//! Local Crosshair Library for BesoOptics.
//!
//! Saves and loads user crosshairs across all 3 studio modes:
//! - Red Dots & Holos (parametric presets + imported Custom PNG images with crop/zoom/offset)
//! - Sniper & Magnified Scopes (parametric presets + imported Custom PNG images)
//! - Crosshair Sandbox (all parametric layers + 128x128 freehand mirror drawing canvas via BESO1)
//!
//! Stored in `%LOCALAPPDATA%\BesoOptics\library\` as `<id>.meta`, `<id>.thumb.png`, and optional `<id>.png`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::{imageops::FilterType, RgbaImage};

use crate::holo::{HoloConfig, HoloStyle};
use crate::reticle::{PngTransform, ReticleConfig, ReticleStyle};
use crate::sandbox::SandboxConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryFilter {
    All,
    Holo,
    Scope,
    Sandbox,
}

#[derive(Debug, Clone)]
pub enum LibraryPayload {
    Holo {
        cfg: HoloConfig,
        custom_png_path: Option<PathBuf>,
    },
    Scope {
        cfg: ReticleConfig,
        custom_png_path: Option<PathBuf>,
    },
    Sandbox {
        cfg: SandboxConfig,
    },
}

impl LibraryPayload {
    pub fn kind_badge(&self) -> &'static str {
        match self {
            LibraryPayload::Holo { custom_png_path, .. } => {
                if custom_png_path.is_some() {
                    "Red Dot · PNG"
                } else {
                    "Red Dot"
                }
            }
            LibraryPayload::Scope { custom_png_path, .. } => {
                if custom_png_path.is_some() {
                    "Scope · PNG"
                } else {
                    "Scope"
                }
            }
            LibraryPayload::Sandbox { cfg } => {
                if cfg.canvas.iter().any(|&v| v > 0) {
                    "Sandbox · Draw"
                } else {
                    "Sandbox"
                }
            }
        }
    }

    pub fn matches_filter(&self, filter: LibraryFilter) -> bool {
        match (filter, self) {
            (LibraryFilter::All, _) => true,
            (LibraryFilter::Holo, LibraryPayload::Holo { .. }) => true,
            (LibraryFilter::Scope, LibraryPayload::Scope { .. }) => true,
            (LibraryFilter::Sandbox, LibraryPayload::Sandbox { .. }) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LibraryEntry {
    pub id: String,
    pub name: String,
    pub created: u64,
    pub payload: LibraryPayload,
    pub thumb_path: PathBuf,
}

pub fn library_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("BesoOptics").join("library");
        }
    }
    PathBuf::from("library")
}

fn sanitize_slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('_') {
            out.push('_');
        }
        if out.len() >= 28 {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "crosshair".to_string()
    } else {
        trimmed
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn holo_style_to_str(s: HoloStyle) -> &'static str {
    match s {
        HoloStyle::EoTechRing => "eotech",
        HoloStyle::CleanDot => "dot",
        HoloStyle::Chevron => "chevron",
        HoloStyle::Crosshair => "crosshair",
        HoloStyle::SegmentedArc => "arcs",
        HoloStyle::TPost => "tpost",
        HoloStyle::CustomPng => "png",
    }
}

fn holo_style_from_str(s: &str) -> HoloStyle {
    match s {
        "dot" => HoloStyle::CleanDot,
        "chevron" => HoloStyle::Chevron,
        "crosshair" => HoloStyle::Crosshair,
        "arcs" => HoloStyle::SegmentedArc,
        "tpost" => HoloStyle::TPost,
        "png" => HoloStyle::CustomPng,
        _ => HoloStyle::EoTechRing,
    }
}

fn reticle_style_to_str(s: ReticleStyle) -> &'static str {
    match s {
        ReticleStyle::MilDot => "mildot",
        ReticleStyle::HorusGrid => "horus",
        ReticleStyle::SvdSniper => "svd",
        ReticleStyle::AcogBdc => "acog",
        ReticleStyle::LpvoHolo => "lpvo",
        ReticleStyle::CleanPrecision => "clean",
        ReticleStyle::CustomPng => "png",
    }
}

fn reticle_style_from_str(s: &str) -> ReticleStyle {
    match s {
        "horus" => ReticleStyle::HorusGrid,
        "svd" => ReticleStyle::SvdSniper,
        "acog" => ReticleStyle::AcogBdc,
        "lpvo" => ReticleStyle::LpvoHolo,
        "clean" => ReticleStyle::CleanPrecision,
        "png" => ReticleStyle::CustomPng,
        _ => ReticleStyle::MilDot,
    }
}

