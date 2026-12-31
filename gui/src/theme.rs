//! Multi-theme Vice City & matte dark desktop design system for BesoOptics.
//!
//! Includes 4 zero-slop matte themes switchable live in Settings (persisted to disk):
//! - `Vice Sunset` (Default — matches the new BesoOptics Vice City banner & logo)
//! - `Midnight Blue` (Classic iOS matte slate & blue)
//! - `Miami Teal` (Ocean Drive night charcoal & turquoise)
//! - `Graphite` (Stealth tactical carbon & warm amber)

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Pos2, Rect, Stroke};

const INTER_TTF: &[u8] = include_bytes!("../assets/Inter.ttf");
const JETBRAINS_MONO_TTF: &[u8] = include_bytes!("../assets/JetBrainsMono-Regular.ttf");

/// Subtle hairline `rgba(255, 255, 255, 0.06)` -> premultiplied `(15, 15, 15, 15)`.
pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15);

pub const STATUS_OK: Color32 = Color32::from_rgb(52, 199, 89);
pub const STATUS_WARN: Color32 = Color32::from_rgb(245, 158, 11);
pub const STATUS_ERR: Color32 = Color32::from_rgb(239, 68, 68);

/// Transition duration: snappy 130ms ease-out.
pub const ANIM_SECS: f32 = 0.13;

static ACTIVE_THEME: AtomicU8 = AtomicU8::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTheme {
    Obsidian = 0,
    MidnightBlue = 1,
    Graphite = 2,
    MiamiTeal = 3,
    ViceSunset = 4,
}

