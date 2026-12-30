//! Matte surface-elevated custom egui widgets for BesoOptics (theme-aware across all 4 palettes).

use std::ops::RangeInclusive;

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::theme::{lerp_color, pal, ANIM_SECS, HAIRLINE, STATUS_ERR};

/// Clean surface-elevated matte card (no heavy border, zero card gradient).
pub fn surface_card(ui: &mut egui::Ui, title: &str, badge: Option<&str>, body: impl FnOnce(&mut egui::Ui)) {
    let tp = pal();
    egui::Frame::NONE
        .fill(tp.bg_card)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(12.5).strong().color(tp.text_primary));
                    if let Some(b) = badge {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(b).monospace().size(10.5).color(tp.text_tertiary));
                        });
                    }
                });
                ui.add_space(8.0);
            }
            body(ui);
        });
}

/// Snappy 130ms segmented pill switcher (`accent_active = true` uses theme accent for primary tabs;
/// `false` uses subtle elevated `seg_neutral` for environment/optic sub-switchers).
pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id_salt: &str,
    selected: &mut T,
    items: &[(T, &str)],
    height: f32,
    accent_active: bool,
) -> bool {
    let tp = pal();
    let n = items.len().max(1);
    let total_w = ui.available_width().max(80.0);
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());
    let pad = 2.5;
    let inner = outer.shrink(pad);
    let seg_w = inner.width() / n as f32;
    let cur_idx = items.iter().position(|(v, _)| *v == *selected).unwrap_or(0) as f32;

    let anim_idx = ui.ctx().animate_value_with_time(Id::new(id_salt).with("seg"), cur_idx, ANIM_SECS);
    let p = ui.painter();

    let track_rad = (height * 0.28).round() as u8;
    p.rect_filled(outer, CornerRadius::same(track_rad), tp.bg_input);

    let thumb_x = inner.left() + anim_idx * seg_w;
    let thumb = Rect::from_min_size(Pos2::new(thumb_x, inner.top()), Vec2::new(seg_w, inner.height()));
    let thumb_rad = ((height - pad * 2.0) * 0.25).round() as u8;
    let thumb_col = if accent_active { tp.accent } else { tp.seg_neutral };
    p.rect_filled(thumb, CornerRadius::same(thumb_rad), thumb_col);

    let mut changed = false;
    for (i, &(val, label)) in items.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(inner.left() + i as f32 * seg_w, inner.top()),
            Vec2::new(seg_w, inner.height()),
        );
        let resp = ui.interact(seg_rect, Id::new(id_salt).with(i), Sense::click());
        if resp.clicked() && *selected != val {
            *selected = val;
            changed = true;
        }
        let active_t = (1.0 - (anim_idx - i as f32).abs()).clamp(0.0, 1.0);
        let hover_t = if resp.hovered() { 0.3 } else { 0.0 };
        let col = lerp_color(tp.text_secondary, Color32::WHITE, (active_t + hover_t).clamp(0.0, 1.0));
        p.text(
            seg_rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(if height >= 30.0 { 12.0 } else { 11.0 }),
            col,
        );
    }
    changed
}

pub fn compact_segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id_salt: &str,
    selected: &mut T,
    items: &[(T, &str)],
    item_w: f32,
    height: f32,
    accent_active: bool,
) -> bool {
    let total_w = item_w * items.len() as f32 + 5.0;
    ui.allocate_ui(Vec2::new(total_w, height), |ui| {
        ui.set_width(total_w);
        segmented_control(ui, id_salt, selected, items, height, accent_active)
    })
    .inner
}

/// Matte iOS pill switch using the active theme accent.
pub fn ios_switch_row(ui: &mut egui::Ui, id_salt: &str, label: &str, sub: Option<&str>, on: &mut bool) -> bool {
    let tp = pal();
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(label).size(12.0).color(tp.text_primary));
            if let Some(s) = sub {
                ui.label(RichText::new(s).size(10.5).color(tp.text_tertiary));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sw_size = Vec2::new(36.0, 20.0);
            let (rect, resp) = ui.allocate_exact_size(sw_size, Sense::click());
            if resp.clicked() {
                *on = !*on;
                changed = true;
            }
            let t = ui.ctx().animate_bool_with_time(Id::new(id_salt), *on, ANIM_SECS);
            let p = ui.painter();
            let rad = CornerRadius::same(10);
            let track = lerp_color(tp.bg_input, tp.accent, t);
            p.rect_filled(rect, rad, track);

            let knob_r = 7.5;
            let kx = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
            p.circle_filled(Pos2::new(kx, rect.center().y), knob_r, Color32::WHITE);
        });
    });
    changed
}

