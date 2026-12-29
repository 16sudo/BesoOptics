//! Parametric 3D scope reticle renderer + Custom PNG loader.
//!
//! Renders at any resolution (e.g. 512x512 for live GUI preview, 2048x2048 for DGTX export)
//! with sub-pixel anti-aliasing and preserves GTA VI's bottom-right calibration strip.

use std::path::Path;

use image::{imageops::FilterType, Rgba, RgbaImage};

const BR_STRIP_PNG: &[u8] = include_bytes!("../assets/br_strip.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReticleStyle {
    MilDot,
    HorusGrid,
    SvdSniper,
    AcogBdc,
    LpvoHolo,
    CleanPrecision,
    CustomPng,
}

impl ReticleStyle {
    pub const ALL: [ReticleStyle; 7] = [
        ReticleStyle::MilDot,
        ReticleStyle::HorusGrid,
        ReticleStyle::SvdSniper,
        ReticleStyle::AcogBdc,
        ReticleStyle::LpvoHolo,
        ReticleStyle::CleanPrecision,
        ReticleStyle::CustomPng,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReticleStyle::MilDot => "Mil-Dot",
            ReticleStyle::HorusGrid => "Sniper Grid",
            ReticleStyle::SvdSniper => "SVD Sniper",
            ReticleStyle::AcogBdc => "ACOG BDC",
            ReticleStyle::LpvoHolo => "LPVO Holo",
            ReticleStyle::CleanPrecision => "Clean",
            ReticleStyle::CustomPng => "Custom PNG",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PngTransform {
    pub scale: f32,    // 0.15 ..= 3.0 (1.0 fits cropped image cleanly preserving aspect ratio)
    pub offset_x: f32, // -0.5 ..= 0.5 (fraction of canvas width)
    pub offset_y: f32, // -0.5 ..= 0.5 (fraction of canvas height)
    pub crop_l: f32,   // 0.0 ..= 0.45
    pub crop_r: f32,   // 0.0 ..= 0.45
    pub crop_t: f32,   // 0.0 ..= 0.45
    pub crop_b: f32,   // 0.0 ..= 0.45
    pub bg_cutoff: u8, // 0 ..= 128 (strips dark background / haze below cutoff)
}

impl Default for PngTransform {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            crop_l: 0.0,
            crop_r: 0.0,
            crop_t: 0.0,
            crop_b: 0.0,
            bg_cutoff: 0,
        }
    }
}

