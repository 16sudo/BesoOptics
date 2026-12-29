//! Native multi-threaded BC7 Mode 6 + Gfx10 64 KiB tiled DGTX v2 (.dgtex) encoder.
//!
//! Matches VISE's reference ttpf.py / dgtex.py bit-for-bit for GTA VI 1.0.2.1's
//! 2048x2048 BC7_UNORM_SRGB 10-mip scope reticle texture (key 0x77C57BD636C982CB).

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::Path;
use std::thread;

use image::{imageops::FilterType, GrayImage, RgbaImage};

pub const HEAD_BYTES: usize = 512;
pub const VERSION: u32 = 2;
pub const ACTION_REPLACE: u32 = 1;
pub const TILE_SIZE: u32 = 65536;
pub const KEY_SCOPE_RETICLE: u64 = 0x77C5_7BD6_36C9_82CB;
pub const POOL_REL: &str = r"data\ttdb\weapons\ttdb_weapons.ttpf";
/// Exact 16-byte stock descriptor from ttdb_weapons.ttpf (base address bits cleared).
pub const STOCK_RETICLE_RECORD: [u8; 16] = [255, 199, 255, 113, 27, 3, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0];
pub const STOCK_RETICLE_PIECES: [u32; 4] = [131_072, 262_144, 1_048_576, 4_194_304];
pub const RETICLE_DATA_BYTES: usize = 5_636_096;
pub const RETICLE_MIPS: usize = 10;

/// Gfx10 64 KiB swizzle pattern for 16-byte BC7 blocks (log2(16) == 4).
const PATTERN_64K_16B: [i8; 16] = [0, 0, 0, 0, 1, -1, 2, -2, -3, 3, -4, 4, -5, 5, -6, 6];
const TILE_ACROSS: usize = 64; // 64 BC7 blocks = 256 px
const TILE_DOWN: usize = 64;
const TAIL_GRID_X: usize = 4;
const TAIL_GRID_Y: usize = 4;
const MAX_TAIL: usize = 12;

const BC7_WEIGHTS: [f32; 16] = [
    0.0 / 64.0,
    4.0 / 64.0,
    9.0 / 64.0,
    13.0 / 64.0,
    17.0 / 64.0,
    21.0 / 64.0,
    26.0 / 64.0,
    30.0 / 64.0,
    34.0 / 64.0,
    38.0 / 64.0,
    43.0 / 64.0,
    47.0 / 64.0,
    51.0 / 64.0,
    55.0 / 64.0,
    60.0 / 64.0,
    64.0 / 64.0,
];

#[inline]
fn swizzle_part(v: usize, from_x: bool) -> usize {
    let mut acc = 0usize;
    for (bit, &shift) in PATTERN_64K_16B.iter().enumerate() {
        if from_x && shift > 0 {
            acc |= ((v >> ((shift as usize) - 1)) & 1) << bit;
        } else if !from_x && shift < 0 {
            acc |= ((v >> (((-shift) as usize) - 1)) & 1) << bit;
        }
    }
    acc
}