/// Matte hairline slider with fixed 2-decimal JetBrains Mono readout (`1.63x`, `-0.37`).
/// Double-clicking either the slider track OR the value badge resets `val` to `default_val`.
pub fn hairline_slider(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    val: &mut f32,
    default_val: f32,
    range: RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let tp = pal();
    let mut changed = false;
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(11.5).color(tp.text_secondary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let formatted = format!("{:.2}{}", *val, suffix);
                let (b_rect, b_resp) = ui.allocate_exact_size(Vec2::new(58.0, 19.0), Sense::click_and_drag());
                if b_resp.double_clicked() {
                    *val = default_val;
                    changed = true;
                } else if b_resp.dragged() {
                    let fine = if ui.input(|i| i.modifiers.shift) { 0.0005 } else { span / 400.0 };
                    *val = (*val + b_resp.drag_delta().x * fine).clamp(min, max);
                    changed = true;
                }
                let hov = b_resp.hovered() || b_resp.dragged();
                let bp = ui.painter();
                bp.rect_filled(
                    b_rect,
                    CornerRadius::same(5),
                    if hov { tp.bg_input_hover } else { tp.bg_input },
                );
                bp.text(
                    b_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    formatted,
                    FontId::monospace(11.0),
                    tp.text_primary,
                );
                b_resp.on_hover_text("Drag to fine-tune · Double-click to reset");
            });
        });

        let track_w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(track_w, 18.0), Sense::click_and_drag());
        let pad_x = 7.0;
        let usable = (rect.width() - pad_x * 2.0).max(1.0);

        if resp.double_clicked() {
            *val = default_val;
            changed = true;
        } else if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let frac = ((pos.x - (rect.left() + pad_x)) / usable).clamp(0.0, 1.0);
                let next = min + frac * span;
                if (next - *val).abs() > 1e-6 {
                    *val = next;
                    changed = true;
                }
            }
        }

        let frac = ((*val - min) / span).clamp(0.0, 1.0);
        let hov_t = ui
            .ctx()
            .animate_bool_with_time(Id::new(id_salt).with("hov"), resp.hovered() || resp.dragged(), ANIM_SECS);
        let p = ui.painter();
        let cy = rect.center().y;
        let x0 = rect.left() + pad_x;
        let x1 = rect.right() - pad_x;
        let kx = x0 + frac * usable;

        let track_h = 4.0;
        p.rect_filled(
            Rect::from_min_max(Pos2::new(x0, cy - track_h * 0.5), Pos2::new(x1, cy + track_h * 0.5)),
            CornerRadius::same(2),
            tp.bg_input,
        );
        p.rect_filled(
            Rect::from_min_max(Pos2::new(x0, cy - track_h * 0.5), Pos2::new(kx, cy + track_h * 0.5)),
            CornerRadius::same(2),
            lerp_color(tp.accent, tp.accent_hover, hov_t),
        );

        let thumb_r = 6.0 + hov_t * 1.2;
        p.circle_filled(Pos2::new(kx, cy), thumb_r, Color32::WHITE);
    });
    changed
}

/// Clean collapsible accordion header + body (collapsed by default).
pub fn collapsible_section(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    open: &mut bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    let tp = pal();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    if resp.clicked() {
        *open = !*open;
    }
    let anim = ui.ctx().animate_bool_with_time(Id::new(id_salt), *open, ANIM_SECS);
    let hov = ui
        .ctx()
        .animate_bool_with_time(Id::new(id_salt).with("h"), resp.hovered(), ANIM_SECS);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), lerp_color(tp.bg_input, tp.bg_input_hover, hov));

    let cc = Pos2::new(rect.left() + 14.0, rect.center().y);
    let ang = anim * std::f32::consts::FRAC_PI_2;
    let rot = |dx: f32, dy: f32| -> Pos2 {
        let (s, c) = ang.sin_cos();
        Pos2::new(cc.x + dx * c - dy * s, cc.y + dx * s + dy * c)
    };
    let chev_stroke = Stroke::new(1.5_f32, tp.text_secondary);
    p.line_segment([rot(-2.0, -3.5), rot(2.5, 0.0)], chev_stroke);
    p.line_segment([rot(2.5, 0.0), rot(-2.0, 3.5)], chev_stroke);

    p.text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        FontId::proportional(11.5),
        tp.text_secondary,
    );

    if *open {
        ui.add_space(6.0);
        body(ui);
    }
}