fn write_png_tf(out: &mut String, tf: &PngTransform) {
    out.push_str(&format!(
        "tf_scale={:.5}\ntf_ox={:.5}\ntf_oy={:.5}\ntf_cl={:.5}\ntf_cr={:.5}\ntf_ct={:.5}\ntf_cb={:.5}\ntf_cut={}\n",
        tf.scale, tf.offset_x, tf.offset_y, tf.crop_l, tf.crop_r, tf.crop_t, tf.crop_b, tf.bg_cutoff
    ));
}

fn parse_rgb(val: &str) -> Option<[u8; 3]> {
    let mut it = val.split(',');
    let r = it.next()?.trim().parse::<u8>().ok()?;
    let g = it.next()?.trim().parse::<u8>().ok()?;
    let b = it.next()?.trim().parse::<u8>().ok()?;
    Some([r, g, b])
}

pub fn save_entry(
    dir: &Path,
    name: &str,
    payload: &LibraryPayload,
    custom_png: Option<&RgbaImage>,
    thumb_src: &RgbaImage,
) -> Result<LibraryEntry, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create library folder: {e}"))?;

    let display_name = {
        let t = name.trim();
        if t.is_empty() {
            "Untitled Crosshair".to_string()
        } else {
            t.chars().take(48).collect()
        }
    };
    let created = now_unix_secs();
    let slug = sanitize_slug(&display_name);
    let mut id = format!("{created}_{slug}");
    let mut suffix = 1u32;
    while dir.join(format!("{id}.meta")).exists() {
        id = format!("{created}_{slug}_{suffix}");
        suffix += 1;
    }

    // Save 96x96 preview thumbnail
    let thumb_path = dir.join(format!("{id}.thumb.png"));
    let thumb = if thumb_src.dimensions() == (96, 96) {
        thumb_src.clone()
    } else {
        image::imageops::resize(thumb_src, 96, 96, FilterType::Triangle)
    };
    thumb
        .save(&thumb_path)
        .map_err(|e| format!("Could not save library thumbnail: {e}"))?;

    // Save raw custom PNG if present
    let saved_png_path = if let Some(img) = custom_png {
        let p = dir.join(format!("{id}.png"));
        img.save(&p)
            .map_err(|e| format!("Could not save custom PNG to library: {e}"))?;
        Some(p)
    } else {
        None
    };

    let mut meta = String::new();
    meta.push_str(&format!(
        "version=1\nname={}\ncreated={created}\n",
        display_name.replace(['\r', '\n'], " ")
    ));

    let final_payload = match payload {
        LibraryPayload::Holo { cfg, .. } => {
            meta.push_str("kind=holo\n");
            meta.push_str(&format!("style={}\n", holo_style_to_str(cfg.style)));
            meta.push_str(&format!("color={},{},{}\n", cfg.color[0], cfg.color[1], cfg.color[2]));
            meta.push_str(&format!("hot_core={}\n", if cfg.hot_core { 1 } else { 0 }));
            meta.push_str(&format!("brightness={:.4}\n", cfg.brightness));
            meta.push_str(&format!("optic_scale={:.4}\n", cfg.optic_scale));
            meta.push_str(&format!("size={:.4}\n", cfg.size));
            meta.push_str(&format!("thickness={:.4}\n", cfg.thickness));
            meta.push_str(&format!("dot_size={:.4}\n", cfg.dot_size));
            meta.push_str(&format!("has_png={}\n", if saved_png_path.is_some() { 1 } else { 0 }));
            write_png_tf(&mut meta, &cfg.png_tf);
            LibraryPayload::Holo {
                cfg: cfg.clone(),
                custom_png_path: saved_png_path,
            }
        }
        LibraryPayload::Scope { cfg, .. } => {
            meta.push_str("kind=scope\n");
            meta.push_str(&format!("style={}\n", reticle_style_to_str(cfg.style)));
            meta.push_str(&format!(
                "color={},{},{}\n",
                cfg.illum_color[0], cfg.illum_color[1], cfg.illum_color[2]
            ));
            meta.push_str(&format!("full_illum={}\n", if cfg.full_illuminated { 1 } else { 0 }));
            meta.push_str(&format!("thickness={:.4}\n", cfg.thickness));
            meta.push_str(&format!("center_size={:.4}\n", cfg.center_size));
            meta.push_str(&format!("scale={:.4}\n", cfg.scale));
            meta.push_str(&format!("center_gap={:.4}\n", cfg.center_gap));
            meta.push_str(&format!("has_png={}\n", if saved_png_path.is_some() { 1 } else { 0 }));
            write_png_tf(&mut meta, &cfg.png_tf);
            LibraryPayload::Scope {
                cfg: cfg.clone(),
                custom_png_path: saved_png_path,
            }
        }
        LibraryPayload::Sandbox { cfg } => {
            meta.push_str("kind=sandbox\n");
            let beso_path = dir.join(format!("{id}.beso"));
            cfg.save_to_file(&beso_path)?;
            LibraryPayload::Sandbox { cfg: cfg.clone() }
        }
    };

    fs::write(dir.join(format!("{id}.meta")), meta)
        .map_err(|e| format!("Could not write library entry: {e}"))?;

    Ok(LibraryEntry {
        id,
        name: display_name,
        created,
        payload: final_payload,
        thumb_path,
    })
}