/// Encode one 4x4 RGBA block into BC7 Mode 6 (16 bytes), matching ttpf.py::_bc7_mode6_blocks.
#[inline]
pub fn encode_bc7_mode6_block(px: &[[f32; 4]; 16]) -> [u8; 16] {
    // Fast path: uniform block (90%+ of a transparent scope reticle!).
    let first = px[0];
    if px[1..].iter().all(|p| *p == first) {
        let mut c0 = [0u64; 4];
        let mut best_err = f32::INFINITY;
        let mut best_p = 0u64;
        for bit in 0..=1u64 {
            let mut c_try = [0u64; 4];
            let mut err = 0.0f32;
            for ch in 0..4 {
                let q = ((first[ch] - bit as f32) * 0.5).round().clamp(0.0, 127.0);
                let d = q * 2.0 + bit as f32 - first[ch];
                err += d * d;
                c_try[ch] = q as u64;
            }
            if err < best_err {
                best_err = err;
                c0 = c_try;
                best_p = bit;
            }
        }
        let mut lo: u64 = 1u64 << 6;
        let mut n = 7u32;
        for ch in 0..4 {
            lo |= c0[ch] << n;
            n += 7;
            lo |= c0[ch] << n;
            n += 7;
        }
        lo |= best_p << 63;
        let hi: u64 = best_p; // all indices 0
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&lo.to_le_bytes());
        out[8..].copy_from_slice(&hi.to_le_bytes());
        return out;
    }

    let mut mean = [0.0f32; 4];
    for p in px {
        for ch in 0..4 {
            mean[ch] += p[ch];
        }
    }
    for m in &mut mean {
        *m *= 1.0 / 16.0;
    }

    let mut d = [[0.0f32; 4]; 16];
    let mut cov = [[0.0f32; 4]; 4];
    for k in 0..16 {
        for ch in 0..4 {
            d[k][ch] = px[k][ch] - mean[ch];
        }
        for i in 0..4 {
            for j in 0..4 {
                cov[i][j] += d[k][i] * d[k][j];
            }
        }
    }

    // Power iteration for principal RGBA axis (8 steps, matches ttpf.py).
    let mut v = [0.5f32; 4];
    for _ in 0..8 {
        let mut v2 = [0.0f32; 4];
        for i in 0..4 {
            v2[i] = cov[i][0] * v[0] + cov[i][1] * v[1] + cov[i][2] * v[2] + cov[i][3] * v[3];
        }
        let norm = (v2[0] * v2[0] + v2[1] * v2[1] + v2[2] * v2[2] + v2[3] * v2[3]).sqrt();
        if norm > 1e-9 {
            let inv = 1.0 / norm;
            for i in 0..4 {
                v[i] = v2[i] * inv;
            }
        }
    }

    let mut lo_t = f32::INFINITY;
    let mut hi_t = f32::NEG_INFINITY;
    for dk in &d {
        let t = dk[0] * v[0] + dk[1] * v[1] + dk[2] * v[2] + dk[3] * v[3];
        if t < lo_t {
            lo_t = t;
        }
        if t > hi_t {
            hi_t = t;
        }
    }
    let e0 = [
        mean[0] + v[0] * lo_t,
        mean[1] + v[1] * lo_t,
        mean[2] + v[2] * lo_t,
        mean[3] + v[3] * lo_t,
    ];
    let e1 = [
        mean[0] + v[0] * hi_t,
        mean[1] + v[1] * hi_t,
        mean[2] + v[2] * hi_t,
        mean[3] + v[3] * hi_t,
    ];

    let quant = |e: [f32; 4]| -> ([u64; 4], u64) {
        let mut best_err = f32::INFINITY;
        let mut best_c = [0u64; 4];
        let mut best_p = 0u64;
        for bit in 0..=1u64 {
            let mut c = [0u64; 4];
            let mut err = 0.0f32;
            for ch in 0..4 {
                let q = ((e[ch] - bit as f32) * 0.5).round().clamp(0.0, 127.0);
                let diff = q * 2.0 + bit as f32 - e[ch];
                err += diff * diff;
                c[ch] = q as u64;
            }
            if err < best_err {
                best_err = err;
                best_c = c;
                best_p = bit;
            }
        }
        (best_c, best_p)
    };

    let (mut c0, mut p0) = quant(e0);
    let (mut c1, mut p1) = quant(e1);
    let mut v0 = [0.0f32; 4];
    let mut v1 = [0.0f32; 4];
    for ch in 0..4 {
        v0[ch] = (c0[ch] * 2 + p0) as f32;
        v1[ch] = (c1[ch] * 2 + p1) as f32;
    }

    let mut palette = [[0.0f32; 4]; 16];
    for (k, &wk) in BC7_WEIGHTS.iter().enumerate() {
        let iw = 1.0 - wk;
        for ch in 0..4 {
            palette[k][ch] = v0[ch] * iw + v1[ch] * wk;
        }
    }

    let mut idx = [0u64; 16];
    for k in 0..16 {
        let mut best_dist = f32::INFINITY;
        let mut best_i = 0u64;
        for (i, col) in palette.iter().enumerate() {
            let dr = px[k][0] - col[0];
            let dg = px[k][1] - col[1];
            let db = px[k][2] - col[2];
            let da = px[k][3] - col[3];
            let dist = dr * dr + dg * dg + db * db + da * da;
            if dist < best_dist {
                best_dist = dist;
                best_i = i as u64;
            }
        }
        idx[k] = best_i;
    }

    if idx[0] >= 8 {
        std::mem::swap(&mut c0, &mut c1);
        std::mem::swap(&mut p0, &mut p1);
        for slot in &mut idx {
            *slot = 15 - *slot;
        }
    }

    let mut lo: u64 = 1u64 << 6;
    let mut n = 7u32;
    for ch in 0..4 {
        lo |= c0[ch] << n;
        n += 7;
        lo |= c1[ch] << n;
        n += 7;
    }
    lo |= p0 << 63;

    let mut hi: u64 = p1 | (idx[0] << 1);
    for k in 1..16 {
        hi |= idx[k] << (4 + (k - 1) * 4);
    }

    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&lo.to_le_bytes());
    out[8..].copy_from_slice(&hi.to_le_bytes());
    out
}

