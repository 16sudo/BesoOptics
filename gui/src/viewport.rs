//! Interactive 3D & 2D Calibrated Optical Viewport for BesoOptics.
//!
//! - Renders real depth-tested 3D procedural optics via `GlOpticRenderer` (`egui_glow` + `glow`)
//! - Smooth camera controls:
//!   - Default view: `1:1 ADS` (`yaw = 0°`, `pitch = 0°`, `zoom = 1.0`)
//!   - Left-click drag (in `3D` mode): smoothly orbit/tilt `±25°` yaw/pitch to inspect housing, glass & parallax
//!   - Right-click drag or `Shift` + drag (or Left-click drag in `2D` mode): position Custom PNG directly
//!   - Scroll wheel: smooth zoom in/out (`0.72x .. 2.40x`)
//!   - Double-click (or top-left `Reset 1:1` pill): smoothly spring back to straight-on `1:1 ADS`
//! - Top-right semi-transparent utility bar: `3D` / `2D` | `Guides` | `Target` | `BC4`
//! - Crisp `1px` `~35%` opacity alignment `Guides` crosshair

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::gl_viewport::{GlOpticRenderer, GlSceneParams};
use crate::mesh3d::Optic3dKind;
use crate::theme::{lerp_color, pal, ANIM_SECS, HAIRLINE};

