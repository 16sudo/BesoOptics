//! Crosshair Sandbox Creator — Modular Layer Builder + 4-Way Mirror Freehand Canvas.
//!
//! Lets players design custom crosshairs from scratch (combining Center Dot/Ring, Cross/T/X Arms,
//! Outer Circle/Holo Arcs/Box Brackets, Chevron + BDC Drop Dots, AND a live symmetrical freehand
//! draw pad) and apply them to Red Dots & Holos (`128x128 BC4`), 3D Sniper & Rifle Scopes
//! (`2048x2048 BC7`), or both — plus save/load shareable `.beso` preset files.

use std::f32::consts::PI;
use std::fs;
use std::path::Path;

use eframe::egui::{self, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use image::{GrayImage, Luma, Rgba, RgbaImage};

use crate::reticle::paste_vanilla_br_strip;
use crate::theme::{pal, HAIRLINE};

pub const CANVAS_DIM: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxTemplate {
    ProCross,
    HoloCircleDot,
    ChevronTac,
    XMarker,
    BoxSight,
    BlankDraw,
}

impl SandboxTemplate {
    pub const ALL: [SandboxTemplate; 6] = [
        SandboxTemplate::ProCross,
        SandboxTemplate::HoloCircleDot,
        SandboxTemplate::ChevronTac,
        SandboxTemplate::XMarker,
        SandboxTemplate::BoxSight,
        SandboxTemplate::BlankDraw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SandboxTemplate::ProCross => "Pro Cross",
            SandboxTemplate::HoloCircleDot => "Circle + Dot",
            SandboxTemplate::ChevronTac => "Chevron BDC",
            SandboxTemplate::XMarker => "X-Marker",
            SandboxTemplate::BoxSight => "Holo Box",
            SandboxTemplate::BlankDraw => "Blank (Draw)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmsMode {
    Off,
    Cross4,
    TPost,
    DiagonalX,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingMode {
    Off,
    FullCircle,
    QuadArcs,
    CornerBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawSymmetry {
    FourWay,
    Horizontal,
    EightWay,
    Freehand,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SandboxConfig {
    pub color: [u8; 3],
    pub dark_outline: bool,
    pub brightness: f32,
    pub optic_scale: f32,

    // Layer 1: Center Dot / Ring
    pub dot_enabled: bool,
    pub dot_hollow: bool,
    pub dot_radius: f32,    // 1.0 .. 16.0 (in 128px base units)
    pub dot_thickness: f32, // 0.8 .. 4.5

    // Layer 2: Crosshair Arms
    pub arms_mode: ArmsMode,
    pub arm_length: f32,    // 4.0 .. 46.0
    pub arm_gap: f32,       // 0.0 .. 28.0
    pub arm_thickness: f32, // 0.7 .. 5.0
    pub arm_taper: bool,

    // Layer 3: Outer Ring / Holo Brackets
    pub ring_mode: RingMode,
    pub ring_radius: f32,    // 10.0 .. 48.0
    pub ring_thickness: f32, // 0.7 .. 4.5
    pub ring_gap_deg: f32,   // 10.0 .. 54.0

    // Layer 4: Tactical Chevron & BDC Drop Dots
    pub chevron_enabled: bool,
    pub chevron_size: f32,      // 5.0 .. 24.0
    pub chevron_thickness: f32, // 0.8 .. 4.5
    pub bdc_dots: u8,           // 0 .. 5
    pub bdc_spacing: f32,       // 5.0 .. 14.0

    // Layer 5: Freehand Symmetrical Draw Grid (64x64)
    pub canvas: Vec<u8>,
    pub symmetry: DrawSymmetry,
    pub eraser: bool,
    pub brush_radius: f32,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self::from_template(SandboxTemplate::ProCross)
    }
}

impl SandboxConfig {
    pub fn from_template(tpl: SandboxTemplate) -> Self {
        let mut base = Self {
            color: [255, 71, 133], // Vice City Rose default
            dark_outline: true,
            brightness: 1.15,
            optic_scale: 1.00,

            dot_enabled: true,
            dot_hollow: false,
            dot_radius: 2.4,
            dot_thickness: 1.5,

            arms_mode: ArmsMode::Cross4,
            arm_length: 18.0,
            arm_gap: 6.5,
            arm_thickness: 1.7,
            arm_taper: false,

            ring_mode: RingMode::Off,
            ring_radius: 26.0,
            ring_thickness: 1.7,
            ring_gap_deg: 26.0,

            chevron_enabled: false,
            chevron_size: 13.0,
            chevron_thickness: 1.9,
            bdc_dots: 0,
            bdc_spacing: 7.5,

            canvas: vec![0u8; CANVAS_DIM * CANVAS_DIM],
            symmetry: DrawSymmetry::FourWay,
            eraser: false,
            brush_radius: 1.5,
        };

        match tpl {
            SandboxTemplate::ProCross => {}
            SandboxTemplate::HoloCircleDot => {
                base.color = [24, 255, 72];
                base.arms_mode = ArmsMode::Cross4;
                base.arm_gap = 21.0;
                base.arm_length = 11.0;
                base.ring_mode = RingMode::QuadArcs;
                base.ring_radius = 25.0;
                base.ring_gap_deg = 22.0;
            }
            SandboxTemplate::ChevronTac => {
                base.color = [255, 42, 42];
                base.dot_enabled = false;
                base.arms_mode = ArmsMode::TPost;
                base.arm_gap = 18.0;
                base.arm_length = 16.0;
                base.arm_taper = true;
                base.chevron_enabled = true;
                base.chevron_size = 14.0;
                base.bdc_dots = 3;
                base.bdc_spacing = 7.5;
            }
            SandboxTemplate::XMarker => {
                base.color = [20, 232, 255];
                base.dot_enabled = true;
                base.dot_radius = 2.0;
                base.arms_mode = ArmsMode::DiagonalX;
                base.arm_gap = 6.0;
                base.arm_length = 17.0;
                base.arm_taper = true;
            }
            SandboxTemplate::BoxSight => {
                base.color = [255, 192, 24];
                base.dot_enabled = true;
                base.dot_hollow = true;
                base.dot_radius = 4.2;
                base.dot_thickness = 1.4;
                base.arms_mode = ArmsMode::Off;
                base.ring_mode = RingMode::CornerBox;
                base.ring_radius = 24.0;
                base.ring_thickness = 1.8;
            }
            SandboxTemplate::BlankDraw => {
                base.dot_enabled = false;
                base.arms_mode = ArmsMode::Off;
                base.ring_mode = RingMode::Off;
                base.chevron_enabled = false;
                base.bdc_dots = 0;
            }
        }
        base
    }

    pub fn clear_canvas(&mut self) {
        self.canvas.fill(0);
    }

    pub fn has_canvas_ink(&self) -> bool {
        self.canvas.iter().any(|&v| v > 0)
    }

    /// Paint a stroke segment from `p0` to `p1` (in `[0..CANVAS_DIM]` float grid space) with symmetry.
    pub fn paint_canvas_segment(&mut self, p0: [f32; 2], p1: [f32; 2], erase: bool) {
        if self.canvas.len() != CANVAS_DIM * CANVAS_DIM {
            self.canvas.resize(CANVAS_DIM * CANVAS_DIM, 0);
        }
        let c = (CANVAS_DIM as f32 - 1.0) * 0.5;
        let rad = self.brush_radius.clamp(0.6, 5.0);

        let mut pairs: Vec<([f32; 2], [f32; 2])> = Vec::with_capacity(8);
        let d0 = [p0[0] - c, p0[1] - c];
        let d1 = [p1[0] - c, p1[1] - c];

        match self.symmetry {
            DrawSymmetry::Freehand => {
                pairs.push(([c + d0[0], c + d0[1]], [c + d1[0], c + d1[1]]));
            }
            DrawSymmetry::Horizontal => {
                for sx in [-1.0_f32, 1.0] {
                    pairs.push(([c + d0[0] * sx, c + d0[1]], [c + d1[0] * sx, c + d1[1]]));
                }
            }
            DrawSymmetry::FourWay => {
                for sx in [-1.0_f32, 1.0] {
                    for sy in [-1.0_f32, 1.0] {
                        pairs.push(([c + d0[0] * sx, c + d0[1] * sy], [c + d1[0] * sx, c + d1[1] * sy]));
                    }
                }
            }
            DrawSymmetry::EightWay => {
                for sx in [-1.0_f32, 1.0] {
                    for sy in [-1.0_f32, 1.0] {
                        pairs.push(([c + d0[0] * sx, c + d0[1] * sy], [c + d1[0] * sx, c + d1[1] * sy]));
                        pairs.push(([c + d0[1] * sx, c + d0[0] * sy], [c + d1[1] * sx, c + d1[0] * sy]));
                    }
                }
            }
        }

        for (a, b) in pairs {
            let min_x = (a[0].min(b[0]) - rad - 1.5).floor().max(0.0) as usize;
            let max_x = (a[0].max(b[0]) + rad + 1.5).ceil().min((CANVAS_DIM - 1) as f32) as usize;
            let min_y = (a[1].min(b[1]) - rad - 1.5).floor().max(0.0) as usize;
            let max_y = (a[1].max(b[1]) + rad + 1.5).ceil().min((CANVAS_DIM - 1) as f32) as usize;

            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let d = dist_seg(x as f32, y as f32, a[0], a[1], b[0], b[1]);
                    let cov = ((rad + 0.55 - d) / 1.1).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let idx = y * CANVAS_DIM + x;
                        let cur = self.canvas[idx] as f32 / 255.0;
                        let next = if erase {
                            (cur * (1.0 - cov)).clamp(0.0, 1.0)
                        } else {
                            cur.max(cov)
                        };
                        self.canvas[idx] = (next * 255.0).round() as u8;
                    }
                }
            }
        }
    }

    /// Save shareable `.beso` preset file.
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let mut hex = String::with_capacity(CANVAS_DIM * CANVAS_DIM * 2);
        for &b in &self.canvas {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        let arms_id = match self.arms_mode {
            ArmsMode::Off => 0,
            ArmsMode::Cross4 => 1,
            ArmsMode::TPost => 2,
            ArmsMode::DiagonalX => 3,
        };
        let ring_id = match self.ring_mode {
            RingMode::Off => 0,
            RingMode::FullCircle => 1,
            RingMode::QuadArcs => 2,
            RingMode::CornerBox => 3,
        };
        let txt = format!(
            "rgb={},{},{}\ndark_outline={}\nbrightness={:.2}\noptic_scale={:.2}\n\
             dot_enabled={}\ndot_hollow={}\ndot_radius={:.2}\ndot_thickness={:.2}\n\
             arms_mode={arms_id}\narm_length={:.2}\narm_gap={:.2}\narm_thickness={:.2}\narm_taper={}\n\
             ring_mode={ring_id}\nring_radius={:.2}\nring_thickness={:.2}\nring_gap_deg={:.2}\n\
             chevron_enabled={}\nchevron_size={:.2}\nchevron_thickness={:.2}\nbdc_dots={}\nbdc_spacing={:.2}\n\
             canvas={hex}\n",
            self.color[0],
            self.color[1],
            self.color[2],
            self.dark_outline as u8,
            self.brightness,
            self.optic_scale,
            self.dot_enabled as u8,
            self.dot_hollow as u8,
            self.dot_radius,
            self.dot_thickness,
            self.arm_length,
            self.arm_gap,
            self.arm_thickness,
            self.arm_taper as u8,
            self.ring_radius,
            self.ring_thickness,
            self.ring_gap_deg,
            self.chevron_enabled as u8,
            self.chevron_size,
            self.chevron_thickness,
            self.bdc_dots,
            self.bdc_spacing,
        );
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(path, txt).map_err(|e| format!("Failed saving preset: {e}"))
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let txt = fs::read_to_string(path).map_err(|e| format!("Failed reading preset: {e}"))?;
        let mut cfg = Self::default();
        for raw in txt.lines() {
            let Some((k, v)) = raw.trim().split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "rgb" => {
                    let p: Vec<u8> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                    if p.len() == 3 {
                        cfg.color = [p[0], p[1], p[2]];
                    }
                }
                "dark_outline" => cfg.dark_outline = v == "1",
                "brightness" => if let Ok(f) = v.parse() { cfg.brightness = f; },
                "optic_scale" => if let Ok(f) = v.parse() { cfg.optic_scale = f; },
                "dot_enabled" => cfg.dot_enabled = v == "1",
                "dot_hollow" => cfg.dot_hollow = v == "1",
                "dot_radius" => if let Ok(f) = v.parse() { cfg.dot_radius = f; },
                "dot_thickness" => if let Ok(f) = v.parse() { cfg.dot_thickness = f; },
                "arms_mode" => {
                    cfg.arms_mode = match v {
                        "0" => ArmsMode::Off,
                        "2" => ArmsMode::TPost,
                        "3" => ArmsMode::DiagonalX,
                        _ => ArmsMode::Cross4,
                    };
                }
                "arm_length" => if let Ok(f) = v.parse() { cfg.arm_length = f; },
                "arm_gap" => if let Ok(f) = v.parse() { cfg.arm_gap = f; },
                "arm_thickness" => if let Ok(f) = v.parse() { cfg.arm_thickness = f; },
                "arm_taper" => cfg.arm_taper = v == "1",
                "ring_mode" => {
                    cfg.ring_mode = match v {
                        "1" => RingMode::FullCircle,
                        "2" => RingMode::QuadArcs,
                        "3" => RingMode::CornerBox,
                        _ => RingMode::Off,
                    };
                }
                "ring_radius" => if let Ok(f) = v.parse() { cfg.ring_radius = f; },
                "ring_thickness" => if let Ok(f) = v.parse() { cfg.ring_thickness = f; },
                "ring_gap_deg" => if let Ok(f) = v.parse() { cfg.ring_gap_deg = f; },
                "chevron_enabled" => cfg.chevron_enabled = v == "1",
                "chevron_size" => if let Ok(f) = v.parse() { cfg.chevron_size = f; },
                "chevron_thickness" => if let Ok(f) = v.parse() { cfg.chevron_thickness = f; },
                "bdc_dots" => if let Ok(n) = v.parse::<u8>() { cfg.bdc_dots = n.min(5); },
                "bdc_spacing" => if let Ok(f) = v.parse() { cfg.bdc_spacing = f; },
                "canvas" => {
                    if v.len() == CANVAS_DIM * CANVAS_DIM * 2 {
                        for i in 0..CANVAS_DIM * CANVAS_DIM {
                            if let Ok(b) = u8::from_str_radix(&v[i * 2..i * 2 + 2], 16) {
                                cfg.canvas[i] = b;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(cfg)
    }
}

#[inline]
fn dist_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 1e-6 {
        (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - (ax + abx * t)).hypot(py - (ay + aby * t))
}

#[inline]
fn dist_tapered_arm(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, hw_outer: f32, taper: bool) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 1e-6 {
        (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    // `a` is inner tip near center, `b` is outer end
    let hw = if taper {
        hw_outer * (0.28 + 0.72 * t)
    } else {
        hw_outer
    };
    (px - (ax + abx * t)).hypot(py - (ay + aby * t)) - hw
}

/// Evaluate signed distance (in 128px base coordinate units, `<= 0` inside) for all active parametric layers.
fn eval_parametric_sdf_128(cfg: &SandboxConfig, px: f32, py: f32) -> f32 {
    let r = px.hypot(py);
    let mut d = f32::INFINITY;

    // Layer 1: Center Dot or Hollow Ring
    if cfg.dot_enabled {
        let dr = cfg.dot_radius.clamp(0.8, 24.0);
        if cfg.dot_hollow {
            let hw = (cfg.dot_thickness * 0.5).clamp(0.35, 3.5);
            d = d.min((r - dr).abs() - hw);
        } else {
            d = d.min(r - dr);
        }
    }

    // Layer 2: Crosshair Arms
    let gap = cfg.arm_gap.clamp(0.0, 40.0);
    let end = (gap + cfg.arm_length.clamp(1.0, 54.0)).min(58.0);
    let arm_hw = (cfg.arm_thickness * 0.5).clamp(0.3, 4.0);
    match cfg.arms_mode {
        ArmsMode::Off => {}
        ArmsMode::Cross4 => {
            for &(dx, dy) in &[(1.0_f32, 0.0_f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                d = d.min(dist_tapered_arm(
                    px,
                    py,
                    dx * gap,
                    dy * gap,
                    dx * end,
                    dy * end,
                    arm_hw,
                    cfg.arm_taper,
                ));
            }
        }
        ArmsMode::TPost => {
            for &(dx, dy) in &[(1.0_f32, 0.0_f32), (-1.0, 0.0), (0.0, 1.0)] {
                d = d.min(dist_tapered_arm(
                    px,
                    py,
                    dx * gap,
                    dy * gap,
                    dx * end,
                    dy * end,
                    arm_hw,
                    cfg.arm_taper,
                ));
            }
        }
        ArmsMode::DiagonalX => {
            let k = std::f32::consts::FRAC_1_SQRT_2;
            for &(sx, sy) in &[(1.0_f32, 1.0_f32), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
                let (dx, dy) = (sx * k, sy * k);
                d = d.min(dist_tapered_arm(
                    px,
                    py,
                    dx * gap,
                    dy * gap,
                    dx * end,
                    dy * end,
                    arm_hw,
                    cfg.arm_taper,
                ));
            }
        }
    }

    // Layer 3: Outer Ring / Holo Arcs / Corner Box
    let rr = cfg.ring_radius.clamp(6.0, 54.0);
    let r_hw = (cfg.ring_thickness * 0.5).clamp(0.3, 3.5);
    match cfg.ring_mode {
        RingMode::Off => {}
        RingMode::FullCircle => {
            d = d.min((r - rr).abs() - r_hw);
        }
        RingMode::QuadArcs => {
            let half_gap = (cfg.ring_gap_deg * 0.5).clamp(4.0, 38.0);
            let ang = py.atan2(px);
            let deg90 = ang.to_degrees().rem_euclid(90.0);
            if deg90 >= half_gap && deg90 <= 90.0 - half_gap {
                d = d.min((r - rr).abs() - r_hw);
            } else {
                let base = (ang.to_degrees().rem_euclid(360.0) / 90.0).floor() * 90.0;
                for cap_deg in [base + half_gap, base + 90.0 - half_gap] {
                    let rad = cap_deg * PI / 180.0;
                    d = d.min((px - rr * rad.cos()).hypot(py - rr * rad.sin()) - r_hw);
                }
            }
        }
        RingMode::CornerBox => {
            let arm = (rr * 0.42).clamp(4.0, 22.0);
            let ax = px.abs();
            let ay = py.abs();
            d = d.min(dist_seg(ax, ay, rr - arm, rr, rr, rr) - r_hw);
            d = d.min(dist_seg(ax, ay, rr, rr - arm, rr, rr) - r_hw);
        }
    }

    // Layer 4: Tactical Chevron & BDC Holdover Dots
    if cfg.chevron_enabled {
        let cs = cfg.chevron_size.clamp(3.0, 30.0);
        let c_hw = (cfg.chevron_thickness * 0.5).clamp(0.35, 3.5);
        let tip_y = if cfg.dot_enabled { -cs * 0.35 } else { -1.5 };
        d = d.min(dist_seg(px, py, 0.0, tip_y, -cs * 0.85, tip_y + cs * 0.92) - c_hw);
        d = d.min(dist_seg(px, py, 0.0, tip_y, cs * 0.85, tip_y + cs * 0.92) - c_hw);
    }

    if cfg.bdc_dots > 0 {
        let start_y = if cfg.chevron_enabled {
            cfg.chevron_size * 0.75 + cfg.bdc_spacing
        } else {
            cfg.arm_gap.max(5.0) + cfg.bdc_spacing * 0.6
        };
        let dot_r = (cfg.arm_thickness * 0.62).clamp(0.9, 2.4);
        for i in 0..cfg.bdc_dots.min(5) {
            let cy = start_y + i as f32 * cfg.bdc_spacing;
            if cy < 55.0 {
                d = d.min(px.hypot(py - cy) - dot_r);
            }
        }
    }

    d
}

/// Bilinear sample from the `64x64` freehand canvas at normalized coordinate `(u, v)` in `[0..1]`.
fn sample_canvas_bilinear(canvas: &[u8], u: f32, v: f32) -> f32 {
    if canvas.len() != CANVAS_DIM * CANVAS_DIM || !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return 0.0;
    }
    let fx = u * (CANVAS_DIM - 1) as f32;
    let fy = v * (CANVAS_DIM - 1) as f32;
    let x0 = (fx.floor() as usize).min(CANVAS_DIM - 1);
    let y0 = (fy.floor() as usize).min(CANVAS_DIM - 1);
    let x1 = (x0 + 1).min(CANVAS_DIM - 1);
    let y1 = (y0 + 1).min(CANVAS_DIM - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let v00 = canvas[y0 * CANVAS_DIM + x0] as f32 / 255.0;
    let v10 = canvas[y0 * CANVAS_DIM + x1] as f32 / 255.0;
    let v01 = canvas[y1 * CANVAS_DIM + x0] as f32 / 255.0;
    let v11 = canvas[y1 * CANVAS_DIM + x1] as f32 / 255.0;
    let vx0 = v00 + (v10 - v00) * tx;
    let vx1 = v01 + (v11 - v01) * tx;
    vx0 + (vx1 - vx0) * ty
}

/// Render Sandbox crosshair as a `size x size` grayscale mask for Holo & Red-Dot sights (`128` BC4 / `256` preview).
pub fn render_sandbox_holo_mask(cfg: &SandboxConfig, size: u32) -> GrayImage {
    let mut out = GrayImage::new(size, size);
    let inv_s = 128.0 / size as f32;
    let c = (size as f32 - 1.0) * 0.5;
    let aa_128 = 1.35 * inv_s;
    let has_ink = cfg.has_canvas_ink();

    for y in 0..size {
        let py = (y as f32 - c) * inv_s;
        let v_norm = (y as f32 + 0.5) / size as f32;
        for x in 0..size {
            let px = (x as f32 - c) * inv_s;
            let r_128 = px.hypot(py);
            let edge_fade = ((59.0 - r_128) / 3.5).clamp(0.0, 1.0);
            if edge_fade <= 0.0 {
                continue;
            }
            let d = eval_parametric_sdf_128(cfg, px, py);
            let mut cov = (0.5 - d / aa_128).clamp(0.0, 1.0);
            if has_ink {
                let u_norm = (x as f32 + 0.5) / size as f32;
                let ink = sample_canvas_bilinear(&cfg.canvas, u_norm, v_norm);
                cov = cov.max(ink);
            }
            let val = (cov * edge_fade * 255.0).round().clamp(0.0, 255.0) as u8;
            out.put_pixel(x, y, Luma([val]));
        }
    }
    out
}

/// Render Sandbox crosshair as a `size x size` RGBA image for 3D Sniper & Magnified Scopes (`512` preview / `2048` BC7).
/// Maps the Sandbox `128px` design radius cleanly into the visible scope eyebox (`UV 0.15..0.85`).
pub fn render_sandbox_scope_rgba(cfg: &SandboxConfig, out_size: u32, include_br_strip: bool) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(out_size, out_size, Rgba([0, 0, 0, 0]));
    // Map `[-64..+64]` Sandbox space across `56%` of the 2048px scope texture (`80%` of the `0.15..0.85` eyebox)
    let span_px = out_size as f32 * 0.56 * cfg.optic_scale.clamp(0.50, 1.65);
    let inv_s = 128.0 / span_px.max(16.0);
    let c = (out_size as f32 - 1.0) * 0.5;
    let aa_128 = 1.25 * inv_s;
    let outline_128 = if cfg.dark_outline { (1.5 * inv_s).max(0.45) } else { 0.0 };
    let has_ink = cfg.has_canvas_ink();
    let col = cfg.color;

    let min_px = ((c - span_px * 0.54).floor().max(0.0)) as u32;
    let max_px = ((c + span_px * 0.54).ceil().min((out_size - 1) as f32)) as u32;

    for y in min_px..=max_px {
        let py = (y as f32 - c) * inv_s;
        let v_norm = py / 128.0 + 0.5;
        for x in min_px..=max_px {
            let px = (x as f32 - c) * inv_s;
            if px.hypot(py) > 62.0 {
                continue;
            }
            let d = eval_parametric_sdf_128(cfg, px, py);
            let mut fill_a = (0.5 - d / aa_128).clamp(0.0, 1.0);
            let mut out_a = if cfg.dark_outline {
                (0.5 - (d - outline_128) / aa_128).clamp(0.0, 1.0)
            } else {
                fill_a
            };

            if has_ink {
                let u_norm = px / 128.0 + 0.5;
                let ink = sample_canvas_bilinear(&cfg.canvas, u_norm, v_norm);
                fill_a = fill_a.max(ink);
                out_a = out_a.max(ink);
            }

            if out_a > 0.002 {
                let mix_t = (fill_a / out_a.max(1e-4)).clamp(0.0, 1.0);
                let r = (12.0 * (1.0 - mix_t) + col[0] as f32 * mix_t).round() as u8;
                let g = (12.0 * (1.0 - mix_t) + col[1] as f32 * mix_t).round() as u8;
                let b = (15.0 * (1.0 - mix_t) + col[2] as f32 * mix_t).round() as u8;
                let a = (out_a * 255.0).round() as u8;
                out.put_pixel(x, y, Rgba([r, g, b, a]));
            }
        }
    }

    if include_br_strip && out_size == 2048 {
        paste_vanilla_br_strip(&mut out);
    }
    out
}

/// Interactive symmetry drawing pad widget for the Crosshair Sandbox inspector.
pub fn draw_symmetry_canvas_widget(
    ui: &mut egui::Ui,
    cfg: &mut SandboxConfig,
    last_drag_grid: &mut Option<[f32; 2]>,
) -> bool {
    let tp = pal();
    let pad_side = ui.available_width().min(228.0);
    let mut changed = false;

    ui.vertical_centered(|ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(pad_side), Sense::click_and_drag());
        let p = ui.painter_at(rect);

        p.rect_filled(rect, CornerRadius::same(10), tp.bg_app);

        // Subtle 8x8 alignment grid + symmetry mirror axes
        let cell_px = rect.width() / CANVAS_DIM as f32;
        let grid_col = Color32::from_rgba_unmultiplied(255, 255, 255, 10);
        for g in (8..CANVAS_DIM).step_by(8) {
            let off = g as f32 * cell_px;
            p.line_segment(
                [Pos2::new(rect.left() + off, rect.top()), Pos2::new(rect.left() + off, rect.bottom())],
                Stroke::new(1.0_f32, grid_col),
            );
            p.line_segment(
                [Pos2::new(rect.left(), rect.top() + off), Pos2::new(rect.right(), rect.top() + off)],
                Stroke::new(1.0_f32, grid_col),
            );
        }

        let axis_col = Color32::from_rgba_unmultiplied(tp.accent.r(), tp.accent.g(), tp.accent.b(), 65);
        let center = rect.center();
        if matches!(cfg.symmetry, DrawSymmetry::Horizontal | DrawSymmetry::FourWay | DrawSymmetry::EightWay) {
            p.line_segment(
                [Pos2::new(center.x, rect.top()), Pos2::new(center.x, rect.bottom())],
                Stroke::new(1.0_f32, axis_col),
            );
        }
        if matches!(cfg.symmetry, DrawSymmetry::FourWay | DrawSymmetry::EightWay) {
            p.line_segment(
                [Pos2::new(rect.left(), center.y), Pos2::new(rect.right(), center.y)],
                Stroke::new(1.0_f32, axis_col),
            );
        }
        if cfg.symmetry == DrawSymmetry::EightWay {
            p.line_segment([rect.left_top(), rect.right_bottom()], Stroke::new(1.0_f32, axis_col));
            p.line_segment([rect.right_top(), rect.left_bottom()], Stroke::new(1.0_f32, axis_col));
        }

        // Paint active canvas ink cells
        let [cr, cg, cb] = cfg.color;
        for y in 0..CANVAS_DIM {
            for x in 0..CANVAS_DIM {
                let v = cfg.canvas[y * CANVAS_DIM + x];
                if v > 4 {
                    let r_cell = Rect::from_min_size(
                        Pos2::new(rect.left() + x as f32 * cell_px, rect.top() + y as f32 * cell_px),
                        Vec2::splat((cell_px + 0.4).max(1.0)),
                    );
                    p.rect_filled(r_cell, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(cr, cg, cb, v));
                }
            }
        }

        // Handle left-click paint & right-click erase
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let secondary_down = ui.input(|i| i.pointer.secondary_down());
        if (resp.dragged() || resp.clicked() || (resp.hovered() && (primary_down || secondary_down)))
            && (primary_down || secondary_down)
        {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if rect.contains(pos) {
                    let gx = ((pos.x - rect.left()) / rect.width() * (CANVAS_DIM - 1) as f32)
                        .clamp(0.0, (CANVAS_DIM - 1) as f32);
                    let gy = ((pos.y - rect.top()) / rect.height() * (CANVAS_DIM - 1) as f32)
                        .clamp(0.0, (CANVAS_DIM - 1) as f32);
                    let cur = [gx, gy];
                    let prev = last_drag_grid.unwrap_or(cur);
                    let erase = cfg.eraser || secondary_down;
                    cfg.paint_canvas_segment(prev, cur, erase);
                    *last_drag_grid = Some(cur);
                    changed = true;
                }
            }
        } else {
            *last_drag_grid = None;
        }

        // Brush cursor preview
        if let Some(hpos) = resp.hover_pos() {
            let br_px = (cfg.brush_radius * cell_px).max(2.0);
            p.circle_stroke(
                hpos,
                br_px,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
            );
        }

        p.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, HAIRLINE),
            StrokeKind::Inside,
        );
        let _ = Id::new("sandbox_pad");
    });

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_templates_and_mirror_draw_render_clean_holo_and_scope() {
        for tpl in SandboxTemplate::ALL {
            let mut cfg = SandboxConfig::from_template(tpl);
            if tpl == SandboxTemplate::BlankDraw {
                cfg.paint_canvas_segment([20.0, 20.0], [26.0, 24.0], false);
                assert!(cfg.has_canvas_ink());
            }
            let mask = render_sandbox_holo_mask(&cfg, 128);
            assert!(mask.as_raw().iter().copied().max().unwrap_or(0) > 180, "{tpl:?} empty holo mask");
            assert_eq!(mask.get_pixel(0, 0).0[0], 0);

            let scope = render_sandbox_scope_rgba(&cfg, 256, false);
            assert!(scope.pixels().any(|p| p.0[3] > 180), "{tpl:?} empty scope rgba");
        }
    }

    #[test]
    fn sandbox_preset_roundtrip_preserves_layers_and_canvas() {
        let mut cfg = SandboxConfig::from_template(SandboxTemplate::ChevronTac);
        cfg.paint_canvas_segment([18.0, 18.0], [22.0, 22.0], false);
        let tmp = std::env::temp_dir().join("beso_sandbox_test.beso");
        cfg.save_to_file(&tmp).unwrap();
        let loaded = SandboxConfig::load_from_file(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(loaded.color, cfg.color);
        assert_eq!(loaded.arms_mode, cfg.arms_mode);
        assert_eq!(loaded.bdc_dots, cfg.bdc_dots);
        assert_eq!(loaded.canvas, cfg.canvas);
    }
}
