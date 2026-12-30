//! Procedural 3D triangle mesh generator for all 7 GTA VI weapon optics.
//!
//! Generates outward-facing watertight 3D housings (machined aluminum tubes, beveled ocular/objective
//! bells, hollow baffled inner barrels, knurled turrets, picatinny rail mounts, and ACOG fiber-optic
//! light pipes) plus exact matching 3D inner lens aperture meshes — zero external crate dependencies.

use std::f32::consts::{PI, TAU};

/// Interleaved vertex: `pos (3) + normal (3) + mat_id (1)` = 7 floats (28 bytes).
/// Material IDs:
/// - `0.0`: Matte anodized outer optic body
/// - `1.0`: Deep matte light-baffled inner scope barrel wall
/// - `2.0`: Knurled tactical turret dial / power ring
/// - `3.0`: Parkerized steel picatinny mount & clamp bolts
/// - `4.0`: Translucent glowing ACOG fiber-optic collector tube
pub const FLOATS_PER_VERT: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Optic3dKind {
    StiffTipDot,
    EoTechHolo,
    PistolReflex,
    RifleDot01,
    Sniper8x,
    Lpvo6x,
    Acog4x,
}

impl Optic3dKind {
    /// `(aperture_half_w, aperture_half_h, z_lens, is_rect_lens, eyebox_tightness, is_magnified_scope)`
    pub fn optical_params(self) -> (f32, f32, f32, bool, f32, bool) {
        match self {
            Optic3dKind::StiffTipDot => (0.225, 0.225, 0.04, false, 0.55, false),
            Optic3dKind::EoTechHolo => (0.255, 0.205, 0.03, true, 0.42, false),
            Optic3dKind::PistolReflex => (0.215, 0.165, 0.04, true, 0.36, false),
            Optic3dKind::RifleDot01 => (0.235, 0.235, 0.04, false, 0.52, false),
            Optic3dKind::Sniper8x => (0.355, 0.355, 0.26, false, 1.45, true),
            Optic3dKind::Lpvo6x => (0.350, 0.350, 0.25, false, 1.15, true),
            Optic3dKind::Acog4x => (0.345, 0.345, 0.23, false, 1.25, true),
        }
    }
}

pub struct OpticMeshPair {
    /// Interleaved triangle vertices (`FLOATS_PER_VERT` per vertex) for the 3D opaque housing.
    pub housing_verts: Vec<f32>,
    /// Interleaved triangle vertices (`pos.xyz + lens_uv.xy`, 5 floats per vertex) for the inner lens disc/window.
    pub lens_verts: Vec<f32>,
}

#[derive(Default)]
struct MeshBuilder {
    verts: Vec<f32>,
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-6 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

impl MeshBuilder {
    fn push_vert(&mut self, p: [f32; 3], n: [f32; 3], mat: f32) {
        let nn = norm3(n);
        self.verts.extend_from_slice(&[p[0], p[1], p[2], nn[0], nn[1], nn[2], mat]);
    }