fn encode_mip_bc7(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let bw = (w as usize + 3) / 4;
    let bh = (h as usize + 3) / 4;
    let raw = img.as_raw();
    let stride = w as usize * 4;
    let mut out = vec![0u8; bw * bh * 16];

    let workers = thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(bh.max(1));
    if bh < 32 || workers <= 1 {
        encode_block_rows(raw, w as usize, h as usize, stride, bw, 0, bh, &mut out);
        return out;
    }

    let rows_per_chunk = (bh + workers - 1) / workers;
    let bytes_per_row = bw * 16;
    thread::scope(|scope| {
        for (chunk_idx, slice) in out.chunks_mut(rows_per_chunk * bytes_per_row).enumerate() {
            let y_start = chunk_idx * rows_per_chunk;
            let y_end = (y_start + slice.len() / bytes_per_row).min(bh);
            scope.spawn(move || {
                encode_block_rows(raw, w as usize, h as usize, stride, bw, y_start, y_end, slice);
            });
        }
    });
    out
}

fn encode_block_rows(
    raw: &[u8],
    w: usize,
    h: usize,
    stride: usize,
    bw: usize,
    y_start: usize,
    y_end: usize,
    out: &mut [u8],
) {
    let mut px = [[0.0f32; 4]; 16];
    for by in y_start..y_end {
        let local_row = by - y_start;
        for bx in 0..bw {
            for py in 0..4 {
                let sy = (by * 4 + py).min(h - 1);
                let row_off = sy * stride;
                for px_i in 0..4 {
                    let sx = (bx * 4 + px_i).min(w - 1);
                    let o = row_off + sx * 4;
                    let idx = py * 4 + px_i;
                    px[idx][0] = raw[o] as f32;
                    px[idx][1] = raw[o + 1] as f32;
                    px[idx][2] = raw[o + 2] as f32;
                    px[idx][3] = raw[o + 3] as f32;
                }
            }
            let block = encode_bc7_mode6_block(&px);
            let dst = (local_row * bw + bx) * 16;
            out[dst..dst + 16].copy_from_slice(&block);
        }
    }
}

/// Bleed nearest drawn RGB into transparent texels so <=128px mips don't darken to grey.
fn bleed_rgb(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let (wu, hu) = (w as usize, h as usize);
    let mut raw = img.as_raw().clone();
    let mut seen = vec![0u8; wu * hu];
    let mut queue = VecDeque::new();
    for i in 0..(wu * hu) {
        if raw[i * 4 + 3] != 0 {
            seen[i] = 1;
            queue.push_back(i);
        }
    }
    if queue.is_empty() || queue.len() == wu * hu {
        return img.clone();
    }
    while let Some(i) = queue.pop_front() {
        let x = i % wu;
        let y = i / wu;
        let c = [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2]];
        let neighbors = [
            (x.wrapping_add(1), y),
            (x.wrapping_sub(1), y),
            (x, y.wrapping_add(1)),
            (x, y.wrapping_sub(1)),
        ];
        for (nx, ny) in neighbors {
            if nx >= wu || ny >= hu {
                continue;
            }
            let j = ny * wu + nx;
            if seen[j] != 0 {
                continue;
            }
            seen[j] = 1;
            raw[j * 4] = c[0];
            raw[j * 4 + 1] = c[1];
            raw[j * 4 + 2] = c[2];
            queue.push_back(j);
        }
    }
    RgbaImage::from_raw(w, h, raw).expect("bleed_rgb buffer size")
}