pub fn load_all_entries(dir: &Path) -> Vec<LibraryEntry> {
    let mut entries = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return entries;
    };
    for ent in rd.filter_map(|e| e.ok()) {
        let p = ent.path();
        if p.extension().and_then(|s| s.to_str()) != Some("meta") {
            continue;
        }
        let Some(id) = p.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string()) else {
            continue;
        };
        let Ok(text) = fs::read_to_string(&p) else {
            continue;
        };
        if let Some(entry) = parse_entry(dir, &id, &text) {
            entries.push(entry);
        }
    }
    entries.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.name.cmp(&b.name)));
    entries
}

fn parse_entry(dir: &Path, id: &str, text: &str) -> Option<LibraryEntry> {
    let mut name = id.to_string();
    let mut created = 0u64;
    let mut kind = String::new();
    let mut style = String::new();
    let mut color = [24u8, 255, 72];
    let mut hot_core = true;
    let mut brightness = 1.0f32;
    let mut optic_scale = 1.0f32;
    let mut size = 1.0f32;
    let mut thickness = 1.0f32;
    let mut dot_size = 1.0f32;
    let mut full_illum = false;
    let mut center_size = 1.0f32;
    let mut scale = 1.0f32;
    let mut center_gap = 20.0f32;
    let mut has_png = false;
    let mut tf = PngTransform::default();
    let mut sandbox_code = String::new();

    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "name" => name = v.to_string(),
            "created" => created = v.parse().unwrap_or(0),
            "kind" => kind = v.to_string(),
            "style" => style = v.to_string(),
            "color" => {
                if let Some(c) = parse_rgb(v) {
                    color = c;
                }
            }
            "hot_core" => hot_core = v == "1",
            "brightness" => brightness = v.parse().unwrap_or(1.0),
            "optic_scale" => optic_scale = v.parse().unwrap_or(1.0),
            "size" => size = v.parse().unwrap_or(1.0),
            "thickness" => thickness = v.parse().unwrap_or(1.0),
            "dot_size" => dot_size = v.parse().unwrap_or(1.0),
            "full_illum" => full_illum = v == "1",
            "center_size" => center_size = v.parse().unwrap_or(1.0),
            "scale" => scale = v.parse().unwrap_or(1.0),
            "center_gap" => center_gap = v.parse().unwrap_or(20.0),
            "has_png" => has_png = v == "1",
            "tf_scale" => tf.scale = v.parse().unwrap_or(1.0),
            "tf_ox" => tf.offset_x = v.parse().unwrap_or(0.0),
            "tf_oy" => tf.offset_y = v.parse().unwrap_or(0.0),
            "tf_cl" => tf.crop_l = v.parse().unwrap_or(0.0),
            "tf_cr" => tf.crop_r = v.parse().unwrap_or(0.0),
            "tf_ct" => tf.crop_t = v.parse().unwrap_or(0.0),
            "tf_cb" => tf.crop_b = v.parse().unwrap_or(0.0),
            "tf_cut" => tf.bg_cutoff = v.parse().unwrap_or(0),
            "code" => sandbox_code = v.to_string(),
            _ => {}
        }
    }

    let png_path = dir.join(format!("{id}.png"));
    let custom_png_path = if has_png && png_path.is_file() {
        Some(png_path)
    } else {
        None
    };

    let payload = match kind.as_str() {
        "holo" => {
            let mut cfg = HoloConfig::preset(holo_style_from_str(&style));
            cfg.color = color;
            cfg.hot_core = hot_core;
            cfg.brightness = brightness.clamp(0.4, 2.0);
            cfg.optic_scale = optic_scale.clamp(0.5, 3.0);
            cfg.size = size.clamp(0.55, 1.45);
            cfg.thickness = thickness.clamp(0.6, 2.0);
            cfg.dot_size = dot_size.clamp(0.0, 2.0);
            cfg.png_tf = tf;
            LibraryPayload::Holo { cfg, custom_png_path }
        }
        "scope" => {
            let mut cfg = ReticleConfig::preset(reticle_style_from_str(&style));
            cfg.illum_color = color;
            cfg.full_illuminated = full_illum;
            cfg.thickness = thickness.clamp(0.6, 2.2);
            cfg.center_size = center_size.clamp(0.5, 2.0);
            cfg.scale = scale.clamp(0.7, 1.5);
            cfg.center_gap = center_gap.clamp(0.0, 40.0);
            cfg.png_tf = tf;
            LibraryPayload::Scope { cfg, custom_png_path }
        }
        "sandbox" => {
            let beso_path = dir.join(format!("{id}.beso"));
            let cfg = if beso_path.is_file() {
                SandboxConfig::load_from_file(&beso_path).ok()?
            } else {
                SandboxConfig::decode_share_code(&sandbox_code).ok()?
            };
            LibraryPayload::Sandbox { cfg }
        }
        _ => return None,
    };

    Some(LibraryEntry {
        id: id.to_string(),
        name,
        created,
        payload,
        thumb_path: dir.join(format!("{id}.thumb.png")),
    })
}