impl UiTheme {
    pub const ALL: [UiTheme; 5] = [
        UiTheme::Obsidian,
        UiTheme::MidnightBlue,
        UiTheme::Graphite,
        UiTheme::MiamiTeal,
        UiTheme::ViceSunset,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UiTheme::Obsidian => "Obsidian",
            UiTheme::MidnightBlue => "Midnight Blue",
            UiTheme::Graphite => "Graphite",
            UiTheme::MiamiTeal => "Miami Teal",
            UiTheme::ViceSunset => "Vice Sunset",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            UiTheme::Obsidian => "Default · Pure monochrome carbon & crisp white",
            UiTheme::MidnightBlue => "Matte dark slate & restrained blue accent",
            UiTheme::Graphite => "Neutral carbon & subtle warm amber",
            UiTheme::MiamiTeal => "Dark charcoal & muted ocean teal",
            UiTheme::ViceSunset => "Twilight plum & Vice rose accent",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            UiTheme::Obsidian => "obsidian",
            UiTheme::MidnightBlue => "midnight_blue",
            UiTheme::Graphite => "graphite",
            UiTheme::MiamiTeal => "miami_teal",
            UiTheme::ViceSunset => "vice_sunset",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim() {
            "obsidian" => UiTheme::Obsidian,
            "midnight_blue" => UiTheme::MidnightBlue,
            "graphite" => UiTheme::Graphite,
            "miami_teal" => UiTheme::MiamiTeal,
            "vice_sunset" => UiTheme::ViceSunset,
            _ => UiTheme::Obsidian,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => UiTheme::MidnightBlue,
            2 => UiTheme::Graphite,
            3 => UiTheme::MiamiTeal,
            4 => UiTheme::ViceSunset,
            _ => UiTheme::Obsidian,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub bg_app: Color32,
    pub bg_card: Color32,
    pub bg_input: Color32,
    pub bg_input_hover: Color32,
    pub seg_neutral: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub accent: Color32,
    pub accent_fg: Color32,
    pub accent_hover: Color32,
    pub accent_press: Color32,
    pub accent_disabled: Color32,
    /// Optional 3-stop top window ribbon `(left, mid, right)`.
    pub ribbon: Option<(Color32, Color32, Color32)>,
}

impl UiTheme {
    pub fn palette(self) -> ThemePalette {
        match self {
            UiTheme::Obsidian => ThemePalette {
                bg_app: Color32::from_rgb(10, 10, 12),       // #0a0a0c
                bg_card: Color32::from_rgb(17, 17, 20),      // #111114
                bg_input: Color32::from_rgb(26, 26, 31),     // #1a1a1f
                bg_input_hover: Color32::from_rgb(36, 36, 43),
                seg_neutral: Color32::from_rgb(44, 44, 52),
                text_primary: Color32::from_rgb(244, 244, 246),
                text_secondary: Color32::from_rgb(154, 154, 164),
                text_tertiary: Color32::from_rgb(104, 104, 114),
                accent: Color32::from_rgb(236, 236, 240),    // Crisp monochrome white
                accent_fg: Color32::from_rgb(12, 12, 15),    // High-contrast ink on white
                accent_hover: Color32::from_rgb(255, 255, 255),
                accent_press: Color32::from_rgb(208, 208, 216),
                accent_disabled: Color32::from_rgb(56, 56, 64),
                ribbon: None,
            },
            UiTheme::ViceSunset => ThemePalette {
                bg_app: Color32::from_rgb(13, 11, 20),       // #0d0b14
                bg_card: Color32::from_rgb(21, 18, 33),      // #151221
                bg_input: Color32::from_rgb(32, 27, 48),     // #201b30
                bg_input_hover: Color32::from_rgb(43, 36, 64),
                seg_neutral: Color32::from_rgb(49, 41, 72),
                text_primary: Color32::from_rgb(246, 244, 250),
                text_secondary: Color32::from_rgb(162, 154, 182),
                text_tertiary: Color32::from_rgb(112, 103, 132),
                accent: Color32::from_rgb(244, 63, 133),     // #f43f85 Vice Rose
                accent_fg: Color32::WHITE,
                accent_hover: Color32::from_rgb(255, 88, 152),
                accent_press: Color32::from_rgb(219, 46, 114),
                accent_disabled: Color32::from_rgb(76, 34, 58),
                ribbon: Some((
                    Color32::from_rgb(109, 40, 217), // Vice violet
                    Color32::from_rgb(244, 63, 133), // Vice rose
                    Color32::from_rgb(255, 158, 92), // Sunset peach-amber
                )),
            },
            UiTheme::MidnightBlue => ThemePalette {
                bg_app: Color32::from_rgb(11, 12, 16),       // #0b0c10
                bg_card: Color32::from_rgb(19, 21, 26),      // #13151a
                bg_input: Color32::from_rgb(27, 30, 38),     // #1b1e26
                bg_input_hover: Color32::from_rgb(35, 39, 50),
                seg_neutral: Color32::from_rgb(40, 45, 57),
                text_primary: Color32::from_rgb(238, 241, 246),
                text_secondary: Color32::from_rgb(148, 156, 172),
                text_tertiary: Color32::from_rgb(98, 105, 120),
                accent: Color32::from_rgb(59, 130, 246),     // #3b82f6
                accent_fg: Color32::WHITE,
                accent_hover: Color32::from_rgb(76, 144, 252),
                accent_press: Color32::from_rgb(45, 112, 224),
                accent_disabled: Color32::from_rgb(32, 46, 72),
                ribbon: None,
            },
            UiTheme::MiamiTeal => ThemePalette {
                bg_app: Color32::from_rgb(10, 14, 18),
                bg_card: Color32::from_rgb(17, 23, 30),
                bg_input: Color32::from_rgb(25, 34, 44),
                bg_input_hover: Color32::from_rgb(33, 45, 58),
                seg_neutral: Color32::from_rgb(38, 52, 66),
                text_primary: Color32::from_rgb(238, 245, 248),
                text_secondary: Color32::from_rgb(146, 166, 178),
                text_tertiary: Color32::from_rgb(96, 114, 126),
                accent: Color32::from_rgb(14, 178, 196),
                accent_fg: Color32::WHITE,
                accent_hover: Color32::from_rgb(34, 198, 216),
                accent_press: Color32::from_rgb(10, 152, 168),
                accent_disabled: Color32::from_rgb(24, 58, 66),
                ribbon: None,
            },
            UiTheme::Graphite => ThemePalette {
                bg_app: Color32::from_rgb(12, 12, 14),
                bg_card: Color32::from_rgb(20, 20, 24),
                bg_input: Color32::from_rgb(30, 30, 36),
                bg_input_hover: Color32::from_rgb(40, 40, 48),
                seg_neutral: Color32::from_rgb(48, 48, 56),
                text_primary: Color32::from_rgb(242, 242, 245),
                text_secondary: Color32::from_rgb(156, 156, 166),
                text_tertiary: Color32::from_rgb(106, 106, 116),
                accent: Color32::from_rgb(245, 158, 11),
                accent_fg: Color32::from_rgb(14, 14, 16),
                accent_hover: Color32::from_rgb(251, 176, 36),
                accent_press: Color32::from_rgb(217, 136, 6),
                accent_disabled: Color32::from_rgb(72, 54, 24),
                ribbon: None,
            },
        }
    }
}

#[inline]
pub fn current_theme() -> UiTheme {
    UiTheme::from_u8(ACTIVE_THEME.load(Ordering::Relaxed))
}

#[inline]
pub fn pal() -> ThemePalette {
    current_theme().palette()
}

pub fn set_theme(ctx: &egui::Context, theme: UiTheme) {
    ACTIVE_THEME.store(theme as u8, Ordering::Relaxed);
    apply_visuals(ctx);
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("inter_ui".into(), Arc::new(FontData::from_static(INTER_TTF)));
    fonts
        .font_data
        .insert("jb_mono".into(), Arc::new(FontData::from_static(JETBRAINS_MONO_TTF)));

    if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
        fam.insert(0, "inter_ui".into());
    }
    if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
        fam.insert(0, "jb_mono".into());
    }
    ctx.set_fonts(fonts);
}