fn build_mip_chain(base: &RgbaImage, mips: usize) -> Vec<RgbaImage> {
    let mut levels = Vec::with_capacity(mips);
    levels.push(base.clone());
    for _ in 1..mips {
        let prev = levels.last().unwrap();
        let nw = (prev.width() / 2).max(1);
        let nh = (prev.height() / 2).max(1);
        levels.push(image::imageops::resize(prev, nw, nh, FilterType::Lanczos3));
    }

    // Bleed RGB into transparent texels at 256px and rebuild <=128px mip RGB channels.
    if let Some(start_idx) = levels.iter().position(|lv| lv.width() <= 256 && lv.height() <= 256) {
        let mut src = bleed_rgb(&levels[start_idx]);
        for px in src.pixels_mut() {
            px.0[3] = 255;
        }
        for i in start_idx..mips {
            if i > start_idx {
                src = image::imageops::resize(&src, levels[i].width(), levels[i].height(), FilterType::Lanczos3);
            }
            if levels[i].width() <= 128 || levels[i].height() <= 128 {
                let dst = &mut levels[i];
                for (dp, sp) in dst.pixels_mut().zip(src.pixels()) {
                    dp.0[0] = sp.0[0];
                    dp.0[1] = sp.0[1];
                    dp.0[2] = sp.0[2];
                }
            }
        }
    }
    levels
}

/// Tile the 10 BC7 mip payloads (2048x2048 down to 4x4) into the exact 5,636,096-byte Gfx10 64 KiB layout.
fn tile_reticle_mips(payloads: &[Vec<u8>]) -> Vec<u8> {
    assert_eq!(payloads.len(), RETICLE_MIPS);
    let mut out = vec![0u8; RETICLE_DATA_BYTES];
    let tile = TILE_SIZE as usize;

    // Non-tail levels: mip 3 @ 64K, mip 2 @ 128K, mip 1 @ 384K, mip 0 @ 1408K.
    let non_tail: [(usize, usize, usize); 4] = [
        (0, 512, 1_441_792),
        (1, 256, 393_216),
        (2, 128, 131_072),
        (3, 64, 65_536),
    ];
    for (mip_idx, blocks, offset) in non_tail {
        let data = &payloads[mip_idx];
        assert_eq!(data.len(), blocks * blocks * 16);
        let tiles_across = blocks / TILE_ACROSS;
        let xparts: Vec<usize> = (0..blocks).map(|x| swizzle_part(x, true)).collect();
        let mut src = 0usize;
        for y in 0..blocks {
            let row = (y / TILE_DOWN) * tiles_across;
            let ypart = swizzle_part(y, false);
            for x in 0..blocks {
                let tile_index = row + x / TILE_ACROSS;
                let at = offset + tile_index * tile + (xparts[x] | ypart);
                out[at..at + 16].copy_from_slice(&data[src..src + 16]);
                src += 16;
            }
        }
    }

    // Tail levels: mips 4..9 all pack into the first 64 KiB tile at offset 0.
    let tail_start = 4usize;
    for mip_idx in tail_start..RETICLE_MIPS {
        let blocks = (512usize >> mip_idx).max(1);
        let data = &payloads[mip_idx];
        assert_eq!(data.len(), blocks * blocks * 16);
        let entry = MAX_TAIL - 1 - (mip_idx - tail_start);
        let place = if entry > 6 { 16usize << entry } else { entry << 8 };
        let mut tx = 0usize;
        let mut ty = 0usize;
        for bit in 0..6 {
            tx |= ((place >> (9 + 2 * bit)) & 1) << bit;
            ty |= ((place >> (8 + 2 * bit)) & 1) << bit;
        }
        let tile_x = tx * TAIL_GRID_X;
        let tile_y = ty * TAIL_GRID_Y;
        let xparts: Vec<usize> = (0..blocks).map(|x| swizzle_part(x + tile_x, true)).collect();
        let mut src = 0usize;
        for y in 0..blocks {
            let ypart = swizzle_part(y + tile_y, false);
            for x in 0..blocks {
                let at = xparts[x] | ypart;
                out[at..at + 16].copy_from_slice(&data[src..src + 16]);
                src += 16;
            }
        }
    }

    out
}