const MAX_ORBIT_DEG: f32 = 25.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Backdrop {
    Concrete,
    Daylight,
    Sunset,
    Night,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpticModel {
    StiffTipDot,
    EoTechHolo,
    PistolReflex,
    RifleDot01,
}

impl OpticModel {
    pub fn label(self) -> &'static str {
        match self {
            OpticModel::StiffTipDot => "Stiff Tip",
            OpticModel::EoTechHolo => "EOTech",
            OpticModel::PistolReflex => "Pistol Holo",
            OpticModel::RifleDot01 => "Rifle Dot",
        }
    }

    pub fn vanilla_reticle_scale(self) -> f32 {
        match self {
            OpticModel::StiffTipDot => 3.0,  // w_at_optic_dot_02
            OpticModel::EoTechHolo => 3.0,   // w_at_optic_holo_01
            OpticModel::PistolReflex => 5.0, // w_at_pi_optic_holo_01
            OpticModel::RifleDot01 => 2.0,   // w_at_optic_dot_01
        }
    }

    pub fn to_3d_kind(self) -> Optic3dKind {
        match self {
            OpticModel::StiffTipDot => Optic3dKind::StiffTipDot,
            OpticModel::EoTechHolo => Optic3dKind::EoTechHolo,
            OpticModel::PistolReflex => Optic3dKind::PistolReflex,
            OpticModel::RifleDot01 => Optic3dKind::RifleDot01,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScopeMagnification {
    Sniper8x,
    Acog4x,
    Lpvo6x,
}

impl ScopeMagnification {
    pub fn label(self) -> &'static str {
        match self {
            ScopeMagnification::Sniper8x => "8x Sniper",
            ScopeMagnification::Lpvo6x => "1–6x LPVO",
            ScopeMagnification::Acog4x => "4x ACOG",
        }
    }

    pub fn target_scale(self) -> f32 {
        match self {
            ScopeMagnification::Sniper8x => 1.55,
            ScopeMagnification::Lpvo6x => 1.25,
            ScopeMagnification::Acog4x => 0.95,
        }
    }

    pub fn to_3d_kind(self) -> Optic3dKind {
        match self {
            ScopeMagnification::Sniper8x => Optic3dKind::Sniper8x,
            ScopeMagnification::Lpvo6x => Optic3dKind::Lpvo6x,
            ScopeMagnification::Acog4x => Optic3dKind::Acog4x,
        }
    }
}

pub fn projected_reticle_fraction(vanilla_scale: f32, optic_scale: f32) -> f32 {
    let eff = (vanilla_scale / optic_scale.clamp(0.50, 3.00)).clamp(0.75, 12.0);
    1.0 / eff
}

pub struct ViewportToggles {
    pub mode_3d: bool,
    pub show_guides: bool,
    pub show_target: bool,
    pub show_bc4: bool,
    pub sway_enabled: bool,
}

pub struct ViewportCache {
    renderer: Arc<GlOpticRenderer>,
    target_yaw_deg: f32,
    target_pitch_deg: f32,
    anim_yaw_deg: f32,
    anim_pitch_deg: f32,
    target_zoom: f32,
    anim_zoom: f32,
    recoil_pitch_deg: f32,
    recoil_yaw_deg: f32,
    recoil_vel_p: f32,
    recoil_vel_y: f32,
    recoil_zoom_kick: f32,
    muzzle_flash: f32,
    sway_time: f32,
    shot_counter: u32,
}

impl Default for ViewportCache {
    fn default() -> Self {
        Self {
            renderer: GlOpticRenderer::new(),
            target_yaw_deg: 0.0,
            target_pitch_deg: 0.0,
            anim_yaw_deg: 0.0,
            anim_pitch_deg: 0.0,
            target_zoom: 1.0,
            anim_zoom: 1.0,
            recoil_pitch_deg: 0.0,
            recoil_yaw_deg: 0.0,
            recoil_vel_p: 0.0,
            recoil_vel_y: 0.0,
            recoil_zoom_kick: 0.0,
            muzzle_flash: 0.0,
            sway_time: 0.0,
            shot_counter: 0,
        }
    }
}

impl ViewportCache {
    pub fn reset_ads(&mut self) {
        self.target_yaw_deg = 0.0;
        self.target_pitch_deg = 0.0;
        self.target_zoom = 1.0;
    }

    pub fn trigger_test_shot(&mut self) {
        self.shot_counter = self.shot_counter.wrapping_add(1);
        let dir = if self.shot_counter % 2 == 0 { 1.0 } else { -1.0 };
        self.recoil_vel_p += 82.0;
        self.recoil_vel_y += dir * 24.0;
        self.recoil_zoom_kick = -0.06;
        self.muzzle_flash = 1.0;
    }

    fn is_off_ads(&self) -> bool {
        self.anim_yaw_deg.abs() > 0.4 || self.anim_pitch_deg.abs() > 0.4 || (self.anim_zoom - 1.0).abs() > 0.03
    }

    fn step_camera_spring(&mut self, ctx: &egui::Context, mode_3d: bool, sway_enabled: bool) {
        let goal_yaw = if mode_3d { self.target_yaw_deg } else { 0.0 };
        let goal_pitch = if mode_3d { self.target_pitch_deg } else { 0.0 };
        let goal_zoom = self.target_zoom;

        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let k = 1.0 - (-16.0 * dt).exp();
        self.anim_yaw_deg += (goal_yaw - self.anim_yaw_deg) * k;
        self.anim_pitch_deg += (goal_pitch - self.anim_pitch_deg) * k;
        self.anim_zoom += (goal_zoom - self.anim_zoom) * k;

        if sway_enabled {
            self.sway_time += dt;
        }

        // Damped spring integration for recoil kick & 110ms muzzle flash decay
        let stiff = 165.0;
        let damp = 18.0;
        let acc_p = -stiff * self.recoil_pitch_deg - damp * self.recoil_vel_p;
        let acc_y = -stiff * self.recoil_yaw_deg - damp * self.recoil_vel_y;
        self.recoil_vel_p += acc_p * dt;
        self.recoil_vel_y += acc_y * dt;
        self.recoil_pitch_deg = (self.recoil_pitch_deg + self.recoil_vel_p * dt).clamp(-4.0, 9.5);
        self.recoil_yaw_deg = (self.recoil_yaw_deg + self.recoil_vel_y * dt).clamp(-4.0, 4.0);

        self.recoil_zoom_kick *= (-14.0 * dt).exp();
        self.muzzle_flash *= (-22.0 * dt).exp();
        if self.muzzle_flash < 0.004 {
            self.muzzle_flash = 0.0;
        }

        let recoil_active = self.recoil_pitch_deg.abs() > 0.02
            || self.recoil_vel_p.abs() > 0.05
            || self.recoil_yaw_deg.abs() > 0.02
            || self.muzzle_flash > 0.004;

        let settling = (goal_yaw - self.anim_yaw_deg).abs() > 0.02
            || (goal_pitch - self.anim_pitch_deg).abs() > 0.02
            || (goal_zoom - self.anim_zoom).abs() > 0.002;
        if settling || sway_enabled || recoil_active {
            ctx.request_repaint();
        }
    }
}

/// Live camo wrap parameters passed to the GL mesh shader (shared `gl_viewport.rs` interface).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct CamoUniforms {
    pub tex_id: egui::TextureId,
    pub scale: [f32; 2],
    pub rotation_rad: f32,
    pub contrast: f32,
}

fn active_kind_screen_frac(kind: Optic3dKind, procedural_frac: f32) -> f32 {
    if crate::zdr_loader::try_real_optic(kind).is_some() {
        if kind.optical_params().5 { 0.74 } else { 0.46 }
    } else {
        procedural_frac
    }
}

/// Compute square viewport side so the bottom environment switcher ALWAYS fits cleanly without clipping.
fn compute_stage_side(ui: &egui::Ui) -> f32 {
    let max_h = (ui.available_height() - 40.0).max(240.0);
    ui.available_width().min(max_h).clamp(240.0, 520.0)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_holo_stage(
    ui: &mut egui::Ui,
    cache: &mut ViewportCache,
    reticle_tex: Option<&egui::TextureHandle>,
    model: OpticModel,
    backdrop: Backdrop,
    optic_scale: f32,
    holo_brightness: f32,
    toggles: &mut ViewportToggles,
    has_custom_png: bool,
    png_tf: &mut crate::reticle::PngTransform,
) {
    let kind = model.to_3d_kind();
    let (ap_rx, ap_ry, _, _, _, _) = kind.optical_params();
    let desired_screen_frac = (ap_rx.max(ap_ry) * 2.0).clamp(0.36, 0.52);
    let ret_frac = projected_reticle_fraction(model.vanilla_reticle_scale(), optic_scale);

    draw_optic_stage_common(
        ui,
        cache,
        kind,
        model.label(),
        reticle_tex,
        backdrop,
        ret_frac,
        desired_screen_frac,
        true,
        holo_brightness,
        true,
        1.0,
        toggles,
        true,
        has_custom_png,
        png_tf,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_scope_stage(
    ui: &mut egui::Ui,
    cache: &mut ViewportCache,
    reticle_tex: Option<&egui::TextureHandle>,
    scope_mag: ScopeMagnification,
    backdrop: Backdrop,
    clear_glass: bool,
    toggles: &mut ViewportToggles,
    has_custom_png: bool,
    png_tf: &mut crate::reticle::PngTransform,
) {
    // `render_reticle` maps the visible scope eyebox to UV `0.15..0.85` (`70%` of the 2048x2048 texture),
    // so `1.0 / 0.70` maps UV `0.15..0.85` cleanly across `100%` of the 3D scope's inner lens aperture!
    let ret_frac = 1.0 / 0.70;
    draw_optic_stage_common(
        ui,
        cache,
        scope_mag.to_3d_kind(),
        scope_mag.label(),
        reticle_tex,
        backdrop,
        ret_frac,
        0.86,
        false,
        1.0,
        clear_glass,
        scope_mag.target_scale(),
        toggles,
        false,
        has_custom_png,
        png_tf,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_optic_stage_common(
    ui: &mut egui::Ui,
    cache: &mut ViewportCache,
    kind: Optic3dKind,
    sight_label: &str,
    reticle_tex: Option<&egui::TextureHandle>,
    backdrop: Backdrop,
    ret_lens_frac: f32,
    screen_aperture_frac: f32,
    is_holo: bool,
    holo_brightness: f32,
    clear_glass: bool,
    target_scale: f32,
    toggles: &mut ViewportToggles,
    include_bc4: bool,
    has_custom_png: bool,
    png_tf: &mut crate::reticle::PngTransform,
) {
    let side = compute_stage_side(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
    let eff_frac = active_kind_screen_frac(kind, screen_aperture_frac);

    let pill_w = if include_bc4 { 196.0 } else { 150.0 };
    let pill_bar_rect = Rect::from_min_max(
        Pos2::new(rect.right() - pill_w - 8.0, rect.top() + 8.0),
        Pos2::new(rect.right() - 8.0, rect.top() + 32.0),
    );
    let hud_reset_rect = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.top() + 10.0), Vec2::new(170.0, 22.0));
    let action_bar_rect = Rect::from_min_max(
        Pos2::new(rect.right() - 104.0 - 8.0, rect.bottom() - 32.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0),
    );

    let pointer_in_overlay = resp
        .interact_pointer_pos()
        .map(|pos| {
            pill_bar_rect.contains(pos)
                || action_bar_rect.contains(pos)
                || (cache.is_off_ads() && hud_reset_rect.contains(pos))
        })
        .unwrap_or(false);

    if !pointer_in_overlay {
        if resp.double_clicked() {
            cache.reset_ads();
        } else if resp.dragged() {
            let delta = resp.drag_delta();
            let shift_or_secondary =
                ui.input(|i| i.modifiers.shift || i.pointer.secondary_down());
            // In 2D mode (or Shift/Right-drag in 3D mode), dragging moves a Custom PNG directly;
            // in 3D mode, normal left-drag orbits/tilts the 3D optic housing ±25°!
            if has_custom_png && (!toggles.mode_3d || shift_or_secondary) {
                let aperture_px = side * eff_frac * cache.anim_zoom;
                let ret_px = (aperture_px * ret_lens_frac).max(32.0);
                let factor = 1.0 / ret_px;
                png_tf.offset_x = (png_tf.offset_x + delta.x * factor).clamp(-0.5, 0.5);
                png_tf.offset_y = (png_tf.offset_y + delta.y * factor).clamp(-0.5, 0.5);
            } else if toggles.mode_3d {
                cache.target_yaw_deg = (cache.target_yaw_deg - delta.x * 0.17).clamp(-MAX_ORBIT_DEG, MAX_ORBIT_DEG);
                cache.target_pitch_deg = (cache.target_pitch_deg + delta.y * 0.17).clamp(-MAX_ORBIT_DEG, MAX_ORBIT_DEG);
            }
        }

        if resp.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let shift = ui.input(|i| i.modifiers.shift);
                if has_custom_png && shift {
                    let mult = if scroll > 0.0 { 1.06 } else { 1.0 / 1.06 };
                    png_tf.scale = (png_tf.scale * mult).clamp(0.15, 3.0);
                } else {
                    let mult = if scroll > 0.0 { 1.08 } else { 1.0 / 1.08 };
                    cache.target_zoom = (cache.target_zoom * mult).clamp(0.72, 2.40);
                }
            }
        }
    }

    cache.step_camera_spring(ui.ctx(), toggles.mode_3d, toggles.sway_enabled);

    let (sway_yaw, sway_pitch) = if toggles.sway_enabled {
        let t = cache.sway_time;
        ((t * 1.15).sin() * 2.2, (t * 2.30).sin() * 1.3)
    } else {
        (0.0, 0.0)
    };
    let gun_yaw = sway_yaw + cache.recoil_yaw_deg;
    let gun_pitch = sway_pitch + cache.recoil_pitch_deg;
    let eff_zoom = (cache.anim_zoom + cache.recoil_zoom_kick).clamp(0.60, 2.55);

    let ppp = ui.ctx().pixels_per_point();
    let params = GlSceneParams {
        kind,
        backdrop,
        yaw_rad: cache.anim_yaw_deg.to_radians(),
        pitch_rad: cache.anim_pitch_deg.to_radians(),
        gun_yaw_rad: gun_yaw.to_radians(),
        gun_pitch_rad: gun_pitch.to_radians(),
        cam_zoom: eff_zoom,
        reticle_lens_frac: ret_lens_frac,
        reticle_tex_id: reticle_tex.map(|t| t.id()),
        is_holo_emissive: is_holo,
        holo_brightness,
        clear_glass,
        show_target: toggles.show_target,
        target_scale,
        corner_radius_px: 14.0 * ppp,
        muzzle_flash: cache.muzzle_flash,
        aspect: 1.0,
        camo: None,
    };

    let p = ui.painter_at(rect);
    p.add(cache.renderer.paint_callback(rect, params));

    // Crisp 1px ~35% opacity alignment Guides overlay
    if toggles.show_guides {
        let aperture_px = side * eff_frac * cache.anim_zoom;
        let ret_px = (aperture_px * (if is_holo { ret_lens_frac } else { 0.94 })).max(24.0);
        draw_clean_guides(&p, rect.center(), aperture_px * 0.46, ret_px * 0.5);
    }

    p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);

    // Top-left minimal live camera / sight badge (clickable to spring back to 1:1 ADS when tilted or zoomed)
    let _ = sight_label;
    let status_text = if toggles.mode_3d && (cache.anim_yaw_deg.abs() > 0.5 || cache.anim_pitch_deg.abs() > 0.5) {
        format!("{:+.0}° / {:+.0}° · Reset", -cache.anim_yaw_deg, cache.anim_pitch_deg)
    } else if (cache.anim_zoom - 1.0).abs() > 0.03 {
        format!("{:.2}x · Reset", cache.anim_zoom)
    } else if !toggles.mode_3d {
        "2D Align".to_string()
    } else if include_bc4 && toggles.show_bc4 {
        "BC4 128px".to_string()
    } else {
        "1:1 ADS".to_string()
    };

    if paint_hud_pill(ui, &p, Pos2::new(rect.left() + 10.0, rect.top() + 10.0), &status_text, cache.is_off_ads()) {
        cache.reset_ads();
    }

    // Subtle bottom-left interaction hint only when hovering
    if resp.hovered() && !pointer_in_overlay {
        let hint = if !toggles.mode_3d && has_custom_png {
            "Drag to move image · Scroll to zoom · Double-click reset"
        } else if toggles.mode_3d && has_custom_png {
            "Drag to tilt 3D · Right-drag moves image · Scroll to zoom"
        } else if toggles.mode_3d {
            "Drag to tilt 3D · Scroll to zoom · Double-click 1:1 ADS"
        } else {
            "Scroll to zoom · Double-click 1:1 ADS"
        };
        paint_subtle_hint(&p, Pos2::new(rect.left() + 10.0, rect.bottom() - 28.0), hint);
    }

    // Top-right semi-transparent utility pill bar: `3D/2D | Guides | Target | BC4`
    draw_utility_pills(ui, &p, pill_bar_rect, toggles, include_bc4);

    // Bottom-right compact simulation pill: `Sway | Fire`
    if draw_action_pills(ui, &p, action_bar_rect, &mut toggles.sway_enabled) {
        cache.trigger_test_shot();
    }
}

/// Bottom-right compact simulation pill (`Sway` ADS breathing toggle + `Fire` recoil test shot).
fn draw_action_pills(ui: &mut egui::Ui, p: &egui::Painter, bar_rect: Rect, sway: &mut bool) -> bool {
    let tp = pal();
    p.rect_filled(
        bar_rect,
        CornerRadius::same(8),
        Color32::from_rgba_unmultiplied(tp.bg_app.r(), tp.bg_app.g(), tp.bg_app.b(), 204),
    );
    p.rect_stroke(bar_rect, CornerRadius::same(8), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);

    let inner = bar_rect.shrink(2.0);
    let seg_w = inner.width() * 0.5;

    // Left slot: Sway toggle
    let r_sway = Rect::from_min_size(inner.min, Vec2::new(seg_w, inner.height()));
    let resp_sway = ui
        .interact(r_sway, Id::new("vp_act_sway"), Sense::click())
        .on_hover_text("Simulate subtle ADS breathing sway");
    if resp_sway.clicked() {
        *sway = !*sway;
    }
    let t_sway = ui.ctx().animate_bool_with_time(Id::new("vp_act_sway_a"), *sway, ANIM_SECS);
    if t_sway > 0.01 {
        p.rect_filled(
            r_sway.shrink(0.5),
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(tp.accent.r(), tp.accent.g(), tp.accent.b(), (t_sway * 225.0) as u8),
        );
    } else if resp_sway.hovered() {
        p.rect_filled(r_sway.shrink(0.5), CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 18));
    }
    let sway_col = if t_sway > 0.35 {
        lerp_color(tp.text_secondary, tp.accent_fg, t_sway)
    } else if resp_sway.hovered() {
        tp.text_primary
    } else {
        tp.text_secondary
    };
    p.text(r_sway.center(), egui::Align2::CENTER_CENTER, "Sway", FontId::proportional(10.5), sway_col);

    // Right slot: Fire recoil test button
    let r_fire = Rect::from_min_size(Pos2::new(inner.left() + seg_w, inner.top()), Vec2::new(seg_w, inner.height()));
    let resp_fire = ui
        .interact(r_fire, Id::new("vp_act_fire"), Sense::click())
        .on_hover_text("Simulate recoil kick & muzzle flash");
    if resp_fire.is_pointer_button_down_on() {
        p.rect_filled(
            r_fire.shrink(0.5),
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(tp.accent.r(), tp.accent.g(), tp.accent.b(), 235),
        );
    } else if resp_fire.hovered() {
        p.rect_filled(r_fire.shrink(0.5), CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 22));
    }
    let fire_col = if resp_fire.is_pointer_button_down_on() {
        tp.accent_fg
    } else if resp_fire.hovered() {
        tp.text_primary
    } else {
        tp.text_secondary
    };
    p.text(r_fire.center(), egui::Align2::CENTER_CENTER, "Fire", FontId::proportional(10.5), fire_col);

    resp_fire.clicked()
}