    /// Push a triangle guaranteed to wind counter-clockwise with respect to the average vertex normal.
    fn tri(&mut self, a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3]), c: ([f32; 3], [f32; 3]), mat: f32) {
        let face = cross3(sub3(b.0, a.0), sub3(c.0, a.0));
        let avg_n = [a.1[0] + b.1[0] + c.1[0], a.1[1] + b.1[1] + c.1[1], a.1[2] + b.1[2] + c.1[2]];
        if dot3(face, avg_n) >= 0.0 {
            self.push_vert(a.0, a.1, mat);
            self.push_vert(b.0, b.1, mat);
            self.push_vert(c.0, c.1, mat);
        } else {
            self.push_vert(a.0, a.1, mat);
            self.push_vert(c.0, c.1, mat);
            self.push_vert(b.0, b.1, mat);
        }
    }

    fn quad(
        &mut self,
        a: ([f32; 3], [f32; 3]),
        b: ([f32; 3], [f32; 3]),
        c: ([f32; 3], [f32; 3]),
        d: ([f32; 3], [f32; 3]),
        mat: f32,
    ) {
        self.tri(a, b, c, mat);
        self.tri(a, c, d, mat);
    }

    /// Revolve a 2D `(z, radius, mat)` profile around the Z optical axis (center `cx, cy`).
    fn lathe_z(&mut self, cx: f32, cy: f32, profile: &[(f32, f32, f32)], segs: usize) {
        if profile.len() < 2 {
            return;
        }
        for k in 0..profile.len() - 1 {
            let (z0, r0, mat) = profile[k];
            let (z1, r1, _) = profile[k + 1];
            let dz = z1 - z0;
            // Outward/inward radial normal slope depending on contour direction:
            // Positive r = outward housing normal; negative r = inward inner-barrel normal.
            let sign = if r0 >= 0.0 && r1 >= 0.0 { 1.0 } else { -1.0 };
            let ar0 = r0.abs();
            let ar1 = r1.abs();
            let adr = ar1 - ar0;
            // Tangent along profile is (adr, dz); normal perpendicular is (|dz|*sign, -adr*sign_z)
            let nr_mag = dz.abs().max(1e-4) * sign;
            let nz = if dz.abs() < 1e-5 {
                if adr > 0.0 { -1.0 * sign } else { 1.0 * sign }
            } else {
                -adr * sign / dz.signum()
            };

            for i in 0..segs {
                let a0 = TAU * (i as f32) / (segs as f32);
                let a1 = TAU * ((i + 1) as f32) / (segs as f32);
                let (s0, c0) = a0.sin_cos();
                let (s1, c1) = a1.sin_cos();

                let n0 = norm3([c0 * nr_mag, s0 * nr_mag, nz * dz.abs().max(1e-4)]);
                let n1 = norm3([c1 * nr_mag, s1 * nr_mag, nz * dz.abs().max(1e-4)]);

                let p00 = [cx + c0 * ar0, cy + s0 * ar0, z0];
                let p10 = [cx + c1 * ar0, cy + s1 * ar0, z0];
                let p11 = [cx + c1 * ar1, cy + s1 * ar1, z1];
                let p01 = [cx + c0 * ar1, cy + s0 * ar1, z1];
                self.quad((p00, n0), (p10, n1), (p11, n1), (p01, n0), mat);
            }
        }
    }

    /// Build a capped 3D cylinder turret along Y (`axis = 1`) or X (`axis = 0`).
    fn add_turret_cylinder(&mut self, center: [f32; 3], axis: usize, radius: f32, half_len: f32, segs: usize, mat: f32) {
        let mut dir_axis = [0.0f32; 3];
        dir_axis[axis] = 1.0;
        let (u_ax, v_ax) = match axis {
            0 => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            1 => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            _ => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        };

        let bevel = (radius * 0.14).min(half_len * 0.35);
        let rings = [
            (-half_len, radius - bevel, -0.7, 0.7),
            (-half_len + bevel, radius, 0.0, 1.0),
            (half_len - bevel, radius, 0.0, 1.0),
            (half_len, radius - bevel, 0.7, 0.7),
        ];

        for k in 0..rings.len() - 1 {
            let (h0, r0, na0, nr0) = rings[k];
            let (h1, r1, na1, nr1) = rings[k + 1];
            for i in 0..segs {
                let a0 = TAU * (i as f32) / (segs as f32);
                let a1 = TAU * ((i + 1) as f32) / (segs as f32);
                let (s0, c0) = a0.sin_cos();
                let (s1, c1) = a1.sin_cos();

                let pt = |h: f32, r: f32, c: f32, s: f32| -> [f32; 3] {
                    [
                        center[0] + dir_axis[0] * h + (u_ax[0] * c + v_ax[0] * s) * r,
                        center[1] + dir_axis[1] * h + (u_ax[1] * c + v_ax[1] * s) * r,
                        center[2] + dir_axis[2] * h + (u_ax[2] * c + v_ax[2] * s) * r,
                    ]
                };
                let nm = |na: f32, nr: f32, c: f32, s: f32| -> [f32; 3] {
                    norm3([
                        dir_axis[0] * na + (u_ax[0] * c + v_ax[0] * s) * nr,
                        dir_axis[1] * na + (u_ax[1] * c + v_ax[1] * s) * nr,
                        dir_axis[2] * na + (u_ax[2] * c + v_ax[2] * s) * nr,
                    ])
                };

                self.quad(
                    (pt(h0, r0, c0, s0), nm(na0, nr0, c0, s0)),
                    (pt(h0, r0, c1, s1), nm(na0, nr0, c1, s1)),
                    (pt(h1, r1, c1, s1), nm(na1, nr1, c1, s1)),
                    (pt(h1, r1, c0, s0), nm(na1, nr1, c0, s0)),
                    mat,
                );
            }
        }

        // End caps
        for &(h, sign) in &[(-half_len, -1.0f32), (half_len, 1.0f32)] {
            let cap_r = radius - bevel;
            let n_cap = [dir_axis[0] * sign, dir_axis[1] * sign, dir_axis[2] * sign];
            let c_pt = [
                center[0] + dir_axis[0] * h,
                center[1] + dir_axis[1] * h,
                center[2] + dir_axis[2] * h,
            ];
            for i in 0..segs {
                let a0 = TAU * (i as f32) / (segs as f32);
                let a1 = TAU * ((i + 1) as f32) / (segs as f32);
                let (s0, c0) = a0.sin_cos();
                let (s1, c1) = a1.sin_cos();
                let p0 = [
                    c_pt[0] + (u_ax[0] * c0 + v_ax[0] * s0) * cap_r,
                    c_pt[1] + (u_ax[1] * c0 + v_ax[1] * s0) * cap_r,
                    c_pt[2] + (u_ax[2] * c0 + v_ax[2] * s0) * cap_r,
                ];
                let p1 = [
                    c_pt[0] + (u_ax[0] * c1 + v_ax[0] * s1) * cap_r,
                    c_pt[1] + (u_ax[1] * c1 + v_ax[1] * s1) * cap_r,
                    c_pt[2] + (u_ax[2] * c1 + v_ax[2] * s1) * cap_r,
                ];
                self.tri((c_pt, n_cap), (p0, n_cap), (p1, n_cap), mat);
            }
        }
    }

    /// Extrude a rounded-rectangle box along Z (`z0..z1`) centered at `(cx, cy)`.
    #[allow(clippy::too_many_arguments)]
    fn add_rounded_box_z(
        &mut self,
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        corner_r: f32,
        z0: f32,
        z1: f32,
        mat: f32,
    ) {
        let prof = rounded_rect_profile(cx, cy, w, h, corner_r, 5);
        let n = prof.len();
        let bev = ((z1 - z0) * 0.08).min(0.014);
        let z_rings = [
            (z0, bev, -0.7, 0.7),
            (z0 + bev, 0.0, 0.0, 1.0),
            (z1 - bev, 0.0, 0.0, 1.0),
            (z1, bev, 0.7, 0.7),
        ];
        for k in 0..z_rings.len() - 1 {
            let (za, ins_a, nza, nra) = z_rings[k];
            let (zb, ins_b, nzb, nrb) = z_rings[k + 1];
            for i in 0..n {
                let j = (i + 1) % n;
                let (pa, na) = prof[i];
                let (pb, nb) = prof[j];
                let v00 = [pa[0] - na[0] * ins_a, pa[1] - na[1] * ins_a, za];
                let v10 = [pb[0] - nb[0] * ins_a, pb[1] - nb[1] * ins_a, za];
                let v11 = [pb[0] - nb[0] * ins_b, pb[1] - nb[1] * ins_b, zb];
                let v01 = [pa[0] - na[0] * ins_b, pa[1] - na[1] * ins_b, zb];
                let nm_a = norm3([na[0] * nra, na[1] * nra, nza]);
                let nm_b = norm3([nb[0] * nra, nb[1] * nra, nza]);
                let nm_b2 = norm3([nb[0] * nrb, nb[1] * nrb, nzb]);
                let nm_a2 = norm3([na[0] * nrb, na[1] * nrb, nzb]);
                self.quad((v00, nm_a), (v10, nm_b), (v11, nm_b2), (v01, nm_a2), mat);
            }
        }
        for &(zc, nz) in &[(z0, -1.0f32), (z1, 1.0f32)] {
            let nc = [0.0, 0.0, nz];
            let c_pt = [cx, cy, zc];
            for i in 0..n {
                let j = (i + 1) % n;
                let p0 = [prof[i].0[0] - prof[i].1[0] * bev, prof[i].0[1] - prof[i].1[1] * bev, zc];
                let p1 = [prof[j].0[0] - prof[j].1[0] * bev, prof[j].0[1] - prof[j].1[1] * bev, zc];
                self.tri((c_pt, nc), (p0, nc), (p1, nc), mat);
            }
        }
    }

    /// Extrude a hollow rounded-rectangle tunnel along Z (`z0..z1`) with outer profile `outer` and inner aperture `inner`.
    #[allow(clippy::too_many_arguments)]
    fn add_hollow_rounded_hood_z(
        &mut self,
        cx: f32,
        cy: f32,
        out_w: f32,
        out_h: f32,
        out_r: f32,
        in_w: f32,
        in_h: f32,
        in_r: f32,
        z0: f32,
        z1: f32,
        outer_mat: f32,
        inner_mat: f32,
    ) {
        let outer = rounded_rect_profile(cx, cy, out_w, out_h, out_r, 6);
        let inner = rounded_rect_profile(cx, cy, in_w, in_h, in_r, 6);
        let n = outer.len();

        for i in 0..n {
            let j = (i + 1) % n;
            let (oa, ona) = outer[i];
            let (ob, onb) = outer[j];
            let (ia, ina) = inner[i];
            let (ib, inb) = inner[j];

            // Outer wall
            self.quad(
                ([oa[0], oa[1], z0], [ona[0], ona[1], 0.0]),
                ([ob[0], ob[1], z0], [onb[0], onb[1], 0.0]),
                ([ob[0], ob[1], z1], [onb[0], onb[1], 0.0]),
                ([oa[0], oa[1], z1], [ona[0], ona[1], 0.0]),
                outer_mat,
            );
            // Inner tunnel wall (normals face INWARD toward bore)
            self.quad(
                ([ia[0], ia[1], z0], [-ina[0], -ina[1], 0.0]),
                ([ib[0], ib[1], z0], [-inb[0], -inb[1], 0.0]),
                ([ib[0], ib[1], z1], [-inb[0], -inb[1], 0.0]),
                ([ia[0], ia[1], z1], [-ina[0], -ina[1], 0.0]),
                inner_mat,
            );
            // Front (-Z) and Rear (+Z) annular bezel faces
            let nf = [0.0, 0.0, -1.0];
            self.quad(
                ([ia[0], ia[1], z0], nf),
                ([ib[0], ib[1], z0], nf),
                ([ob[0], ob[1], z0], nf),
                ([oa[0], oa[1], z0], nf),
                outer_mat,
            );
            let nb = [0.0, 0.0, 1.0];
            self.quad(
                ([ia[0], ia[1], z1], nb),
                ([ib[0], ib[1], z1], nb),
                ([ob[0], ob[1], z1], nb),
                ([oa[0], oa[1], z1], nb),
                outer_mat,
            );
        }
    }

    /// Build a MIL-STD-1913 slotted Picatinny rail + chamfered flat-top AR-15 upper receiver below rifle optics.
    fn add_picatinny_receiver(&mut self, top_y: f32, z_front: f32, z_rear: f32) {
        let len = (z_rear - z_front).max(0.2);
        // Main Picatinny rail spine (parkerized steel, mat 3.0)
        self.add_rounded_box_z(0.0, top_y - 0.022, 0.24, 0.044, 0.008, z_front, z_rear, 3.0);
        // 8 machined cross-slot recoil lugs along the top of the rail
        let lugs = 8usize;
        let step = len / (lugs as f32);
        let lug_len = step * 0.56;
        for i in 0..lugs {
            let zc = z_front + (i as f32 + 0.5) * step;
            self.add_rounded_box_z(
                0.0,
                top_y + 0.004,
                0.275,
                0.022,
                0.005,
                zc - lug_len * 0.5,
                zc + lug_len * 0.5,
                3.0,
            );
        }
        // Matte anodized flat-top upper receiver body directly under the rail (mat 0.0)
        self.add_rounded_box_z(0.0, top_y - 0.145, 0.36, 0.21, 0.036, z_front - 0.06, z_rear + 0.04, 0.0);
        // Rear charging-handle T-latch boss at the back of the upper receiver
        self.add_rounded_box_z(0.0, top_y - 0.065, 0.22, 0.042, 0.012, z_rear + 0.02, z_rear + 0.085, 3.0);
    }
}