/// Encode a 2048x2048 RGBA image into complete DGTX v2 bytes (5,636,608 B) for key 0x77C57BD636C982CB.
pub fn encode_scope_reticle_dgtex(img: &RgbaImage) -> Vec<u8> {
    let sized = if img.dimensions() == (2048, 2048) {
        std::borrow::Cow::Borrowed(img)
    } else {
        std::borrow::Cow::Owned(image::imageops::resize(img, 2048, 2048, FilterType::Lanczos3))
    };

    let mips = build_mip_chain(&sized, RETICLE_MIPS);
    let payloads: Vec<Vec<u8>> = mips.iter().map(encode_mip_bc7).collect();
    let tiled = tile_reticle_mips(&payloads);
    assert_eq!(tiled.len(), RETICLE_DATA_BYTES);

    let mut file = vec![0u8; HEAD_BYTES + RETICLE_DATA_BYTES];
    file[0..4].copy_from_slice(b"DGTX");
    file[4..8].copy_from_slice(&VERSION.to_le_bytes());
    file[8..12].copy_from_slice(&ACTION_REPLACE.to_le_bytes());
    file[12..16].copy_from_slice(&TILE_SIZE.to_le_bytes());
    file[16..24].copy_from_slice(&KEY_SCOPE_RETICLE.to_le_bytes());
    file[24..40].copy_from_slice(&STOCK_RETICLE_RECORD);
    file[40..44].copy_from_slice(&(RETICLE_DATA_BYTES as u32).to_le_bytes());
    file[44..48].copy_from_slice(&(STOCK_RETICLE_PIECES.len() as u32).to_le_bytes());
    for (i, &piece) in STOCK_RETICLE_PIECES.iter().enumerate() {
        let off = 48 + i * 4;
        file[off..off + 4].copy_from_slice(&piece.to_le_bytes());
    }
    let rel_bytes = POOL_REL.as_bytes();
    file[176..178].copy_from_slice(&(rel_bytes.len() as u16).to_le_bytes());
    file[178..178 + rel_bytes.len()].copy_from_slice(rel_bytes);
    file[HEAD_BYTES..].copy_from_slice(&tiled);
    file
}

pub fn write_scope_reticle_dgtex(img: &RgbaImage, out_path: &Path) -> io::Result<usize> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = encode_scope_reticle_dgtex(img);
    fs::write(out_path, &bytes)?;
    Ok(bytes.len())
}

// ---- BC4_UNORM 128x128 (6-mip, 4 KiB Gfx10 tiled) Holo / Red-Dot reticle encoder ----

pub const HOLO_POOL_REL: &str = r"data\ttdb\weapons\weapon_liveries.ttpf";
pub const HOLO_TILE_SIZE: u32 = 4096;
/// Exact 16-byte stock descriptor shared by all 6 holo/red-dot masks in weapon_liveries.ttpf (base cleared).
pub const HOLO_STOCK_RECORD: [u8; 16] = [127, 192, 31, 96, 128, 2, 32, 1, 0, 0, 0, 0, 0, 0, 0, 0];
pub const HOLO_PIECES: [u32; 1] = [12_288];
pub const HOLO_DATA_BYTES: usize = 12_288;
pub const HOLO_MIPS: usize = 6;

/// Gfx10 4 KiB swizzle pattern for 8-byte BC4 blocks (log2(8) == 3, matches ttpf.py::PATTERNS_4K[3]).
const PATTERN_4K_8B: [i8; 12] = [0, 0, 0, 1, -1, -2, 2, 3, -3, 4, -4, 5];
const HOLO_TILE_DOWN: usize = 16;   // 16 BC4 blocks = 64 px (32 blocks across = 1 tile wide)

#[inline]
fn swizzle_part_4k_8b(v: usize, from_x: bool) -> usize {
    let mut acc = 0usize;
    for (bit, &shift) in PATTERN_4K_8B.iter().enumerate() {
        if from_x && shift > 0 {
            acc |= ((v >> ((shift as usize) - 1)) & 1) << bit;
        } else if !from_x && shift < 0 {
            acc |= ((v >> (((-shift) as usize) - 1)) & 1) << bit;
        }
    }
    acc
}

