//! Holo & Red-Dot reticle mask renderer (128x128 BC4) + weapon_surface_presets.zmt PSIN color patcher.
//!
//! Shape overrides ship as native DGTX v2 textures targeting `data\ttdb\weapons\weapon_liveries.ttpf`.
//! Color & glow intensity patch the user's own vanilla `weapon_surface_presets.zmt` (never bundled).

use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use image::{GrayImage, Luma, Rgba, RgbaImage};

use crate::reticle::{sample_transformed_png, PngTransform};

/// All 6 holo & red-dot reticle texture keys in `data\ttdb\weapons\weapon_liveries.ttpf`.
pub const PISTOL_HOLO_TARGETS: &[(&str, u64)] = &[
    ("holo_pistol_01.dgtex", 0xC860_5EF0_5982_25C8), // w_at_pi_optic_holo_01
];

pub const RIFLE_HOLO_TARGETS: &[(&str, u64)] = &[
    ("holo_rifle_01.dgtex", 0x4F90_D6CD_5885_97D9), // w_at_optic_holo_01 + w_at_pi_optic_holo_02
    ("holo_rifle_02.dgtex", 0x9BB5_02A3_E54F_96D3), // w_at_optic_holo_02
];

pub const RED_DOT_TARGETS: &[(&str, u64)] = &[
    ("dot_base_01.dgtex", 0xEFFB_20FE_C2DC_8EBB),   // Base 0x5A1301EB (pi_dot_01/02, optic_dot_01)
    ("dot_rifle_02.dgtex", 0xD760_AF32_F904_5FE1),  // w_at_optic_dot_02
    ("dot_rifle_03.dgtex", 0xECE8_C3C5_B4A6_EE60),  // w_at_optic_dot_03
];

pub const ALL_HOLO_FILENAMES: &[&str] = &[
    "holo_pistol_01.dgtex",
    "holo_rifle_01.dgtex",
    "holo_rifle_02.dgtex",
    "dot_base_01.dgtex",
    "dot_rifle_02.dgtex",
    "dot_rifle_03.dgtex",
];

/// 6-shape Live Switcher pack: puts a distinct custom shape on every weapon_liveries slot
/// so Gun Store sights stay distinct AND CustomOpticsLive can cycle all 6 shapes mid-game.
pub const LIVE_PACK_SLOTS: &[(&str, u64, HoloStyle)] = &[
    ("holo_pistol_01.dgtex", 0xC860_5EF0_5982_25C8, HoloStyle::EoTechRing),
    ("dot_base_01.dgtex", 0xEFFB_20FE_C2DC_8EBB, HoloStyle::CleanDot),
    ("holo_rifle_01.dgtex", 0x4F90_D6CD_5885_97D9, HoloStyle::Chevron),
    ("holo_rifle_02.dgtex", 0x9BB5_02A3_E54F_96D3, HoloStyle::Crosshair),
    ("dot_rifle_02.dgtex", 0xD760_AF32_F904_5FE1, HoloStyle::SegmentedArc),
    ("dot_rifle_03.dgtex", 0xECE8_C3C5_B4A6_EE60, HoloStyle::TPost),
];

// Verified PSIN offsets inside GTA VI 1.0.2.1 `data.rpf/data/weapon_surface_presets.zmt` (2,365,920 B).
const HASH_RETICLE_COLOR: u32 = 0x587B_7F6D;
const HASH_EMISSIVE_STRENGTH: u32 = 0x6F23_5650;
const HASH_RETICLE_SCALE: u32 = 0x5BB2_0A63;

/// Main reticle RGB color slots (RGBA8 LE) across BASE_RETICLE + all per-optic overrides.
const WSP_MAIN_COLOR_OFFSETS: &[usize] = &[
    0x007b88, // BASE_RETICLE (0x5A1301EB) -> pi_holo_02, pi_dot_01/02, optic_dot_02
    0x05a568, // w_at_pi_optic_holo_01 outer glow
    0x018058, // w_at_optic_holo_01
    0x04fa98, // w_at_optic_holo_02
    0x01bcac, // w_at_optic_dot_01
    0x049cf0, // w_at_optic_dot_03
];