/// Top-right semi-transparent utility pill bar (`3D`/`2D` | `Guides` | `Target` | `BC4`).
fn draw_utility_pills(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    bar_rect: Rect,
    toggles: &mut ViewportToggles,
    include_bc4: bool,
) {
    let tp = pal();
    p.rect_filled(
        bar_rect,
        CornerRadius::same(8),
        Color32::from_rgba_unmultiplied(tp.bg_app.r(), tp.bg_app.g(), tp.bg_app.b(), 204),
    );
    p.rect_stroke(bar_rect, CornerRadius::same(8), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);

    let count = if include_bc4 { 4 } else { 3 };
    let inner = bar_rect.shrink(2.0);
    let seg_w = inner.width() / count as f32;

    let slot = |idx: usize, id_key: &str, label: &str, active: &mut bool| {
        let r = Rect::from_min_size(
            Pos2::new(inner.left() + idx as f32 * seg_w, inner.top()),
            Vec2::new(seg_w, inner.height()),
        );
        let resp = ui.interact(r, Id::new(("vp_util_pill", id_key)), Sense::click());
        if resp.clicked() {
            *active = !*active;
        }
        let t = ui
            .ctx()
            .animate_bool_with_time(Id::new(("vp_util_anim", id_key)), *active, ANIM_SECS);
        if t > 0.01 {
            p.rect_filled(
                r.shrink(0.5),
                CornerRadius::same(6),
                Color32::from_rgba_unmultiplied(tp.accent.r(), tp.accent.g(), tp.accent.b(), (t * 225.0) as u8),
            );
        } else if resp.hovered() {
            p.rect_filled(r.shrink(0.5), CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 18));
        }
        let col = if t > 0.35 {
            lerp_color(tp.text_secondary, tp.accent_fg, t)
        } else if resp.hovered() {
            tp.text_primary
        } else {
            tp.text_secondary
        };
        p.text(r.center(), egui::Align2::CENTER_CENTER, label, FontId::proportional(10.5), col);
    };

    let mode_label = if toggles.mode_3d { "3D" } else { "2D" };
    slot(0, "mode_3d", mode_label, &mut toggles.mode_3d);
    slot(1, "guides", "Guides", &mut toggles.show_guides);
    slot(2, "target", "Target", &mut toggles.show_target);
    if include_bc4 {
        slot(3, "bc4", "BC4", &mut toggles.show_bc4);
    }
}