/// Encode one 4x4 grayscale block into BC4_UNORM (8 bytes), matching ttpf.py::_encode_bc4_block.
#[inline]
pub fn encode_bc4_block(vals: &[u8; 16]) -> [u8; 8] {
    let mut v_min = 255u8;
    let mut v_max = 0u8;
    for &v in vals {
        if v < v_min {
            v_min = v;
        }
        if v > v_max {
            v_max = v;
        }
    }
    if v_max == v_min {
        return [v_min, v_min, 0, 0, 0, 0, 0, 0];
    }
    let a0 = v_max as i32;
    let a1 = v_min as i32;
    let palette: [i32; 8] = [
        a0,
        a1,
        (6 * a0 + a1) / 7,
        (5 * a0 + 2 * a1) / 7,
        (4 * a0 + 3 * a1) / 7,
        (3 * a0 + 4 * a1) / 7,
        (2 * a0 + 5 * a1) / 7,
        (a0 + 6 * a1) / 7,
    ];
    let mut bits = 0u64;
    for (i, &v) in vals.iter().enumerate() {
        let vi = v as i32;
        let mut best_idx = 0u64;
        let mut best_err = i32::MAX;
        for (idx, &p) in palette.iter().enumerate() {
            let err = (vi - p).abs();
            if err < best_err {
                best_err = err;
                best_idx = idx as u64;
            }
        }
        bits |= best_idx << (i * 3);
    }
    let b = bits.to_le_bytes();
    [v_max, v_min, b[0], b[1], b[2], b[3], b[4], b[5]]
}

fn encode_mip_bc4(img: &GrayImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let (wu, hu) = (w as usize, h as usize);
    let bw = (wu + 3) / 4;
    let bh = (hu + 3) / 4;
    let raw = img.as_raw();
    let mut out = vec![0u8; bw * bh * 8];
    let mut blk = [0u8; 16];
    for by in 0..bh {
        for bx in 0..bw {
            for py in 0..4 {
                let sy = (by * 4 + py).min(hu - 1);
                let row = sy * wu;
                for px in 0..4 {
                    let sx = (bx * 4 + px).min(wu - 1);
                    blk[py * 4 + px] = raw[row + sx];
                }
            }
            let enc = encode_bc4_block(&blk);
            let dst = (by * bw + bx) * 8;
            out[dst..dst + 8].copy_from_slice(&enc);
        }
    }
    out
}

/// Encode a 128×128 mask through actual BC4 4×4 block compression and decode it back to 128×128
/// so the viewport's `BC4` toggle previews true hardware-quantized texels before export.
pub fn quantize_preview_bc4(img: &GrayImage) -> GrayImage {
    let base = if img.dimensions() == (128, 128) {
        img.clone()
    } else {
        image::imageops::resize(img, 128, 128, FilterType::Lanczos3)
    };
    let enc = encode_mip_bc4(&base);
    let mut out = GrayImage::new(128, 128);
    for by in 0..32usize {
        for bx in 0..32usize {
            let b = &enc[(by * 32 + bx) * 8..(by * 32 + bx + 1) * 8];
            let a0 = b[0] as i32;
            let a1 = b[1] as i32;
            let pal: [u8; 8] = if a0 > a1 {
                [
                    a0 as u8,
                    a1 as u8,
                    ((6 * a0 + a1 + 3) / 7) as u8,
                    ((5 * a0 + 2 * a1 + 3) / 7) as u8,
                    ((4 * a0 + 3 * a1 + 3) / 7) as u8,
                    ((3 * a0 + 4 * a1 + 3) / 7) as u8,
                    ((2 * a0 + 5 * a1 + 3) / 7) as u8,
                    ((a0 + 6 * a1 + 3) / 7) as u8,
                ]
            } else {
                [
                    a0 as u8,
                    a1 as u8,
                    ((4 * a0 + a1 + 2) / 5) as u8,
                    ((3 * a0 + 2 * a1 + 2) / 5) as u8,
                    ((2 * a0 + 3 * a1 + 2) / 5) as u8,
                    ((a0 + 4 * a1 + 2) / 5) as u8,
                    0,
                    255,
                ]
            };
            let mut bits = 0u64;
            for i in 0..6 {
                bits |= (b[2 + i] as u64) << (i * 8);
            }
            for py in 0..4usize {
                for px in 0..4usize {
                    let idx = ((bits >> ((py * 4 + px) * 3)) & 7) as usize;
                    out.put_pixel((bx * 4 + px) as u32, (by * 4 + py) as u32, image::Luma([pal[idx]]));
                }
            }
        }
    }
    out
}

