//! Real GTA VI 1.0.2.1 weapon & optic mesh loader (Method 1: read straight from the
//! operator's own game install, cache compact meshes locally, zero bundled assets).
//!
//! Pipeline:
//! 1. Locate the game folder (Darner `game-folder.txt` or VODKA `launcher-config.json`,
//!    plus an explicit `BESO_GAME_DIR` override).
//! 2. Open `data.rpf` with the vendored vicerpf read path; keys/cipher tables are read
//!    from the local `game_scarlett_master.exe` at run time.
//! 3. Descend into the nested `models/weapons.rpf` archive and decode the requested
//!    `.zdr` / `.zft` resources (RSC8 decoded: system block + graphics block).
//! 4. Unpack Drawable → LOD0 → Model → Geometry: packed positions, octahedral normals,
//!    UV0, cluster index buffer; split solid housing/paintable geometry from transparent
//!    lens geometry by the shader's render group (`shader + 0x39 & 0x7F == 1`).
//! 5. Cache the compact binary mesh under `%LOCALAPPDATA%\BesoOptics\mesh-cache\`, so
//!    later launches load in well under 10 ms. Corrupt or stale caches fail closed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::mesh3d::Optic3dKind;
use crate::rpf9::exe::Exe;
use crate::rpf9::hash::name64;
use crate::rpf9::rpf::{Archive, Entry};

const SYS_BASE: u64 = 0x5000_0000;
const GFX_BASE: u64 = 0x6000_0000;
const RSC8_MAGIC: u32 = 0x3843_5352; // "RSC8" little-endian
const CACHE_MAGIC: &[u8; 4] = b"BMSH";
const CACHE_VERSION: u32 = 1;
const MAX_VERTS: usize = 2_000_000;
const MAX_INDICES: usize = 6_000_000;

/// Material code carried per vertex. The GL shaders map these to PBR constants and,
/// for BesoSkins, decide whether the live camo texture is sampled on the UV.
pub const MAT_ANODIZED: f32 = 0.0; // optic housing / wrapped weapon body (paintable)
pub const MAT_GUNMETAL: f32 = 1.0; // bare steel / non-paintable hardware
pub const MAT_POLYMER: f32 = 2.0; // matte polymer grip / furniture
pub const MAT_LENS: f32 = 3.0; // transparent lens glass

/// One unpacked vertex: 9 floats in the GL VBO (`pos, normal, uv, mat`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub mat: f32,
}

pub const VERT_FLOATS: usize = 9;