/// Compact drag-and-drop PNG strip showing a live thumbnail + filename + resolution (clickable to browse).
pub fn png_drop_strip(
    ui: &mut egui::Ui,
    id_salt: &str,
    thumb: Option<&egui::TextureHandle>,
    filename: Option<&str>,
    dims: Option<(u32, u32)>,
) -> bool {
    let tp = pal();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
    let hov = ui
        .ctx()
        .animate_bool_with_time(Id::new(id_salt), resp.hovered(), ANIM_SECS);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), lerp_color(tp.bg_input, tp.bg_input_hover, hov));
    p.rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);

    let thumb_rect = Rect::from_min_size(Pos2::new(rect.left() + 7.0, rect.top() + 7.0), Vec2::splat(32.0));
    p.rect_filled(thumb_rect, CornerRadius::same(6), tp.bg_app);

    if let Some(tex) = thumb {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        p.image(tex.id(), thumb_rect.shrink(2.0), uv, Color32::WHITE);
    } else {
        let c = thumb_rect.center();
        let st = Stroke::new(1.4_f32, tp.text_tertiary);
        p.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], st);
        p.line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y + 5.0)], st);
    }

    let text_x = thumb_rect.right() + 10.0;
    if let Some(name) = filename {
        p.text(
            Pos2::new(text_x, rect.center().y - 7.0),
            egui::Align2::LEFT_CENTER,
            name,
            FontId::proportional(12.0),
            tp.text_primary,
        );
        let meta = dims
            .map(|(dw, dh)| format!("{dw}×{dh} px · Click or drop to replace"))
            .unwrap_or_else(|| "Click or drop PNG to replace".into());
        p.text(
            Pos2::new(text_x, rect.center().y + 8.0),
            egui::Align2::LEFT_CENTER,
            meta,
            FontId::monospace(10.0),
            tp.text_tertiary,
        );
    } else {
        p.text(
            Pos2::new(text_x, rect.center().y - 6.0),
            egui::Align2::LEFT_CENTER,
            "Drop PNG image here or click to browse",
            FontId::proportional(12.0),
            tp.text_primary,
        );
        p.text(
            Pos2::new(text_x, rect.center().y + 8.0),
            egui::Align2::LEFT_CENTER,
            "Auto-crops transparent or dark borders",
            FontId::proportional(10.5),
            tp.text_tertiary,
        );
    }

    resp.clicked()
}

/// Solid theme-accent primary CTA button (no gradient).
pub fn primary_button(ui: &mut egui::Ui, id_salt: &str, label: &str, enabled: bool, size: Vec2) -> bool {
    let tp = pal();
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hov = ui
        .ctx()
        .animate_bool_with_time(Id::new(id_salt), enabled && resp.hovered(), ANIM_SECS);
    let fill = if !enabled {
        tp.accent_disabled
    } else if resp.is_pointer_button_down_on() {
        tp.accent_press
    } else {
        lerp_color(tp.accent, tp.accent_hover, hov)
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), fill);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if enabled { Color32::WHITE } else { tp.text_secondary },
    );
    enabled && resp.clicked()
}

/// Matte secondary dark button.
pub fn secondary_button(ui: &mut egui::Ui, id_salt: &str, label: &str, enabled: bool, size: Vec2) -> bool {
    let tp = pal();
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hov = ui
        .ctx()
        .animate_bool_with_time(Id::new(id_salt), enabled && resp.hovered(), ANIM_SECS);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), lerp_color(tp.bg_input, tp.bg_input_hover, hov));
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        if enabled { tp.text_primary } else { tp.text_tertiary },
    );
    enabled && resp.clicked()
}

