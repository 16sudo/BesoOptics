//! Embedded Vice City palm-frond & `VI` scope reticle emblem for BesoOptics.

use eframe::egui::{self, Color32, Pos2, Rect};
use image::imageops::FilterType;

const LOGO_128_PNG: &[u8] = include_bytes!("../assets/logo_128.png");

pub fn load_header_logo_tex(ctx: &egui::Context) -> egui::TextureHandle {
    let rgba = image::load_from_memory(LOGO_128_PNG)
        .expect("bundled logo_128.png must decode")
        .to_rgba8();
    let (w, h) = rgba.dimensions();
    let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    ctx.load_texture("beso_vice_logo", img, egui::TextureOptions::LINEAR)
}

pub fn paint_logo_tex(p: &egui::Painter, rect: Rect, tex: &egui::TextureHandle) {
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    p.image(tex.id(), rect, uv, Color32::WHITE);
}

pub fn build_window_icon() -> egui::IconData {
    let rgba = image::load_from_memory(LOGO_128_PNG)
        .expect("bundled logo_128.png must decode")
        .to_rgba8();
    let icon = image::imageops::resize(&rgba, 64, 64, FilterType::Lanczos3);
    egui::IconData {
        rgba: icon.into_raw(),
        width: 64,
        height: 64,
    }
}