/// A decoded real model split into its solid body and its transparent lens.
#[derive(Clone, Debug)]
pub struct RealMesh {
    pub name: String,
    pub verts: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub lens_verts: Vec<MeshVertex>,
    pub lens_indices: Vec<u32>,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl RealMesh {
    /// Centre of the lens submesh (or of the body when the model has no lens).
    pub fn lens_center(&self) -> [f32; 3] {
        let src: &[MeshVertex] = if !self.lens_verts.is_empty() { &self.lens_verts } else { &self.verts };
        if src.is_empty() {
            return [0.0; 3];
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in src {
            for k in 0..3 {
                lo[k] = lo[k].min(v.pos[k]);
                hi[k] = hi[k].max(v.pos[k]);
            }
        }
        [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5]
    }

    /// Half-extents of the lens submesh in its own Y/Z plane (used to calibrate the
    /// nominal aperture so the real optic frames identically to the procedural one).
    pub fn lens_half_extents(&self) -> [f32; 2] {
        if self.lens_verts.is_empty() {
            return [0.0, 0.0];
        }
        let c = self.lens_center();
        let mut rx: f32 = 0.0;
        let mut ry: f32 = 0.0;
        for v in &self.lens_verts {
            rx = rx.max((v.pos[1] - c[1]).abs());
            ry = ry.max((v.pos[2] - c[2]).abs());
        }
        [rx, ry]
    }
}

/// Which game file backs an optic preview kind.
pub fn optic_asset_name(kind: Optic3dKind) -> &'static str {
    match kind {
        Optic3dKind::StiffTipDot => "w_at_optic_dot_02",
        Optic3dKind::EoTechHolo => "w_at_optic_holo_01",
        Optic3dKind::PistolReflex => "w_at_pi_optic_holo_01",
        Optic3dKind::RifleDot01 => "w_at_optic_dot_01",
        Optic3dKind::Sniper8x => "w_at_optic_scope_04",
        Optic3dKind::Lpvo6x => "w_at_optic_scope_02",
        Optic3dKind::Acog4x => "w_at_optic_scope_01",
    }
}

// ============================================================================
// Resource decoding (pure, testable, fail-closed)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoaderError {
    BadMagic,
    Truncated(&'static str),
    BadPointer(&'static str),
    Unsupported(&'static str),
    TooLarge(&'static str),
    NonFinite(&'static str),
    Io(String),
}

impl std::fmt::Display for LoaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoaderError::BadMagic => write!(f, "not an RSC8 resource"),
            LoaderError::Truncated(w) => write!(f, "truncated resource: {w}"),
            LoaderError::BadPointer(w) => write!(f, "pointer out of range: {w}"),
            LoaderError::Unsupported(w) => write!(f, "unsupported model layout: {w}"),
            LoaderError::TooLarge(w) => write!(f, "model exceeds size gate: {w}"),
            LoaderError::NonFinite(w) => write!(f, "non-finite vertex data: {w}"),
            LoaderError::Io(w) => write!(f, "io: {w}"),
        }
    }
}

impl std::error::Error for LoaderError {}

/// A decoded resource split into its system and graphics blocks.
struct Res<'a> {
    sys: &'a [u8],
    gfx: &'a [u8],
}

fn u16le(b: &[u8], at: usize) -> Result<u16, LoaderError> {
    let s = b.get(at..at + 2).ok_or(LoaderError::Truncated("u16"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(b: &[u8], at: usize) -> Result<u32, LoaderError> {
    let s = b.get(at..at + 4).ok_or(LoaderError::Truncated("u32"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn u64le(b: &[u8], at: usize) -> Result<u64, LoaderError> {
    let s = b.get(at..at + 8).ok_or(LoaderError::Truncated("u64"))?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn f32le(b: &[u8], at: usize) -> Result<f32, LoaderError> {
    Ok(f32::from_le_bytes(u32le(b, at)?.to_le_bytes()))
}

fn vec3f(b: &[u8], at: usize) -> Result<[f32; 3], LoaderError> {
    Ok([f32le(b, at)?, f32le(b, at + 4)?, f32le(b, at + 8)?])
}

fn add_at(base: usize, delta: usize) -> Result<usize, LoaderError> {
    base.checked_add(delta).ok_or(LoaderError::Truncated("offset overflow"))
}

fn mul_at(a: usize, b: usize) -> Result<usize, LoaderError> {
    a.checked_mul(b).ok_or(LoaderError::TooLarge("count * stride overflow"))
}

impl<'a> Res<'a> {
    fn sp(&self, at: usize) -> Result<Option<usize>, LoaderError> {
        let p = u64le(self.sys, at)?;
        if p == 0 {
            return Ok(None);
        }
        if p < SYS_BASE {
            return Ok(None);
        }
        let off = p - SYS_BASE;
        if off < self.sys.len() as u64 {
            Ok(Some(off as usize))
        } else if p >= GFX_BASE {
            // A graphics pointer where a system pointer was expected: treat as absent.
            Ok(None)
        } else {
            Err(LoaderError::BadPointer("system"))
        }
    }

    fn gp(&self, at: usize) -> Result<Option<usize>, LoaderError> {
        let p = u64le(self.sys, at)?;
        if p < GFX_BASE {
            return Ok(None);
        }
        let off = p - GFX_BASE;
        if off < self.gfx.len() as u64 {
            Ok(Some(off as usize))
        } else {
            Err(LoaderError::BadPointer("graphics"))
        }
    }

    fn sys_str(&self, at: usize) -> Option<String> {
        let o = self.sp(at).ok()??;
        let end = self.sys.get(o..)?.iter().position(|&c| c == 0)? + o;
        Some(String::from_utf8_lossy(&self.sys[o..end]).into_owned())
    }
}

/// Split raw decoded entry bytes into sys/gfx. Accepts both the loose RSC8 container
/// (16-byte header) and the raw RPF-extracted resource (needs the virtual block size).
pub fn split_resource<'a>(bytes: &'a [u8], virt: Option<u64>) -> Result<(&'a [u8], &'a [u8]), LoaderError> {
    if bytes.len() >= 16 && u32le(bytes, 0)? == RSC8_MAGIC {
        let sys_flags = u32le(bytes, 8)?;
        let sys_size = (sys_flags & 0x7FFF_FFF0) as usize;
        let start = 16usize;
        let end = start.checked_add(sys_size).ok_or(LoaderError::Truncated("rsc8 sys size"))?;
        if sys_size == 0 || end > bytes.len() {
            return Err(LoaderError::Truncated("rsc8 system block"));
        }
        return Ok((&bytes[start..end], &bytes[end..]));
    }
    let virt = virt.ok_or(LoaderError::BadMagic)? as usize;
    if virt == 0 || virt >= bytes.len() {
        return Err(LoaderError::Truncated("virtual block size"));
    }
    Ok((&bytes[..virt], &bytes[virt..]))
}

#[derive(Clone, Debug)]
struct Decl {
    offsets: Vec<u32>,
    sizes: Vec<u8>,
    encs: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Buf {
    count: u32,
    unit: usize,
    data: usize,
}

fn read_buffer(r: &Res<'_>, at: usize) -> Result<Buf, LoaderError> {
    let count = u32le(r.sys, add_at(at, 8)?)?;
    let stride = u16le(r.sys, add_at(at, 12)?)? & 0x0FFF;
    let data = r.gp(add_at(at, 24)?)?.ok_or(LoaderError::BadPointer("buffer data"))?;
    if stride == 0 {
        return Err(LoaderError::Truncated("zero buffer stride"));
    }
    Ok(Buf { count, unit: stride as usize, data })
}

fn read_decl(r: &Res<'_>, at: usize) -> Result<Decl, LoaderError> {
    if add_at(at, 0x138)? + 1 > r.sys.len() {
        return Err(LoaderError::Truncated("vertex declaration"));
    }
    let mut offsets = Vec::with_capacity(52);
    let mut sizes = Vec::with_capacity(52);
    let mut encs = Vec::with_capacity(52);
    for s in 0..52usize {
        offsets.push(u32le(r.sys, at + s * 4)?);
        sizes.push(r.sys[at + 0xD0 + s]);
        encs.push(r.sys[at + 0x104 + s]);
    }
    Ok(Decl { offsets, sizes, encs })
}

/// Unpack the cluster index buffer into a triangle list of vertex indices.
fn unpack_indices(ib: &[u8], buf_len: usize) -> Result<Vec<u32>, LoaderError> {
    if buf_len < 12 || buf_len > ib.len() {
        return Err(LoaderError::Truncated("index buffer"));
    }
    let b = &ib[..buf_len];
    let cnt = u16le(b, 0)? as usize;
    let _flags = u16le(b, 2)?;
    let ntri = u32le(b, 4)? as usize;
    let nref = u32le(b, 8)? as usize;
    if cnt == 0 || cnt > 65535 {
        return Err(LoaderError::Unsupported("meshlet count"));
    }
    let table_end = 12usize.checked_add(mul_at(cnt, 16)?).ok_or(LoaderError::TooLarge("cluster table"))?;
    let tri_end = table_end.checked_add(mul_at(ntri, 4)?).ok_or(LoaderError::TooLarge("cluster tris"))?;
    if ntri * 3 > MAX_INDICES || nref > MAX_INDICES {
        return Err(LoaderError::TooLarge("index counts"));
    }
    let narrow_end = tri_end.checked_add(mul_at(nref, 2)?).ok_or(LoaderError::TooLarge("cluster refs"))?;
    let wide_end = tri_end.checked_add(mul_at(nref, 4)?).ok_or(LoaderError::TooLarge("cluster refs"))?;
    // Wide (u32) references are used when the narrow layout does not fill the buffer.
    let wide = narrow_end > buf_len && wide_end <= buf_len;
    if !wide && narrow_end > buf_len {
        return Err(LoaderError::Truncated("cluster refs"));
    }
    let read_ref = |i: usize| -> Result<u32, LoaderError> {
        if wide { u32le(b, tri_end + 4 * i) } else { Ok(u16le(b, tri_end + 2 * i)? as u32) }
    };
    // Meshlet first-reference / first-triangle are stored as wrapping u16s.
    let mut starts: Vec<(usize, usize)> = Vec::with_capacity(cnt);
    let mut last = (0usize, 0usize);
    for k in 0..cnt {
        let rec = 12 + 16 * k;
        let mut v = u16le(b, rec + 4)? as usize;
        let mut t = u16le(b, rec + 6)? as usize;
        while v < last.0 {
            v += 1 << 16;
        }
        while t < last.1 {
            t += 1 << 16;
        }
        if v > nref || t > ntri {
            return Err(LoaderError::Unsupported("meshlet start"));
        }
        starts.push((v, t));
        last = (v, t);
    }
    let mut out = Vec::with_capacity(ntri * 3);
    let mut max_index: u32 = 0;
    for k in 0..cnt {
        let (vb0, t0) = starts[k];
        let (vb1, t1) = if k + 1 < cnt { starts[k + 1] } else { (nref, ntri) };
        if t0 > t1 || t1 > ntri || vb0 > vb1 || vb1 > nref {
            return Err(LoaderError::Unsupported("meshlet range"));
        }
        let span = vb1 - vb0;
        for t in t0..t1 {
            let w = u32le(b, table_end + 4 * t)?;
            for shift in [0u32, 7, 14] {
                let local = ((w >> shift) & 0x7F) as usize;
                if local >= span {
                    return Err(LoaderError::Unsupported("meshlet local index"));
                }
                let idx = read_ref(vb0 + local)?;
                max_index = max_index.max(idx);
                out.push(idx);
            }
        }
    }
    if max_index as usize >= MAX_VERTS {
        return Err(LoaderError::TooLarge("vertex index"));
    }
    Ok(out)
}

fn decode_position(q: u64, order: u32, off: [f32; 3], scale: [f32; 3]) -> Result<[f32; 3], LoaderError> {
    let f = [
        ((q >> 8) & 0xFF_FFFF) as f32,
        (((q >> 32) & 0xFFFF) << 8 | (q & 0xFF)) as f32,
        (q >> 48) as f32,
    ];
    let v = [f[0] * scale[0] + off[0], f[1] * scale[1] + off[1], f[2] * scale[2] + off[2]];
    let ord: [usize; 3] = match order {
        0 => [2, 1, 0],
        1 => [1, 2, 0],
        2 => [0, 1, 2],
        _ => return Err(LoaderError::Unsupported("position axis order")),
    };
    Ok([v[ord[0]], v[ord[1]], v[ord[2]]])
}

fn octahedral_normal(w: u32) -> [f32; 3] {
    let bits = if w >> 31 == 1 { 10 } else { 8 };
    let max = ((1u32 << bits) - 1) as f32;
    let field = |k: u32| ((w >> (bits * k)) & ((1u32 << bits) - 1)) as f32 / max * 2.0 - 1.0;
    let (x, y) = (field(0), field(1));
    let z = 1.0 - x.abs() - y.abs();
    let fold = (-z).max(0.0);
    let v = [x - fold.copysign(x), y - fold.copysign(y), z];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 && l.is_finite() { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

fn field10(w: u32, k: u32) -> f32 {
    ((w >> (10 * k)) & 0x3FF) as f32 / 1023.0 * 2.0 - 1.0
}

/// Decode one geometry's vertices into `verts` (with the supplied material code) and
/// append its triangles to `indices` with the geometry's vertex base offset.
fn decode_geometry(
    r: &Res<'_>,
    geom_at: usize,
    mat: f32,
    verts: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
) -> Result<(), LoaderError> {
    let vb_at = r.sp(add_at(geom_at, 8)?)?.ok_or(LoaderError::BadPointer("vertex buffer"))?;
    let vb = read_buffer(r, vb_at)?;
    let vb_len = mul_at(vb.count as usize, vb.unit)?;
    let vb_bytes = r.gfx.get(vb.data..add_at(vb.data, vb_len)?).ok_or(LoaderError::Truncated("vertex data"))?;
    if vb_bytes.len() < 0x80 {
        return Err(LoaderError::Truncated("vertex header"));
    }
    let decl_at = r.sp(add_at(vb_at, 0x40)?)?.ok_or(LoaderError::BadPointer("vertex declaration"))?;
    let decl = read_decl(r, decl_at)?;
    let declared = u32le(r.sys, add_at(decl_at, 0x138)?)? >> 10;

    let meshlet_at = r.sp(add_at(geom_at, 0x40)?)?.ok_or(LoaderError::BadPointer("meshlet object"))?;
    let ib_at = r.sp(meshlet_at)?.ok_or(LoaderError::BadPointer("index buffer"))?;
    let ib = read_buffer(r, ib_at)?;
    let ib_len = mul_at(ib.count as usize, ib.unit)?;
    let ib_bytes = r.gfx.get(ib.data..add_at(ib.data, ib_len)?).ok_or(LoaderError::Truncated("index data"))?;
    let geo_indices = unpack_indices(ib_bytes, ib_len)?;
    if geo_indices.is_empty() {
        return Ok(());
    }
    let n = (*geo_indices.iter().max().unwrap() as usize) + 1;
    if n > MAX_VERTS || n > declared as usize {
        return Err(LoaderError::Unsupported("vertex count exceeds declaration"));
    }

    // Positions: slot 0.
    let (psize, pty) = (decl.sizes[0], decl.encs[0]);
    let pos_off = decl.offsets[0] as usize;
    match (psize, pty) {
        (8, 0x10) => {
            let end = add_at(pos_off, mul_at(n, 8)?)?;
            if end > vb_bytes.len() {
                return Err(LoaderError::Truncated("positions"));
            }
            let order = u32le(vb_bytes, 0x6C)?;
            let off = vec3f(vb_bytes, 0x60)?;
            let scale = vec3f(vb_bytes, 0x70)?;
            for i in 0..n {
                let q = u64le(vb_bytes, pos_off + 8 * i)?;
                verts.push(MeshVertex { pos: decode_position(q, order, off, scale)?, normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0], mat });
            }
        }
        (12, 6) => {
            let end = add_at(pos_off, mul_at(n, 12)?)?;
            if end > vb_bytes.len() {
                return Err(LoaderError::Truncated("positions"));
            }
            for i in 0..n {
                verts.push(MeshVertex { pos: vec3f(vb_bytes, pos_off + 12 * i)?, normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0], mat });
            }
        }
        _ => return Err(LoaderError::Unsupported("position format")),
    }
    let base = verts.len() - n;

    // Normals: slot 4 (optional; defaults to +Z).
    let (nsize, nty) = (decl.sizes[4], decl.encs[4]);
    if nsize != 0 {
        let noff = decl.offsets[4] as usize;
        let bytes_per = nsize as usize;
        if add_at(noff, mul_at(n, bytes_per)?)? > vb_bytes.len() {
            return Err(LoaderError::Truncated("normals"));
        }
        for i in 0..n {
            let at = noff + i * bytes_per;
            let nrm = match (nsize, nty) {
                (4, 0x29) => octahedral_normal(u32le(vb_bytes, at)?),
                (4, 0x18) => {
                    let w = u32le(vb_bytes, at)?;
                    let v = [field10(w, 0), field10(w, 1), field10(w, 2)];
                    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                    if l > 0.0 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
                }
                (12, 6) => vec3f(vb_bytes, at)?,
                _ => return Err(LoaderError::Unsupported("normal format")),
            };
            if nrm.iter().all(|v| v.is_finite()) {
                verts[base + i].normal = nrm;
            } else {
                return Err(LoaderError::NonFinite("normal"));
            }
        }
    }

    // UV0: slot 28 (optional; defaults to 0,0).
    let (usize_b, uty) = (decl.sizes[28], decl.encs[28]);
    if usize_b != 0 {
        let uoff = decl.offsets[28] as usize;
        let bytes_per = usize_b as usize;
        if add_at(uoff, mul_at(n, bytes_per)?)? > vb_bytes.len() {
            return Err(LoaderError::Truncated("uv0"));
        }
        for i in 0..n {
            let at = uoff + i * bytes_per;
            let uv = match (usize_b, uty) {
                (4, 0x26) => [
                    u16le(vb_bytes, at)? as i16 as f32 / 8192.0,
                    u16le(vb_bytes, at + 2)? as i16 as f32 / 8192.0,
                ],
                (8, 0x10) => [f32le(vb_bytes, at)?, f32le(vb_bytes, at + 4)?],
                _ => return Err(LoaderError::Unsupported("uv format")),
            };
            if !uv[0].is_finite() || !uv[1].is_finite() {
                return Err(LoaderError::NonFinite("uv"));
            }
            verts[base + i].uv = uv;
        }
    }

    for v in &verts[base..] {
        if !v.pos.iter().all(|c| c.is_finite()) {
            return Err(LoaderError::NonFinite("position"));
        }
    }
    for idx in geo_indices {
        indices.push(base as u32 + idx);
    }
    Ok(())
}

/// Shader table of a drawable: (name hash, render group).
struct ShaderInfo {
    hash: u32,
    group: u8,
}

fn read_shaders(r: &Res<'_>, drawable: usize) -> Result<Vec<ShaderInfo>, LoaderError> {
    let Some(group) = r.sp(add_at(drawable, 16)?)? else {
        return Ok(Vec::new());
    };
    let count = u16le(r.sys, add_at(group, 24)?)? as usize;
    if count > 4096 {
        return Err(LoaderError::TooLarge("shader count"));
    }
    let Some(list) = r.sp(add_at(group, 16)?)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let Some(sh) = r.sp(add_at(list, i * 8)?)? else {
            return Err(LoaderError::BadPointer("shader"));
        };
        let hash = u32le(r.sys, sh)?;
        let group = *r.sys.get(sh + 0x39).ok_or(LoaderError::Truncated("shader group"))? & 0x7F;
        out.push(ShaderInfo { hash, group });
    }
    Ok(out)
}

/// Material code for a shader when decoding optics versus weapon wraps.
fn material_for(sh: Option<&ShaderInfo>, for_skins: bool) -> f32 {
    let Some(sh) = sh else { return MAT_ANODIZED };
    if sh.group == 1 {
        return MAT_LENS;
    }
    if for_skins {
        // Paintable wrap shaders identified on weapon hardware; anything else is
        // bare gunmetal/polymer that the live camo must not cover.
        match sh.hash {
            0xE68A_4A98 | 0xBCF0_3FC1 => MAT_ANODIZED,
            0x3C1D_7B9A | 0x2F6A_1D44 => MAT_POLYMER,
            _ => MAT_GUNMETAL,
        }
    } else {
        MAT_ANODIZED
    }
}

fn decode_drawable(r: &Res<'_>, drawable: usize, for_skins: bool) -> Result<RealMesh, LoaderError> {
    let name = r.sys_str(add_at(drawable, 168)?).unwrap_or_else(|| "real_mesh".to_string());
    let shaders = read_shaders(r, drawable)?;
    let lod = r.sp(add_at(drawable, 80)?)?.ok_or(LoaderError::BadPointer("lod group"))?;
    let model_count = u16le(r.sys, add_at(lod, 8)?)? as usize;
    let model_list = r.sp(lod)?.ok_or(LoaderError::BadPointer("model list"))?;
    if model_count == 0 {
        return Err(LoaderError::Unsupported("no LOD models"));
    }
    let model = r.sp(add_at(model_list, 0)?)?.ok_or(LoaderError::BadPointer("model"))?;
    let geom_count = u16le(r.sys, add_at(model, 16)?)? as usize;
    let geom_list = r.sp(add_at(model, 8)?)?.ok_or(LoaderError::BadPointer("geometry list"))?;
    if geom_count == 0 || geom_count > 256 {
        return Err(LoaderError::Unsupported("geometry count"));
    }
    let shader_idx_ptr = r.sp(add_at(model, 32)?)?;

    let mut verts = Vec::new();
    let mut indices = Vec::new();
    let mut lens_verts = Vec::new();
    let mut lens_indices = Vec::new();
    for gi in 0..geom_count {
        let Some(g) = r.sp(add_at(geom_list, gi * 8)?)? else {
            continue;
        };
        let sidx = match shader_idx_ptr {
            Some(sp) => u16le(r.sys, add_at(sp, gi * 2)?)? as usize,
            None => gi,
        };
        let sh = shaders.get(sidx).or_else(|| shaders.get(gi));
        let mat = material_for(sh, for_skins);
        if mat == MAT_LENS {
            decode_geometry(r, g, mat, &mut lens_verts, &mut lens_indices)?;
        } else {
            decode_geometry(r, g, mat, &mut verts, &mut indices)?;
        }
    }
    if verts.is_empty() && lens_verts.is_empty() {
        return Err(LoaderError::Unsupported("empty model"));
    }
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in verts.iter().chain(lens_verts.iter()) {
        for k in 0..3 {
            lo[k] = lo[k].min(v.pos[k]);
            hi[k] = hi[k].max(v.pos[k]);
        }
    }
    Ok(RealMesh { name, verts, indices, lens_verts, lens_indices, min: lo, max: hi })
}

/// Decode a complete resource: `kind` selects the drawable root layout (`true` = `.zft`
/// fragment whose root at +0x18 points at the drawable array, `false` = `.zdr` root).
pub fn decode_resource(bytes: &[u8], virt: Option<u64>, fragment: bool, for_skins: bool) -> Result<RealMesh, LoaderError> {
    let (sys, gfx) = split_resource(bytes, virt)?;
    let r = Res { sys, gfx };
    let drawable = if fragment {
        let count = u16le(sys, 0x30)?;
        let arr = r.sp(0x18)?.ok_or(LoaderError::BadPointer("fragment drawables"))?;
        if count == 0 {
            return Err(LoaderError::Unsupported("fragment has no drawables"));
        }
        arr
    } else {
        0
    };
    decode_drawable(&r, drawable, for_skins)
}

// ============================================================================
// Compact binary mesh cache
// ============================================================================

fn fnv1a64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn write_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn encode_mesh(m: &RealMesh) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + (m.verts.len() + m.lens_verts.len()) * 36);
    out.extend_from_slice(CACHE_MAGIC);
    write_u32(&mut out, CACHE_VERSION);
    write_u32(&mut out, m.name.len() as u32);
    out.extend_from_slice(m.name.as_bytes());
    write_u32(&mut out, m.verts.len() as u32);
    write_u32(&mut out, m.indices.len() as u32);
    write_u32(&mut out, m.lens_verts.len() as u32);
    write_u32(&mut out, m.lens_indices.len() as u32);
    for v in m.min.iter().chain(m.max.iter()) {
        write_f32(&mut out, *v);
    }
    for verts in [&m.verts, &m.lens_verts] {
        for v in verts.iter() {
            for f in v.pos.iter().chain(v.normal.iter()).chain(v.uv.iter()).chain(std::iter::once(&v.mat)) {
                write_f32(&mut out, *f);
            }
        }
    }
    for i in &m.indices {
        write_u32(&mut out, *i);
    }
    for i in &m.lens_indices {
        write_u32(&mut out, *i);
    }
    let sum = fnv1a64(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    out
}

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], LoaderError> {
        let end = self.at.checked_add(n).ok_or(LoaderError::Truncated("cache"))?;
        let s = self.b.get(self.at..end).ok_or(LoaderError::Truncated("cache"))?;
        self.at = end;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, LoaderError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn f32(&mut self) -> Result<f32, LoaderError> {
        Ok(f32::from_le_bytes(self.u32()?.to_le_bytes()))
    }
    fn verts(&mut self, n: usize) -> Result<Vec<MeshVertex>, LoaderError> {
        if n > MAX_VERTS {
            return Err(LoaderError::TooLarge("cache verts"));
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let pos = [self.f32()?, self.f32()?, self.f32()?];
            let normal = [self.f32()?, self.f32()?, self.f32()?];
            let uv = [self.f32()?, self.f32()?];
            let mat = self.f32()?;
            if !pos.iter().chain(normal.iter()).chain(uv.iter()).chain(std::iter::once(&mat)).all(|f| f.is_finite()) {
                return Err(LoaderError::NonFinite("cache vertex"));
            }
            out.push(MeshVertex { pos, normal, uv, mat });
        }
        Ok(out)
    }
    fn indices(&mut self, n: usize, vert_count: usize) -> Result<Vec<u32>, LoaderError> {
        if n > MAX_INDICES {
            return Err(LoaderError::TooLarge("cache indices"));
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let v = self.u32()?;
            if v as usize >= vert_count {
                return Err(LoaderError::Unsupported("cache index out of range"));
            }
            out.push(v);
        }
        Ok(out)
    }
}

fn decode_mesh_cache(bytes: &[u8]) -> Result<RealMesh, LoaderError> {
    if bytes.len() < 8 || &bytes[..4] != CACHE_MAGIC {
        return Err(LoaderError::BadMagic);
    }
    let body = &bytes[..bytes.len() - 8];
    let stored = u64le(bytes, bytes.len() - 8)?;
    if fnv1a64(body) != stored {
        return Err(LoaderError::Truncated("cache checksum"));
    }
    let mut c = Cursor { b: body, at: 4 };
    if c.u32()? != CACHE_VERSION {
        return Err(LoaderError::Unsupported("cache version"));
    }
    let name_len = c.u32()? as usize;
    let name = String::from_utf8_lossy(c.take(name_len)?).into_owned();
    let nv = c.u32()? as usize;
    let ni = c.u32()? as usize;
    let nlv = c.u32()? as usize;
    let nli = c.u32()? as usize;
    let mut min = [0f32; 3];
    let mut max = [0f32; 3];
    for k in 0..3 {
        min[k] = c.f32()?;
    }
    for k in 0..3 {
        max[k] = c.f32()?;
    }
    let verts = c.verts(nv)?;
    let lens_verts = c.verts(nlv)?;
    let indices = c.indices(ni, nv)?;
    let lens_indices = c.indices(nli, nlv)?;
    if c.at != body.len() {
        return Err(LoaderError::Truncated("cache trailing bytes"));
    }
    Ok(RealMesh { name, verts, indices, lens_verts, lens_indices, min, max })
}

// ============================================================================
// Game folder detection, archive extraction, global cache
// ============================================================================

fn valid_game_dir(dir: &Path) -> bool {
    dir.join("data.rpf").is_file() && dir.join("game_scarlett_master.exe").is_file()
}

fn strip_quotes(s: &str) -> &str {
    s.trim().trim_matches('"').trim()
}

/// Extract `"gameDir" : "..."` from VODKA's launcher-config.json without a JSON crate.
fn vodka_game_dir(json: &str) -> Option<String> {
    let idx = json.find("\"gameDir\"")?;
    let rest = &json[idx + "\"gameDir\"".len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let quote = after.find('"')?;
    let body = &after[quote + 1..];
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(match next {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                }
            }
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

/// Auto-locate the operator's GTA VI `game` folder. `BESO_GAME_DIR` overrides.
pub fn find_game_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("BESO_GAME_DIR") {
        let p = PathBuf::from(strip_quotes(&dir));
        if valid_game_dir(&p) {
            return Some(p);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let f = Path::new(&local).join("darner").join("game-folder.txt");
        if let Ok(txt) = std::fs::read_to_string(&f) {
            let p = PathBuf::from(strip_quotes(&txt));
            if valid_game_dir(&p) {
                return Some(p);
            }
        }
    }
    if let Ok(roam) = std::env::var("APPDATA") {
        let f = Path::new(&roam).join("app.skuza.vodka").join("launcher-config.json");
        if let Ok(txt) = std::fs::read_to_string(&f) {
            if let Some(dir) = vodka_game_dir(&txt) {
                let p = PathBuf::from(dir);
                if valid_game_dir(&p) {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    Some(base.join("BesoOptics").join("mesh-cache"))
}

fn cache_path(key: &str) -> Option<PathBuf> {
    Some(cache_dir()?.join(format!("{key}.mesh")))
}

/// Read a cached mesh, failing closed to `None` on corruption.
fn load_cached(key: &str) -> Option<RealMesh> {
    let p = cache_path(key)?;
    let bytes = std::fs::read(p).ok()?;
    decode_mesh_cache(&bytes).ok()
}

fn store_cached(key: &str, mesh: &RealMesh) {
    let Some(p) = cache_path(key) else { return };
    let Some(dir) = p.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let bytes = encode_mesh(mesh);
    let tmp = p.with_extension("mesh.tmp");
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

fn entry_for<'a>(archive: &'a Archive, name: &str) -> Option<&'a Entry> {
    let h = name64(name);
    archive.entries.iter().find(|e| e.name == h && e.ty != Some(0))
}

struct GameArchive {
    exe: Exe,
    weapons: Archive,
}

fn open_weapons_archive(game_dir: &Path) -> Result<GameArchive, LoaderError> {
    let exe_path = game_dir.join("game_scarlett_master.exe");
    let exe = Exe::load(&exe_path).map_err(|e| LoaderError::Io(format!("exe: {e:#}")))?;
    let data = Archive::open(&exe, &game_dir.join("data.rpf")).map_err(|e| LoaderError::Io(format!("data.rpf: {e:#}")))?;
    // RPF9 hashes the lowercase path without its type extension ("models/weapons.rpf" -> "models/weapons").
    let nested = data
        .entries
        .iter()
        .find(|e| e.name == name64("models/weapons") && data.is_archive(e))
        .ok_or_else(|| LoaderError::Io("models/weapons.rpf not in data.rpf".into()))?;
    let weapons = data
        .nested(&exe, nested, "models/weapons.rpf")
        .map_err(|e| LoaderError::Io(format!("models/weapons.rpf: {e:#}")))?;
    Ok(GameArchive { exe, weapons })
}

/// Extract and decode one asset (by base name, e.g. `w_at_optic_holo_01`) from the
/// operator's archive, or return the cached mesh.
fn load_asset(ga: &GameArchive, key: &str, asset: &str) -> Result<RealMesh, LoaderError> {
    let entry = entry_for(&ga.weapons, asset).ok_or(LoaderError::Unsupported("asset not found"))?;
    let fragment = entry.ty == Some(3);
    let bytes = ga.weapons.read(&ga.exe, entry).map_err(|e| LoaderError::Io(format!("{asset}: {e:#}")))?;
    let virt = if entry.virt == 0 { None } else { Some(entry.virt) };
    let mesh = decode_resource(&bytes, virt, fragment, false)?;
    store_cached(key, &mesh);
    Ok(mesh)
}

static OPTIC_CACHE: OnceLock<Mutex<HashMap<&'static str, Arc<RealMesh>>>> = OnceLock::new();
static PROBE_DONE: OnceLock<Mutex<bool>> = OnceLock::new();
static PRELOAD_PENDING: AtomicBool = AtomicBool::new(false);

fn optic_cache() -> &'static Mutex<HashMap<&'static str, Arc<RealMesh>>> {
    OPTIC_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn kind_key(kind: Optic3dKind) -> &'static str {
    match kind {
        Optic3dKind::StiffTipDot => "optic_stiff_tip_dot",
        Optic3dKind::EoTechHolo => "optic_eotech_holo",
        Optic3dKind::PistolReflex => "optic_pistol_reflex",
        Optic3dKind::RifleDot01 => "optic_rifle_dot01",
        Optic3dKind::Sniper8x => "optic_sniper_8x",
        Optic3dKind::Lpvo6x => "optic_lpvo_6x",
        Optic3dKind::Acog4x => "optic_acog_4x",
    }
}

/// Non-blocking lookup used by the renderer. Returns the real mesh once the
/// background preload has finished a successful extraction.
pub fn try_real_optic(kind: Optic3dKind) -> Option<Arc<RealMesh>> {
    optic_cache().lock().ok()?.get(kind_key(kind)).cloned()
}

/// Load cached meshes immediately (fast path) and kick off a background extraction
/// of any missing ones. Safe to call once at startup; repeat calls are no-ops.
pub fn preload_real_optics() {
    let done = PROBE_DONE.get_or_init(|| Mutex::new(false));
    {
        let Ok(mut d) = done.lock() else { return };
        if *d {
            return;
        }
        *d = true;
    }
    // Fast path: cached meshes on this thread (each decode is a few ms).
    let mut have: HashMap<&'static str, Arc<RealMesh>> = HashMap::new();
    let mut missing: Vec<(&'static str, &'static str, Optic3dKind)> = Vec::new();
    for kind in Optic3dKind::ALL {
        let key = kind_key(kind);
        if let Some(m) = load_cached(key) {
            have.insert(key, Arc::new(m));
        } else {
            missing.push((key, optic_asset_name(kind), kind));
        }
    }
    if let Ok(mut c) = optic_cache().lock() {
        c.extend(have);
    }
    if missing.is_empty() {
        return;
    }
    PRELOAD_PENDING.store(true, Ordering::Release);
    std::thread::spawn(move || {
        if let Some(dir) = find_game_dir() {
            if let Ok(ga) = open_weapons_archive(&dir) {
                for (key, asset, _kind) in missing {
                    if let Ok(mesh) = load_asset(&ga, key, asset) {
                        if let Ok(mut c) = optic_cache().lock() {
                            c.insert(key, Arc::new(mesh));
                        }
                    }
                }
            }
        }
        PRELOAD_PENDING.store(false, Ordering::Release);
    });
}

/// True while the background extraction thread is still working on missing meshes.
pub fn preload_pending() -> bool {
    PRELOAD_PENDING.load(Ordering::Acquire)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u32(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(b: &mut [u8], at: usize, v: u64) {
        b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn put_f32(b: &mut [u8], at: usize, v: f32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    const BLOCK: usize = 0x600;

    /// Build a minimal valid decoded RSC8 drawable with one geometry (one triangle).
    fn synthetic_scene() -> Vec<u8> {
        // Layout inside the system block (BLOCK bytes):
        //   0x000 drawable (0x110 bytes)
        //   0x110 shader group / 0x140 lod / 0x150 shader list / 0x160 model list / 0x170 model
        //   0x1B0 shader index list / 0x1C0 geom list / 0x1D0 geometry / 0x220 vertex buffer
        //   0x270 decl (0x13C bytes) / 0x3B0 meshlet obj / 0x3C0 index buffer / 0x400 shader / 0x440 name
        // Graphics block: vertex data at 0x00 (0x80 header + 3 verts), index data at 0x200.
        let mut sys = vec![0u8; BLOCK];
        let mut gfx = vec![0u8; BLOCK];
        let sp = |off: usize| SYS_BASE + off as u64;
        let gp = |off: usize| GFX_BASE + off as u64;
        // drawable: shader group +0x10, bounds +0x30.., lod +0x50, name +0xA8
        put_u64(&mut sys, 0x10, sp(0x110));
        put_u64(&mut sys, 0x50, sp(0x140));
        put_u64(&mut sys, 0xA8, sp(0x440));
        sys[0x440..0x44A].copy_from_slice(b"test_mesh\0");
        // shader group: list +0x10, count +0x18
        put_u64(&mut sys, 0x110 + 0x10, sp(0x150));
        sys[0x110 + 0x18..0x110 + 0x1A].copy_from_slice(&1u16.to_le_bytes());
        put_u64(&mut sys, 0x150, sp(0x400));
        // lod group: models +0, count +8
        put_u64(&mut sys, 0x140, sp(0x160));
        sys[0x140 + 8..0x140 + 10].copy_from_slice(&1u16.to_le_bytes());
        put_u64(&mut sys, 0x160, sp(0x170));
        // model: geoms +8, count +0x10, shader idx +0x20
        put_u64(&mut sys, 0x170 + 8, sp(0x1C0));
        sys[0x170 + 0x10..0x170 + 0x12].copy_from_slice(&1u16.to_le_bytes());
        put_u64(&mut sys, 0x170 + 0x20, sp(0x1B0));
        sys[0x1B0..0x1B2].copy_from_slice(&0u16.to_le_bytes());
        put_u64(&mut sys, 0x1C0, sp(0x1D0));
        // geometry: vb +8, meshlet obj +0x40
        put_u64(&mut sys, 0x1D0 + 8, sp(0x220));
        put_u64(&mut sys, 0x1D0 + 0x40, sp(0x3B0));
        // vertex buffer: count +8 (units), stride +0xC, data +0x18, decl +0x40
        put_u32(&mut sys, 0x220 + 8, (0x200 / 4) as u32);
        sys[0x220 + 0xC..0x220 + 0xE].copy_from_slice(&4u16.to_le_bytes());
        put_u64(&mut sys, 0x220 + 0x18, gp(0x00));
        put_u64(&mut sys, 0x220 + 0x40, sp(0x270));
        // declaration: slot 0 at 0x80 size 8 enc 0x10, slot 4 at 0xE0 size 4 enc 0x29, slot 28 at 0x100 size 4 enc 0x26
        put_u32(&mut sys, 0x270 + 0, 0x80);
        put_u32(&mut sys, 0x270 + 4 * 4, 0xE0);
        put_u32(&mut sys, 0x270 + 28 * 4, 0x100);
        sys[0x270 + 0xD0 + 0] = 8;
        sys[0x270 + 0x104 + 0] = 0x10;
        sys[0x270 + 0xD0 + 4] = 4;
        sys[0x270 + 0x104 + 4] = 0x29;
        sys[0x270 + 0xD0 + 28] = 4;
        sys[0x270 + 0x104 + 28] = 0x26;
        put_u32(&mut sys, 0x270 + 0x138, 3 << 10); // 3 vertices
        // meshlet object -> index buffer
        put_u64(&mut sys, 0x3B0, sp(0x3C0));
        put_u32(&mut sys, 0x3C0 + 8, (44 / 4) as u32); // 12 header + 16 table + 1 tri * 4 + 3 refs * 2 = 42 -> pad 44
        sys[0x3C0 + 0xC..0x3C0 + 0xE].copy_from_slice(&4u16.to_le_bytes());
        put_u64(&mut sys, 0x3C0 + 0x18, gp(0x200));
        // shader: name hash, render group 0
        put_u32(&mut sys, 0x400, 0xBCF0_3FC1);
        sys[0x400 + 0x39] = 0;

        // Vertex data header
        put_f32(&mut gfx, 0x60, 0.0);
        put_f32(&mut gfx, 0x64, 0.0);
        put_f32(&mut gfx, 0x68, 0.0);
        put_u32(&mut gfx, 0x6C, 0);
        put_f32(&mut gfx, 0x70, 1.0);
        put_f32(&mut gfx, 0x74, 1.0);
        put_f32(&mut gfx, 0x78, 1.0);
        // three vertices: fields A=bits8..31 (z), B=bits32..47|bits0..7 (y), C=bits48..63 (x)
        let mkq = |a: u64, b: u64, c: u64| (a << 8) | (b & 0xFF) | ((b >> 8) << 32) | (c << 48);
        let verts = [(0u64, 0u64, 0u64), (1, 0, 0), (0, 0, 1)]; // (z,y,x) fields
        for (i, (a, b, c)) in verts.iter().enumerate() {
            put_u64(&mut gfx, 0x80 + i * 8, mkq(*a, *b, *c));
            put_u32(&mut gfx, 0xE0 + i * 4, 0x8007_FDFF); // 10-bit octahedral x=511,y=511 (bit31 set) -> +Z
            gfx[0x100 + i * 4..0x100 + i * 4 + 2].copy_from_slice(&(8192i16).to_le_bytes());
        }
        // Index data at gfx+0x200: head, one meshlet table entry, tri word, refs
        let ib = 0x200;
        gfx[ib..ib + 2].copy_from_slice(&1u16.to_le_bytes());
        put_u32(&mut gfx, ib + 4, 1);
        put_u32(&mut gfx, ib + 8, 3);
        gfx[ib + 12..ib + 14].copy_from_slice(&((2u16) | (0u16 << 7)).to_le_bytes());
        gfx[ib + 12 + 4..ib + 12 + 6].copy_from_slice(&0u16.to_le_bytes());
        gfx[ib + 12 + 6..ib + 12 + 8].copy_from_slice(&0u16.to_le_bytes());
        put_u32(&mut gfx, ib + 12 + 16, 0 | (1 << 7) | (2 << 14));
        gfx[ib + 12 + 16 + 4..ib + 12 + 16 + 6].copy_from_slice(&0u16.to_le_bytes());
        gfx[ib + 12 + 16 + 6..ib + 12 + 16 + 8].copy_from_slice(&1u16.to_le_bytes());
        gfx[ib + 12 + 16 + 8..ib + 12 + 16 + 10].copy_from_slice(&2u16.to_le_bytes());

        // Raw extracted resource: sys || gfx, virtual size = sys.len()
        let mut out = sys;
        out.extend_from_slice(&gfx);
        out
    }

    #[test]
    fn synthetic_resource_unpacks_valid_triangle() {
        let bytes = synthetic_scene();
        let mesh = decode_resource(&bytes, Some(BLOCK as u64), false, false).expect("decode synthetic mesh");
        // Axis order 0 maps packed field A (z) to Z and field C (x) to X.
        assert_eq!(mesh.verts[1].pos, [0.0, 0.0, 1.0]);
        assert_eq!(mesh.verts[2].pos, [1.0, 0.0, 0.0]);
        assert_eq!(mesh.verts.len(), 3);
        assert_eq!(mesh.indices, vec![0, 1, 2]);
        assert_eq!(mesh.name, "test_mesh");
        assert!(mesh.verts.iter().all(|v| v.normal.iter().all(|n| n.is_finite())));
        for v in &mesh.verts {
            assert!(v.pos.iter().all(|p| p.is_finite()));
        }
        // normals point to +Z from the octahedral encoding
        for v in &mesh.verts {
            assert!((v.normal[2] - 1.0).abs() < 1e-5, "normal {:?}", v.normal);
        }
        // UV encoded as 8192 -> 1.0
        assert!((mesh.verts[0].uv[0] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn truncated_and_corrupt_inputs_fail_closed() {
        let bytes = synthetic_scene();
        assert!(decode_resource(&[], None, false, false).is_err());
        assert!(decode_resource(&bytes[..16], Some(BLOCK as u64), false, false).is_err());
        assert!(decode_resource(&bytes, Some(0), false, false).is_err());
        assert!(decode_resource(&bytes, Some(1 << 30), false, false).is_err());
        assert!(decode_resource(&bytes[..0x300], Some(BLOCK as u64), false, false).is_err());
        // Bogus pointer inside the system block must error rather than panic.
        let mut bad = bytes.clone();
        put_u64(&mut bad, 0x50, SYS_BASE + 0x9999);
        assert!(decode_resource(&bad, Some(BLOCK as u64), false, false).is_err());
        // Non-finite float position fails closed.
        let mut nan = bytes.clone();
        put_u32(&mut nan, BLOCK + 0x70, f32::NAN.to_bits());
        assert!(matches!(decode_resource(&nan, Some(BLOCK as u64), false, false), Err(LoaderError::NonFinite(_))));
        // Fragment layout pointing nowhere fails closed.
        assert!(decode_resource(&bytes, Some(BLOCK as u64), true, false).is_err());
    }

    #[test]
    fn cache_roundtrip_and_corruption_fail_closed() {
        let bytes = synthetic_scene();
        let mesh = decode_resource(&bytes, Some(BLOCK as u64), false, false).unwrap();
        let enc = encode_mesh(&mesh);
        let back = decode_mesh_cache(&enc).expect("cache roundtrip");
        assert_eq!(back.name, mesh.name);
        assert_eq!(back.verts.len(), mesh.verts.len());
        assert_eq!(back.indices, mesh.indices);
        assert_eq!(back.min, mesh.min);
        let mut corrupt = enc.clone();
        corrupt[10] ^= 0xFF;
        assert!(decode_mesh_cache(&corrupt).is_err());
        assert!(decode_mesh_cache(&enc[..enc.len() - 1]).is_err());
        assert!(decode_mesh_cache(b"nope").is_err());
    }

    #[test]
    fn rsc8_loose_header_splits_blocks() {
        // Loose container: "RSC8", version, sys_flags(size), gfx_flags(size), then blocks.
        let raw = synthetic_scene();
        let mut loose = Vec::new();
        loose.extend_from_slice(&RSC8_MAGIC.to_le_bytes());
        loose.extend_from_slice(&0u32.to_le_bytes());
        loose.extend_from_slice(&((raw.len() - BLOCK) as u32 | 0x8000_0000).to_le_bytes());
        loose.extend_from_slice(&(BLOCK as u32).to_le_bytes());
        loose.extend_from_slice(&raw);
        let (sys, gfx) = split_resource(&loose, None).unwrap();
        assert_eq!(sys.len(), BLOCK);
        assert_eq!(gfx.len(), BLOCK);
        let mesh = decode_resource(&loose, None, false, false).unwrap();
        assert_eq!(mesh.indices, vec![0, 1, 2]);
    }

    #[test]
    #[ignore]
    fn real_game_extract_all_optics() {
        let dir = find_game_dir().expect("game folder auto-detected");
        let ga = open_weapons_archive(&dir).expect("weapons archive opens");
        for kind in Optic3dKind::ALL {
            let asset = optic_asset_name(kind);
            let t = std::time::Instant::now();
            let mesh = load_asset(&ga, kind_key(kind), asset).unwrap_or_else(|e| panic!("{asset}: {e:?}"));
            eprintln!(
                "{asset}: {} verts, {} tris, lens {} verts, {} tris, bbox {:?}..{:?}, took {:?}",
                mesh.verts.len(),
                mesh.indices.len() / 3,
                mesh.lens_verts.len(),
                mesh.lens_indices.len() / 3,
                mesh.min,
                mesh.max,
                t.elapsed()
            );
            eprintln!("   lens_center {:?} lens_half {:?} mats {:?}", mesh.lens_center(), mesh.lens_half_extents(),
                mesh.verts.iter().map(|v| v.mat).fold(Vec::<String>::new(), |mut a, m| { let s = format!("{m:.0}"); if !a.contains(&s) { a.push(s); } a }));
            assert!(!mesh.verts.is_empty() && mesh.indices.len() % 3 == 0);
        }
    }

    #[test]
    fn vodka_config_extracts_gamedir() {
        let json = r#"{ "version": 2, "gameDir": "D:\\Games\\Grand Theft Auto VI\\game", "x": 1 }"#;
        assert_eq!(vodka_game_dir(json).as_deref(), Some("D:\\Games\\Grand Theft Auto VI\\game"));
        assert_eq!(vodka_game_dir("{}"), None);
    }
}