/// Clean vector gear icon button for the top header Settings toggle (no emoji).
/// Shows a subtle amber notification dot in the top-right corner when `alert_dot` is true.
pub fn icon_gear_button(ui: &mut egui::Ui, id_salt: &str, active: bool, alert_dot: bool) -> bool {
    let tp = pal();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let hov = ui
        .ctx()
        .animate_bool_with_time(Id::new(id_salt), resp.hovered(), ANIM_SECS);
    let act_t = ui
        .ctx()
        .animate_bool_with_time(Id::new(id_salt).with("act"), active, ANIM_SECS);
    let p = ui.painter();
    let bg = if active {
        lerp_color(tp.bg_input, tp.accent, act_t)
    } else {
        lerp_color(tp.bg_input, tp.bg_input_hover, hov)
    };
    p.rect_filled(rect, CornerRadius::same(8), bg);

    let c = rect.center();
    let fg = if active {
        Color32::WHITE
    } else {
        lerp_color(tp.text_secondary, tp.text_primary, hov)
    };
    // Crisp 8-tooth vector gear wheel
    let st = Stroke::new(1.5_f32, fg);
    p.circle_stroke(c, 4.6, st);
    let tooth_st = Stroke::new(1.8_f32, fg);
    for i in 0..8 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_4 + act_t * 0.4;
        let (s, cs) = a.sin_cos();
        p.line_segment(
            [Pos2::new(c.x + cs * 5.2, c.y + s * 5.2), Pos2::new(c.x + cs * 7.2, c.y + s * 7.2)],
            tooth_st,
        );
    }
    if alert_dot && !active {
        p.circle_filled(Pos2::new(rect.right() - 5.5, rect.top() + 5.5), 3.2, crate::theme::STATUS_WARN);
    }
    resp.on_hover_text(if alert_dot {
        "Settings & Troubleshooting (issues detected)"
    } else {
        "Theme, Updates & Troubleshooting"
    })
    .clicked()
}

/// Subtle borderless ghost/text button (for `Restore Vanilla` on far-left footer).
pub fn ghost_danger_button(ui: &mut egui::Ui, id_salt: &str, label: &str, enabled: bool, size: Vec2) -> bool {
    let tp = pal();
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hov = ui
        .ctx()
        .animate_bool_with_time(Id::new(id_salt), enabled && resp.hovered(), ANIM_SECS);
    let p = ui.painter();
    if hov > 0.01 {
        p.rect_filled(
            rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(239, 68, 68, (hov * 24.0) as u8),
        );
    }
    let col = if !enabled {
        tp.text_tertiary
    } else {
        lerp_color(tp.text_secondary, STATUS_ERR, hov)
    };
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, FontId::proportional(12.0), col);
    enabled && resp.clicked()
}

/// Circular color swatch row + native sRGB picker.
pub fn swatch_picker(ui: &mut egui::Ui, label: &str, swatches: &[(&str, [u8; 3]); 6], target: &mut [u8; 3]) {
    let tp = pal();
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5).color(tp.text_secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.color_edit_button_srgb(target);
            ui.add_space(4.0);
            for &(name, rgb) in swatches.iter().rev() {
                let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let selected = *target == rgb;
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                let sel_t = ui.ctx().animate_bool_with_time(Id::new(("sw", label, name)), selected, ANIM_SECS);
                let p = ui.painter();
                if sel_t > 0.02 {
                    p.circle_stroke(
                        r.center(),
                        8.8,
                        Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, (sel_t * 210.0) as u8)),
                    );
                }
                p.circle_filled(r.center(), 6.8, col);
                if resp.on_hover_text(name).clicked() {
                    *target = rgb;
                }
            }
        });
    });
}

/// Clean matte floating status toast pill at top-center.
pub fn paint_toast(ctx: &egui::Context, color: Color32, text: &str, progress: f32) {
    if progress <= 0.01 {
        return;
    }
    let tp = pal();
    let screen = ctx.screen_rect();
    let max_w = (screen.width() - 80.0).min(520.0);
    let galley = ctx.fonts(|f| f.layout(text.to_owned(), FontId::proportional(11.5), tp.text_primary, max_w - 40.0));
    let pill_w = (galley.size().x + 38.0).clamp(160.0, max_w);
    let pill_h = (galley.size().y + 16.0).max(32.0);
    let y = egui::lerp(-38.0..=12.0, progress);
    let rect = Rect::from_center_size(Pos2::new(screen.center().x, y + pill_h * 0.5), Vec2::new(pill_w, pill_h));

    let layer = egui::LayerId::new(egui::Order::Foreground, Id::new("beso_toast"));
    let p = ctx.layer_painter(layer);
    let alpha = (progress * 246.0).round() as u8;
    p.rect_filled(
        rect,
        CornerRadius::same(16),
        Color32::from_rgba_unmultiplied(tp.bg_card.r(), tp.bg_card.g(), tp.bg_card.b(), alpha),
    );
    p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);

    p.circle_filled(
        Pos2::new(rect.left() + 15.0, rect.center().y),
        3.5,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
    );
    p.galley(
        Pos2::new(rect.left() + 26.0, rect.center().y - galley.size().y * 0.5),
        galley,
        tp.text_primary,
    );
}