pub fn apply_visuals(ctx: &egui::Context) {
    let p = pal();
    let mut style = (*ctx.style()).clone();
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.scroll.bar_inner_margin = 4.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.spacing.scroll.floating = true;
    style.spacing.item_spacing = egui::Vec2::new(8.0, 6.0);
    style.animation_time = ANIM_SECS;

    let mut v = egui::Visuals::dark();
    v.panel_fill = p.bg_app;
    v.window_fill = p.bg_card;
    v.extreme_bg_color = p.bg_input;
    v.faint_bg_color = p.bg_card;
    v.override_text_color = Some(p.text_primary);
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    v.widgets.noninteractive.bg_fill = p.bg_card;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.corner_radius = CornerRadius::same(10);

    v.widgets.inactive.bg_fill = p.bg_input;
    v.widgets.inactive.weak_bg_fill = p.bg_input;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    v.widgets.hovered.bg_fill = p.bg_input_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);

    v.widgets.active.bg_fill = p.accent;
    v.widgets.active.bg_stroke = Stroke::NONE;
    v.widgets.active.corner_radius = CornerRadius::same(8);

    v.window_corner_radius = CornerRadius::same(12);
    style.visuals = v;
    ctx.set_style(style);
}

/// Paint a crisp 2px smooth multi-stop sunset accent ribbon along the top edge of `rect` when active.
pub fn paint_top_ribbon(painter: &egui::Painter, rect: Rect) {
    let Some((c0, c1, c2)) = pal().ribbon else {
        return;
    };
    const SEGS: usize = 32;
    let y0 = rect.top();
    let y1 = y0 + 2.0;
    let w = rect.width() / SEGS as f32;
    for i in 0..SEGS {
        let t = (i as f32 + 0.5) / SEGS as f32;
        let col = if t < 0.5 {
            lerp_color(c0, c1, t * 2.0)
        } else {
            lerp_color(c1, c2, (t - 0.5) * 2.0)
        };
        let x0 = rect.left() + i as f32 * w;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x0 + w + 0.5, y1)),
            CornerRadius::ZERO,
            col,
        );
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}