fn rounded_rect_profile(cx: f32, cy: f32, w: f32, h: f32, r: f32, corner_segs: usize) -> Vec<([f32; 2], [f32; 2])> {
    let r = r.min(w * 0.48).min(h * 0.48);
    let corners = [
        (cx + w * 0.5 - r, cy + h * 0.5 - r, 0.0f32),
        (cx - w * 0.5 + r, cy + h * 0.5 - r, PI * 0.5),
        (cx - w * 0.5 + r, cy - h * 0.5 + r, PI),
        (cx + w * 0.5 - r, cy - h * 0.5 + r, PI * 1.5),
    ];
    let mut pts = Vec::with_capacity(4 * (corner_segs + 1));
    for (ox, oy, a0) in corners {
        for s in 0..=corner_segs {
            let a = a0 + (PI * 0.5) * (s as f32 / corner_segs as f32);
            let (sn, cs) = a.sin_cos();
            pts.push(([ox + r * cs, oy + r * sn], [cs, sn]));
        }
    }
    pts
}

fn build_circular_lens(rx: f32, ry: f32, z: f32, segs: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(segs * 3 * 5);
    for i in 0..segs {
        let a0 = TAU * (i as f32) / (segs as f32);
        let a1 = TAU * ((i + 1) as f32) / (segs as f32);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        out.extend_from_slice(&[0.0, 0.0, z, 0.0, 0.0]);
        out.extend_from_slice(&[c0 * rx, s0 * ry, z, c0, s0]);
        out.extend_from_slice(&[c1 * rx, s1 * ry, z, c1, s1]);
    }
    out
}