fn paint_hud_pill(ui: &mut egui::Ui, p: &egui::Painter, pos: Pos2, text: &str, clickable: bool) -> bool {
    let tp = pal();
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(10.5), tp.text_primary);
    let r = Rect::from_min_size(pos, Vec2::new(galley.size().x + 14.0, 22.0));
    let resp = ui.interact(r, Id::new("vp_hud_reset_pill"), if clickable { Sense::click() } else { Sense::hover() });
    let fill = if clickable && resp.hovered() {
        Color32::from_rgba_unmultiplied(tp.bg_input.r(), tp.bg_input.g(), tp.bg_input.b(), 236)
    } else {
        Color32::from_rgba_unmultiplied(tp.bg_app.r(), tp.bg_app.g(), tp.bg_app.b(), 196)
    };
    p.rect_filled(r, CornerRadius::same(7), fill);
    p.rect_stroke(r, CornerRadius::same(7), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);
    p.galley(
        Pos2::new(r.left() + 7.0, r.center().y - galley.size().y * 0.5),
        galley,
        tp.text_primary,
    );
    clickable && resp.clicked()
}

fn paint_subtle_hint(p: &egui::Painter, pos: Pos2, text: &str) {
    let tp = pal();
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(10.0), tp.text_secondary);
    let r = Rect::from_min_size(pos, Vec2::new(galley.size().x + 12.0, 18.0));
    p.rect_filled(
        r,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(tp.bg_app.r(), tp.bg_app.g(), tp.bg_app.b(), 176),
    );
    p.galley(
        Pos2::new(r.left() + 6.0, r.center().y - galley.size().y * 0.5),
        galley,
        tp.text_secondary,
    );
}