/// Tile the 6 BC4 mip payloads (128x128 down to 4x4) into the exact 12,288-byte Gfx10 4 KiB layout.
fn tile_holo_mips(payloads: &[Vec<u8>]) -> Vec<u8> {
    assert_eq!(payloads.len(), HOLO_MIPS);
    let mut out = vec![0u8; HOLO_DATA_BYTES];
    let tile = HOLO_TILE_SIZE as usize;

    // Mip 0: 32x32 BC4 blocks at offset 4096 (2 tiles vertically of 32x16 blocks).
    {
        let data = &payloads[0];
        assert_eq!(data.len(), 32 * 32 * 8);
        let xparts: [usize; 32] = std::array::from_fn(|x| swizzle_part_4k_8b(x, true));
        let mut src = 0usize;
        for y in 0..32usize {
            let tile_index = y / HOLO_TILE_DOWN;
            let ypart = swizzle_part_4k_8b(y, false);
            for &xp in &xparts {
                let at = tile + tile_index * tile + (xp | ypart);
                out[at..at + 8].copy_from_slice(&data[src..src + 8]);
                src += 8;
            }
        }
    }

    // Tail mips 1..5 all pack into tile 0 (offset 0, 4 KiB); exact tile_xy verified from ttpf.Layout.
    const TAIL_SPECS: [(usize, usize, usize, usize); 5] = [
        (1, 16, 16, 0),
        (2, 8, 8, 8),
        (3, 4, 0, 12),
        (4, 2, 0, 8),
        (5, 1, 8, 4),
    ];
    for (mip_idx, blocks, tile_x, tile_y) in TAIL_SPECS {
        let data = &payloads[mip_idx];
        assert_eq!(data.len(), blocks * blocks * 8);
        let xparts: Vec<usize> = (0..blocks).map(|x| swizzle_part_4k_8b(x + tile_x, true)).collect();
        let mut src = 0usize;
        for y in 0..blocks {
            let ypart = swizzle_part_4k_8b(y + tile_y, false);
            for &xp in &xparts {
                let at = xp | ypart;
                out[at..at + 8].copy_from_slice(&data[src..src + 8]);
                src += 8;
            }
        }
    }

    out
}

/// Encode a 128x128 grayscale reticle mask into complete DGTX v2 bytes (12,800 B) for weapon_liveries.ttpf.
pub fn encode_holo_reticle_dgtex(key: u64, img: &GrayImage) -> Vec<u8> {
    let base = if img.dimensions() == (128, 128) {
        img.clone()
    } else {
        image::imageops::resize(img, 128, 128, FilterType::Lanczos3)
    };
    let mut mips = Vec::with_capacity(HOLO_MIPS);
    mips.push(base);
    for _ in 1..HOLO_MIPS {
        let prev = mips.last().unwrap();
        let nw = (prev.width() / 2).max(1);
        let nh = (prev.height() / 2).max(1);
        mips.push(image::imageops::resize(prev, nw, nh, FilterType::Lanczos3));
    }
    let payloads: Vec<Vec<u8>> = mips.iter().map(encode_mip_bc4).collect();
    let tiled = tile_holo_mips(&payloads);
    assert_eq!(tiled.len(), HOLO_DATA_BYTES);

    let mut file = vec![0u8; HEAD_BYTES + HOLO_DATA_BYTES];
    file[0..4].copy_from_slice(b"DGTX");
    file[4..8].copy_from_slice(&VERSION.to_le_bytes());
    file[8..12].copy_from_slice(&ACTION_REPLACE.to_le_bytes());
    file[12..16].copy_from_slice(&HOLO_TILE_SIZE.to_le_bytes());
    file[16..24].copy_from_slice(&key.to_le_bytes());
    file[24..40].copy_from_slice(&HOLO_STOCK_RECORD);
    file[40..44].copy_from_slice(&(HOLO_DATA_BYTES as u32).to_le_bytes());
    file[44..48].copy_from_slice(&(HOLO_PIECES.len() as u32).to_le_bytes());
    file[48..52].copy_from_slice(&HOLO_PIECES[0].to_le_bytes());
    let rel_bytes = HOLO_POOL_REL.as_bytes();
    file[176..178].copy_from_slice(&(rel_bytes.len() as u16).to_le_bytes());
    file[178..178 + rel_bytes.len()].copy_from_slice(rel_bytes);
    file[HEAD_BYTES..].copy_from_slice(&tiled);
    file
}