/// Find tight bounding box of non-empty pixels and return a centered, cropped transform.
pub fn auto_crop_transform(src: &RgbaImage, bg_cutoff: u8, target_scale: f32) -> PngTransform {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 {
        return PngTransform::default();
    }
    // Detect whether image has meaningful transparency; if fully opaque, threshold on luminance.
    let has_alpha = src.pixels().any(|p| p.0[3] < 240);
    let lum_thresh = if has_alpha { bg_cutoff as f32 } else { (bg_cutoff.max(18)) as f32 };
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..h {
        for x in 0..w {
            let [r, g, b, a] = src.get_pixel(x, y).0;
            let lum = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
            let visible = if has_alpha {
                a > 16 && (bg_cutoff == 0 || lum > lum_thresh)
            } else {
                lum > lum_thresh
            };
            if visible {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return PngTransform {
            scale: target_scale,
            bg_cutoff,
            ..Default::default()
        };
    }
    let wf = w as f32;
    let hf = h as f32;
    let crop_l = (min_x as f32 / wf - 0.01).clamp(0.0, 0.95);
    let crop_r = ((w - 1 - max_x) as f32 / wf - 0.01).clamp(0.0, (0.95 - crop_l).max(0.0));
    let crop_t = (min_y as f32 / hf - 0.01).clamp(0.0, 0.95);
    let crop_b = ((h - 1 - max_y) as f32 / hf - 0.01).clamp(0.0, (0.95 - crop_t).max(0.0));
    PngTransform {
        scale: target_scale,
        offset_x: 0.0,
        offset_y: 0.0,
        crop_l,
        crop_r,
        crop_t,
        crop_b,
        bg_cutoff,
    }
}

/// Bilinear-sampled aspect-preserving crop + scale + pan transform into a square `out_size x out_size` RGBA image.
pub fn sample_transformed_png(src: &RgbaImage, tf: &PngTransform, out_size: u32) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(out_size, out_size, Rgba([0, 0, 0, 0]));
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 || out_size == 0 {
        return out;
    }
    let swf = sw as f32;
    let shf = sh as f32;
    let cl = tf.crop_l.clamp(0.0, 0.95);
    let cr = tf.crop_r.clamp(0.0, (0.96 - cl).max(0.0));
    let ct = tf.crop_t.clamp(0.0, 0.95);
    let cb = tf.crop_b.clamp(0.0, (0.96 - ct).max(0.0));
    let sx0 = cl * swf;
    let sx1 = ((1.0 - cr) * swf).max(sx0 + 1.0);
    let sy0 = ct * shf;
    let sy1 = ((1.0 - cb) * shf).max(sy0 + 1.0);
    let cw = sx1 - sx0;
    let ch = sy1 - sy0;
    let cx_s = 0.5 * (sx0 + sx1);
    let cy_s = 0.5 * (sy0 + sy1);

    let out_f = out_size as f32;
    let px_scale = (out_f / cw.max(ch)) * tf.scale.clamp(0.15, 3.0);
    let inv_scale = 1.0 / px_scale;
    let dst_cx = out_f * (0.5 + tf.offset_x.clamp(-0.5, 0.5));
    let dst_cy = out_f * (0.5 + tf.offset_y.clamp(-0.5, 0.5));
    let raw = src.as_raw();
    let swu = sw as usize;
    let cutoff = tf.bg_cutoff as f32;

    for oy in 0..out_size {
        let v = cy_s + (oy as f32 + 0.5 - dst_cy) * inv_scale - 0.5;
        if v < sy0 - 0.5 || v > sy1 - 0.5 {
            continue;
        }
        let v_clamped = v.clamp(0.0, shf - 1.0);
        let y0 = v_clamped.floor() as usize;
        let y1 = (y0 + 1).min(sh as usize - 1);
        let fy = v_clamped - y0 as f32;

        for ox in 0..out_size {
            let u = cx_s + (ox as f32 + 0.5 - dst_cx) * inv_scale - 0.5;
            if u < sx0 - 0.5 || u > sx1 - 0.5 {
                continue;
            }
            let u_clamped = u.clamp(0.0, swf - 1.0);
            let x0 = u_clamped.floor() as usize;
            let x1 = (x0 + 1).min(swu - 1);
            let fx = u_clamped - x0 as f32;

            let i00 = (y0 * swu + x0) * 4;
            let i10 = (y0 * swu + x1) * 4;
            let i01 = (y1 * swu + x0) * 4;
            let i11 = (y1 * swu + x1) * 4;

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let mut px = [0.0f32; 4];
            for ch_i in 0..4 {
                px[ch_i] = raw[i00 + ch_i] as f32 * w00
                    + raw[i10 + ch_i] as f32 * w10
                    + raw[i01 + ch_i] as f32 * w01
                    + raw[i11 + ch_i] as f32 * w11;
            }
            if cutoff > 0.0 {
                let lum = (0.299 * px[0] + 0.587 * px[1] + 0.114 * px[2]) * (px[3] / 255.0);
                if lum <= cutoff {
                    continue;
                }
                // Soft feather 12 levels above cutoff for smooth anti-aliased edges
                let feather = ((lum - cutoff) / 12.0).clamp(0.0, 1.0);
                px[3] *= feather;
            }
            out.put_pixel(
                ox,
                oy,
                Rgba([
                    px[0].round().clamp(0.0, 255.0) as u8,
                    px[1].round().clamp(0.0, 255.0) as u8,
                    px[2].round().clamp(0.0, 255.0) as u8,
                    px[3].round().clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReticleConfig {
    pub style: ReticleStyle,
    pub illum_color: [u8; 3],
    pub full_illuminated: bool,
    pub thickness: f32,  // 0.6 .. 2.2
    pub center_size: f32, // 0.5 .. 2.0
    pub scale: f32,      // 0.7 .. 1.5
    pub center_gap: f32, // 0.0 .. 40.0 (in 2048-px units)
    pub png_tf: PngTransform,
}

impl ReticleConfig {
    pub fn preset(style: ReticleStyle) -> Self {
        match style {
            ReticleStyle::MilDot => Self {
                style,
                illum_color: [238, 28, 28],
                full_illuminated: false,
                thickness: 1.0,
                center_size: 1.0,
                scale: 1.0,
                center_gap: 20.0,
                png_tf: PngTransform::default(),
            },
            ReticleStyle::HorusGrid => Self {
                style,
                illum_color: [238, 28, 28],
                full_illuminated: false,
                thickness: 0.95,
                center_size: 1.0,
                scale: 1.0,
                center_gap: 18.0,
                png_tf: PngTransform::default(),
            },
            ReticleStyle::SvdSniper => Self {
                style,
                illum_color: [238, 28, 28],
                full_illuminated: true,
                thickness: 1.0,
                center_size: 1.0,
                scale: 1.0,
                center_gap: 0.0,
                png_tf: PngTransform::default(),
            },
            ReticleStyle::AcogBdc => Self {
                style,
                illum_color: [238, 28, 28],
                full_illuminated: false,
                thickness: 1.0,
                center_size: 1.0,
                scale: 1.0,
                center_gap: 0.0,
                png_tf: PngTransform::default(),
            },
            ReticleStyle::LpvoHolo => Self {
                style,
                illum_color: [32, 240, 102],
                full_illuminated: false,
                thickness: 1.0,
                center_size: 1.0,
                scale: 1.0,
                center_gap: 34.0,
                png_tf: PngTransform::default(),
            },
            ReticleStyle::CleanPrecision => Self {
                style,
                illum_color: [12, 12, 14],
                full_illuminated: false,
                thickness: 0.85,
                center_size: 0.85,
                scale: 1.0,
                center_gap: 23.0,
                png_tf: PngTransform::default(),
            },
            ReticleStyle::CustomPng => Self {
                style,
                illum_color: [238, 28, 28],
                full_illuminated: false,
                thickness: 1.0,
                center_size: 1.0,
                scale: 1.0,
                center_gap: 0.0,
                png_tf: PngTransform::default(),
            },
        }
    }
}

/// Alpha-over blend of `src` onto `dst`.
#[inline]
fn blend_over(dst: &mut [u8; 4], src: [u8; 3], alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = a + da * (1.0 - a);
    if out_a <= 0.0001 {
        return;
    }
    for ch in 0..3 {
        let sc = src[ch] as f32;
        let dc = dst[ch] as f32;
        dst[ch] = ((sc * a + dc * da * (1.0 - a)) / out_a).round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// Anti-aliased filled rectangle in pixel coordinates.
fn draw_rect(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, col: [u8; 3]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let ix0 = (x0.floor() as i32 - 1).max(0);
    let iy0 = (y0.floor() as i32 - 1).max(0);
    let ix1 = (x1.ceil() as i32 + 1).min(w - 1);
    let iy1 = (y1.ceil() as i32 + 1).min(h - 1);
    for y in iy0..=iy1 {
        let fy = y as f32 + 0.5;
        let cy = (fy - y0 + 0.5).clamp(0.0, 1.0).min((y1 - fy + 0.5).clamp(0.0, 1.0));
        if cy <= 0.0 {
            continue;
        }
        for x in ix0..=ix1 {
            let fx = x as f32 + 0.5;
            let cx = (fx - x0 + 0.5).clamp(0.0, 1.0).min((x1 - fx + 0.5).clamp(0.0, 1.0));
            if cx > 0.0 {
                blend_over(&mut img.get_pixel_mut(x as u32, y as u32).0, col, cx * cy);
            }
        }
    }
}

/// Anti-aliased filled circle.
fn draw_circle(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, col: [u8; 3]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let ix0 = ((cx - r - 1.5).floor() as i32).max(0);
    let iy0 = ((cy - r - 1.5).floor() as i32).max(0);
    let ix1 = ((cx + r + 1.5).ceil() as i32).min(w - 1);
    let iy1 = ((cy + r + 1.5).ceil() as i32).min(h - 1);
    for y in iy0..=iy1 {
        let dy = y as f32 + 0.5 - cy;
        for x in ix0..=ix1 {
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (r + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_over(&mut img.get_pixel_mut(x as u32, y as u32).0, col, cov);
            }
        }
    }
}

/// Anti-aliased ring arc (degrees, 0 = +X, 90 = +Y).
fn draw_arc(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, half_w: f32, deg_start: f32, deg_end: f32, col: [u8; 3]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let outer = r + half_w + 1.5;
    let ix0 = ((cx - outer).floor() as i32).max(0);
    let iy0 = ((cy - outer).floor() as i32).max(0);
    let ix1 = ((cx + outer).ceil() as i32).min(w - 1);
    let iy1 = ((cy + outer).ceil() as i32).min(h - 1);
    let a0 = deg_start.to_radians();
    let a1 = deg_end.to_radians();
    for y in iy0..=iy1 {
        let dy = y as f32 + 0.5 - cy;
        for x in ix0..=ix1 {
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let r_cov = (half_w + 0.5 - (dist - r).abs()).clamp(0.0, 1.0);
            if r_cov <= 0.0 {
                continue;
            }
            let mut ang = dy.atan2(dx);
            if ang < 0.0 {
                ang += std::f32::consts::TAU;
            }
            let arc_len_0 = (ang - a0) * r;
            let arc_len_1 = (a1 - ang) * r;
            let a_cov = (arc_len_0 + 0.5).clamp(0.0, 1.0).min((arc_len_1 + 0.5).clamp(0.0, 1.0));
            if a_cov > 0.0 {
                blend_over(&mut img.get_pixel_mut(x as u32, y as u32).0, col, r_cov * a_cov);
            }
        }
    }
}

/// Anti-aliased line segment (capsule SDF) for crisp chevrons and tapered posts.
fn draw_segment(img: &mut RgbaImage, ax: f32, ay: f32, bx: f32, by: f32, half_w: f32, col: [u8; 3]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let pad = half_w + 1.5;
    let ix0 = (ax.min(bx) - pad).floor().max(0.0) as i32;
    let iy0 = (ay.min(by) - pad).floor().max(0.0) as i32;
    let ix1 = (ax.max(bx) + pad).ceil().min((w - 1) as f32) as i32;
    let iy1 = (ay.max(by) + pad).ceil().min((h - 1) as f32) as i32;
    let abx = bx - ax;
    let aby = by - ay;
    let len_sq = (abx * abx + aby * aby).max(1e-6);
    for y in iy0..=iy1 {
        let py = y as f32 + 0.5;
        for x in ix0..=ix1 {
            let px = x as f32 + 0.5;
            let t = (((px - ax) * abx + (py - ay) * aby) / len_sq).clamp(0.0, 1.0);
            let dx = px - (ax + abx * t);
            let dy = py - (ay + aby * t);
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (half_w + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_over(&mut img.get_pixel_mut(x as u32, y as u32).0, col, cov);
            }
        }
    }
}

/// Tapered duplex outer post along +X / -X / +Y / -Y from the edge toward `inner_r`.
fn draw_tapered_post(
    img: &mut RgbaImage,
    c: f32,
    size: f32,
    dir: (f32, f32),
    inner_r: f32,
    taper_len: f32,
    outer_hw: f32,
    inner_hw: f32,
    col: [u8; 3],
) {
    let steps = 20;
    // Straight outer section
    let start_r = inner_r + taper_len;
    if dir.0 != 0.0 {
        let (x0, x1) = if dir.0 < 0.0 { (0.0, c - start_r) } else { (c + start_r, size) };
        draw_rect(img, x0, c - outer_hw, x1, c + outer_hw, col);
    } else {
        let (y0, y1) = if dir.1 < 0.0 { (0.0, c - start_r) } else { (c + start_r, size) };
        draw_rect(img, c - outer_hw, y0, c + outer_hw, y1, col);
    }
    // Smooth tapered neck
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let r0 = inner_r + taper_len * t0;
        let r1 = inner_r + taper_len * t1;
        let hw = inner_hw + (outer_hw - inner_hw) * (0.5 * (t0 + t1));
        if dir.0 < 0.0 {
            draw_rect(img, c - r1, c - hw, c - r0, c + hw, col);
        } else if dir.0 > 0.0 {
            draw_rect(img, c + r0, c - hw, c + r1, c + hw, col);
        } else if dir.1 < 0.0 {
            draw_rect(img, c - hw, c - r1, c + hw, c - r0, col);
        } else {
            draw_rect(img, c - hw, c + r0, c + hw, c + r1, col);
        }
    }
}

/// Paste GTA VI's stock bottom-right calibration gradient strip (1840..2048, 1960..2048).
pub fn paste_vanilla_br_strip(img: &mut RgbaImage) {
    if img.dimensions() != (2048, 2048) {
        return;
    }
    if let Ok(strip) = image::load_from_memory(BR_STRIP_PNG) {
        let rgba = strip.to_rgba8();
        for (sx, sy, px) in rgba.enumerate_pixels() {
            img.put_pixel(1840 + sx, 1960 + sy, *px);
        }
    }
}

pub fn load_custom_png(path: &Path) -> Result<RgbaImage, String> {
    let dyn_img = image::open(path).map_err(|e| format!("Failed to open PNG: {e}"))?;
    let mut rgba = dyn_img.to_rgba8();
    // Cap huge inputs to <=2048px on the long edge while preserving exact aspect ratio.
    let (w, h) = rgba.dimensions();
    if w > 2048 || h > 2048 {
        let s = 2048.0 / w.max(h) as f32;
        let nw = ((w as f32 * s).round() as u32).max(1);
        let nh = ((h as f32 * s).round() as u32).max(1);
        rgba = image::imageops::resize(&rgba, nw, nh, FilterType::Lanczos3);
    }
    Ok(rgba)
}

/// Render the configured reticle into an `out_size x out_size` RGBA image.
/// When `include_br_strip` is true and `out_size == 2048`, restores the stock calibration strip.
pub fn render_reticle(
    cfg: &ReticleConfig,
    out_size: u32,
    custom_png: Option<&RgbaImage>,
    include_br_strip: bool,
) -> RgbaImage {
    if cfg.style == ReticleStyle::CustomPng {
        let mut im = if let Some(src) = custom_png {
            sample_transformed_png(src, &cfg.png_tf, out_size)
        } else {
            RgbaImage::from_pixel(out_size, out_size, Rgba([0, 0, 0, 0]))
        };
        if include_br_strip && out_size == 2048 {
            paste_vanilla_br_strip(&mut im);
        }
        return im;
    }

    let mut img = RgbaImage::from_pixel(out_size, out_size, Rgba([0, 0, 0, 0]));
    let s = out_size as f32 / 2048.0; // unit scale relative to 2048px canvas
    let c = out_size as f32 * 0.5;
    let size = out_size as f32;
    let black = [10u8, 10, 12];
    let line_col = if cfg.full_illuminated { cfg.illum_color } else { black };
    let t = cfg.thickness.clamp(0.5, 2.5);
    let cs = cfg.center_size.clamp(0.4, 2.5);
    let sc = cfg.scale.clamp(0.6, 1.6);

    match cfg.style {
        ReticleStyle::MilDot => {
            let inner_r = 430.0 * sc * s;
            let outer_hw = (8.0 * t * s).max(1.2);
            let hair_hw = (2.0 * t * s).max(0.7);
            let gap = cfg.center_gap * s;

            for dir in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                draw_tapered_post(&mut img, c, size, dir, inner_r, 45.0 * s, outer_hw, hair_hw, line_col);
            }
            // Inner hairlines
            draw_rect(&mut img, c - inner_r, c - hair_hw, c - gap, c + hair_hw, line_col);
            draw_rect(&mut img, c + gap, c - hair_hw, c + inner_r, c + hair_hw, line_col);
            draw_rect(&mut img, c - hair_hw, c - inner_r, c + hair_hw, c - gap, line_col);
            draw_rect(&mut img, c - hair_hw, c + gap, c + hair_hw, c + inner_r, line_col);

            // 5 mil-dots + half-mil hash ticks along each arm
            let step = 70.0 * sc * s;
            let dot_r = (5.8 * t * s).max(1.3);
            let tick_hw = (1.5 * t * s).max(0.6);
            let tick_hl = (8.0 * s).max(2.0);
            for i in 1..=5 {
                let off = i as f32 * step;
                draw_circle(&mut img, c - off, c, dot_r, line_col);
                draw_circle(&mut img, c + off, c, dot_r, line_col);
                draw_circle(&mut img, c, c - off, dot_r, line_col);
                draw_circle(&mut img, c, c + off, dot_r, line_col);

                let hoff = off - step * 0.5;
                if hoff > gap + 4.0 * s {
                    draw_rect(&mut img, c - hoff - tick_hw, c - tick_hl, c - hoff + tick_hw, c + tick_hl, line_col);
                    draw_rect(&mut img, c + hoff - tick_hw, c - tick_hl, c + hoff + tick_hw, c + tick_hl, line_col);
                    draw_rect(&mut img, c - tick_hl, c - hoff - tick_hw, c + tick_hl, c - hoff + tick_hw, line_col);
                    draw_rect(&mut img, c - tick_hl, c + hoff - tick_hw, c + tick_hl, c + hoff + tick_hw, line_col);
                }
            }

            // Illuminated center dot with crisp dark daylight outline
            let cd_r = (5.8 * cs * s).max(1.4);
            draw_circle(&mut img, c, c, cd_r + (2.0 * s).max(0.7), black);
            draw_circle(&mut img, c, c, cd_r, cfg.illum_color);
        }

        ReticleStyle::AcogBdc => {
            let side_r = 330.0 * sc * s;
            let bot_r = 420.0 * sc * s;
            let outer_hw = (8.0 * t * s).max(1.2);
            let hair_hw = (2.0 * t * s).max(0.7);

            // Side + bottom tapered posts (open top sight picture)
            draw_tapered_post(&mut img, c, size, (-1.0, 0.0), side_r, 50.0 * s, outer_hw, hair_hw, line_col);
            draw_tapered_post(&mut img, c, size, (1.0, 0.0), side_r, 50.0 * s, outer_hw, hair_hw, line_col);
            draw_tapered_post(&mut img, c, size, (0.0, 1.0), bot_r, 50.0 * s, outer_hw, hair_hw, line_col);

            // Horizontal stadia flanking chevron
            let chev_gap = (64.0 * cs * s).max(14.0 * s);
            draw_rect(&mut img, c - side_r, c - hair_hw, c - chev_gap, c + hair_hw, line_col);
            draw_rect(&mut img, c + chev_gap, c - hair_hw, c + side_r, c + hair_hw, line_col);
            let tick_hw = (1.5 * t * s).max(0.6);
            let tick_hl = (8.0 * s).max(2.0);
            for mult in [130.0f32, 210.0, 290.0] {
                let ox = mult * sc * s;
                if ox > chev_gap + 6.0 * s && ox < side_r {
                    draw_rect(&mut img, c - ox - tick_hw, c - tick_hl, c - ox + tick_hw, c + tick_hl, line_col);
                    draw_rect(&mut img, c + ox - tick_hw, c - tick_hl, c + ox + tick_hw, c + tick_hl, line_col);
                }
            }

            // Illuminated ACOG Chevron (apex dead center at c, c)
            let w_arm = 48.0 * cs * s;
            let h_arm = 46.0 * cs * s;
            let arm_hw = (5.8 * t * s).max(1.3);
            let outline_hw = arm_hw + (2.4 * s).max(0.8);
            draw_segment(&mut img, c, c, c - w_arm, c + h_arm, outline_hw, black);
            draw_segment(&mut img, c, c, c + w_arm, c + h_arm, outline_hw, black);
            draw_segment(&mut img, c, c, c - w_arm, c + h_arm, arm_hw, cfg.illum_color);
            draw_segment(&mut img, c, c, c + w_arm, c + h_arm, arm_hw, cfg.illum_color);

            // BDC vertical drop line + shoulder-width range bars (300m..700m)
            let bdc_top = c + (64.0 * cs * s);
            draw_rect(&mut img, c - hair_hw, bdc_top, c + hair_hw, c + bot_r, line_col);
            for (dy, half_w) in [(88.0f32, 48.0f32), (148.0, 38.0), (215.0, 30.0), (290.0, 24.0), (365.0, 19.0)] {
                let y = c + dy * sc * s;
                let hw = half_w * sc * s;
                if y > bdc_top + 6.0 * s && y < c + bot_r - 8.0 * s {
                    draw_rect(&mut img, c - hw, y - hair_hw, c + hw, y + hair_hw, line_col);
                }
            }
        }

        ReticleStyle::LpvoHolo => {
            let inner_r = 460.0 * sc * s;
            let outer_hw = (9.0 * t * s).max(1.3);
            let hair_hw = (2.0 * t * s).max(0.7);
            let gap = cfg.center_gap * s;

            for dir in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                draw_tapered_post(&mut img, c, size, dir, inner_r, 50.0 * s, outer_hw, hair_hw, line_col);
            }

            // Segmented CQB horseshoe ring (4 arcs with cardinal breaks)
            let ring_r = 210.0 * sc * s;
            let ring_hw = (4.5 * t * s).max(1.1);
            let ring_col = if cfg.full_illuminated { cfg.illum_color } else { black };
            for (a0, a1) in [(12.0, 78.0), (102.0, 168.0), (192.0, 258.0), (282.0, 348.0)] {
                draw_arc(&mut img, c, c, ring_r, ring_hw, a0, a1, ring_col);
            }

            // Inner crosshairs + hold ticks
            draw_rect(&mut img, c - inner_r, c - hair_hw, c - gap, c + hair_hw, line_col);
            draw_rect(&mut img, c + gap, c - hair_hw, c + inner_r, c + hair_hw, line_col);
            draw_rect(&mut img, c - hair_hw, c - inner_r, c + hair_hw, c - gap, line_col);
            draw_rect(&mut img, c - hair_hw, c + gap, c + hair_hw, c + inner_r, line_col);

            let tick_hw = (1.5 * t * s).max(0.6);
            for &(off_u, big) in &[
                (75.0f32, false),
                (130.0, true),
                (185.0, false),
                (270.0, true),
                (340.0, false),
                (400.0, true),
            ] {
                let off = off_u * sc * s;
                let hl = (if big { 11.0 } else { 6.0 } * s).max(1.6);
                if off > gap + 4.0 * s && off < inner_r {
                    draw_rect(&mut img, c - off - tick_hw, c - hl, c - off + tick_hw, c + hl, line_col);
                    draw_rect(&mut img, c + off - tick_hw, c - hl, c + off + tick_hw, c + hl, line_col);
                    draw_rect(&mut img, c - hl, c + off - tick_hw, c + hl, c + off + tick_hw, line_col);
                }
            }

            // Illuminated 2-MOA center dot with crisp outline
            let cd_r = (6.8 * cs * s).max(1.6);
            draw_circle(&mut img, c, c, cd_r + (2.2 * s).max(0.8), black);
            draw_circle(&mut img, c, c, cd_r, cfg.illum_color);
        }

        ReticleStyle::CleanPrecision => {
            let inner_r = 560.0 * sc * s;
            let outer_hw = (5.0 * t * s).max(1.0);
            let hair_hw = (1.6 * t * s).max(0.6);
            let gap = cfg.center_gap * s;

            for dir in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                draw_tapered_post(&mut img, c, size, dir, inner_r, 45.0 * s, outer_hw, hair_hw, line_col);
            }
            draw_rect(&mut img, c - inner_r, c - hair_hw, c - gap, c + hair_hw, line_col);
            draw_rect(&mut img, c + gap, c - hair_hw, c + inner_r, c + hair_hw, line_col);
            draw_rect(&mut img, c - hair_hw, c - inner_r, c + hair_hw, c - gap, line_col);
            draw_rect(&mut img, c - hair_hw, c + gap, c + hair_hw, c + inner_r, line_col);

            let tick_hw = (1.2 * t * s).max(0.5);
            let hl = (7.0 * s).max(1.8);
            for off_u in [110.0f32, 220.0, 330.0, 440.0] {
                let off = off_u * sc * s;
                if off > gap + 4.0 * s && off < inner_r {
                    draw_rect(&mut img, c - off - tick_hw, c - hl, c - off + tick_hw, c + hl, line_col);
                    draw_rect(&mut img, c + off - tick_hw, c - hl, c + off + tick_hw, c + hl, line_col);
                    draw_rect(&mut img, c - hl, c + off - tick_hw, c + hl, c + off + tick_hw, line_col);
                }
            }

            let cd_r = (3.8 * cs * s).max(1.0);
            draw_circle(&mut img, c, c, cd_r, cfg.illum_color);
        }

        ReticleStyle::HorusGrid => {
            // Long-range sniper Horus / Tremor Christmas-tree windage & elevation holdover grid
            let inner_r = 520.0 * sc * s;
            let outer_hw = (7.0 * t * s).max(1.1);
            let hair_hw = (1.7 * t * s).max(0.65);
            let gap = cfg.center_gap * s;

            // Left, right, bottom tapered posts (open upper hemisphere for clear long-range spotting)
            for dir in [(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                draw_tapered_post(&mut img, c, size, dir, inner_r, 45.0 * s, outer_hw, hair_hw, line_col);
            }
            draw_rect(&mut img, c - inner_r, c - hair_hw, c - gap, c + hair_hw, line_col);
            draw_rect(&mut img, c + gap, c - hair_hw, c + inner_r, c + hair_hw, line_col);
            draw_rect(&mut img, c - hair_hw, c - 220.0 * sc * s, c + hair_hw, c - gap, line_col);
            draw_rect(&mut img, c - hair_hw, c + gap, c + hair_hw, c + inner_r, line_col);

            let step = 56.0 * sc * s;
            let tick_hw = (1.3 * t * s).max(0.55);
            let tick_hl = (7.5 * s).max(1.8);
            let dot_r = (3.2 * t * s).max(0.95);

            // Horizontal windage ticks
            for ix in 1..=8 {
                let ox = ix as f32 * step;
                if ox > gap + 4.0 * s && ox < inner_r {
                    let hl = if ix % 2 == 0 { tick_hl * 1.45 } else { tick_hl };
                    draw_rect(&mut img, c - ox - tick_hw, c - hl, c - ox + tick_hw, c + hl, line_col);
                    draw_rect(&mut img, c + ox - tick_hw, c - hl, c + ox + tick_hw, c + hl, line_col);
                }
            }

            // Christmas-tree holdover grid rows below center
            for row in 1..=7 {
                let oy = c + row as f32 * step;
                if oy >= c + inner_r - 6.0 * s {
                    break;
                }
                let bar_hw = (12.0 + row as f32 * 2.5) * sc * s;
                draw_rect(&mut img, c - bar_hw, oy - tick_hw, c + bar_hw, oy + tick_hw, line_col);
                let cols = (row + 1).min(6);
                for col_i in 1..=cols {
                    let ox = col_i as f32 * (step * 0.72);
                    draw_circle(&mut img, c - ox, oy, dot_r, line_col);
                    draw_circle(&mut img, c + ox, oy, dot_r, line_col);
                }
            }

            // Illuminated precision floating sniper center dot
            let cd_r = (4.8 * cs * s).max(1.2);
            draw_circle(&mut img, c, c, cd_r + (1.8 * s).max(0.6), black);
            draw_circle(&mut img, c, c, cd_r, cfg.illum_color);
        }

        ReticleStyle::SvdSniper => {
            // PSO-1 / SVD Dragunov sniper scope: illuminated primary + BDC chevrons & 1.7m rangefinder curve
            let side_r = 460.0 * sc * s;
            let outer_hw = (6.5 * t * s).max(1.1);
            let hair_hw = (1.8 * t * s).max(0.65);

            draw_tapered_post(&mut img, c, size, (-1.0, 0.0), side_r, 44.0 * s, outer_hw, hair_hw, line_col);
            draw_tapered_post(&mut img, c, size, (1.0, 0.0), side_r, 44.0 * s, outer_hw, hair_hw, line_col);

            let horiz_gap = 58.0 * sc * s;
            draw_rect(&mut img, c - side_r, c - hair_hw, c - horiz_gap, c + hair_hw, line_col);
            draw_rect(&mut img, c + horiz_gap, c - hair_hw, c + side_r, c + hair_hw, line_col);

            // Range/windage ticks along horizontal bars
            let tick_hw = (1.4 * t * s).max(0.55);
            for i in 1..=7 {
                let ox = horiz_gap + i as f32 * 48.0 * sc * s;
                if ox < side_r - 8.0 * s {
                    let hl = (if i == 5 { 16.0 } else { 9.0 } * s).max(2.0);
                    draw_rect(&mut img, c - ox - tick_hw, c, c - ox + tick_hw, c + hl * 1.8, line_col);
                    draw_rect(&mut img, c + ox - tick_hw, c, c + ox + tick_hw, c + hl * 1.8, line_col);
                }
            }

            // Primary aiming chevron at (c, c) + 3 ballistic drop chevrons below
            let chev_hw = (3.4 * t * s).max(1.0);
            for (idx, dy_u) in [(0, 0.0f32), (1, 95.0), (2, 185.0), (3, 280.0)] {
                let apex_y = c + dy_u * sc * s;
                let span = (if idx == 0 { 28.0 } else { 20.0 }) * cs * s;
                let col = if idx == 0 || cfg.full_illuminated { cfg.illum_color } else { line_col };
                draw_segment(&mut img, c, apex_y, c - span, apex_y + span * 1.05, chev_hw, col);
                draw_segment(&mut img, c, apex_y, c + span, apex_y + span * 1.05, chev_hw, col);
            }

            // Stadiametric 1.7m rangefinder baseline + curve in lower-left quadrant
            let bx0 = c - 390.0 * sc * s;
            let bx1 = c - 135.0 * sc * s;
            let base_y = c + 295.0 * sc * s;
            draw_rect(&mut img, bx0, base_y - hair_hw, bx1, base_y + hair_hw, line_col);
            let mut prev: Option<(f32, f32)> = None;
            for step_i in 0..=14 {
                let u = step_i as f32 / 14.0;
                let x = bx0 + u * (bx1 - bx0);
                // 1/d hyperbola height (tall at 200m left, tight at 1000m right)
                let h_curve = (155.0 / (1.0 + u * 3.2)) * sc * s;
                let y = base_y - h_curve;
                if let Some((px, py)) = prev {
                    draw_segment(&mut img, px, py, x, y, hair_hw, line_col);
                }
                prev = Some((x, y));
            }
        }

        ReticleStyle::CustomPng => unreachable!(),
    }

    if include_br_strip && out_size == 2048 {
        paste_vanilla_br_strip(&mut img);
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_crop_and_transform_centers_offcenter_png() {
        let mut src = RgbaImage::from_pixel(100, 100, Rgba([0, 0, 0, 0]));
        // Draw an off-center 20x20 square in top-left quadrant (10..30, 10..30).
        for y in 10..30 {
            for x in 10..30 {
                src.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        let tf = auto_crop_transform(&src, 0, 0.8);
        assert!(tf.crop_r > 0.4);
        assert!(tf.crop_b > 0.4);
        let out = sample_transformed_png(&src, &tf, 64);
        // Center pixel (32, 32) should now be bright white and corners transparent.
        assert!(out.get_pixel(32, 32).0[3] > 200);
        assert_eq!(out.get_pixel(0, 0).0[3], 0);
    }
}