/// Crisp 1px ~35% opacity alignment crosshair + subtle corner ticks.
fn draw_clean_guides(p: &egui::Painter, center: Pos2, span_r: f32, tile_half: f32) {
    let tp = pal();
    let cx = center.x.floor() + 0.5;
    let cy = center.y.floor() + 0.5;
    let gap = 8.0;
    let line = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(tp.accent.r(), tp.accent.g(), tp.accent.b(), 90));
    for seg in [
        [Pos2::new(cx - span_r, cy), Pos2::new(cx - gap, cy)],
        [Pos2::new(cx + gap, cy), Pos2::new(cx + span_r, cy)],
        [Pos2::new(cx, cy - span_r), Pos2::new(cx, cy - gap)],
        [Pos2::new(cx, cy + gap), Pos2::new(cx, cy + span_r)],
    ] {
        p.line_segment(seg, line);
    }
    p.circle_filled(
        Pos2::new(cx, cy),
        1.25,
        Color32::from_rgba_unmultiplied(tp.accent.r(), tp.accent.g(), tp.accent.b(), 135),
    );

    let b = tile_half;
    let arm = (b * 0.16).clamp(5.0, 12.0);
    let corner_st = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(238, 241, 246, 46));
    for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let bx = (cx + sx * b).floor() + 0.5;
        let by = (cy + sy * b).floor() + 0.5;
        p.line_segment([Pos2::new(bx, by), Pos2::new(bx - sx * arm, by)], corner_st);
        p.line_segment([Pos2::new(bx, by), Pos2::new(bx, by - sy * arm)], corner_st);
    }
}

pub fn hairline_sep(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 8.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(r.left(), r.center().y), Pos2::new(r.right(), r.center().y)],
        Stroke::new(1.0_f32, HAIRLINE),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibrated_projection_matches_gta6_reticle_scale() {
        let vanilla = projected_reticle_fraction(OpticModel::StiffTipDot.vanilla_reticle_scale(), 1.0);
        assert!((vanilla - 1.0 / 3.0).abs() < 1e-4);
        let doubled = projected_reticle_fraction(OpticModel::StiffTipDot.vanilla_reticle_scale(), 2.0);
        assert!((doubled - 2.0 / 3.0).abs() < 1e-4);
        let pistol = projected_reticle_fraction(OpticModel::PistolReflex.vanilla_reticle_scale(), 1.0);
        assert!((pistol - 0.20).abs() < 1e-4);
    }
}