pub fn write_holo_reticle_dgtex(key: u64, img: &GrayImage, out_path: &Path) -> io::Result<usize> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = encode_holo_reticle_dgtex(key, img);
    fs::write(out_path, &bytes)?;
    Ok(bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bc7_mode6_header_and_uniform_block_valid() {
        let blk = encode_bc7_mode6_block(&[[238.0, 28.0, 28.0, 255.0]; 16]);
        // Mode 6 marker: low 7 bits == 0b1000000 (0x40).
        assert_eq!(blk[0] & 0x7F, 0x40);
    }

    #[test]
    fn dgtex_header_matches_vise_v2_spec() {
        let img = RgbaImage::from_pixel(2048, 2048, image::Rgba([0, 0, 0, 0]));
        let bytes = encode_scope_reticle_dgtex(&img);
        assert_eq!(bytes.len(), HEAD_BYTES + RETICLE_DATA_BYTES);
        assert_eq!(&bytes[0..4], b"DGTX");
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), 65536);
        assert_eq!(u64::from_le_bytes(bytes[16..24].try_into().unwrap()), KEY_SCOPE_RETICLE);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), RETICLE_DATA_BYTES as u32);
        assert_eq!(u32::from_le_bytes(bytes[44..48].try_into().unwrap()), 4);
        let rel_len = u16::from_le_bytes(bytes[176..178].try_into().unwrap()) as usize;
        assert_eq!(&bytes[178..178 + rel_len], POOL_REL.as_bytes());
    }

    #[test]
    fn rendered_mildot_encodes_fast_and_preserves_calibration_strip() {
        let cfg = crate::reticle::ReticleConfig::preset(crate::reticle::ReticleStyle::MilDot);
        let img = crate::reticle::render_reticle(&cfg, 2048, None, true);
        // Bottom-right calibration strip should have opaque pixels around (1930, 2000).
        assert!(img.get_pixel(1930, 2000).0[3] > 200);
        // Center dot should be illuminated crimson red.
        assert!(img.get_pixel(1024, 1024).0[0] > 200);
        let bytes = encode_scope_reticle_dgtex(&img);
        assert_eq!(bytes.len(), HEAD_BYTES + RETICLE_DATA_BYTES);
        if let Ok(out) = std::env::var("OPTICS_CROSS_CHECK_OUT") {
            fs::write(out, &bytes).unwrap();
        }
    }

    #[test]
    fn bc4_block_roundtrip_and_uniform() {
        let uniform = encode_bc4_block(&[180u8; 16]);
        assert_eq!(uniform, [180, 180, 0, 0, 0, 0, 0, 0]);

        let ramp: [u8; 16] = std::array::from_fn(|i| (i * 17) as u8);
        let enc = encode_bc4_block(&ramp);
        let a0 = enc[0] as i32;
        let a1 = enc[1] as i32;
        assert_eq!((a0, a1), (255, 0));
        let pal = [
            a0, a1,
            (6 * a0 + a1) / 7, (5 * a0 + 2 * a1) / 7,
            (4 * a0 + 3 * a1) / 7, (3 * a0 + 4 * a1) / 7,
            (2 * a0 + 5 * a1) / 7, (a0 + 6 * a1) / 7,
        ];
        let mut bits = 0u64;
        for i in 0..6 {
            bits |= (enc[2 + i] as u64) << (i * 8);
        }
        for (i, &orig) in ramp.iter().enumerate() {
            let idx = ((bits >> (i * 3)) & 7) as usize;
            assert!((pal[idx] - orig as i32).abs() <= 19);
        }
    }

    #[test]
    fn holo_dgtex_v2_header_and_size() {
        let mut img = GrayImage::new(128, 128);
        for y in 60..68 {
            for x in 60..68 {
                img.put_pixel(x, y, image::Luma([255]));
            }
        }
        let key = 0xC860_5EF0_5982_25C8u64;
        let bytes = encode_holo_reticle_dgtex(key, &img);
        assert_eq!(bytes.len(), HEAD_BYTES + HOLO_DATA_BYTES);
        assert_eq!(&bytes[0..4], b"DGTX");
        assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), 4096);
        assert_eq!(u64::from_le_bytes(bytes[16..24].try_into().unwrap()), key);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 12_288);
        assert_eq!(u32::from_le_bytes(bytes[44..48].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(bytes[48..52].try_into().unwrap()), 12_288);
        let rel_len = u16::from_le_bytes(bytes[176..178].try_into().unwrap()) as usize;
        assert_eq!(&bytes[178..178 + rel_len], HOLO_POOL_REL.as_bytes());
        if let Ok(out) = std::env::var("OPTICS_HOLO_CROSS_CHECK_OUT") {
            fs::write(out, &bytes).unwrap();
        }
    }
}