fn build_rounded_rect_lens(cx: f32, cy: f32, w: f32, h: f32, r: f32, z: f32) -> Vec<f32> {
    let prof = rounded_rect_profile(cx, cy, w, h, r, 6);
    let mut out = Vec::with_capacity(prof.len() * 3 * 5);
    let inv_rx = 2.0 / w.max(1e-4);
    let inv_ry = 2.0 / h.max(1e-4);
    for i in 0..prof.len() {
        let j = (i + 1) % prof.len();
        let p0 = prof[i].0;
        let p1 = prof[j].0;
        out.extend_from_slice(&[cx, cy, z, 0.0, 0.0]);
        out.extend_from_slice(&[p0[0], p0[1], z, (p0[0] - cx) * inv_rx, (p0[1] - cy) * inv_ry]);
        out.extend_from_slice(&[p1[0], p1[1], z, (p1[0] - cx) * inv_rx, (p1[1] - cy) * inv_ry]);
    }
    out
}

/// Generate the 3D housing mesh + exact matching 3D lens aperture mesh for `kind`.
pub fn generate_optic_3d(kind: Optic3dKind) -> OpticMeshPair {
    let mut mb = MeshBuilder::default();
    let (ap_rx, ap_ry, z_lens, is_rect, _, _) = kind.optical_params();

    let lens_verts = match kind {
        Optic3dKind::StiffTipDot => {
            // Hollow anodized cylindrical tube + beveled lips + top/side knurled turrets + riser + co-witness arch
            let r_in = ap_rx;
            let r_out = ap_rx + 0.056;
            // Closed loop lathe profile (positive r = outward normal, negative r = inward inner-barrel normal)
            let prof = [
                (0.28, r_in + 0.008, 0.0),
                (0.295, r_in + 0.022, 0.0),
                (0.295, r_out - 0.012, 0.0),
                (0.275, r_out, 0.0),
                (-0.275, r_out, 0.0),
                (-0.295, r_out - 0.012, 0.0),
                (-0.295, r_in + 0.022, 0.0),
                (-0.28, r_in + 0.008, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &prof, 56);
            // Inner matte light-absorbing barrel wall
            mb.lathe_z(0.0, 0.0, &[(-0.28, -r_in, 1.0), (0.28, -r_in, 1.0)], 56);

            // Top elevation turret + right windage turret (knurled mat 2.0)
            mb.add_turret_cylinder([0.0, r_out + 0.036, -0.02], 1, 0.088, 0.054, 36, 2.0);
            mb.add_turret_cylinder([r_out + 0.028, 0.0, -0.02], 0, 0.072, 0.044, 32, 2.0);
            // Lower riser & picatinny rail mount (mat 3.0) + cross-bolts + slotted AR receiver
            mb.add_rounded_box_z(0.0, -(r_out + 0.105), 0.25, 0.22, 0.03, -0.22, 0.22, 3.0);
            mb.add_rounded_box_z(0.0, -(r_out + 0.245), 0.34, 0.09, 0.02, -0.34, 0.34, 3.0);
            mb.add_turret_cylinder([0.0, -(r_out + 0.19), 0.11], 0, 0.024, 0.185, 16, 2.0);
            mb.add_turret_cylinder([0.0, -(r_out + 0.19), -0.11], 0, 0.024, 0.185, 16, 2.0);
            mb.add_picatinny_receiver(-(r_out + 0.29), -0.54, 0.46);

            // Lower co-witness iron sight ring inside the bottom third (matches GTA VI Stiff Tip)
            mb.lathe_z(
                0.0,
                -(ap_ry * 0.62),
                &[
                    (-0.24, 0.078, 3.0),
                    (-0.24, 0.104, 3.0),
                    (-0.30, 0.104, 3.0),
                    (-0.30, 0.078, 3.0),
                ],
                32,
            );

            build_circular_lens(ap_rx, ap_ry, z_lens, 56)
        }

        Optic3dKind::EoTechHolo => {
            let cy = 0.0;
            let in_w = ap_rx * 2.0;
            let in_h = ap_ry * 2.0;
            // Inner optical sight window box centered on (0, 0) optical axis
            mb.add_hollow_rounded_hood_z(
                0.0,
                cy,
                in_w + 0.055,
                in_h + 0.055,
                0.06,
                in_w,
                in_h,
                0.042,
                -0.19,
                0.21,
                0.0,
                1.0,
            );
            // Outer chamfered steel protective roll-hood spaced slightly outside inner housing
            mb.add_hollow_rounded_hood_z(
                0.0,
                cy + 0.004,
                in_w + 0.135,
                in_h + 0.13,
                0.09,
                in_w + 0.082,
                in_h + 0.078,
                0.068,
                -0.24,
                0.18,
                0.0,
                0.0,
            );
            // Lower battery deck + QD throw-lever rail base + slotted AR receiver
            mb.add_rounded_box_z(0.0, -(ap_ry + 0.135), in_w + 0.12, 0.14, 0.026, -0.30, 0.23, 3.0);
            mb.add_turret_cylinder([0.0, -(ap_ry + 0.095), -0.24], 0, 0.046, 0.29, 24, 0.0);
            mb.add_rounded_box_z(0.0, -(ap_ry + 0.235), 0.34, 0.09, 0.018, -0.34, 0.30, 3.0);
            mb.add_picatinny_receiver(-(ap_ry + 0.28), -0.54, 0.44);

            let _ = is_rect;
            build_rounded_rect_lens(0.0, cy, in_w, in_h, 0.042, z_lens)
        }

        Optic3dKind::PistolReflex => {
            let cy = 0.0;
            let in_w = ap_rx * 2.0;
            let in_h = ap_ry * 2.0;
            // Slim curved RMR open-emitter protective arch centered on (0, 0) optical axis
            mb.add_hollow_rounded_hood_z(
                0.0,
                cy,
                in_w + 0.074,
                in_h + 0.072,
                0.085,
                in_w,
                in_h,
                0.058,
                -0.08,
                0.10,
                0.0,
                1.0,
            );
            // Open-emitter aluminum deck + beveled handgun slide with rear cocking serrations & suppressor irons
            mb.add_rounded_box_z(0.0, -(ap_ry + 0.068), in_w + 0.08, 0.075, 0.02, -0.24, 0.16, 0.0);
            let slide_w = in_w + 0.18;
            let slide_y = -(ap_ry + 0.215);
            mb.add_rounded_box_z(0.0, slide_y, slide_w, 0.23, 0.032, -0.52, 0.38, 0.0);
            // 6 machined vertical rear cocking serrations along both slide flanks
            for i in 0..6 {
                let zs = 0.13 + (i as f32) * 0.036;
                mb.add_rounded_box_z(0.0, slide_y + 0.005, slide_w + 0.016, 0.155, 0.004, zs, zs + 0.016, 3.0);
            }
            // Suppressor-height rear iron sight ears framing the lower edge of the reflex lens
            mb.add_rounded_box_z(-0.115, -(ap_ry + 0.018), 0.062, 0.068, 0.008, 0.14, 0.21, 3.0);
            mb.add_rounded_box_z(0.115, -(ap_ry + 0.018), 0.062, 0.068, 0.008, 0.14, 0.21, 3.0);
            mb.add_turret_cylinder([(in_w * 0.5) + 0.04, -(ap_ry + 0.055), 0.02], 0, 0.022, 0.012, 16, 2.0);

            build_rounded_rect_lens(0.0, cy, in_w, in_h, 0.058, z_lens)
        }

        Optic3dKind::RifleDot01 => {
            let r_in = ap_rx;
            let r_out = ap_rx + 0.046;
            let prof = [
                (0.26, r_in + 0.006, 0.0),
                (0.275, r_out - 0.008, 0.0),
                (0.255, r_out, 0.0),
                (-0.285, r_out, 0.0),
                (-0.30, r_out - 0.01, 0.0),
                (-0.285, r_in + 0.006, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &prof, 52);
            mb.lathe_z(0.0, 0.0, &[(-0.285, -r_in, 1.0), (0.26, -r_in, 1.0)], 52);

            // 45-degree upper-right rotary rheostat knob + micro caps + slotted AR receiver
            let d45 = (r_out + 0.022) * 0.7071;
            mb.add_turret_cylinder([d45, d45, 0.02], 1, 0.058, 0.032, 28, 2.0);
            mb.add_turret_cylinder([0.0, r_out + 0.016, -0.04], 1, 0.046, 0.022, 24, 2.0);
            mb.add_rounded_box_z(0.0, -(r_out + 0.115), 0.22, 0.22, 0.026, -0.18, 0.18, 3.0);
            mb.add_rounded_box_z(0.0, -(r_out + 0.24), 0.32, 0.08, 0.018, -0.30, 0.30, 3.0);
            mb.add_picatinny_receiver(-(r_out + 0.28), -0.50, 0.44);

            build_circular_lens(ap_rx, ap_ry, z_lens, 52)
        }

        Optic3dKind::Sniper8x => {
            // Long 3D sniper rifle scope: 44mm ocular bell -> 34mm erector tube -> flared 56mm objective bell
            let r_oc_in = ap_rx;
            let r_oc_out = ap_rx + 0.045;
            let r_tube_out = 0.275;
            let r_tube_in = 0.245;
            let r_obj_out = 0.435;
            let r_obj_in = 0.400;

            let outer_prof = [
                (0.42, r_oc_in + 0.008, 0.0),
                (0.435, r_oc_out - 0.008, 0.0),
                (0.41, r_oc_out, 0.0),
                (0.24, r_oc_out, 2.0), // Knurled diopter/power ring
                (0.16, r_oc_out * 0.94, 0.0),
                (0.08, r_tube_out, 0.0),
                (-0.44, r_tube_out, 0.0),
                (-0.62, r_obj_out, 0.0),
                (-0.95, r_obj_out, 0.0),
                (-0.965, r_obj_out - 0.012, 0.0),
                (-0.95, r_obj_in, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &outer_prof, 64);

            // Stepped internal baffled sniper tube (creates authentic 3D exit-pupil & objective clipping on tilt!)
            let inner_prof = [
                (-0.95, -r_obj_in, 1.0),
                (-0.60, -r_obj_in, 1.0),
                (-0.44, -r_tube_in, 1.0),
                (0.10, -r_tube_in, 1.0),
                (0.20, -r_oc_in, 1.0),
                (0.42, -r_oc_in, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &inner_prof, 64);

            // Tall tactical target turrets: Top Elevation, Right Windage, Left Parallax
            mb.add_turret_cylinder([0.0, r_tube_out + 0.085, -0.16], 1, 0.105, 0.085, 36, 2.0);
            mb.add_turret_cylinder([r_tube_out + 0.075, 0.0, -0.16], 0, 0.095, 0.075, 32, 2.0);
            mb.add_turret_cylinder([-(r_tube_out + 0.068), 0.0, -0.16], 0, 0.088, 0.068, 32, 2.0);

            // Dual heavy scope rings & rail
            for &rz in &[0.02f32, -0.34] {
                mb.lathe_z(
                    0.0,
                    0.0,
                    &[
                        (rz + 0.045, r_tube_out + 0.002, 3.0),
                        (rz + 0.045, r_tube_out + 0.036, 3.0),
                        (rz - 0.045, r_tube_out + 0.036, 3.0),
                        (rz - 0.045, r_tube_out + 0.002, 3.0),
                    ],
                    44,
                );
                mb.add_rounded_box_z(0.0, -(r_tube_out + 0.11), 0.28, 0.18, 0.024, rz - 0.045, rz + 0.045, 3.0);
            }
            mb.add_rounded_box_z(0.0, -(r_tube_out + 0.22), 0.34, 0.08, 0.018, -0.52, 0.22, 3.0);
            mb.add_picatinny_receiver(-(r_tube_out + 0.26), -0.72, 0.42);

            build_circular_lens(ap_rx, ap_ry, z_lens, 64)
        }

        Optic3dKind::Lpvo6x => {
            // Straight-tube 1-6x LPVO with knurled ocular ring + protruding throw-lever fin
            let r_in = ap_rx;
            let r_out = ap_rx + 0.044;
            let r_front_out = 0.32;
            let r_front_in = 0.285;
            let outer_prof = [
                (0.40, r_in + 0.008, 0.0),
                (0.412, r_out - 0.008, 0.0),
                (0.39, r_out, 0.0),
                (0.22, r_out + 0.012, 2.0),
                (0.14, r_front_out, 0.0),
                (-0.78, r_front_out, 0.0),
                (-0.795, r_front_out - 0.01, 0.0),
                (-0.78, r_front_in, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &outer_prof, 60);
            let inner_prof = [
                (-0.78, -r_front_in, 1.0),
                (0.12, -r_front_in, 1.0),
                (0.22, -r_in, 1.0),
                (0.40, -r_in, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &inner_prof, 60);

            // Throw-lever fin protruding at upper-left (135 deg) on ocular zoom ring
            mb.add_turret_cylinder([-r_out * 0.78, r_out * 0.78, 0.26], 1, 0.026, 0.065, 16, 2.0);
            // Low-profile capped LPVO turrets + cantilever mount + slotted AR receiver
            mb.add_turret_cylinder([0.0, r_front_out + 0.045, -0.20], 1, 0.082, 0.048, 32, 2.0);
            mb.add_turret_cylinder([r_front_out + 0.042, 0.0, -0.20], 0, 0.076, 0.044, 28, 2.0);
            mb.add_rounded_box_z(0.0, -(r_front_out + 0.13), 0.28, 0.20, 0.026, -0.44, 0.06, 3.0);
            mb.add_picatinny_receiver(-(r_front_out + 0.23), -0.68, 0.38);

            build_circular_lens(ap_rx, ap_ry, z_lens, 60)
        }

        Optic3dKind::Acog4x => {
            // Forged conical Trijicon ACOG 4x32 + glowing top fiber-optic collector rod
            let r_in = ap_rx;
            let r_oc_out = ap_rx + 0.048;
            let r_waist_out = 0.27;
            let r_waist_in = 0.235;
            let r_obj_out = 0.415;
            let r_obj_in = 0.375;

            let outer_prof = [
                (0.38, r_in + 0.008, 0.0),
                (0.395, r_oc_out - 0.008, 0.0),
                (0.36, r_oc_out, 0.0),
                (0.16, r_oc_out * 0.96, 0.0),
                (0.02, r_waist_out, 0.0),
                (-0.20, r_waist_out, 0.0),
                (-0.46, r_obj_out, 0.0),
                (-0.74, r_obj_out, 0.0),
                (-0.755, r_obj_out - 0.012, 0.0),
                (-0.74, r_obj_in, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &outer_prof, 60);
            let inner_prof = [
                (-0.74, -r_obj_in, 1.0),
                (-0.44, -r_obj_in, 1.0),
                (-0.18, -r_waist_in, 1.0),
                (0.04, -r_waist_in, 1.0),
                (0.18, -r_in, 1.0),
                (0.38, -r_in, 1.0),
            ];
            mb.lathe_z(0.0, 0.0, &inner_prof, 60);

            // Translucent glowing crimson/amber fiber-optic light collector tube along top ridge (mat 4.0)
            mb.add_rounded_box_z(0.0, r_oc_out + 0.022, 0.048, 0.042, 0.018, -0.56, 0.20, 4.0);
            // Protective turret bosses + rail base + slotted AR receiver
            mb.add_turret_cylinder([0.0, r_waist_out + 0.06, -0.10], 1, 0.068, 0.045, 24, 2.0);
            mb.add_turret_cylinder([r_waist_out + 0.055, 0.0, -0.10], 0, 0.064, 0.042, 24, 2.0);
            mb.add_rounded_box_z(0.0, -(r_oc_out + 0.08), 0.30, 0.16, 0.024, -0.46, 0.16, 3.0);
            mb.add_picatinny_receiver(-(r_oc_out + 0.16), -0.64, 0.36);

            build_circular_lens(ap_rx, ap_ry, z_lens, 60)
        }
    };

    OpticMeshPair {
        housing_verts: mb.verts,
        lens_verts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_procedural_3d_optic_meshes_have_valid_normals_and_lenses() {
        for kind in [
            Optic3dKind::StiffTipDot,
            Optic3dKind::EoTechHolo,
            Optic3dKind::PistolReflex,
            Optic3dKind::RifleDot01,
            Optic3dKind::Sniper8x,
            Optic3dKind::Lpvo6x,
            Optic3dKind::Acog4x,
        ] {
            let pair = generate_optic_3d(kind);
            assert_eq!(pair.housing_verts.len() % (FLOATS_PER_VERT * 3), 0);
            assert!(pair.housing_verts.len() / FLOATS_PER_VERT >= 300, "{kind:?} mesh too small");
            assert_eq!(pair.lens_verts.len() % 15, 0);
            assert!(!pair.lens_verts.is_empty());

            for chunk in pair.housing_verts.chunks_exact(FLOATS_PER_VERT) {
                let nx = chunk[3];
                let ny = chunk[4];
                let nz = chunk[5];
                let len = (nx * nx + ny * ny + nz * nz).sqrt();
                assert!((len - 1.0).abs() < 1e-2, "{kind:?} unnormalized normal len={len}");
            }
        }
    }
}