/// w_at_pi_optic_holo_01 hot center core (vanilla white 255,255,255,255 smoothstepped with outer glow).
const WSP_PISTOL_HOLO_CORE_OFFSET: usize = 0x05a574;

/// BASE_RETICLE emissive multiplier f32 (vanilla 1000.0; shader requires > 1.0 after auto-exposure).
const WSP_EMISSIVE_OFFSET: usize = 0x08dfe4;

/// All 18 verified per-optic `RETICLE_SCALE` (0x5BB20A63) f32 slots (lyr=0 & lyr=1) and vanilla UV divisors.
/// In `PS_FPWeaponRedDot`, dividing vanilla_scale by `optic_scale` scales the projected reticle 1:1 inside the lens.
pub const WSP_RETICLE_SCALE_SLOTS: &[(usize, f32)] = &[
    (0x12ddf4, 5.0), // w_at_pi_optic_holo_01 lyr 0
    (0x12de00, 5.0), // w_at_pi_optic_holo_01 lyr 1
    (0x0f309c, 4.0), // w_at_pi_optic_holo_02 lyr 0
    (0x0f30a8, 4.0), // w_at_pi_optic_holo_02 lyr 1
    (0x0b8ad0, 3.0), // w_at_optic_holo_01 lyr 0
    (0x0b8adc, 3.0), // w_at_optic_holo_01 lyr 1
    (0x11b3b0, 3.0), // w_at_optic_holo_02 lyr 0
    (0x11b3bc, 3.0), // w_at_optic_holo_02 lyr 1
    (0x1517a0, 3.0), // w_at_pi_optic_dot_01 lyr 0
    (0x1517ac, 3.0), // w_at_pi_optic_dot_01 lyr 1
    (0x127950, 3.0), // w_at_pi_optic_dot_02 lyr 0
    (0x12795c, 3.0), // w_at_pi_optic_dot_02 lyr 1
    (0x0bf04c, 2.0), // w_at_optic_dot_01 lyr 0
    (0x0bf058, 2.0), // w_at_optic_dot_01 lyr 1
    (0x103f08, 3.0), // w_at_optic_dot_02 (Stiff Tip Red Dot) lyr 0
    (0x103f14, 3.0), // w_at_optic_dot_02 (Stiff Tip Red Dot) lyr 1
    (0x1105f8, 4.0), // w_at_optic_dot_03 lyr 0
    (0x110604, 4.0), // w_at_optic_dot_03 lyr 1
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoloStyle {
    EoTechRing,
    CleanDot,
    Chevron,
    Crosshair,
    SegmentedArc,
    TPost,
    CustomPng,
}

impl HoloStyle {
    #[cfg(test)]
    pub const ALL: [HoloStyle; 7] = [
        HoloStyle::EoTechRing,
        HoloStyle::CleanDot,
        HoloStyle::Chevron,
        HoloStyle::Crosshair,
        HoloStyle::SegmentedArc,
        HoloStyle::TPost,
        HoloStyle::CustomPng,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HoloStyle::EoTechRing => "EOTech Ring",
            HoloStyle::CleanDot => "Clean Dot",
            HoloStyle::Chevron => "Chevron",
            HoloStyle::Crosshair => "Crosshair",
            HoloStyle::SegmentedArc => "Holo Arcs",
            HoloStyle::TPost => "T-Post",
            HoloStyle::CustomPng => "Custom PNG",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HoloConfig {
    pub style: HoloStyle,
    pub color: [u8; 3],
    pub hot_core: bool,
    pub brightness: f32,  // 0.4 .. 2.0 (maps to 400 .. 2000 emissive)
    pub optic_scale: f32, // 0.50 .. 3.00 (in-game projected optical scale via RETICLE_SCALE)
    pub size: f32,        // 0.55 .. 1.45 (parametric shape size inside 128x128 tile)
    pub thickness: f32,   // 0.6 .. 2.0
    pub dot_size: f32,    // 0.0 .. 2.0
    pub apply_pistol_holo: bool,
    pub apply_rifle_holo: bool,
    pub apply_red_dots: bool,
    pub live_six_shape_pack: bool,
    pub png_tf: PngTransform,
}

impl HoloConfig {
    pub fn preset(style: HoloStyle) -> Self {
        let (color, size, thickness, dot_size) = match style {
            HoloStyle::EoTechRing => ([24, 255, 72], 1.0, 1.0, 1.0),
            HoloStyle::CleanDot => ([255, 24, 24], 1.0, 1.0, 1.35),
            HoloStyle::Chevron => ([20, 232, 255], 1.0, 1.1, 0.0),
            HoloStyle::Crosshair => ([255, 192, 24], 1.0, 1.0, 0.9),
            HoloStyle::SegmentedArc => ([255, 44, 210], 1.0, 1.05, 1.0),
            HoloStyle::TPost => ([24, 255, 72], 1.0, 1.0, 1.0),
            HoloStyle::CustomPng => ([24, 255, 72], 1.0, 1.0, 1.0),
        };
        Self {
            style,
            color,
            hot_core: true,
            brightness: 1.0,
            optic_scale: 1.0,
            size,
            thickness,
            dot_size,
            apply_pistol_holo: true,
            apply_rifle_holo: true,
            apply_red_dots: true,
            live_six_shape_pack: false,
            png_tf: PngTransform {
                scale: 0.88,
                ..Default::default()
            },
        }
    }

    pub fn selected_targets(&self) -> Vec<(&'static str, u64)> {
        let mut out = Vec::new();
        if self.apply_pistol_holo {
            out.extend_from_slice(PISTOL_HOLO_TARGETS);
        }
        if self.apply_rifle_holo {
            out.extend_from_slice(RIFLE_HOLO_TARGETS);
        }
        if self.apply_red_dots {
            out.extend_from_slice(RED_DOT_TARGETS);
        }
        out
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
    let dx = px - (ax + abx * t);
    let dy = py - (ay + aby * t);
    (dx * dx + dy * dy).sqrt()
}

/// Convert signed distance `d` (in pixels, <= 0 inside) to smooth anti-aliased mask intensity.
#[inline]
fn sdf_cov(d: f32, aa: f32) -> f32 {
    (0.5 - d / aa).clamp(0.0, 1.0)
}

/// Render a square grayscale reticle mask (`size x size`, 128 for BC4 export, 256 for preview).
pub fn render_holo_mask(cfg: &HoloConfig, size: u32, custom_png: Option<&RgbaImage>) -> GrayImage {
    if cfg.style == HoloStyle::CustomPng {
        if let Some(src) = custom_png {
            let transformed = sample_transformed_png(src, &cfg.png_tf, size);
            let mut out = GrayImage::new(size, size);
            let c = (size as f32 - 1.0) * 0.5;
            let s = size as f32 / 128.0;
            for y in 0..size {
                let py = y as f32 - c;
                for x in 0..size {
                    let px = x as f32 - c;
                    let [r, g, b, a] = transformed.get_pixel(x, y).0;
                    // Preserve bright pixels OR opaque colored pixels cleanly as emissive mask intensity.
                    let lum = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
                    let max_ch = r.max(g).max(b) as f32;
                    let intensity = lum.max(max_ch * 0.85) * (a as f32 / 255.0);
                    let r_dist = (px * px + py * py).sqrt();
                    let edge_fade = ((63.0 * s - r_dist) / (2.0 * s)).clamp(0.0, 1.0);
                    let v = (intensity * edge_fade).round().clamp(0.0, 255.0) as u8;
                    out.put_pixel(x, y, Luma([v]));
                }
            }
            return out;
        }
    }

    let mut img = GrayImage::new(size, size);
    let s = size as f32 / 128.0; // design coordinates live in 128x128 space (center at 63.5)
    let c = (size as f32 - 1.0) * 0.5;
    let sc = cfg.size.clamp(0.55, 1.45) * s;
    let hw = 1.65 * cfg.thickness.clamp(0.6, 2.0) * s; // half line width in px
    let aa = 1.45 * s;
    let dot_r = if cfg.dot_size > 0.05 {
        2.6 * cfg.dot_size.clamp(0.0, 2.0) * s
    } else {
        0.0
    };

    for y in 0..size {
        let py = y as f32 - c;
        for x in 0..size {
            let px = x as f32 - c;
            let r = (px * px + py * py).sqrt();
            let mut d = f32::INFINITY;

            // Optional center dot (always shown for CleanDot)
            let effective_dot = if cfg.style == HoloStyle::CleanDot {
                (4.4 * cfg.dot_size.max(0.35) * cfg.size.clamp(0.55, 1.45)) * s
            } else {
                dot_r
            };
            if effective_dot > 0.1 {
                d = d.min(r - effective_dot);
            }

            match cfg.style {
                HoloStyle::CleanDot | HoloStyle::CustomPng => {}
                HoloStyle::EoTechRing => {
                    let ring_r = 26.0 * sc;
                    d = d.min((r - ring_r).abs() - hw);
                    // 4 crisp outer cardinal ticks attached to ring (EOTech EXPS3 signature)
                    let t0 = ring_r - 2.0 * sc;
                    let t1 = ring_r + 8.5 * sc;
                    d = d.min(dist_seg(px, py, 0.0, -t1, 0.0, -t0) - hw * 0.95);
                    d = d.min(dist_seg(px, py, 0.0, t0, 0.0, t1) - hw * 0.95);
                    d = d.min(dist_seg(px, py, -t1, 0.0, -t0, 0.0) - hw * 0.95);
                    d = d.min(dist_seg(px, py, t0, 0.0, t1, 0.0) - hw * 0.95);
                }
                HoloStyle::Chevron => {
                    // Apex sits cleanly at (0, -2) so bullet impacts right on the tip
                    let arm_x = 18.0 * sc;
                    let arm_y = 18.0 * sc;
                    let tip_y = -4.0 * sc;
                    d = d.min(dist_seg(px, py, 0.0, tip_y, -arm_x, tip_y + arm_y) - hw * 1.15);
                    d = d.min(dist_seg(px, py, 0.0, tip_y, arm_x, tip_y + arm_y) - hw * 1.15);
                    // Subtle short horizontal stadia ticks left/right
                    d = d.min(dist_seg(px, py, -32.0 * sc, 4.0 * sc, -22.0 * sc, 4.0 * sc) - hw * 0.8);
                    d = d.min(dist_seg(px, py, 22.0 * sc, 4.0 * sc, 32.0 * sc, 4.0 * sc) - hw * 0.8);
                }
                HoloStyle::Crosshair => {
                    let gap = 9.0 * sc;
                    let outer = 33.0 * sc;
                    d = d.min(dist_seg(px, py, -outer, 0.0, -gap, 0.0) - hw);
                    d = d.min(dist_seg(px, py, gap, 0.0, outer, 0.0) - hw);
                    d = d.min(dist_seg(px, py, 0.0, -outer, 0.0, -gap) - hw);
                    d = d.min(dist_seg(px, py, 0.0, gap, 0.0, outer) - hw);
                }
                HoloStyle::SegmentedArc => {
                    let ring_r = 25.0 * sc;
                    let ang = py.atan2(px); // -PI..PI
                    // 4 quarter-circle brackets centered on 45, 135, -135, -45 deg (leaving cardinal gaps)
                    let deg = ang.to_degrees().rem_euclid(90.0);
                    let in_arc = (16.0..=74.0).contains(&deg);
                    if in_arc {
                        d = d.min((r - ring_r).abs() - hw * 1.05);
                    } else {
                        // Round arc end-caps at 16 and 74 deg in each quadrant
                        let base = (ang.to_degrees().rem_euclid(360.0) / 90.0).floor() * 90.0;
                        for cap_deg in [base + 16.0, base + 74.0] {
                            let rad = cap_deg * PI / 180.0;
                            let cx = ring_r * rad.cos();
                            let cy = ring_r * rad.sin();
                            d = d.min(((px - cx).hypot(py - cy)) - hw * 1.05);
                        }
                    }
                }
                HoloStyle::TPost => {
                    let gap = 10.0 * sc;
                    let outer = 34.0 * sc;
                    d = d.min(dist_seg(px, py, -outer, 0.0, -gap, 0.0) - hw * 1.05);
                    d = d.min(dist_seg(px, py, gap, 0.0, outer, 0.0) - hw * 1.05);
                    d = d.min(dist_seg(px, py, 0.0, gap, 0.0, outer) - hw * 1.05);
                }
            }

            // Soft circular clamp near edges so UV tiling/wrap never bleeds from texture border
            let edge_fade = ((58.0 * s - r) / (4.0 * s)).clamp(0.0, 1.0);
            let val = (sdf_cov(d, aa) * edge_fade * 255.0).round().clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, Luma([val]));
        }
    }
    img
}

/// Convert a grayscale reticle mask into an illuminated RGBA texture with dual-radius optical bloom
/// (tight inner laser/LED corona + soft wide atmospheric glow) for realistic Daylight vs Night testing.
pub fn render_holo_preview(mask: &GrayImage, color: [u8; 3], hot_core: bool, brightness: f32) -> RgbaImage {
    let (w, h) = mask.dimensions();
    let wu = w as usize;
    let hu = h as usize;
    let src = mask.as_raw();

    let box_blur = |input: &[f32], rad: isize| -> Vec<f32> {
        let mut tmp = vec![0.0f32; wu * hu];
        let mut out = vec![0.0f32; wu * hu];
        let inv = 1.0 / (2 * rad + 1) as f32;
        for y in 0..hu {
            let row = y * wu;
            for x in 0..wu {
                let mut s = 0.0f32;
                for k in -rad..=rad {
                    let sx = (x as isize + k).clamp(0, wu as isize - 1) as usize;
                    s += input[row + sx];
                }
                tmp[row + x] = s * inv;
            }
        }
        for y in 0..hu {
            for x in 0..wu {
                let mut s = 0.0f32;
                for k in -rad..=rad {
                    let sy = (y as isize + k).clamp(0, hu as isize - 1) as usize;
                    s += tmp[sy * wu + x];
                }
                out[y * wu + x] = s * inv;
            }
        }
        out
    };

    let base_f: Vec<f32> = src.iter().map(|&v| v as f32 / 255.0).collect();
    let r_tight = (w / 56).clamp(2, 5) as isize;
    let r_wide = (w / 18).clamp(6, 16) as isize;
    // Two-pass separable box blur approximates smooth Gaussian optical bloom
    let tight = box_blur(&box_blur(&base_f, r_tight), r_tight);
    let wide = box_blur(&box_blur(&base_f, r_wide), r_wide);

    let gain = brightness.clamp(0.4, 2.0);
    let mut out = RgbaImage::new(w, h);
    for y in 0..hu {
        for x in 0..wu {
            let i = y * wu + x;
            let m = base_f[i];
            let corona = (tight[i] * 0.78 * gain).clamp(0.0, 1.0);
            let bloom = (wide[i] * 0.42 * gain * gain.sqrt()).clamp(0.0, 0.85);
            let alpha = (m + corona * 0.72 + bloom * 0.58).clamp(0.0, 1.0);
            if alpha <= 0.003 {
                out.put_pixel(x as u32, y as u32, Rgba([0, 0, 0, 0]));
                continue;
            }
            let core_lift = if hot_core {
                ((m - 0.38) / 0.62).clamp(0.0, 1.0) * (0.42 + 0.38 * ((gain - 0.4) / 1.6))
            } else {
                ((m - 0.65) / 0.35).clamp(0.0, 1.0) * 0.18 * gain
            };
            let mix_ch = |c: u8| -> u8 {
                let lit = (c as f32 * (0.90 + 0.24 * gain)).min(255.0);
                (lit + (255.0 - lit) * core_lift).round().clamp(0.0, 255.0) as u8
            };
            out.put_pixel(
                x as u32,
                y as u32,
                Rgba([
                    mix_ch(color[0]),
                    mix_ch(color[1]),
                    mix_ch(color[2]),
                    (alpha * 255.0).round() as u8,
                ]),
            );
        }
    }
    out
}

/// Validate `PSIN` header and all 26 GTA VI 1.0.2.1 reticle parameter hashes without mutating bytes.
pub fn validate_vanilla_wsp_bytes(vanilla: &[u8]) -> Result<(), String> {
    if vanilla.len() < 0x16_0000 || &vanilla[0..4] != b"PSIN" {
        return Err("Not a valid uncompressed PSIN weapon_surface_presets.zmt file.".into());
    }

    let check_hash = |off: usize, expected: u32| -> Result<(), String> {
        if off < 4 || off + 4 > vanilla.len() {
            return Err(format!("weapon_surface_presets.zmt truncated before offset {off:#x}"));
        }
        let got = u32::from_le_bytes(vanilla[off - 4..off].try_into().unwrap());
        if got != expected {
            return Err(format!(
                "Build mismatch at {off:#x}: expected param hash {expected:#010X}, got {got:#010X}"
            ));
        }
        Ok(())
    };

    for &off in WSP_MAIN_COLOR_OFFSETS {
        check_hash(off, HASH_RETICLE_COLOR)?;
    }
    check_hash(WSP_PISTOL_HOLO_CORE_OFFSET, HASH_RETICLE_COLOR)?;
    check_hash(WSP_EMISSIVE_OFFSET, HASH_EMISSIVE_STRENGTH)?;
    for &(off, _) in WSP_RETICLE_SCALE_SLOTS {
        check_hash(off, HASH_RETICLE_SCALE)?;
    }
    Ok(())
}

/// Patch all holo/red-dot reticle color, emissive, and 18 per-optic `RETICLE_SCALE` slots in a vanilla
/// `weapon_surface_presets.zmt`. Fails closed if magic or any param hash doesn't match GTA VI 1.0.2.1.
pub fn patch_weapon_surface_presets(
    vanilla: &[u8],
    color: [u8; 3],
    hot_core: bool,
    brightness: f32,
    optic_scale: f32,
) -> Result<Vec<u8>, String> {
    validate_vanilla_wsp_bytes(vanilla)?;

    let mut out = vanilla.to_vec();
    let rgba = [color[0], color[1], color[2], 255u8];
    for &off in WSP_MAIN_COLOR_OFFSETS {
        out[off..off + 4].copy_from_slice(&rgba);
    }

    let core_rgba = if hot_core {
        let lift = |c: u8| -> u8 { (c as f32 + (255.0 - c as f32) * 0.80).round() as u8 };
        [lift(color[0]), lift(color[1]), lift(color[2]), 255u8]
    } else {
        rgba
    };
    out[WSP_PISTOL_HOLO_CORE_OFFSET..WSP_PISTOL_HOLO_CORE_OFFSET + 4].copy_from_slice(&core_rgba);

    // Keep emissive well above 1.0 post-exposure so PS_FPWeaponRedDot never discards reticle pixels.
    let emissive = (1000.0 * brightness.clamp(0.35, 2.5)).max(250.0);
    out[WSP_EMISSIVE_OFFSET..WSP_EMISSIVE_OFFSET + 4].copy_from_slice(&emissive.to_le_bytes());

    let scale_mult = optic_scale.clamp(0.50, 3.00);
    for &(off, vanilla_scale) in WSP_RETICLE_SCALE_SLOTS {
        let patched_scale = (vanilla_scale / scale_mult).clamp(0.75, 12.0);
        out[off..off + 4].copy_from_slice(&patched_scale.to_le_bytes());
    }

    Ok(out)
}

/// Global persistent backup path (`%LOCALAPPDATA%\BesoOptics\weapon_surface_presets.zmt.vanilla`)
/// so switching runners or clicking Restore Vanilla never loses the user's verified vanilla `.zmt`.
pub fn global_wsp_cache_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| {
        PathBuf::from(d)
            .join("BesoOptics")
            .join("weapon_surface_presets.zmt.vanilla")
    })
}

/// Verify `src` is a valid GTA VI 1.0.2.1 PSIN `.zmt` and cache a pristine copy in `%LOCALAPPDATA%\BesoOptics\`.
pub fn cache_vanilla_wsp_if_valid(src: &Path) -> Option<PathBuf> {
    let bytes = std::fs::read(src).ok()?;
    validate_vanilla_wsp_bytes(&bytes).ok()?;
    let cache = global_wsp_cache_path()?;
    if cache == src {
        return Some(cache);
    }
    if let Some(parent) = cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if !cache.is_file() {
        let _ = std::fs::write(&cache, &bytes);
    }
    if cache.is_file() {
        Some(cache)
    } else {
        Some(src.to_path_buf())
    }
}

/// Auto-locate a valid vanilla `weapon_surface_presets.zmt` across the global cache and ALL detected runners.
pub fn find_vanilla_wsp_across(runners: &[PathBuf]) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(cache) = global_wsp_cache_path() {
        candidates.push(cache);
    }
    for runner in runners {
        if runner.is_dir() {
            let data_dir = runner.join("mods").join("platform").join("data");
            candidates.push(data_dir.join("weapon_surface_presets.zmt.vanilla"));
            candidates.push(data_dir.join("weapon_surface_presets.zmt"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("weapon_surface_presets.zmt.vanilla"));
            candidates.push(dir.join("weapon_surface_presets.zmt"));
        }
    }
    candidates.push(PathBuf::from(r"D:\optics-work\meta\wsp_raw\data.rpf\data\weapon_surface_presets.zmt"));
    for cand in candidates {
        if cand.is_file() {
            if let Some(cached) = cache_vanilla_wsp_if_valid(&cand) {
                return Some(cached);
            }
        }
    }
    None
}

/// Auto-locate a vanilla `weapon_surface_presets.zmt` backup for a single runner.
pub fn find_vanilla_wsp(runner: &Path) -> Option<PathBuf> {
    find_vanilla_wsp_across(&[runner.to_path_buf()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_holo_mask_all_styles_draw_center_and_clean_border() {
        for style in HoloStyle::ALL {
            if style == HoloStyle::CustomPng {
                continue;
            }
            let cfg = HoloConfig::preset(style);
            let mask = render_holo_mask(&cfg, 128, None);
            let peak = mask.as_raw().iter().copied().max().unwrap_or(0);
            assert!(peak > 200, "style {style:?} produced empty mask");
            assert_eq!(mask.get_pixel(0, 0).0[0], 0, "style {style:?} leaked to corner");
            assert_eq!(mask.get_pixel(127, 127).0[0], 0, "style {style:?} leaked to corner");
        }
    }

    #[test]
    fn patch_wsp_rejects_invalid_and_patches_valid_psin() {
        assert!(patch_weapon_surface_presets(b"NOPE", [0, 255, 0], true, 1.0, 1.0).is_err());

        let mut buf = vec![0u8; 0x16_0000];
        buf[0..4].copy_from_slice(b"PSIN");
        // Missing param hashes must fail closed
        assert!(patch_weapon_surface_presets(&buf, [0, 255, 0], true, 1.0, 1.0).is_err());

        for &off in WSP_MAIN_COLOR_OFFSETS {
            buf[off - 4..off].copy_from_slice(&HASH_RETICLE_COLOR.to_le_bytes());
        }
        buf[WSP_PISTOL_HOLO_CORE_OFFSET - 4..WSP_PISTOL_HOLO_CORE_OFFSET]
            .copy_from_slice(&HASH_RETICLE_COLOR.to_le_bytes());
        buf[WSP_EMISSIVE_OFFSET - 4..WSP_EMISSIVE_OFFSET]
            .copy_from_slice(&HASH_EMISSIVE_STRENGTH.to_le_bytes());
        // Still fails closed before RETICLE_SCALE hashes are present
        assert!(patch_weapon_surface_presets(&buf, [0, 255, 0], true, 1.0, 2.0).is_err());

        for &(off, vanilla_scale) in WSP_RETICLE_SCALE_SLOTS {
            buf[off - 4..off].copy_from_slice(&HASH_RETICLE_SCALE.to_le_bytes());
            buf[off..off + 4].copy_from_slice(&vanilla_scale.to_le_bytes());
        }

        let patched = patch_weapon_surface_presets(&buf, [20, 240, 80], false, 1.5, 2.0).unwrap();
        for &off in WSP_MAIN_COLOR_OFFSETS {
            assert_eq!(&patched[off..off + 4], &[20, 240, 80, 255]);
        }
        assert_eq!(
            &patched[WSP_PISTOL_HOLO_CORE_OFFSET..WSP_PISTOL_HOLO_CORE_OFFSET + 4],
            &[20, 240, 80, 255]
        );
        let em = f32::from_le_bytes(patched[WSP_EMISSIVE_OFFSET..WSP_EMISSIVE_OFFSET + 4].try_into().unwrap());
        assert!((em - 1500.0).abs() < 1e-3);
        for &(off, vanilla_scale) in WSP_RETICLE_SCALE_SLOTS {
            let got = f32::from_le_bytes(patched[off..off + 4].try_into().unwrap());
            let expected = (vanilla_scale / 2.0).clamp(0.75, 12.0);
            assert!((got - expected).abs() < 1e-4, "offset {off:#x}: expected {expected}, got {got}");
        }
    }

    #[test]
    fn real_wsp_and_live_holo_smoke_when_requested() {
        let Ok(runner) = std::env::var("OPTICS_LIVE_INSTALL_RUNNER") else {
            return;
        };
        let runner = PathBuf::from(runner);
        let vanilla_path = find_vanilla_wsp(&runner).expect("vanilla weapon_surface_presets.zmt not found");
        let vanilla = std::fs::read(&vanilla_path).unwrap();
        let cfg = HoloConfig::preset(HoloStyle::EoTechRing);
        let patched = patch_weapon_surface_presets(
            &vanilla,
            cfg.color,
            cfg.hot_core,
            cfg.brightness,
            cfg.optic_scale,
        )
        .unwrap();
        assert_eq!(patched.len(), vanilla.len());

        let tex_dir = runner.join("mods").join("textures").join("custom-optics");
        let wsp_dir = runner.join("mods").join("platform").join("data");
        std::fs::create_dir_all(&tex_dir).unwrap();
        std::fs::create_dir_all(&wsp_dir).unwrap();
        let mask = render_holo_mask(&cfg, 128, None);
        for (filename, key) in cfg.selected_targets() {
            crate::dgtex::write_holo_reticle_dgtex(key, &mask, &tex_dir.join(filename)).unwrap();
        }
        std::fs::write(wsp_dir.join("weapon_surface_presets.zmt"), &patched).unwrap();
    }
}