pub fn delete_entry(dir: &Path, id: &str) -> Result<(), String> {
    let meta = dir.join(format!("{id}.meta"));
    let thumb = dir.join(format!("{id}.thumb.png"));
    let png = dir.join(format!("{id}.png"));
    let beso = dir.join(format!("{id}.beso"));
    if meta.is_file() {
        fs::remove_file(&meta).map_err(|e| format!("Could not delete entry: {e}"))?;
    }
    let _ = fs::remove_file(&thumb);
    let _ = fs::remove_file(&png);
    let _ = fs::remove_file(&beso);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::SandboxTemplate;
    use image::Rgba;

    #[test]
    fn library_roundtrip_holo_png_scope_and_sandbox_drawing() {
        let tmp = std::env::temp_dir().join("beso_library_unit_test");
        let _ = fs::remove_dir_all(&tmp);

        let thumb = RgbaImage::from_pixel(64, 64, Rgba([255, 64, 128, 255]));
        let custom_png = RgbaImage::from_pixel(32, 32, Rgba([255, 255, 255, 255]));

        // 1. Holo with custom PNG
        let mut holo_cfg = HoloConfig::preset(HoloStyle::CustomPng);
        holo_cfg.color = [40, 220, 255];
        holo_cfg.optic_scale = 1.65;
        holo_cfg.png_tf.scale = 1.25;
        let e1 = save_entry(
            &tmp,
            "My Custom PNG Dot",
            &LibraryPayload::Holo {
                cfg: holo_cfg.clone(),
                custom_png_path: None,
            },
            Some(&custom_png),
            &thumb,
        )
        .unwrap();

        // 2. Scope preset
        let mut scope_cfg = ReticleConfig::preset(ReticleStyle::HorusGrid);
        scope_cfg.illum_color = [32, 240, 102];
        scope_cfg.full_illuminated = true;
        let e2 = save_entry(
            &tmp,
            "Green Sniper Grid",
            &LibraryPayload::Scope {
                cfg: scope_cfg.clone(),
                custom_png_path: None,
            },
            None,
            &thumb,
        )
        .unwrap();

        // 3. Sandbox with freehand drawing strokes
        let mut sb_cfg = SandboxConfig::from_template(SandboxTemplate::BlankDraw);
        sb_cfg.color = [255, 192, 24];
        sb_cfg.canvas[20 * 64 + 32] = 255;
        sb_cfg.canvas[44 * 64 + 32] = 200;
        let e3 = save_entry(
            &tmp,
            "Hand Drawn Star",
            &LibraryPayload::Sandbox { cfg: sb_cfg.clone() },
            None,
            &thumb,
        )
        .unwrap();

        let loaded = load_all_entries(&tmp);
        assert_eq!(loaded.len(), 3);

        let f1 = loaded.iter().find(|e| e.id == e1.id).unwrap();
        match &f1.payload {
            LibraryPayload::Holo { cfg, custom_png_path } => {
                assert_eq!(cfg.style, HoloStyle::CustomPng);
                assert_eq!(cfg.color, [40, 220, 255]);
                assert!(custom_png_path.as_ref().is_some_and(|p| p.is_file()));
            }
            _ => panic!("expected holo payload"),
        }

        let f2 = loaded.iter().find(|e| e.id == e2.id).unwrap();
        match &f2.payload {
            LibraryPayload::Scope { cfg, .. } => {
                assert_eq!(cfg.style, ReticleStyle::HorusGrid);
                assert!(cfg.full_illuminated);
            }
            _ => panic!("expected scope payload"),
        }

        let f3 = loaded.iter().find(|e| e.id == e3.id).unwrap();
        match &f3.payload {
            LibraryPayload::Sandbox { cfg } => {
                assert_eq!(cfg.color, [255, 192, 24]);
                assert_eq!(cfg.canvas, sb_cfg.canvas);
            }
            _ => panic!("expected sandbox payload"),
        }

        delete_entry(&tmp, &e1.id).unwrap();
        assert_eq!(load_all_entries(&tmp).len(), 2);

        let _ = fs::remove_dir_all(&tmp);
    }
}
