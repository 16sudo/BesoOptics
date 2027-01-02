#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(warnings)]

mod catalog;
mod dgtex;
mod diagnostics;
mod gl_viewport;
mod holo;
mod i18n;
mod library;
mod logo;
mod mesh3d;
mod reticle;
mod rpf9;
mod sandbox;
mod theme;
mod updater;
mod viewport;
mod widgets;
mod zdr_loader;
#[cfg(windows)]
mod win_dialogs;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use image::{imageops::FilterType, RgbaImage};

use catalog::{build_catalog, CatalogCategory, CatalogItem};
use diagnostics::{
    fix_clean_stale_live_plugins, fix_enable_xinput, install_vise_to_runners, open_folder_in_explorer,
    rollback_vise_xinput, run_diagnostics, CheckSeverity, DiagnosticReport, QuickFix, VISE_RELEASES_URL,
};
use holo::{
    cache_vanilla_wsp_if_valid, find_vanilla_wsp, find_vanilla_wsp_across, patch_weapon_surface_presets,
    render_holo_mask, render_holo_preview, HoloConfig, HoloStyle, ALL_HOLO_FILENAMES, LIVE_PACK_SLOTS,
};
use i18n::{current_lang, set_lang, tr, Lang};
use library::{
    delete_entry as delete_library_entry, library_dir, load_all_entries as load_library_entries,
    save_entry as save_library_entry, LibraryEntry, LibraryFilter, LibraryPayload,
};
use reticle::{auto_crop_transform, load_custom_png, render_reticle, PngTransform, ReticleConfig, ReticleStyle};
use sandbox::{
    draw_symmetry_canvas_widget, render_sandbox_holo_mask, render_sandbox_scope_rgba, ArmsMode, CanvasHistory,
    DrawSymmetry, PadInteractState, PadTool, RingMode, SandboxConfig, SandboxTemplate,
};
use theme::{
    current_theme, lerp_color, paint_top_ribbon, pal, set_theme, UiTheme, ANIM_SECS, HAIRLINE, STATUS_ERR, STATUS_OK,
    STATUS_WARN,
};
use updater::{
    load_auto_update, open_url_in_browser, save_auto_update, spawn_update_check, UpdateStatus,
    CURRENT_VERSION, REPO_ISSUES_URL, REPO_RELEASES_URL,
};
use viewport::{
    draw_holo_stage, draw_scope_stage, hairline_sep, projected_reticle_fraction, Backdrop, OpticModel,
    ScopeMagnification, ViewportCache, ViewportToggles,
};
use widgets::{
    collapsible_section, ghost_danger_button, hairline_slider, ios_switch_row, nav_rail_item, paint_toast,
    png_drop_strip, primary_button, secondary_button, segmented_control, surface_card, swatch_picker,
};

const PREVIEW_SIZE: u32 = 512;
const HOLO_PREVIEW_SIZE: u32 = 256;

const SCOPE_SWATCHES: [(&str, [u8; 3]); 6] = [
    ("Vice Rose", [244, 63, 133]),
    ("Crimson", [238, 28, 28]),
    ("Emerald", [32, 240, 102]),
    ("Cyan", [40, 220, 255]),
    ("Amber", [255, 188, 24]),
    ("Black", [12, 12, 14]),
];

const HOLO_SWATCHES: [(&str, [u8; 3]); 6] = [
    ("Vice Rose", [255, 71, 133]),
    ("Neon Green", [24, 255, 72]),
    ("Crimson Red", [255, 24, 24]),
    ("Cyber Cyan", [20, 232, 255]),
    ("Amber Gold", [255, 192, 24]),
    ("Pure White", [250, 252, 255]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Holo,
    Scope,
    Sandbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavPage {
    Crosshairs,
    Designer,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowseSubTab {
    Featured,
    Saved,
    Scopes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesignerSubTab {
    Lines,
    CenterDot,
    Rings,
    DrawPad,
    CustomPng,
    OpticFit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoloInstallMode {
    AllSights,
    LiveSixPack,
    PickSights,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SandboxTarget {
    RedDots,
    Scopes,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SandboxPreviewOptic {
    Holo,
    Scope,
}

enum WorkerDone {
    Applied { summary: String, elapsed_ms: u128 },
    ViseInstalled { summary: String, elapsed_ms: u128 },
    Exported { path: PathBuf, elapsed_ms: u128 },
    Failed(String),
}

struct ToastState {
    color: Color32,
    text: String,
    created_at: Instant,
    sticky: bool,
}

#[derive(Clone)]
struct DetectedPort {
    name: String,
    path: PathBuf,
}

#[derive(Clone, Copy)]
struct AppSettings {
    theme: UiTheme,
    lang: Lang,
    default_3d: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: UiTheme::Obsidian,
            lang: Lang::En,
            default_3d: true,
        }
    }
}

struct BesoOpticsApp {
    logo_tex: egui::TextureHandle,
    tab: ActiveTab,
    nav_page: NavPage,
    browse_tab: BrowseSubTab,
    designer_tab: DesignerSubTab,
    settings: AppSettings,
    optic_model: OpticModel,
    scope_mag: ScopeMagnification,
    backdrop: Backdrop,
    vp_toggles: ViewportToggles,
    vp_cache: ViewportCache,

    // 3D Sniper & Magnified Scope state
    cfg: ReticleConfig,
    last_rendered_cfg: Option<ReticleConfig>,
    custom_png: Option<RgbaImage>,
    custom_png_name: Option<String>,
    custom_png_thumb: Option<egui::TextureHandle>,
    custom_png_dirty: bool,
    scope_crop_open: bool,
    install_clear_glass: bool,
    install_real_brands: bool,
    preview_tex: Option<egui::TextureHandle>,

    // Holo & Red-Dot state
    holo_cfg: HoloConfig,
    holo_install_mode: HoloInstallMode,
    last_rendered_holo: Option<(HoloConfig, bool)>,
    holo_custom_png: Option<RgbaImage>,
    holo_custom_png_name: Option<String>,
    holo_custom_png_thumb: Option<egui::TextureHandle>,
    holo_custom_png_dirty: bool,
    holo_crop_open: bool,
    holo_preview_tex: Option<egui::TextureHandle>,
    wsp_source_path: Option<PathBuf>,

    // Crosshair Sandbox Creator state
    sandbox_cfg: SandboxConfig,
    sandbox_tpl: SandboxTemplate,
    sandbox_target: SandboxTarget,
    sandbox_preview_kind: SandboxPreviewOptic,
    sandbox_holo_tex: Option<egui::TextureHandle>,
    sandbox_scope_tex: Option<egui::TextureHandle>,
    last_rendered_sandbox: Option<(SandboxConfig, SandboxPreviewOptic, bool)>,
    sandbox_history: CanvasHistory,
    sandbox_pad: PadInteractState,
    sandbox_import_code: String,

    // Crosshair Gallery + Saved Library state
    catalog_items: Vec<CatalogItem>,
    catalog_thumbs: HashMap<String, egui::TextureHandle>,
    catalog_cat: CatalogCategory,
    catalog_search: String,
    selected_catalog_id: Option<String>,
    show_code_import_bar: bool,
    library_dir: PathBuf,
    library_entries: Vec<LibraryEntry>,
    library_thumbs: HashMap<String, egui::TextureHandle>,
    library_filter: LibraryFilter,
    library_name_input: String,

    // Universal Ports & Trainers
    detected_ports: Vec<DetectedPort>,
    apply_all_ports: bool,
    runner_dir: String,
    presets_dir: PathBuf,
    diag_report: DiagnosticReport,
    auto_update: bool,
    update_rx: Option<Receiver<UpdateStatus>>,
    update_status: Option<UpdateStatus>,
    update_toast_dismissed: bool,

    busy: bool,
    worker_rx: Option<Receiver<WorkerDone>>,
    toast: Option<ToastState>,
}

impl BesoOpticsApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = load_app_settings();
        theme::install_fonts(&cc.egui_ctx);
        set_theme(&cc.egui_ctx, settings.theme);
        set_lang(settings.lang);
        let logo_tex = logo::load_header_logo_tex(&cc.egui_ctx);

        let detected_ports = detect_all_runners();
        let all_runner_paths: Vec<PathBuf> = detected_ports.iter().map(|p| p.path.clone()).collect();
        let primary_runner = detected_ports.first().map(|p| p.path.clone());
        let wsp_source_path = find_vanilla_wsp_across(&all_runner_paths);
        if let Some(p) = &wsp_source_path {
            let _ = cache_vanilla_wsp_if_valid(p);
        }
        let runner = primary_runner
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let presets_dir = locate_presets_dir();
        let catalog_items = build_catalog();
        let initial_sandbox_cfg = catalog_items
            .first()
            .map(|c| c.cfg.clone())
            .unwrap_or_else(|| SandboxConfig::from_template(SandboxTemplate::ProCross));
        let initial_catalog_id = catalog_items.first().map(|c| c.id.to_string());
        let lib_dir = library_dir();
        let library_entries = load_library_entries(&lib_dir);
        let diag_report = run_diagnostics(Path::new(&runner), wsp_source_path.as_deref());
        let auto_update = load_auto_update();
        let update_rx = if auto_update { Some(spawn_update_check()) } else { None };
        zdr_loader::preload_real_optics();

        Self {
            logo_tex,
            tab: ActiveTab::Sandbox,
            nav_page: NavPage::Crosshairs,
            browse_tab: BrowseSubTab::Featured,
            designer_tab: DesignerSubTab::Lines,
            settings,
            optic_model: OpticModel::StiffTipDot,
            scope_mag: ScopeMagnification::Sniper8x,
            backdrop: Backdrop::Sunset,
            vp_toggles: ViewportToggles {
                mode_3d: settings.default_3d,
                show_guides: false,
                show_target: false,
                show_bc4: false,
                sway_enabled: false,
            },
            vp_cache: ViewportCache::default(),

            cfg: ReticleConfig::preset(ReticleStyle::MilDot),
            last_rendered_cfg: None,
            custom_png: None,
            custom_png_name: None,
            custom_png_thumb: None,
            custom_png_dirty: false,
            scope_crop_open: false,
            install_clear_glass: true,
            install_real_brands: true,
            preview_tex: None,

            holo_cfg: HoloConfig::preset(HoloStyle::EoTechRing),
            holo_install_mode: HoloInstallMode::AllSights,
            last_rendered_holo: None,
            holo_custom_png: None,
            holo_custom_png_name: None,
            holo_custom_png_thumb: None,
            holo_custom_png_dirty: false,
            holo_crop_open: false,
            holo_preview_tex: None,
            wsp_source_path,

            sandbox_cfg: initial_sandbox_cfg,
            sandbox_tpl: SandboxTemplate::ProCross,
            sandbox_target: SandboxTarget::RedDots,
            sandbox_preview_kind: SandboxPreviewOptic::Holo,
            sandbox_holo_tex: None,
            sandbox_scope_tex: None,
            last_rendered_sandbox: None,
            sandbox_history: CanvasHistory::default(),
            sandbox_pad: PadInteractState::default(),
            sandbox_import_code: String::new(),

            catalog_items,
            catalog_thumbs: HashMap::new(),
            catalog_cat: CatalogCategory::All,
            catalog_search: String::new(),
            selected_catalog_id: initial_catalog_id,
            show_code_import_bar: false,
            library_dir: lib_dir,
            library_entries,
            library_thumbs: HashMap::new(),
            library_filter: LibraryFilter::All,
            library_name_input: String::new(),

            apply_all_ports: detected_ports.len() > 1,
            detected_ports,
            runner_dir: runner,
            presets_dir,
            diag_report,
            auto_update,
            update_rx,
            update_status: None,
            update_toast_dismissed: false,
            busy: false,
            worker_rx: None,
            toast: None,
        }
    }

    fn refresh_diagnostics(&mut self) {
        self.diag_report = run_diagnostics(Path::new(self.runner_dir.trim()), self.wsp_source_path.as_deref());
    }

    fn all_detected_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self.detected_ports.iter().map(|p| p.path.clone()).collect();
        let cur = PathBuf::from(self.runner_dir.trim());
        if !cur.as_os_str().is_empty() && !paths.iter().any(|p| p == &cur) {
            paths.push(cur);
        }
        paths
    }

    fn start_vise_install(&mut self) {
        if self.busy {
            return;
        }
        let targets = self.target_runner_dirs();
        if targets.is_empty() {
            self.set_toast(STATUS_ERR, "Select your GTA VI game folder first.", false);
            return;
        }
        let all_detected = self.all_detected_paths();
        self.busy = true;
        self.set_toast(pal().accent, "Installing VISE (downloading & verifying SHA-256)...", true);
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);
        thread::spawn(move || {
            let t0 = Instant::now();
            match install_vise_to_runners(&targets, &all_detected) {
                Ok(summary) => {
                    let _ = tx.send(WorkerDone::ViseInstalled {
                        summary,
                        elapsed_ms: t0.elapsed().as_millis(),
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerDone::Failed(e));
                }
            }
        });
    }

    fn try_auto_find_zmt(&mut self) -> bool {
        let all = self.all_detected_paths();
        if let Some(found) = find_vanilla_wsp_across(&all) {
            self.wsp_source_path = Some(found);
            self.refresh_diagnostics();
            self.set_toast(STATUS_OK, "Auto-found & cached vanilla weapon_surface_presets.zmt!", false);
            true
        } else {
            false
        }
    }

    fn run_fix_all(&mut self) {
        let runner = PathBuf::from(self.runner_dir.trim());
        let mut notes: Vec<String> = Vec::new();
        let mut need_vise = false;

        for item in self.diag_report.items.clone() {
            match item.fix {
                Some(QuickFix::EnableXinputProxy) => match fix_enable_xinput(&runner) {
                    Ok(_) => notes.push("re-enabled xinput1_4.dll".into()),
                    Err(e) => {
                        self.set_toast(STATUS_ERR, e, false);
                        return;
                    }
                },
                Some(QuickFix::CleanStaleLivePlugin) => match fix_clean_stale_live_plugins(&runner) {
                    Ok(_) => notes.push("cleaned stale live plugins".into()),
                    Err(e) => {
                        self.set_toast(STATUS_ERR, e, false);
                        return;
                    }
                },
                Some(QuickFix::AutoFindZmt) => {
                    if self.try_auto_find_zmt() {
                        notes.push("cached vanilla .zmt".into());
                    }
                }
                Some(QuickFix::InstallVise) => {
                    need_vise = true;
                }
                _ => {}
            }
        }

        self.refresh_diagnostics();
        if need_vise {
            self.start_vise_install();
        } else if !notes.is_empty() {
            self.set_toast(STATUS_OK, format!("Auto-fixed: {}.", notes.join(", ")), false);
        } else {
            self.set_toast(
                STATUS_WARN,
                "No automatic fixes left — pick vanilla .zmt manually if needed.",
                false,
            );
        }
    }

    fn set_toast(&mut self, color: Color32, text: impl Into<String>, sticky: bool) {
        self.toast = Some(ToastState {
            color,
            text: text.into(),
            created_at: Instant::now(),
            sticky,
        });
    }

    fn sync_holo_install_flags(&mut self) {
        if self.holo_cfg.style == HoloStyle::CustomPng && self.holo_install_mode == HoloInstallMode::LiveSixPack {
            self.holo_install_mode = HoloInstallMode::AllSights;
        }
        match self.holo_install_mode {
            HoloInstallMode::AllSights => {
                self.holo_cfg.live_six_shape_pack = false;
                self.holo_cfg.apply_pistol_holo = true;
                self.holo_cfg.apply_rifle_holo = true;
                self.holo_cfg.apply_red_dots = true;
            }
            HoloInstallMode::LiveSixPack => {
                self.holo_cfg.live_six_shape_pack = true;
            }
            HoloInstallMode::PickSights => {
                self.holo_cfg.live_six_shape_pack = false;
            }
        }
    }

    fn target_runner_dirs(&self) -> Vec<PathBuf> {
        let current = PathBuf::from(self.runner_dir.trim());
        if self.apply_all_ports && !self.detected_ports.is_empty() {
            let mut list: Vec<PathBuf> = self.detected_ports.iter().map(|p| p.path.clone()).collect();
            if current.is_dir() && !list.iter().any(|p| p == &current) {
                list.push(current);
            }
            list
        } else if !current.as_os_str().is_empty() && current.is_dir() {
            vec![current]
        } else {
            Vec::new()
        }
    }

    fn refresh_previews_if_needed(&mut self, ctx: &egui::Context) {
        match self.tab {
            ActiveTab::Scope => {
                let changed = self.last_rendered_cfg.as_ref() != Some(&self.cfg)
                    || self.custom_png_dirty
                    || self.preview_tex.is_none();
                if changed {
                    let img = render_reticle(&self.cfg, PREVIEW_SIZE, self.custom_png.as_ref(), false);
                    let color_img = egui::ColorImage::from_rgba_unmultiplied(
                        [PREVIEW_SIZE as usize, PREVIEW_SIZE as usize],
                        img.as_raw(),
                    );
                    match &mut self.preview_tex {
                        Some(tex) => tex.set(color_img, egui::TextureOptions::LINEAR),
                        None => {
                            self.preview_tex =
                                Some(ctx.load_texture("reticle_preview", color_img, egui::TextureOptions::LINEAR));
                        }
                    }
                    self.last_rendered_cfg = Some(self.cfg.clone());
                    self.custom_png_dirty = false;
                }
            }
            ActiveTab::Holo => {
                let bc4_mode = self.vp_toggles.show_bc4;
                let state_key = (self.holo_cfg.clone(), bc4_mode);
                let changed = self.last_rendered_holo.as_ref() != Some(&state_key)
                    || self.holo_custom_png_dirty
                    || self.holo_preview_tex.is_none();
                if changed {
                    let (glow, filter) = if bc4_mode {
                        let raw_128 = render_holo_mask(&self.holo_cfg, 128, self.holo_custom_png.as_ref());
                        let q_128 = dgtex::quantize_preview_bc4(&raw_128);
                        let preview = render_holo_preview(
                            &q_128,
                            self.holo_cfg.color,
                            self.holo_cfg.hot_core,
                            self.holo_cfg.brightness,
                        );
                        (preview, egui::TextureOptions::NEAREST)
                    } else {
                        let mask = render_holo_mask(&self.holo_cfg, HOLO_PREVIEW_SIZE, self.holo_custom_png.as_ref());
                        let preview = render_holo_preview(
                            &mask,
                            self.holo_cfg.color,
                            self.holo_cfg.hot_core,
                            self.holo_cfg.brightness,
                        );
                        (preview, egui::TextureOptions::LINEAR)
                    };
                    let (gw, gh) = glow.dimensions();
                    let color_img =
                        egui::ColorImage::from_rgba_unmultiplied([gw as usize, gh as usize], glow.as_raw());
                    match &mut self.holo_preview_tex {
                        Some(tex) => tex.set(color_img, filter),
                        None => {
                            self.holo_preview_tex = Some(ctx.load_texture("holo_preview", color_img, filter));
                        }
                    }
                    self.last_rendered_holo = Some(state_key);
                    self.holo_custom_png_dirty = false;
                }
            }
            ActiveTab::Sandbox => {
                let bc4_mode = self.vp_toggles.show_bc4;
                let key = (self.sandbox_cfg.clone(), self.sandbox_preview_kind, bc4_mode);
                if self.last_rendered_sandbox.as_ref() != Some(&key)
                    || (self.sandbox_preview_kind == SandboxPreviewOptic::Holo && self.sandbox_holo_tex.is_none())
                    || (self.sandbox_preview_kind == SandboxPreviewOptic::Scope && self.sandbox_scope_tex.is_none())
                {
                    if self.sandbox_preview_kind == SandboxPreviewOptic::Holo {
                        let (glow, filter) = if bc4_mode {
                            let raw_128 = render_sandbox_holo_mask(&self.sandbox_cfg, 128);
                            let q_128 = dgtex::quantize_preview_bc4(&raw_128);
                            (
                                render_holo_preview(&q_128, self.sandbox_cfg.color, true, self.sandbox_cfg.brightness),
                                egui::TextureOptions::NEAREST,
                            )
                        } else {
                            let mask = render_sandbox_holo_mask(&self.sandbox_cfg, HOLO_PREVIEW_SIZE);
                            (
                                render_holo_preview(&mask, self.sandbox_cfg.color, true, self.sandbox_cfg.brightness),
                                egui::TextureOptions::LINEAR,
                            )
                        };
                        let (gw, gh) = glow.dimensions();
                        let ci = egui::ColorImage::from_rgba_unmultiplied([gw as usize, gh as usize], glow.as_raw());
                        match &mut self.sandbox_holo_tex {
                            Some(t) => t.set(ci, filter),
                            None => self.sandbox_holo_tex = Some(ctx.load_texture("sb_holo_prev", ci, filter)),
                        }
                    } else {
                        let rgba = render_sandbox_scope_rgba(&self.sandbox_cfg, PREVIEW_SIZE, false);
                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                            [PREVIEW_SIZE as usize, PREVIEW_SIZE as usize],
                            rgba.as_raw(),
                        );
                        match &mut self.sandbox_scope_tex {
                            Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                            None => {
                                self.sandbox_scope_tex =
                                    Some(ctx.load_texture("sb_scope_prev", ci, egui::TextureOptions::LINEAR));
                            }
                        }
                    }
                    self.last_rendered_sandbox = Some(key);
                }
            }
        }
    }

    fn load_png_from_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        match load_custom_png(&path) {
            Ok(img) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                let thumb_rgba = image::imageops::resize(&img, 64, 64, FilterType::Triangle);
                let thumb_ci = egui::ColorImage::from_rgba_unmultiplied([64, 64], thumb_rgba.as_raw());
                if self.tab == ActiveTab::Scope {
                    self.cfg.png_tf = auto_crop_transform(&img, 0, 0.85);
                    self.custom_png = Some(img);
                    self.custom_png_name = name.clone();
                    self.custom_png_thumb =
                        Some(ctx.load_texture("scope_png_thumb", thumb_ci, egui::TextureOptions::LINEAR));
                    self.cfg.style = ReticleStyle::CustomPng;
                    self.custom_png_dirty = true;
                } else {
                    self.tab = ActiveTab::Holo;
                    self.holo_cfg.png_tf = auto_crop_transform(&img, 0, 0.88);
                    self.holo_custom_png = Some(img);
                    self.holo_custom_png_name = name.clone();
                    self.holo_custom_png_thumb =
                        Some(ctx.load_texture("holo_png_thumb", thumb_ci, egui::TextureOptions::LINEAR));
                    self.holo_cfg.style = HoloStyle::CustomPng;
                    if self.holo_install_mode == HoloInstallMode::LiveSixPack {
                        self.holo_install_mode = HoloInstallMode::AllSights;
                    }
                    self.holo_custom_png_dirty = true;
                }
                self.set_toast(
                    STATUS_OK,
                    format!("Loaded {}", name.unwrap_or_else(|| path.display().to_string())),
                    false,
                );
            }
            Err(e) => self.set_toast(STATUS_ERR, e, false),
        }
    }

    fn start_apply_scope(&mut self) {
        let runners = self.target_runner_dirs();
        if runners.is_empty() {
            self.set_toast(STATUS_ERR, "Select your GTA VI game folder first.", false);
            return;
        }
        if self.cfg.style == ReticleStyle::CustomPng && self.custom_png.is_none() {
            self.set_toast(STATUS_ERR, "Drop or select a PNG image first.", false);
            return;
        }

        let cfg = self.cfg.clone();
        let custom_png = self.custom_png.clone();
        let install_glass = self.install_clear_glass;
        let install_brands = self.install_real_brands;
        let presets_dir = self.presets_dir.clone();

        let (tx, rx) = mpsc::channel();
        self.busy = true;
        self.worker_rx = Some(rx);
        self.set_toast(pal().accent, "Installing reticle to all magnified scopes…", true);

        thread::spawn(move || {
            let t0 = Instant::now();
            let res = (|| -> Result<String, String> {
                let reticle_img = render_reticle(&cfg, 2048, custom_png.as_ref(), true);
                deploy_scope_image_to_runners(&reticle_img, &runners, &presets_dir, install_glass, install_brands)
            })();

            let msg = match res {
                Ok(summary) => WorkerDone::Applied {
                    summary,
                    elapsed_ms: t0.elapsed().as_millis(),
                },
                Err(e) => WorkerDone::Failed(e),
            };
            let _ = tx.send(msg);
        });
    }

    fn start_apply_holo(&mut self) {
        self.sync_holo_install_flags();

        let runners = self.target_runner_dirs();
        if runners.is_empty() {
            self.set_toast(STATUS_ERR, "Select your GTA VI game folder first.", false);
            return;
        }
        if self.holo_cfg.style == HoloStyle::CustomPng && self.holo_custom_png.is_none() {
            self.set_toast(STATUS_ERR, "Drop or select a PNG image first.", false);
            return;
        }
        let targets = self.holo_cfg.selected_targets();
        if !self.holo_cfg.live_six_shape_pack && targets.is_empty() {
            self.set_toast(STATUS_ERR, "Turn on at least one sight group.", false);
            return;
        }

        let cfg = self.holo_cfg.clone();
        let custom_png = self.holo_custom_png.clone();
        let wsp_src = self
            .wsp_source_path
            .clone()
            .or_else(|| runners.iter().find_map(|r| find_vanilla_wsp(r)));

        let (tx, rx) = mpsc::channel();
        self.busy = true;
        self.worker_rx = Some(rx);
        self.set_toast(pal().accent, "Installing red-dot & holo reticles…", true);

        thread::spawn(move || {
            let t0 = Instant::now();
            let res = (|| -> Result<String, String> {
                let mut encoded_files: Vec<(&'static str, Vec<u8>)> = Vec::new();
                if cfg.live_six_shape_pack && cfg.style != HoloStyle::CustomPng {
                    for &(filename, key, style) in LIVE_PACK_SLOTS {
                        let mut slot_cfg = cfg.clone();
                        slot_cfg.style = style;
                        if style == HoloStyle::CleanDot {
                            slot_cfg.dot_size = cfg.dot_size.max(1.2);
                        }
                        let mask = render_holo_mask(&slot_cfg, 128, None);
                        encoded_files.push((filename, dgtex::encode_holo_reticle_dgtex(key, &mask)));
                    }
                } else {
                    let mask = render_holo_mask(&cfg, 128, custom_png.as_ref());
                    for &(filename, key) in &targets {
                        encoded_files.push((filename, dgtex::encode_holo_reticle_dgtex(key, &mask)));
                    }
                }

                deploy_holo_files_to_runners(&encoded_files, &cfg, &runners, wsp_src.as_deref())
            })();

            let msg = match res {
                Ok(summary) => WorkerDone::Applied {
                    summary,
                    elapsed_ms: t0.elapsed().as_millis(),
                },
                Err(e) => WorkerDone::Failed(e),
            };
            let _ = tx.send(msg);
        });
    }

    fn start_apply_sandbox(&mut self) {
        let runners = self.target_runner_dirs();
        if runners.is_empty() {
            self.set_toast(STATUS_ERR, "Select your GTA VI game folder first.", false);
            return;
        }

        let sb = self.sandbox_cfg.clone();
        let target = self.sandbox_target;
        let presets_dir = self.presets_dir.clone();
        let install_glass = self.install_clear_glass;
        let install_brands = self.install_real_brands;
        let wsp_src = self
            .wsp_source_path
            .clone()
            .or_else(|| runners.iter().find_map(|r| find_vanilla_wsp(r)));

        let (tx, rx) = mpsc::channel();
        self.busy = true;
        self.worker_rx = Some(rx);
        self.set_toast(pal().accent, "Encoding custom Sandbox crosshair…", true);

        thread::spawn(move || {
            let t0 = Instant::now();
            let res = (|| -> Result<String, String> {
                let mut parts = Vec::new();
                if matches!(target, SandboxTarget::RedDots | SandboxTarget::Both) {
                    let mask = render_sandbox_holo_mask(&sb, 128);
                    let mut holo_equiv = HoloConfig::preset(HoloStyle::EoTechRing);
                    holo_equiv.color = sb.color;
                    holo_equiv.brightness = sb.brightness;
                    holo_equiv.optic_scale = sb.optic_scale;
                    holo_equiv.live_six_shape_pack = false;
                    let all_targets = holo_equiv.selected_targets();
                    let mut encoded = Vec::with_capacity(all_targets.len());
                    for (filename, key) in all_targets {
                        encoded.push((filename, dgtex::encode_holo_reticle_dgtex(key, &mask)));
                    }
                    let s = deploy_holo_files_to_runners(&encoded, &holo_equiv, &runners, wsp_src.as_deref())?;
                    parts.push(s);
                }
                if matches!(target, SandboxTarget::Scopes | SandboxTarget::Both) {
                    let scope_rgba = render_sandbox_scope_rgba(&sb, 2048, true);
                    let s = deploy_scope_image_to_runners(
                        &scope_rgba,
                        &runners,
                        &presets_dir,
                        install_glass,
                        install_brands,
                    )?;
                    parts.push(s);
                }
                Ok(parts.join(" + "))
            })();

            let msg = match res {
                Ok(summary) => WorkerDone::Applied {
                    summary,
                    elapsed_ms: t0.elapsed().as_millis(),
                },
                Err(e) => WorkerDone::Failed(e),
            };
            let _ = tx.send(msg);
        });
    }

    fn start_export(&mut self, out_path: PathBuf) {
        match self.tab {
            ActiveTab::Scope => {
                if self.cfg.style == ReticleStyle::CustomPng && self.custom_png.is_none() {
                    self.set_toast(STATUS_ERR, "Drop or select a PNG image first.", false);
                    return;
                }
                let cfg = self.cfg.clone();
                let custom_png = self.custom_png.clone();
                let (tx, rx) = mpsc::channel();
                self.busy = true;
                self.worker_rx = Some(rx);
                self.set_toast(pal().accent, "Exporting 2048×2048 BC7 .dgtex…", true);

                thread::spawn(move || {
                    let t0 = Instant::now();
                    let reticle_img = render_reticle(&cfg, 2048, custom_png.as_ref(), true);
                    let msg = match dgtex::write_scope_reticle_dgtex(&reticle_img, &out_path) {
                        Ok(_) => WorkerDone::Exported {
                            path: out_path,
                            elapsed_ms: t0.elapsed().as_millis(),
                        },
                        Err(e) => WorkerDone::Failed(format!("Export failed: {e}")),
                    };
                    let _ = tx.send(msg);
                });
            }
            ActiveTab::Holo => {
                self.sync_holo_install_flags();
                if self.holo_cfg.style == HoloStyle::CustomPng && self.holo_custom_png.is_none() {
                    self.set_toast(STATUS_ERR, "Drop or select a PNG image first.", false);
                    return;
                }
                let cfg = self.holo_cfg.clone();
                let custom_png = self.holo_custom_png.clone();
                let key = cfg
                    .selected_targets()
                    .first()
                    .map(|(_, k)| *k)
                    .unwrap_or(holo::PISTOL_HOLO_TARGETS[0].1);
                let (tx, rx) = mpsc::channel();
                self.busy = true;
                self.worker_rx = Some(rx);
                self.set_toast(pal().accent, "Exporting 128×128 BC4 .dgtex…", true);

                thread::spawn(move || {
                    let t0 = Instant::now();
                    let mask = render_holo_mask(&cfg, 128, custom_png.as_ref());
                    let msg = match dgtex::write_holo_reticle_dgtex(key, &mask, &out_path) {
                        Ok(_) => WorkerDone::Exported {
                            path: out_path,
                            elapsed_ms: t0.elapsed().as_millis(),
                        },
                        Err(e) => WorkerDone::Failed(format!("Export failed: {e}")),
                    };
                    let _ = tx.send(msg);
                });
            }
            ActiveTab::Sandbox => {
                let sb = self.sandbox_cfg.clone();
                let export_scope = self.sandbox_preview_kind == SandboxPreviewOptic::Scope
                    || self.sandbox_target == SandboxTarget::Scopes;
                let (tx, rx) = mpsc::channel();
                self.busy = true;
                self.worker_rx = Some(rx);
                self.set_toast(pal().accent, "Exporting Sandbox .dgtex…", true);

                thread::spawn(move || {
                    let t0 = Instant::now();
                    let res = if export_scope {
                        let rgba = render_sandbox_scope_rgba(&sb, 2048, true);
                        dgtex::write_scope_reticle_dgtex(&rgba, &out_path)
                    } else {
                        let mask = render_sandbox_holo_mask(&sb, 128);
                        dgtex::write_holo_reticle_dgtex(holo::RED_DOT_TARGETS[1].1, &mask, &out_path)
                    };
                    let msg = match res {
                        Ok(_) => WorkerDone::Exported {
                            path: out_path,
                            elapsed_ms: t0.elapsed().as_millis(),
                        },
                        Err(e) => WorkerDone::Failed(format!("Export failed: {e}")),
                    };
                    let _ = tx.send(msg);
                });
            }
        }
    }

    fn restore_vanilla(&mut self) {
        let runners = self.target_runner_dirs();
        let mut removed_any = false;

        for runner in runners {
            let tex_dir = runner.join("mods").join("textures").join("custom-optics");
            let wsp_file = runner
                .join("mods")
                .join("platform")
                .join("data")
                .join("weapon_surface_presets.zmt");
            let live_ini = runner.join("mods").join("custom-optics-live.ini");
            let live_asi = runner.join("plugins").join("CustomOpticsLive.asi");
            let live_scr = runner.join("scripts").join("CustomOpticsLive.asi");
            let live_dll = runner.join("menyooStuff").join("plugins").join("CustomOpticsLive.dll");

            if tex_dir.exists() && fs::remove_dir_all(&tex_dir).is_ok() {
                removed_any = true;
            }
            for p in [wsp_file, live_ini, live_asi, live_scr, live_dll] {
                if p.is_file() && fs::remove_file(&p).is_ok() {
                    removed_any = true;
                }
            }
        }

        if removed_any {
            self.refresh_diagnostics();
            self.set_toast(STATUS_OK, "Restored default GTA VI optics — restart game.", false);
        } else {
            self.set_toast(pal().text_secondary, "Already using default GTA VI optics.", false);
        }
    }

    fn draw_nav_rail(&mut self, ctx: &egui::Context) {
        let tp = pal();
        egui::SidePanel::left("beso_nav_rail")
            .exact_width(184.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(tp.bg_card)
                    .stroke(Stroke::new(1.0_f32, HAIRLINE))
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 12,
                        top: 14,
                        bottom: 12,
                    }),
            )
            .show(ctx, |ui| {
                // Optional 2px top ribbon only for themes that define one (Obsidian has None)
                let top_rect = Rect::from_min_max(
                    Pos2::new(0.0, 0.0),
                    Pos2::new(ctx.screen_rect().width(), 2.0),
                );
                paint_top_ribbon(ui.painter(), top_rect);

                // Compact Brand Header
                ui.horizontal(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                    logo::paint_logo_tex(ui.painter(), logo_rect, &self.logo_tex);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new("BesoOptics").size(14.5).strong().color(tp.text_primary));
                        ui.label(RichText::new(format!("GTA VI · v{CURRENT_VERSION}")).size(10.5).color(tp.text_tertiary));
                    });
                });

                ui.add_space(16.0);
                ui.label(RichText::new("Browse").size(11.0).color(tp.text_tertiary));
                ui.add_space(4.0);

                if nav_rail_item(
                    ui,
                    "nav_crosshairs",
                    tr("Crosshairs"),
                    self.nav_page == NavPage::Crosshairs,
                    None,
                ) {
                    self.nav_page = NavPage::Crosshairs;
                }

                ui.add_space(14.0);
                ui.label(RichText::new("Create").size(11.0).color(tp.text_tertiary));
                ui.add_space(4.0);

                if nav_rail_item(
                    ui,
                    "nav_designer",
                    tr("Designer"),
                    self.nav_page == NavPage::Designer,
                    None,
                ) {
                    self.nav_page = NavPage::Designer;
                    if self.tab == ActiveTab::Scope && self.designer_tab != DesignerSubTab::CustomPng {
                        self.tab = ActiveTab::Sandbox;
                    }
                }

                // Bottom section: Settings, Update pill, Active Port pill
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let diag_dot = if self.diag_report.has_issues() {
                        Some(STATUS_WARN)
                    } else {
                        Some(STATUS_OK)
                    };
                    if nav_rail_item(
                        ui,
                        "nav_settings",
                        tr("Settings & Help"),
                        self.nav_page == NavPage::Settings,
                        diag_dot,
                    ) {
                        if self.nav_page == NavPage::Settings {
                            self.nav_page = NavPage::Crosshairs;
                        } else {
                            self.nav_page = NavPage::Settings;
                            self.refresh_diagnostics();
                        }
                    }

                    ui.add_space(6.0);

                    // Active runner port summary strip
                    let active_port_name = self
                        .detected_ports
                        .iter()
                        .find(|p| p.path == Path::new(self.runner_dir.trim()))
                        .map(|p| p.name.as_str())
                        .unwrap_or(if Path::new(self.runner_dir.trim()).is_dir() {
                            "Custom Folder"
                        } else {
                            "No Port Found"
                        });
                    let installed = self.diag_report.active_dgtex_count;
                    let port_sub = if installed > 0 {
                        format!("{installed} active")
                    } else {
                        tr("Default").into()
                    };
                    let (pr, presp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
                    let pfill = if presp.hovered() { tp.bg_input_hover } else { tp.bg_input };
                    ui.painter().rect_filled(pr, CornerRadius::same(8), pfill);
                    ui.painter().text(
                        Pos2::new(pr.left() + 10.0, pr.center().y - 6.0),
                        egui::Align2::LEFT_CENTER,
                        active_port_name,
                        FontId::proportional(11.5),
                        tp.text_primary,
                    );
                    ui.painter().text(
                        Pos2::new(pr.left() + 10.0, pr.center().y + 7.5),
                        egui::Align2::LEFT_CENTER,
                        &port_sub,
                        FontId::proportional(10.5),
                        tp.text_tertiary,
                    );
                    if presp.on_hover_text("Open Settings & Troubleshooting").clicked() {
                        self.nav_page = NavPage::Settings;
                        self.refresh_diagnostics();
                    }

                    if let Some(UpdateStatus::UpdateAvailable { latest_tag, url, .. }) = self.update_status.clone() {
                        ui.add_space(6.0);
                        if primary_button(
                            ui,
                            "btn_rail_upd",
                            &format!("Update {latest_tag}"),
                            true,
                            Vec2::new(ui.available_width(), 28.0),
                        ) {
                            open_url_in_browser(&url);
                        }
                    }
                });
            });
    }

    fn draw_footer(&mut self, ctx: &egui::Context) {
        let tp = pal();
        egui::TopBottomPanel::bottom("beso_footer")
            .frame(egui::Frame::NONE.fill(tp.bg_card).inner_margin(egui::Margin::symmetric(20, 10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ghost_danger_button(ui, "btn_restore", tr("Reset to Default"), !self.busy, Vec2::new(124.0, 32.0)) {
                        self.restore_vanilla();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let apply_label = if self.busy {
                            tr("Applying…")
                        } else {
                            match self.tab {
                                ActiveTab::Scope => tr("Apply to All Scopes"),
                                ActiveTab::Holo => match self.holo_install_mode {
                                    HoloInstallMode::AllSights => tr("Apply to All Red Dots"),
                                    HoloInstallMode::LiveSixPack => tr("Apply 6-Shape Pack"),
                                    HoloInstallMode::PickSights => tr("Apply Selected Sights"),
                                },
                                ActiveTab::Sandbox => match self.sandbox_target {
                                    SandboxTarget::RedDots => tr("Apply to Red Dots"),
                                    SandboxTarget::Scopes => tr("Apply to All Scopes"),
                                    SandboxTarget::Both => tr("Apply to All Optics"),
                                },
                            }
                        };
                        if primary_button(ui, "btn_apply", apply_label, !self.busy, Vec2::new(168.0, 32.0)) {
                            match self.tab {
                                ActiveTab::Holo => self.start_apply_holo(),
                                ActiveTab::Scope => self.start_apply_scope(),
                                ActiveTab::Sandbox => self.start_apply_sandbox(),
                            }
                        }

                        ui.add_space(6.0);
                        if secondary_button(ui, "btn_export", tr("Export .dgtex"), !self.busy, Vec2::new(112.0, 32.0)) {
                            let default_name = match self.tab {
                                ActiveTab::Scope => "scope_reticle_custom.dgtex",
                                ActiveTab::Holo => "dot_rifle_02.dgtex",
                                ActiveTab::Sandbox => {
                                    if self.sandbox_preview_kind == SandboxPreviewOptic::Scope {
                                        "scope_reticle_sandbox.dgtex"
                                    } else {
                                        "dot_rifle_sandbox.dgtex"
                                    }
                                }
                            };
                            #[cfg(windows)]
                            if let Some(p) = win_dialogs::save_dgtex_file(default_name) {
                                self.start_export(p);
                            }
                        }
                    });
                });
            });
    }

    fn draw_left_column(&mut self, ui: &mut egui::Ui) {
        let tp = pal();
        ui.spacing_mut().item_spacing.y = 6.0;

        let show_as_scope = match self.tab {
            ActiveTab::Holo => false,
            ActiveTab::Scope => true,
            ActiveTab::Sandbox => self.sandbox_preview_kind == SandboxPreviewOptic::Scope,
        };

        if !show_as_scope {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Preview Sight")).size(11.0).color(tp.text_tertiary));
                ui.add_space(4.0);
                segmented_control(
                    ui,
                    "optic_model_seg",
                    &mut self.optic_model,
                    &[
                        (OpticModel::StiffTipDot, "Stiff Tip"),
                        (OpticModel::EoTechHolo, "EOTech"),
                        (OpticModel::PistolReflex, "Pistol"),
                        (OpticModel::RifleDot01, "Rifle Dot"),
                    ],
                    26.0,
                    false,
                );
            });

            if self.tab == ActiveTab::Sandbox {
                let mut dummy_tf = PngTransform::default();
                draw_holo_stage(
                    ui,
                    &mut self.vp_cache,
                    self.sandbox_holo_tex.as_ref(),
                    self.optic_model,
                    self.backdrop,
                    self.sandbox_cfg.optic_scale,
                    self.sandbox_cfg.brightness,
                    &mut self.vp_toggles,
                    false,
                    &mut dummy_tf,
                );
            } else {
                let has_custom_png = self.holo_cfg.style == HoloStyle::CustomPng && self.holo_custom_png.is_some();
                draw_holo_stage(
                    ui,
                    &mut self.vp_cache,
                    self.holo_preview_tex.as_ref(),
                    self.optic_model,
                    self.backdrop,
                    self.holo_cfg.optic_scale,
                    self.holo_cfg.brightness,
                    &mut self.vp_toggles,
                    has_custom_png,
                    &mut self.holo_cfg.png_tf,
                );
            }
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Preview Sight")).size(11.0).color(tp.text_tertiary));
                ui.add_space(4.0);
                segmented_control(
                    ui,
                    "scope_mag_seg",
                    &mut self.scope_mag,
                    &[
                        (ScopeMagnification::Sniper8x, "8x Sniper"),
                        (ScopeMagnification::Lpvo6x, "1–6x LPVO"),
                        (ScopeMagnification::Acog4x, "4x ACOG"),
                    ],
                    26.0,
                    false,
                );
            });

            if self.tab == ActiveTab::Sandbox {
                let mut dummy_tf = PngTransform::default();
                draw_scope_stage(
                    ui,
                    &mut self.vp_cache,
                    self.sandbox_scope_tex.as_ref(),
                    self.scope_mag,
                    self.backdrop,
                    self.install_clear_glass,
                    &mut self.vp_toggles,
                    false,
                    &mut dummy_tf,
                );
            } else {
                let has_custom_png = self.cfg.style == ReticleStyle::CustomPng && self.custom_png.is_some();
                draw_scope_stage(
                    ui,
                    &mut self.vp_cache,
                    self.preview_tex.as_ref(),
                    self.scope_mag,
                    self.backdrop,
                    self.install_clear_glass,
                    &mut self.vp_toggles,
                    has_custom_png,
                    &mut self.cfg.png_tf,
                );
            }
        }

        segmented_control(
            ui,
            "backdrop_seg",
            &mut self.backdrop,
            &[
                (Backdrop::Concrete, tr("Range Bay")),
                (Backdrop::Daylight, tr("Vice Beach")),
                (Backdrop::Sunset, tr("Leonida Sunset")),
                (Backdrop::Night, tr("Night Street")),
            ],
            26.0,
            false,
        );
    }

    fn default_library_save_name(&self) -> String {
        match self.tab {
            ActiveTab::Holo => {
                if self.holo_cfg.style == HoloStyle::CustomPng {
                    self.holo_custom_png_name
                        .as_deref()
                        .and_then(|n| Path::new(n).file_stem().and_then(|s| s.to_str()))
                        .unwrap_or("Custom PNG Dot")
                        .to_string()
                } else {
                    format!("Red Dot · {}", self.holo_cfg.style.label())
                }
            }
            ActiveTab::Scope => {
                if self.cfg.style == ReticleStyle::CustomPng {
                    self.custom_png_name
                        .as_deref()
                        .and_then(|n| Path::new(n).file_stem().and_then(|s| s.to_str()))
                        .unwrap_or("Custom PNG Scope")
                        .to_string()
                } else {
                    format!("Scope · {}", self.cfg.style.label())
                }
            }
            ActiveTab::Sandbox => {
                if self.sandbox_cfg.canvas.iter().any(|&v| v > 0) {
                    "Custom Drawing".to_string()
                } else {
                    format!("Sandbox · {}", self.sandbox_tpl.label())
                }
            }
        }
    }

    fn save_current_to_library(&mut self, ctx: &egui::Context) {
        let name = if self.library_name_input.trim().is_empty() {
            self.default_library_save_name()
        } else {
            self.library_name_input.trim().to_string()
        };

        let (payload, custom_png, thumb_rgba) = match self.tab {
            ActiveTab::Holo => {
                let png_ref = if self.holo_cfg.style == HoloStyle::CustomPng {
                    self.holo_custom_png.as_ref()
                } else {
                    None
                };
                let mask = render_holo_mask(&self.holo_cfg, 128, png_ref);
                let thumb = render_holo_preview(
                    &mask,
                    self.holo_cfg.color,
                    self.holo_cfg.hot_core,
                    self.holo_cfg.brightness,
                );
                (
                    LibraryPayload::Holo {
                        cfg: self.holo_cfg.clone(),
                        custom_png_path: None,
                    },
                    png_ref,
                    thumb,
                )
            }
            ActiveTab::Scope => {
                let png_ref = if self.cfg.style == ReticleStyle::CustomPng {
                    self.custom_png.as_ref()
                } else {
                    None
                };
                let thumb = render_reticle(&self.cfg, 256, png_ref, false);
                (
                    LibraryPayload::Scope {
                        cfg: self.cfg.clone(),
                        custom_png_path: None,
                    },
                    png_ref,
                    thumb,
                )
            }
            ActiveTab::Sandbox => {
                let thumb = render_sandbox_scope_rgba(&self.sandbox_cfg, 256, false);
                (
                    LibraryPayload::Sandbox {
                        cfg: self.sandbox_cfg.clone(),
                    },
                    None,
                    thumb,
                )
            }
        };

        match save_library_entry(&self.library_dir, &name, &payload, custom_png, &thumb_rgba) {
            Ok(entry) => {
                let id = entry.id.clone();
                let saved_name = entry.name.clone();
                self.library_entries.insert(0, entry);
                let small = image::imageops::resize(&thumb_rgba, 96, 96, FilterType::Triangle);
                let ci = egui::ColorImage::from_rgba_unmultiplied([96, 96], small.as_raw());
                let tex = ctx.load_texture(format!("lib_thumb_{id}"), ci, egui::TextureOptions::LINEAR);
                self.library_thumbs.insert(id, tex);
                self.library_name_input.clear();
                self.set_toast(STATUS_OK, format!("Saved \"{saved_name}\" to Library."), false);
            }
            Err(e) => self.set_toast(STATUS_ERR, e, false),
        }
    }

    fn import_png_to_library(&mut self, ctx: &egui::Context, path: PathBuf) {
        match load_custom_png(&path) {
            Ok(img) => {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Custom PNG")
                    .to_string();
                let name = if self.library_name_input.trim().is_empty() {
                    stem.clone()
                } else {
                    self.library_name_input.trim().to_string()
                };
                let mut cfg = HoloConfig::preset(HoloStyle::CustomPng);
                cfg.color = self.holo_cfg.color;
                cfg.png_tf = auto_crop_transform(&img, 18, 0.88);
                let mask = render_holo_mask(&cfg, 128, Some(&img));
                let thumb = render_holo_preview(&mask, cfg.color, cfg.hot_core, cfg.brightness);
                let payload = LibraryPayload::Holo {
                    cfg: cfg.clone(),
                    custom_png_path: None,
                };
                match save_library_entry(&self.library_dir, &name, &payload, Some(&img), &thumb) {
                    Ok(entry) => {
                        let id = entry.id.clone();
                        self.library_entries.insert(0, entry.clone());
                        let small = image::imageops::resize(&thumb, 96, 96, FilterType::Triangle);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([96, 96], small.as_raw());
                        let tex = ctx.load_texture(format!("lib_thumb_{id}"), ci, egui::TextureOptions::LINEAR);
                        self.library_thumbs.insert(id, tex);
                        self.library_name_input.clear();
                        self.load_from_library(ctx, &entry);
                        self.set_toast(STATUS_OK, format!("Imported \"{}\" into Library.", entry.name), false);
                    }
                    Err(e) => self.set_toast(STATUS_ERR, e, false),
                }
            }
            Err(e) => self.set_toast(STATUS_ERR, e, false),
        }
    }

    fn load_from_library(&mut self, ctx: &egui::Context, entry: &LibraryEntry) {
        match &entry.payload {
            LibraryPayload::Holo { cfg, custom_png_path } => {
                self.holo_cfg = cfg.clone();
                if let Some(p) = custom_png_path {
                    if let Ok(img) = load_custom_png(p) {
                        let small = image::imageops::resize(&img, 64, 64, FilterType::Triangle);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([64, 64], small.as_raw());
                        self.holo_custom_png_thumb =
                            Some(ctx.load_texture("holo_png_thumb", ci, egui::TextureOptions::LINEAR));
                        self.holo_custom_png = Some(img);
                        self.holo_custom_png_name = Some(format!("{}.png", entry.name));
                        self.holo_custom_png_dirty = true;
                    }
                }
                self.tab = ActiveTab::Holo;
                self.last_rendered_holo = None;
            }
            LibraryPayload::Scope { cfg, custom_png_path } => {
                self.cfg = cfg.clone();
                if let Some(p) = custom_png_path {
                    if let Ok(img) = load_custom_png(p) {
                        let small = image::imageops::resize(&img, 64, 64, FilterType::Triangle);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([64, 64], small.as_raw());
                        self.custom_png_thumb =
                            Some(ctx.load_texture("scope_png_thumb", ci, egui::TextureOptions::LINEAR));
                        self.custom_png = Some(img);
                        self.custom_png_name = Some(format!("{}.png", entry.name));
                        self.custom_png_dirty = true;
                    }
                }
                self.tab = ActiveTab::Scope;
                self.last_rendered_cfg = None;
            }
            LibraryPayload::Sandbox { cfg } => {
                self.sandbox_history.push(&self.sandbox_cfg.canvas);
                self.sandbox_cfg = cfg.clone();
                self.tab = ActiveTab::Sandbox;
                self.last_rendered_sandbox = None;
            }
        }
        self.set_toast(STATUS_OK, format!("Loaded \"{}\" into 3D viewport.", entry.name), false);
    }

    fn draw_preview_sidebar(&mut self, ui: &mut egui::Ui) {
        let tp = pal();
        egui::ScrollArea::vertical()
            .id_salt("right_preview_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.draw_left_column(ui);
                ui.add_space(10.0);

                // Compact Install Target selector right under the 3D preview
                surface_card(ui, tr("Apply To"), None, |ui| {
                    if self.tab == ActiveTab::Sandbox {
                        if segmented_control(
                            ui,
                            "prev_sb_target",
                            &mut self.sandbox_target,
                            &[
                                (SandboxTarget::RedDots, "Red Dots"),
                                (SandboxTarget::Scopes, "Scopes"),
                                (SandboxTarget::Both, "Both"),
                            ],
                            24.0,
                            false,
                        ) {
                            match self.sandbox_target {
                                SandboxTarget::RedDots => self.sandbox_preview_kind = SandboxPreviewOptic::Holo,
                                SandboxTarget::Scopes => self.sandbox_preview_kind = SandboxPreviewOptic::Scope,
                                SandboxTarget::Both => {}
                            }
                        }
                    } else if self.tab == ActiveTab::Holo {
                        let mut pick_custom = self.holo_install_mode != HoloInstallMode::AllSights;
                        if segmented_control(
                            ui,
                            "prev_holo_target",
                            &mut pick_custom,
                            &[(false, tr("All Red Dots")), (true, tr("Choose Sights"))],
                            24.0,
                            false,
                        ) {
                            self.holo_install_mode = if pick_custom {
                                HoloInstallMode::PickSights
                            } else {
                                HoloInstallMode::AllSights
                            };
                        }
                        self.sync_holo_install_flags();
                    } else {
                        ui.label(
                            RichText::new("Applies to all magnified scopes (Sniper, Marksman, ACOG & LPVO).")
                                .size(10.5)
                                .color(tp.text_tertiary),
                        );
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 6.0) * 0.5;
                        if self.nav_page == NavPage::Crosshairs {
                            if secondary_button(ui, "prev_open_des", "Customize", true, Vec2::new(w, 26.0)) {
                                self.nav_page = NavPage::Designer;
                                if self.tab == ActiveTab::Holo && self.holo_cfg.style == HoloStyle::CustomPng {
                                    self.designer_tab = DesignerSubTab::CustomPng;
                                } else if self.tab == ActiveTab::Scope {
                                    self.tab = ActiveTab::Sandbox;
                                    self.designer_tab = DesignerSubTab::Lines;
                                }
                            }
                        } else if secondary_button(ui, "prev_back_gal", tr("Crosshairs"), true, Vec2::new(w, 26.0)) {
                            self.nav_page = NavPage::Crosshairs;
                        }
                        if secondary_button(ui, "prev_save_btn", tr("Saved"), true, Vec2::new(w, 26.0)) {
                            let ctx = ui.ctx().clone();
                            self.save_current_to_library(&ctx);
                        }
                    });
                });
            });
    }

    fn draw_crosshairs_page(&mut self, ui: &mut egui::Ui) {
        let tp = pal();

        // Top underline tab bar: Featured | Saved (N) | Scopes   ...   [Code] [Import PNG]
        let saved_label = format!("{} ({})", tr("Saved"), self.library_entries.len());
        let mut trigger_import_png = false;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if underline_tab(ui, "btab_feat", tr("Featured"), self.browse_tab == BrowseSubTab::Featured) {
                self.browse_tab = BrowseSubTab::Featured;
                if self.tab == ActiveTab::Scope {
                    self.tab = ActiveTab::Sandbox;
                }
            }
            if underline_tab(ui, "btab_saved", &saved_label, self.browse_tab == BrowseSubTab::Saved) {
                self.browse_tab = BrowseSubTab::Saved;
            }
            if underline_tab(ui, "btab_scopes", tr("Scopes"), self.browse_tab == BrowseSubTab::Scopes) {
                self.browse_tab = BrowseSubTab::Scopes;
                self.tab = ActiveTab::Scope;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "top_imp_png", tr("Import Image"), true, Vec2::new(108.0, 26.0)) {
                    trigger_import_png = true;
                }
                if secondary_button(ui, "top_imp_code", "Share Code", true, Vec2::new(88.0, 26.0)) {
                    self.show_code_import_bar = !self.show_code_import_bar;
                }
            });
        });
        hairline_sep(ui);

        if trigger_import_png {
            #[cfg(windows)]
            if let Some(p) = win_dialogs::pick_png_file() {
                let ctx = ui.ctx().clone();
                self.import_png_to_library(&ctx, p);
                self.browse_tab = BrowseSubTab::Saved;
            }
        }

        if self.show_code_import_bar {
            egui::Frame::NONE
                .fill(tp.bg_card)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let edit = egui::TextEdit::singleline(&mut self.sandbox_import_code)
                            .desired_width((ui.available_width() - 160.0).max(120.0))
                            .hint_text("Paste BESO1-... share code");
                        ui.add(edit);
                        if primary_button(ui, "bar_imp_go", "Load Code", true, Vec2::new(78.0, 24.0)) {
                            match SandboxConfig::decode_share_code(&self.sandbox_import_code) {
                                Ok(cfg) => {
                                    self.sandbox_history.push(&self.sandbox_cfg.canvas);
                                    self.sandbox_cfg = cfg;
                                    self.tab = ActiveTab::Sandbox;
                                    self.sandbox_import_code.clear();
                                    self.show_code_import_bar = false;
                                    self.set_toast(STATUS_OK, "Loaded crosshair share code.", false);
                                }
                                Err(e) => self.set_toast(STATUS_ERR, e, false),
                            }
                        }
                        if secondary_button(ui, "bar_copy_go", "Copy Mine", true, Vec2::new(72.0, 24.0)) {
                            let code = self.sandbox_cfg.encode_share_code();
                            ui.ctx().copy_text(code);
                            self.set_toast(STATUS_OK, "Copied BESO1 share code.", false);
                        }
                    });
                });
            ui.add_space(8.0);
        }

        match self.browse_tab {
            BrowseSubTab::Featured => self.draw_featured_grid(ui),
            BrowseSubTab::Saved => self.draw_saved_grid(ui),
            BrowseSubTab::Scopes => self.draw_scope_inspector(ui),
        }
    }

    fn draw_featured_grid(&mut self, ui: &mut egui::Ui) {
        let tp = pal();

        // Category pills + Search bar
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for cat in CatalogCategory::ALL {
                let active = self.catalog_cat == cat;
                let g = ui.painter().layout_no_wrap(cat.label().into(), FontId::proportional(11.5), Color32::WHITE);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 20.0, 26.0), Sense::click());
                let fill = if active {
                    tp.accent
                } else if resp.hovered() {
                    tp.bg_input_hover
                } else {
                    tp.bg_card
                };
                ui.painter().rect_filled(r, CornerRadius::same(7), fill);
                if !active {
                    ui.painter().rect_stroke(r, CornerRadius::same(7), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);
                }
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    cat.label(),
                    FontId::proportional(11.5),
                    if active { tp.accent_fg } else { tp.text_secondary },
                );
                if resp.clicked() {
                    self.catalog_cat = cat;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.catalog_search)
                        .desired_width(146.0)
                        .hint_text("Search crosshairs…"),
                );
            });
        });

        ui.add_space(10.0);

        // Lazily render 96x96 thumbnails for catalog items
        let ctx = ui.ctx().clone();
        for item in &self.catalog_items {
            if !self.catalog_thumbs.contains_key(item.id) {
                let rgba = render_sandbox_scope_rgba(&item.cfg, 96, false);
                let ci = egui::ColorImage::from_rgba_unmultiplied([96, 96], rgba.as_raw());
                let tex = ctx.load_texture(format!("cat_thumb_{}", item.id), ci, egui::TextureOptions::LINEAR);
                self.catalog_thumbs.insert(item.id.to_string(), tex);
            }
        }

        let q = self.catalog_search.trim().to_ascii_lowercase();
        let visible_indices: Vec<usize> = self
            .catalog_items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                (self.catalog_cat == CatalogCategory::All || item.category == self.catalog_cat)
                    && (q.is_empty() || item.name.to_ascii_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();

        let avail_w = ui.available_width().max(320.0);
        let cols = ((avail_w / 142.0).floor() as usize).clamp(2, 5);
        let gap = 10.0_f32;
        let tile_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let tile_h = 114.0_f32;

        let mut picked_idx: Option<usize> = None;
        let mut bookmark_idx: Option<usize> = None;

        for row in visible_indices.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &idx in row {
                    let item = &self.catalog_items[idx];
                    let is_selected = self.selected_catalog_id.as_deref() == Some(item.id) && self.tab == ActiveTab::Sandbox;
                    let is_saved = self.library_entries.iter().any(|e| e.name.eq_ignore_ascii_case(item.name));

                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                    let bm_rect = Rect::from_min_size(Pos2::new(rect.right() - 28.0, rect.top() + 6.0), Vec2::splat(22.0));
                    let bm_resp = ui.interact(bm_rect, Id::new(format!("cat_bm_{}", item.id)), Sense::click());

                    let p = ui.painter();
                    let bg = if resp.hovered() && !bm_resp.hovered() {
                        tp.bg_input_hover
                    } else {
                        tp.bg_card
                    };
                    p.rect_filled(rect, CornerRadius::same(10), bg);
                    let stroke = if is_selected {
                        Stroke::new(1.5_f32, tp.accent)
                    } else {
                        Stroke::new(1.0_f32, HAIRLINE)
                    };
                    p.rect_stroke(rect, CornerRadius::same(10), stroke, StrokeKind::Inside);

                    // Centered reticle thumbnail
                    if let Some(tex) = self.catalog_thumbs.get(item.id) {
                        let img_r = Rect::from_center_size(Pos2::new(rect.center().x, rect.center().y - 8.0), Vec2::splat(68.0));
                        p.image(tex.id(), img_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }

                    // Bottom name label
                    p.text(
                        Pos2::new(rect.center().x, rect.bottom() - 13.0),
                        egui::Align2::CENTER_CENTER,
                        item.name,
                        FontId::proportional(11.0),
                        if is_selected { tp.text_primary } else { tp.text_secondary },
                    );

                    // Top-right bookmark star button
                    let bm_bg = if bm_resp.hovered() {
                        tp.bg_input
                    } else {
                        Color32::TRANSPARENT
                    };
                    p.rect_filled(bm_rect, CornerRadius::same(5), bm_bg);
                    p.text(
                        bm_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        if is_saved { "★" } else { "☆" },
                        FontId::proportional(13.0),
                        if is_saved { tp.accent } else { tp.text_tertiary },
                    );

                    if bm_resp.clicked() {
                        bookmark_idx = Some(idx);
                    } else if resp.clicked() {
                        picked_idx = Some(idx);
                    }
                }
            });
            ui.add_space(gap);
        }

        if let Some(idx) = picked_idx {
            let item = &self.catalog_items[idx];
            self.sandbox_cfg = item.cfg.clone();
            self.selected_catalog_id = Some(item.id.to_string());
            self.library_name_input = item.name.to_string();
            self.tab = ActiveTab::Sandbox;
            self.last_rendered_sandbox = None;
        }
        if let Some(idx) = bookmark_idx {
            let item = self.catalog_items[idx].clone();
            if let Some(existing_id) = self
                .library_entries
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(item.name))
                .map(|e| e.id.clone())
            {
                if delete_library_entry(&self.library_dir, &existing_id).is_ok() {
                    self.library_entries.retain(|e| e.id != existing_id);
                    self.library_thumbs.remove(&existing_id);
                    self.set_toast(tp.accent, format!("Removed \"{}\" from Saved.", item.name), false);
                }
            } else {
                let thumb = render_sandbox_scope_rgba(&item.cfg, 128, false);
                let payload = LibraryPayload::Sandbox { cfg: item.cfg };
                match save_library_entry(&self.library_dir, item.name, &payload, None, &thumb) {
                    Ok(entry) => {
                        let id = entry.id.clone();
                        self.library_entries.insert(0, entry);
                        let small = image::imageops::resize(&thumb, 96, 96, FilterType::Triangle);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([96, 96], small.as_raw());
                        let tex = ui
                            .ctx()
                            .load_texture(format!("lib_thumb_{id}"), ci, egui::TextureOptions::LINEAR);
                        self.library_thumbs.insert(id, tex);
                        self.set_toast(STATUS_OK, format!("Saved \"{}\" to Saved tab.", item.name), false);
                    }
                    Err(e) => self.set_toast(STATUS_ERR, e, false),
                }
            }
        }
    }

    fn draw_saved_grid(&mut self, ui: &mut egui::Ui) {
        let tp = pal();

        // Top action row: compact filter pills on left, Save Current & Folder cleanly on right
        let mut trigger_save_cur = false;
        let mut open_lib_folder = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for (flt, label) in [
                (LibraryFilter::All, "All"),
                (LibraryFilter::Holo, "PNG / Dots"),
                (LibraryFilter::Scope, "Scopes"),
                (LibraryFilter::Sandbox, "Designer"),
            ] {
                let active = self.library_filter == flt;
                let g = ui
                    .painter()
                    .layout_no_wrap(label.into(), FontId::proportional(11.5), Color32::WHITE);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 18.0, 26.0), Sense::click());
                let fill = if active {
                    tp.accent
                } else if resp.hovered() {
                    tp.bg_input_hover
                } else {
                    tp.bg_card
                };
                ui.painter().rect_filled(r, CornerRadius::same(7), fill);
                if !active {
                    ui.painter()
                        .rect_stroke(r, CornerRadius::same(7), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);
                }
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(11.5),
                    if active { tp.accent_fg } else { tp.text_secondary },
                );
                if resp.clicked() {
                    self.library_filter = flt;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "saved_open_dir", "Folder", true, Vec2::new(62.0, 26.0)) {
                    open_lib_folder = true;
                }
                if primary_button(ui, "saved_save_cur", "+ Save Current", true, Vec2::new(112.0, 26.0)) {
                    trigger_save_cur = true;
                }
            });
        });
        ui.add_space(10.0);

        if trigger_save_cur {
            let ctx = ui.ctx().clone();
            self.save_current_to_library(&ctx);
        }
        if open_lib_folder {
            let _ = fs::create_dir_all(&self.library_dir);
            open_folder_in_explorer(&self.library_dir);
        }

        // Lazily load missing thumbnails from disk
        let ctx_ref = ui.ctx().clone();
        for entry in &self.library_entries {
            if !self.library_thumbs.contains_key(&entry.id) && entry.thumb_path.is_file() {
                if let Ok(img) = load_custom_png(&entry.thumb_path) {
                    let (w, h) = img.dimensions();
                    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
                    let tex = ctx_ref.load_texture(format!("lib_thumb_{}", entry.id), ci, egui::TextureOptions::LINEAR);
                    self.library_thumbs.insert(entry.id.clone(), tex);
                }
            }
        }

        let filtered: Vec<LibraryEntry> = self
            .library_entries
            .iter()
            .filter(|e| e.payload.matches_filter(self.library_filter))
            .cloned()
            .collect();

        if filtered.is_empty() {
            surface_card(ui, "No Saved Crosshairs Yet", None, |ui| {
                ui.label(
                    RichText::new(
                        "Click the ☆ star on any Featured crosshair, save a creation from Designer, or click Import Image above.",
                    )
                    .size(11.5)
                    .color(tp.text_tertiary),
                );
            });
            return;
        }

        let avail_w = ui.available_width().max(320.0);
        let cols = ((avail_w / 148.0).floor() as usize).clamp(2, 5);
        let gap = 10.0_f32;
        let tile_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let tile_h = 124.0_f32;

        let mut load_entry: Option<LibraryEntry> = None;
        let mut delete_id: Option<String> = None;

        for row in filtered.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for entry in row {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                    let del_rect = Rect::from_min_size(Pos2::new(rect.right() - 26.0, rect.top() + 6.0), Vec2::splat(20.0));
                    let del_resp = ui.interact(del_rect, Id::new(format!("sav_del_{}", entry.id)), Sense::click());

                    let p = ui.painter();
                    let bg = if resp.hovered() && !del_resp.hovered() {
                        tp.bg_input_hover
                    } else {
                        tp.bg_card
                    };
                    p.rect_filled(rect, CornerRadius::same(10), bg);
                    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, HAIRLINE), StrokeKind::Inside);

                    if let Some(tex) = self.library_thumbs.get(&entry.id) {
                        let img_r = Rect::from_center_size(Pos2::new(rect.center().x, rect.center().y - 12.0), Vec2::splat(66.0));
                        p.image(tex.id(), img_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }

                    p.text(
                        Pos2::new(rect.center().x, rect.bottom() - 24.0),
                        egui::Align2::CENTER_CENTER,
                        &entry.name,
                        FontId::proportional(11.5),
                        tp.text_primary,
                    );
                    p.text(
                        Pos2::new(rect.center().x, rect.bottom() - 10.0),
                        egui::Align2::CENTER_CENTER,
                        entry.payload.kind_badge(),
                        FontId::proportional(10.0),
                        tp.text_tertiary,
                    );

                    if del_resp.hovered() || resp.hovered() {
                        p.rect_filled(
                            del_rect,
                            CornerRadius::same(5),
                            if del_resp.hovered() {
                                Color32::from_rgba_unmultiplied(239, 68, 68, 45)
                            } else {
                                Color32::TRANSPARENT
                            },
                        );
                        p.text(
                            del_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "×",
                            FontId::proportional(13.0),
                            if del_resp.hovered() { STATUS_ERR } else { tp.text_tertiary },
                        );
                    }

                    if del_resp.clicked() {
                        delete_id = Some(entry.id.clone());
                    } else if resp.clicked() {
                        load_entry = Some(entry.clone());
                    }
                }
            });
            ui.add_space(gap);
        }

        if let Some(entry) = load_entry {
            let ctx = ui.ctx().clone();
            self.load_from_library(&ctx, &entry);
            self.selected_catalog_id = None;
        }
        if let Some(id) = delete_id {
            match delete_library_entry(&self.library_dir, &id) {
                Ok(()) => {
                    self.library_entries.retain(|e| e.id != id);
                    self.library_thumbs.remove(&id);
                    self.set_toast(tp.accent, "Removed from Saved.", false);
                }
                Err(e) => self.set_toast(STATUS_ERR, e, false),
            }
        }
    }

    fn draw_designer_page(&mut self, ui: &mut egui::Ui) {
        let tp = pal();

        // Studio top bar: Name + Save + Copy Code + Import PNG + Clear
        let mut trigger_save = false;
        let mut trigger_imp_png = false;
        ui.horizontal(|ui| {
            let name_hint = self.default_library_save_name();
            ui.add(
                egui::TextEdit::singleline(&mut self.library_name_input)
                    .desired_width((ui.available_width() - 270.0).max(120.0))
                    .hint_text(format!("Crosshair name ({name_hint})")),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "des_imp_png", "PNG", true, Vec2::new(50.0, 26.0)) {
                    trigger_imp_png = true;
                }
                if secondary_button(ui, "des_copy_code", "Share", true, Vec2::new(62.0, 26.0)) {
                    let code = self.sandbox_cfg.encode_share_code();
                    ui.ctx().copy_text(code);
                    self.set_toast(STATUS_OK, "Copied BESO1 share code to clipboard.", false);
                }
                if primary_button(ui, "des_save_btn", "Save", true, Vec2::new(68.0, 26.0)) {
                    trigger_save = true;
                }
            });
        });

        if trigger_save {
            let ctx = ui.ctx().clone();
            self.save_current_to_library(&ctx);
        }
        if trigger_imp_png {
            #[cfg(windows)]
            if let Some(p) = win_dialogs::pick_png_file() {
                let ctx = ui.ctx().clone();
                self.tab = ActiveTab::Holo;
                self.designer_tab = DesignerSubTab::CustomPng;
                self.load_png_from_path(&ctx, p);
            }
        }

        ui.add_space(6.0);

        // Horizontal Studio Category Tabs (Crosshair X-inspired, tailored to GTA VI optics)
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (tab, label) in [
                (DesignerSubTab::Lines, "Lines"),
                (DesignerSubTab::CenterDot, "Center Dot"),
                (DesignerSubTab::Rings, "Ring & Arcs"),
                (DesignerSubTab::DrawPad, "Draw Pad"),
                (DesignerSubTab::CustomPng, "Custom PNG"),
                (DesignerSubTab::OpticFit, "Optic Fit"),
            ] {
                if underline_tab(ui, &format!("dtab_{label}"), label, self.designer_tab == tab) {
                    self.designer_tab = tab;
                    if tab == DesignerSubTab::CustomPng {
                        self.tab = ActiveTab::Holo;
                        self.holo_cfg.style = HoloStyle::CustomPng;
                    } else if tab != DesignerSubTab::OpticFit && self.tab != ActiveTab::Sandbox {
                        self.tab = ActiveTab::Sandbox;
                    }
                }
            }
        });
        hairline_sep(ui);
        ui.add_space(6.0);

        match self.designer_tab {
            DesignerSubTab::Lines => {
                surface_card(ui, "Lines & Color", None, |ui| {
                    swatch_picker(ui, tr("Color"), &HOLO_SWATCHES, &mut self.sandbox_cfg.color);
                    hairline_sep(ui);
                    ui.label(RichText::new("Arm Style").size(11.5).color(tp.text_secondary));
                    ui.add_space(3.0);
                    segmented_control(
                        ui,
                        "des_arms_mode",
                        &mut self.sandbox_cfg.arms_mode,
                        &[
                            (ArmsMode::Off, "Off"),
                            (ArmsMode::Cross4, "+ Cross"),
                            (ArmsMode::TPost, "T-Post"),
                            (ArmsMode::DiagonalX, "X-Diag"),
                        ],
                        26.0,
                        false,
                    );
                    if self.sandbox_cfg.arms_mode != ArmsMode::Off {
                        ui.add_space(8.0);
                        hairline_slider(ui, "des_arm_l", "Length", &mut self.sandbox_cfg.arm_length, 14.0, 4.0..=46.0, "px");
                        ui.add_space(5.0);
                        hairline_slider(ui, "des_arm_g", "Center Gap", &mut self.sandbox_cfg.arm_gap, 5.0, 0.0..=28.0, "px");
                        ui.add_space(5.0);
                        hairline_slider(ui, "des_arm_w", "Thickness", &mut self.sandbox_cfg.arm_thickness, 1.8, 0.7..=5.0, "px");
                        ui.add_space(5.0);
                        ios_switch_row(ui, "des_arm_tap", "Tapered Tips", None, &mut self.sandbox_cfg.arm_taper);
                    }
                });
            }
            DesignerSubTab::CenterDot => {
                surface_card(ui, "Center Dot & Chevron", None, |ui| {
                    ios_switch_row(ui, "des_dot_on", "Enable Center Dot", None, &mut self.sandbox_cfg.dot_enabled);
                    if self.sandbox_cfg.dot_enabled {
                        ui.add_space(5.0);
                        ios_switch_row(ui, "des_dot_hol", "Hollow Ring Style", None, &mut self.sandbox_cfg.dot_hollow);
                        ui.add_space(5.0);
                        hairline_slider(ui, "des_dot_r", "Radius", &mut self.sandbox_cfg.dot_radius, 2.4, 1.0..=16.0, "px");
                        if self.sandbox_cfg.dot_hollow {
                            ui.add_space(5.0);
                            hairline_slider(ui, "des_dot_t", "Ring Width", &mut self.sandbox_cfg.dot_thickness, 1.5, 0.8..=4.5, "px");
                        }
                    }
                    hairline_sep(ui);
                    ios_switch_row(ui, "des_chev_on", "Center Chevron (^)", None, &mut self.sandbox_cfg.chevron_enabled);
                    if self.sandbox_cfg.chevron_enabled {
                        ui.add_space(5.0);
                        hairline_slider(ui, "des_chev_s", "Chevron Size", &mut self.sandbox_cfg.chevron_size, 13.0, 5.0..=24.0, "px");
                        ui.add_space(5.0);
                        hairline_slider(ui, "des_chev_w", "Chevron Width", &mut self.sandbox_cfg.chevron_thickness, 1.9, 0.8..=4.5, "px");
                    }
                    hairline_sep(ui);
                    let mut bdc_f = self.sandbox_cfg.bdc_dots as f32;
                    if hairline_slider(ui, "des_bdc_n", "Bullet Drop Dots (BDC)", &mut bdc_f, 0.0, 0.0..=5.0, "") {
                        self.sandbox_cfg.bdc_dots = bdc_f.round().clamp(0.0, 5.0) as u8;
                    }
                    if self.sandbox_cfg.bdc_dots > 0 {
                        ui.add_space(5.0);
                        hairline_slider(ui, "des_bdc_sp", "Drop Spacing", &mut self.sandbox_cfg.bdc_spacing, 7.5, 5.0..=14.0, "px");
                    }
                });
            }
            DesignerSubTab::Rings => {
                surface_card(ui, "Outer Ring & Holo Brackets", None, |ui| {
                    segmented_control(
                        ui,
                        "des_ring_mode",
                        &mut self.sandbox_cfg.ring_mode,
                        &[
                            (RingMode::Off, "Off"),
                            (RingMode::FullCircle, "Circle"),
                            (RingMode::QuadArcs, "4 Arcs"),
                            (RingMode::CornerBox, "Box"),
                        ],
                        26.0,
                        false,
                    );
                    if self.sandbox_cfg.ring_mode != RingMode::Off {
                        ui.add_space(8.0);
                        hairline_slider(ui, "des_ring_r", "Ring Radius", &mut self.sandbox_cfg.ring_radius, 25.0, 10.0..=48.0, "px");
                        ui.add_space(5.0);
                        hairline_slider(ui, "des_ring_w", "Ring Width", &mut self.sandbox_cfg.ring_thickness, 1.7, 0.7..=4.5, "px");
                        if self.sandbox_cfg.ring_mode == RingMode::QuadArcs {
                            ui.add_space(5.0);
                            hairline_slider(ui, "des_ring_g", "Arc Gap", &mut self.sandbox_cfg.ring_gap_deg, 28.0, 10.0..=54.0, "°");
                        }
                    }
                });
            }
            DesignerSubTab::DrawPad => {
                surface_card(ui, "Freehand Symmetry Pad", Some("Ctrl+Z Undo · Shift=Snap"), |ui| {
                    segmented_control(
                        ui,
                        "des_sym_mode",
                        &mut self.sandbox_cfg.symmetry,
                        &[
                            (DrawSymmetry::FourWay, "4-Way"),
                            (DrawSymmetry::Horizontal, "Mirror X"),
                            (DrawSymmetry::EightWay, "8-Way"),
                            (DrawSymmetry::Freehand, "Free"),
                        ],
                        24.0,
                        false,
                    );
                    ui.add_space(5.0);
                    segmented_control(
                        ui,
                        "des_pad_tool",
                        &mut self.sandbox_cfg.tool,
                        &[
                            (PadTool::Brush, "Brush"),
                            (PadTool::Line, "Line"),
                            (PadTool::Ring, "Ring"),
                            (PadTool::Eraser, "Eraser"),
                        ],
                        25.0,
                        false,
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if secondary_button(ui, "des_undo", "Undo", self.sandbox_history.can_undo(), Vec2::new(62.0, 24.0)) {
                            self.sandbox_history.undo(&mut self.sandbox_cfg.canvas);
                        }
                        if secondary_button(ui, "des_redo", "Redo", self.sandbox_history.can_redo(), Vec2::new(62.0, 24.0)) {
                            self.sandbox_history.redo(&mut self.sandbox_cfg.canvas);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if secondary_button(ui, "des_clear_pad", "Clear Pad", true, Vec2::new(80.0, 24.0)) {
                                self.sandbox_history.push(&self.sandbox_cfg.canvas);
                                self.sandbox_cfg.clear_canvas();
                            }
                        });
                    });
                    ui.add_space(5.0);
                    hairline_slider(ui, "des_brush_r", "Brush Size", &mut self.sandbox_cfg.brush_radius, 1.5, 0.7..=4.2, "px");
                    ui.add_space(8.0);
                    draw_symmetry_canvas_widget(ui, &mut self.sandbox_cfg, &mut self.sandbox_history, &mut self.sandbox_pad);
                });
            }
            DesignerSubTab::CustomPng => {
                let png_name = self.holo_custom_png_name.clone();
                let png_dims = self.holo_custom_png.as_ref().map(|i| i.dimensions());
                let mut pick_clicked = false;
                surface_card(ui, "Custom PNG Image", None, |ui| {
                    if png_drop_strip(
                        ui,
                        "des_drop_strip",
                        self.holo_custom_png_thumb.as_ref(),
                        png_name.as_deref(),
                        png_dims,
                    ) {
                        pick_clicked = true;
                    }
                    if self.holo_custom_png.is_some() {
                        ui.add_space(8.0);
                        swatch_picker(ui, tr("Color"), &HOLO_SWATCHES, &mut self.holo_cfg.color);
                        ui.add_space(6.0);
                        draw_png_transform_section(
                            ui,
                            "des_png",
                            &mut self.holo_cfg.png_tf,
                            self.holo_custom_png.as_ref(),
                            0.88,
                            &mut self.holo_crop_open,
                        );
                    }
                });
                if pick_clicked {
                    #[cfg(windows)]
                    if let Some(path) = win_dialogs::pick_png_file() {
                        let ctx = ui.ctx().clone();
                        self.load_png_from_path(&ctx, path);
                    }
                }
            }
            DesignerSubTab::OpticFit => {
                let is_holo = self.tab == ActiveTab::Holo;
                let cur_scale = if is_holo {
                    self.holo_cfg.optic_scale
                } else {
                    self.sandbox_cfg.optic_scale
                };
                let proj_pct = (projected_reticle_fraction(self.optic_model.vanilla_reticle_scale(), cur_scale) * 100.0)
                    .round() as i32;
                let badge = format!("{proj_pct}% of lens");
                let mut auto_zmt = false;
                let mut pick_zmt = false;
                surface_card(ui, "In-Game Optic Scale & Glow", Some(&badge), |ui| {
                    if is_holo {
                        hairline_slider(
                            ui,
                            "des_opt_scale",
                            tr("Size Inside Sight"),
                            &mut self.holo_cfg.optic_scale,
                            1.00,
                            0.50..=3.00,
                            "x",
                        );
                        ui.add_space(6.0);
                        hairline_slider(
                            ui,
                            "des_opt_bright",
                            tr("Glow Brightness"),
                            &mut self.holo_cfg.brightness,
                            1.15,
                            0.40..=2.00,
                            "x",
                        );
                        ui.add_space(6.0);
                        ios_switch_row(ui, "des_hot_core", tr("Bright Center Core"), None, &mut self.holo_cfg.hot_core);
                    } else {
                        hairline_slider(
                            ui,
                            "des_opt_scale",
                            tr("Size Inside Sight"),
                            &mut self.sandbox_cfg.optic_scale,
                            1.00,
                            0.50..=3.00,
                            "x",
                        );
                        ui.add_space(6.0);
                        hairline_slider(
                            ui,
                            "des_opt_bright",
                            tr("Glow Brightness"),
                            &mut self.sandbox_cfg.brightness,
                            1.15,
                            0.40..=2.00,
                            "x",
                        );
                        ui.add_space(6.0);
                        ios_switch_row(
                            ui,
                            "des_dark_out",
                            "Dark Scope Outline",
                            Some("Crisp dark border so bright reticles stay visible against daytime sky"),
                            &mut self.sandbox_cfg.dark_outline,
                        );
                    }
                    if self.wsp_source_path.is_none() {
                        hairline_sep(ui);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Needs vanilla weapon_surface_presets.zmt for color & size")
                                    .size(10.5)
                                    .color(STATUS_WARN),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if secondary_button(ui, "des_zmt_br", tr("Browse"), true, Vec2::new(66.0, 24.0)) {
                                    pick_zmt = true;
                                }
                                if primary_button(ui, "des_zmt_auto", "You Do It", !self.busy, Vec2::new(78.0, 24.0)) {
                                    auto_zmt = true;
                                }
                            });
                        });
                    }
                });
                if auto_zmt && !self.try_auto_find_zmt() {
                    pick_zmt = true;
                }
                if pick_zmt {
                    #[cfg(windows)]
                    if let Some(p) = win_dialogs::pick_zmt_file() {
                        if let Some(cached) = cache_vanilla_wsp_if_valid(&p) {
                            self.wsp_source_path = Some(cached);
                            self.refresh_diagnostics();
                            self.set_toast(STATUS_OK, "Verified & cached vanilla .zmt globally.", false);
                        } else {
                            self.set_toast(STATUS_ERR, "Invalid .zmt — failed PSIN hash check.", false);
                        }
                    }
                }

                ui.add_space(8.0);
                surface_card(ui, "Starter Templates", None, |ui| {
                    style_chip_grid(
                        ui,
                        "des_tpls",
                        &SandboxTemplate::ALL,
                        self.sandbox_tpl,
                        SandboxTemplate::label,
                        |tpl| {
                            let prev_col = self.sandbox_cfg.color;
                            self.sandbox_tpl = tpl;
                            self.sandbox_cfg = SandboxConfig::from_template(tpl);
                            if tpl == SandboxTemplate::BlankDraw {
                                self.sandbox_cfg.color = prev_col;
                                self.designer_tab = DesignerSubTab::DrawPad;
                            }
                            self.tab = ActiveTab::Sandbox;
                        },
                    );
                });
            }
        }
    }

    fn draw_settings_inspector(&mut self, ui: &mut egui::Ui) {
        let tp = pal();

        // Game Port selector dropdown (shows all detected ports + allows switching right in Settings)
        let port_count_badge = if self.detected_ports.is_empty() {
            "None detected".to_string()
        } else {
            format!("{} detected", self.detected_ports.len())
        };
        let mut selected_port_path: Option<PathBuf> = None;
        let mut trigger_rescan_ports = false;
        let mut trigger_browse_port = false;

        surface_card(ui, tr("Game Folder"), Some(&port_count_badge), |ui| {
            let cur_path = Path::new(self.runner_dir.trim());
            let selected_label = self
                .detected_ports
                .iter()
                .find(|p| p.path == cur_path)
                .map(|p| {
                    let cnt = installed_dgtex_count(&p.path);
                    if cnt > 0 {
                        format!("{} ({cnt} active)", p.name)
                    } else {
                        p.name.clone()
                    }
                })
                .unwrap_or_else(|| {
                    if self.runner_dir.trim().is_empty() {
                        "Select GTA VI port…".to_string()
                    } else {
                        cur_path
                            .file_name()
                            .map(|s| format!("Custom: {}", s.to_string_lossy()))
                            .unwrap_or_else(|| "Custom folder".to_string())
                    }
                });

            egui::ComboBox::from_id_salt("settings_port_combo")
                .width(ui.available_width())
                .selected_text(RichText::new(&selected_label).size(12.0).color(tp.text_primary))
                .show_ui(ui, |ui| {
                    if self.detected_ports.is_empty() {
                        ui.label(
                            RichText::new("No ports detected automatically — use Browse below.")
                                .size(11.0)
                                .color(tp.text_tertiary),
                        );
                    }
                    for port in &self.detected_ports {
                        let is_cur = port.path == cur_path;
                        let cnt = installed_dgtex_count(&port.path);
                        let row_txt = if cnt > 0 {
                            format!("{}  ·  {cnt} active", port.name)
                        } else {
                            port.name.clone()
                        };
                        if ui.selectable_label(is_cur, row_txt).clicked() && !is_cur {
                            selected_port_path = Some(port.path.clone());
                        }
                    }
                });

            if !self.runner_dir.trim().is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(self.runner_dir.trim())
                        .size(10.0)
                        .family(egui::FontFamily::Monospace)
                        .color(tp.text_tertiary),
                );
            }

            if self.detected_ports.len() > 1 {
                ui.add_space(6.0);
                ios_switch_row(
                    ui,
                    "settings_apply_all_ports",
                    &format!("Apply to all {} detected ports", self.detected_ports.len()),
                    None,
                    &mut self.apply_all_ports,
                );
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if secondary_button(ui, "settings_port_browse", tr("Browse"), true, Vec2::new(82.0, 25.0)) {
                    trigger_browse_port = true;
                }
                if secondary_button(ui, "settings_port_rescan", "Rescan Ports", true, Vec2::new(98.0, 25.0)) {
                    trigger_rescan_ports = true;
                }
            });
        });

        if let Some(new_path) = selected_port_path {
            if self.wsp_source_path.is_none() {
                self.wsp_source_path = find_vanilla_wsp(&new_path);
            }
            self.runner_dir = new_path.to_string_lossy().into_owned();
            self.refresh_diagnostics();
        }
        if trigger_rescan_ports {
            self.detected_ports = detect_all_runners();
            if self.runner_dir.trim().is_empty() {
                if let Some(first) = self.detected_ports.first() {
                    self.runner_dir = first.path.to_string_lossy().into_owned();
                }
            }
            self.refresh_diagnostics();
            self.set_toast(
                tp.accent,
                format!("Found {} GTA VI port(s).", self.detected_ports.len()),
                false,
            );
        }
        if trigger_browse_port {
            #[cfg(windows)]
            if let Some(dir) = win_dialogs::pick_runner_folder() {
                if self.wsp_source_path.is_none() {
                    self.wsp_source_path = find_vanilla_wsp(&dir);
                }
                self.runner_dir = dir.to_string_lossy().into_owned();
                self.refresh_diagnostics();
            }
        }

        ui.add_space(8.0);

        surface_card(ui, tr("Language"), Some(current_lang().label()), |ui| {
            style_chip_grid(ui, "settings_lang", &Lang::ALL, current_lang(), Lang::label, |lang| {
                self.settings.lang = lang;
                set_lang(lang);
                save_app_settings(&self.settings);
            });
        });

        ui.add_space(8.0);

        surface_card(ui, tr("Theme & Appearance"), Some(current_theme().label()), |ui| {
            ui.label(
                RichText::new("Pick a visual theme. Saved automatically across launches.")
                    .size(11.0)
                    .color(tp.text_tertiary),
            );
            ui.add_space(6.0);

            for theme_opt in UiTheme::ALL {
                let active = current_theme() == theme_opt;
                let opt_pal = theme_opt.palette();
                let w = ui.available_width();
                let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 44.0), Sense::click());
                let hov = resp.hovered();
                let p = ui.painter();
                let fill = if active {
                    lerp_color(tp.bg_input, tp.accent, 0.22)
                } else if hov {
                    tp.bg_input_hover
                } else {
                    tp.bg_input
                };
                p.rect_filled(r, CornerRadius::same(9), fill);
                if active {
                    p.rect_stroke(r, CornerRadius::same(9), Stroke::new(1.5_f32, tp.accent), StrokeKind::Inside);
                }

                // Live mini palette swatch preview circles (surface + accent)
                let sw_c = Pos2::new(r.left() + 18.0, r.center().y);
                p.circle_filled(sw_c, 9.5, opt_pal.bg_app);
                p.circle_stroke(sw_c, 9.5, Stroke::new(1.0_f32, HAIRLINE));
                p.circle_filled(Pos2::new(sw_c.x + 8.0, sw_c.y), 7.5, opt_pal.accent);

                p.text(
                    Pos2::new(r.left() + 40.0, r.center().y - 7.0),
                    egui::Align2::LEFT_CENTER,
                    theme_opt.label(),
                    FontId::proportional(12.0),
                    tp.text_primary,
                );
                p.text(
                    Pos2::new(r.left() + 40.0, r.center().y + 8.0),
                    egui::Align2::LEFT_CENTER,
                    theme_opt.subtitle(),
                    FontId::proportional(10.5),
                    tp.text_tertiary,
                );

                if resp.clicked() && !active {
                    self.settings.theme = theme_opt;
                    set_theme(ui.ctx(), theme_opt);
                    save_app_settings(&self.settings);
                }
                ui.add_space(4.0);
            }
        });

        ui.add_space(8.0);

        surface_card(ui, tr("Viewport Preferences"), None, |ui| {
            if ios_switch_row(
                ui,
                "pref_default_3d",
                "Start Viewport in 3D Mode",
                Some("Off opens flat 2D alignment view on startup"),
                &mut self.settings.default_3d,
            ) {
                self.vp_toggles.mode_3d = self.settings.default_3d;
                save_app_settings(&self.settings);
            }
        });

        ui.add_space(8.0);

        // Built-in Troubleshooting & Health Diagnostics card
        let diag_badge = if self.diag_report.has_issues() {
            "Action Needed"
        } else {
            "All Checks OK"
        };
        let mut pending_fix: Option<QuickFix> = None;
        let mut trigger_fix_all = false;
        let mut trigger_recheck = false;
        let mut trigger_copy_report = false;
        let mut trigger_open_mods = false;
        let mut trigger_open_vise_manual = false;
        let mut trigger_rollback_xinput = false;

        surface_card(ui, tr("Troubleshooting & Health Check"), Some(diag_badge), |ui| {
            let row_w = ui.available_width();
            for (idx, item) in self.diag_report.items.iter().enumerate() {
                let dot_col = match item.severity {
                    CheckSeverity::Ok => STATUS_OK,
                    CheckSeverity::Warn => STATUS_WARN,
                    CheckSeverity::Error => STATUS_ERR,
                };
                let text_max_w = if item.fix.is_some() {
                    (row_w - 108.0).max(120.0)
                } else {
                    (row_w - 22.0).max(120.0)
                };
                ui.horizontal(|ui| {
                    let (dr, _) = ui.allocate_exact_size(Vec2::new(10.0, 16.0), Sense::hover());
                    ui.painter().circle_filled(dr.center(), 3.6, dot_col);
                    ui.allocate_ui(Vec2::new(text_max_w, 0.0), |ui| {
                        ui.set_max_width(text_max_w);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(&item.title).size(11.5).strong().color(tp.text_primary));
                            ui.label(RichText::new(&item.detail).size(10.5).color(tp.text_tertiary));
                        });
                    });
                    if let Some(fix) = item.fix {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let btn_lbl = match fix {
                                QuickFix::InstallVise
                                | QuickFix::EnableXinputProxy
                                | QuickFix::CleanStaleLivePlugin
                                | QuickFix::AutoFindZmt => "You Do It",
                                QuickFix::SelectZmtFile => "Select .zmt",
                            };
                            let enabled = !self.busy;
                            let clicked = if matches!(fix, QuickFix::InstallVise) {
                                primary_button(ui, &format!("diag_fix_{idx}"), btn_lbl, enabled, Vec2::new(82.0, 24.0))
                            } else {
                                secondary_button(ui, &format!("diag_fix_{idx}"), btn_lbl, enabled, Vec2::new(82.0, 24.0))
                            };
                            if clicked {
                                pending_fix = Some(fix);
                            }
                        });
                    }
                });
                ui.add_space(4.0);
            }

            hairline_sep(ui);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                if self.diag_report.has_auto_fixes()
                    && primary_button(ui, "diag_fix_all", "Fix All (You Do It)", !self.busy, Vec2::new(124.0, 25.0))
                {
                    trigger_fix_all = true;
                }
                if secondary_button(ui, "diag_recheck", "Re-check", true, Vec2::new(72.0, 25.0)) {
                    trigger_recheck = true;
                }
                if secondary_button(ui, "diag_open_mods", "Mods Folder", true, Vec2::new(92.0, 25.0)) {
                    trigger_open_mods = true;
                }
                if secondary_button(ui, "diag_copy", "Copy Report", true, Vec2::new(86.0, 25.0)) {
                    trigger_copy_report = true;
                }
                if secondary_button(ui, "diag_vise_manual", "Manual VISE DL", true, Vec2::new(104.0, 25.0)) {
                    trigger_open_vise_manual = true;
                }
                if self.diag_report.has_xinput_backup
                    && secondary_button(ui, "diag_rollback", "Rollback xinput", !self.busy, Vec2::new(106.0, 25.0))
                {
                    trigger_rollback_xinput = true;
                }
            });

            ui.add_space(6.0);
            egui::CollapsingHeader::new(
                RichText::new("Troubleshooting & Fallbacks Guide")
                    .size(11.0)
                    .strong()
                    .color(tp.text_secondary),
            )
            .id_salt("diag_troubleshoot_guide")
            .default_open(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (q, a) in [
                    (
                        "Reticles don't show in-game",
                        "Click 'You Do It' to install VISE, then restart GTA VI. Check that xinput1_4.dll isn't renamed .off or quarantined by Windows Security.",
                    ),
                    (
                        "Shapes work, but red-dot color/size stays default",
                        "Needs vise-vfs.asi (included in You Do It) + a cached vanilla weapon_surface_presets.zmt.",
                    ),
                    (
                        "Offline or GitHub blocked during You Do It",
                        "BesoOptics automatically clones VISE from any other healthy port (e.g. VODKA Continued -> Darner). If none exist, use 'Manual VISE DL' to grab the zip.",
                    ),
                    (
                        "Game won't boot after installing VISE",
                        "Click 'Rollback xinput' above to restore xinput1_4.dll.pre-vise.bak, or add an exclusion for your runner folder in Windows Security.",
                    ),
                    (
                        "Running Darner + Kerosene / other mods",
                        "You Do It preserves your existing ViceHook.dll, vise.ini, and Kerosene files automatically.",
                    ),
                ] {
                    ui.label(RichText::new(format!("• {q}")).size(10.5).strong().color(tp.text_primary));
                    ui.label(RichText::new(format!("  {a}")).size(10.0).color(tp.text_tertiary));
                }
            });
        });

        if trigger_fix_all {
            self.run_fix_all();
        }
        if let Some(fix) = pending_fix {
            let runner = PathBuf::from(self.runner_dir.trim());
            match fix {
                QuickFix::InstallVise => {
                    self.start_vise_install();
                }
                QuickFix::EnableXinputProxy => match fix_enable_xinput(&runner) {
                    Ok(m) => self.set_toast(STATUS_OK, m, false),
                    Err(e) => self.set_toast(STATUS_ERR, e, false),
                },
                QuickFix::CleanStaleLivePlugin => match fix_clean_stale_live_plugins(&runner) {
                    Ok(m) => self.set_toast(STATUS_OK, m, false),
                    Err(e) => self.set_toast(STATUS_ERR, e, false),
                },
                QuickFix::AutoFindZmt => {
                    if !self.try_auto_find_zmt() {
                        #[cfg(windows)]
                        if let Some(p) = win_dialogs::pick_zmt_file() {
                            match cache_vanilla_wsp_if_valid(&p) {
                                Some(cached) => {
                                    self.wsp_source_path = Some(cached);
                                    self.set_toast(STATUS_OK, "Verified & cached vanilla .zmt globally.", false);
                                }
                                None => self.set_toast(
                                    STATUS_ERR,
                                    "Invalid .zmt — failed GTA VI PSIN parameter hash check.",
                                    false,
                                ),
                            }
                        } else {
                            self.set_toast(
                                STATUS_WARN,
                                "No vanilla .zmt found in detected ports — select it manually once.",
                                false,
                            );
                        }
                    }
                }
                QuickFix::SelectZmtFile => {
                    #[cfg(windows)]
                    if let Some(p) = win_dialogs::pick_zmt_file() {
                        match cache_vanilla_wsp_if_valid(&p) {
                            Some(cached) => {
                                self.wsp_source_path = Some(cached);
                                self.set_toast(STATUS_OK, "Verified & cached vanilla .zmt globally.", false);
                            }
                            None => self.set_toast(
                                STATUS_ERR,
                                "Invalid .zmt — failed GTA VI PSIN parameter hash check.",
                                false,
                            ),
                        }
                    }
                }
            }
            self.refresh_diagnostics();
        }
        if trigger_open_vise_manual {
            open_url_in_browser(VISE_RELEASES_URL);
        }
        if trigger_rollback_xinput {
            let runner = PathBuf::from(self.runner_dir.trim());
            match rollback_vise_xinput(&runner) {
                Ok(m) => self.set_toast(STATUS_OK, m, false),
                Err(e) => self.set_toast(STATUS_ERR, e, false),
            }
            self.refresh_diagnostics();
        }
        if trigger_recheck {
            self.refresh_diagnostics();
            self.set_toast(tp.accent, "Diagnostics refreshed.", false);
        }
        if trigger_open_mods {
            let mods_dir = PathBuf::from(self.runner_dir.trim()).join("mods").join("textures").join("custom-optics");
            open_folder_in_explorer(&mods_dir);
        }
        if trigger_copy_report {
            let txt = self.diag_report.format_support_report(Path::new(self.runner_dir.trim()));
            ui.ctx().copy_text(txt);
            self.set_toast(STATUS_OK, "Copied diagnostic report to clipboard.", false);
        }

        ui.add_space(8.0);

        // GitHub Auto-Update Checker card
        let ver_badge = format!("v{CURRENT_VERSION}");
        surface_card(ui, tr("Updates"), Some(&ver_badge), |ui| {
            let (status_col, status_txt, dl_url) = match &self.update_status {
                Some(UpdateStatus::UpToDate { latest_tag }) => {
                    (STATUS_OK, format!("Up to date ({latest_tag})"), None)
                }
                Some(UpdateStatus::UpdateAvailable { latest_tag, url, .. }) => (
                    tp.accent,
                    format!("New version available: {latest_tag}"),
                    Some(url.clone()),
                ),
                Some(UpdateStatus::OfflineOrError(e)) => (tp.text_tertiary, format!("Check skipped: {e}"), None),
                None => (
                    tp.text_tertiary,
                    if self.update_rx.is_some() {
                        "Checking GitHub Releases…".into()
                    } else if !self.auto_update {
                        "Auto-check on startup is off".into()
                    } else {
                        "Not checked yet".into()
                    },
                    None,
                ),
            };
            ui.label(RichText::new(status_txt).size(11.5).color(status_col));
            ui.add_space(6.0);
            if ios_switch_row(ui, "upd_auto_chk", "Auto-Check on Startup", None, &mut self.auto_update) {
                save_auto_update(self.auto_update);
                if self.auto_update {
                    if self.update_rx.is_none() {
                        self.update_status = None;
                        self.update_rx = Some(spawn_update_check());
                    }
                } else if self.update_rx.is_some() {
                    self.update_rx = None;
                    self.update_status = None;
                }
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if secondary_button(
                    ui,
                    "btn_check_upd",
                    "Check for Updates",
                    self.update_rx.is_none(),
                    Vec2::new(126.0, 26.0),
                ) {
                    self.update_status = None;
                    self.update_toast_dismissed = false;
                    self.update_rx = Some(spawn_update_check());
                }
                if let Some(url) = dl_url {
                    if primary_button(ui, "btn_dl_upd", "Download Update", true, Vec2::new(126.0, 26.0)) {
                        open_url_in_browser(&url);
                    }
                } else if secondary_button(ui, "btn_open_rel", "GitHub Releases", true, Vec2::new(114.0, 26.0)) {
                    open_url_in_browser(REPO_RELEASES_URL);
                }
                if secondary_button(ui, "btn_report_bug", "Report a Bug", true, Vec2::new(104.0, 26.0)) {
                    open_url_in_browser(REPO_ISSUES_URL);
                }
            });
        });

        ui.add_space(8.0);
        if secondary_button(ui, "btn_close_settings", tr("Back to Optic Studio"), true, Vec2::new(ui.available_width(), 30.0))
        {
            self.nav_page = NavPage::Crosshairs;
        }
    }

    fn draw_scope_inspector(&mut self, ui: &mut egui::Ui) {
        let tp = pal();
        surface_card(ui, tr("Choose Scope Reticle"), Some("All Magnified Scopes"), |ui| {
            style_chip_grid(ui, "scope_styles", &ReticleStyle::ALL, self.cfg.style, ReticleStyle::label, |s| {
                if s == ReticleStyle::CustomPng {
                    self.cfg.style = ReticleStyle::CustomPng;
                } else {
                    self.cfg = ReticleConfig::preset(s);
                }
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Applies to all magnified scopes in GTA VI (Sniper, Marksman, ACOG & LPVO).")
                    .size(10.5)
                    .color(tp.text_tertiary),
            );
        });

        ui.add_space(8.0);

        if self.cfg.style == ReticleStyle::CustomPng {
            let png_name = self.custom_png_name.clone();
            let png_dims = self.custom_png.as_ref().map(|i| i.dimensions());
            let mut pick_clicked = false;
            surface_card(ui, "Custom Image", None, |ui| {
                if png_drop_strip(
                    ui,
                    "scope_drop_strip",
                    self.custom_png_thumb.as_ref(),
                    png_name.as_deref(),
                    png_dims,
                ) {
                    pick_clicked = true;
                }
                if self.custom_png.is_some() {
                    ui.add_space(8.0);
                    draw_png_transform_section(
                        ui,
                        "scope_png",
                        &mut self.cfg.png_tf,
                        self.custom_png.as_ref(),
                        0.85,
                        &mut self.scope_crop_open,
                    );
                }
            });
            if pick_clicked {
                #[cfg(windows)]
                if let Some(path) = win_dialogs::pick_png_file() {
                    let ctx = ui.ctx().clone();
                    self.load_png_from_path(&ctx, path);
                }
            }
        } else {
            let preset_def = ReticleConfig::preset(self.cfg.style);
            surface_card(ui, tr("Customize Reticle"), None, |ui| {
                swatch_picker(ui, tr("Color"), &SCOPE_SWATCHES, &mut self.cfg.illum_color);
                ui.add_space(6.0);
                ios_switch_row(
                    ui,
                    "s_full_il",
                    "Glow Entire Crosshair",
                    Some("Off keeps etched black lines with a glowing center"),
                    &mut self.cfg.full_illuminated,
                );
                ui.add_space(6.0);
                hairline_slider(
                    ui,
                    "s_thick",
                    "Line Width",
                    &mut self.cfg.thickness,
                    preset_def.thickness,
                    0.60..=2.20,
                    "x",
                );
                ui.add_space(4.0);
                hairline_slider(
                    ui,
                    "s_center",
                    "Center Size",
                    &mut self.cfg.center_size,
                    preset_def.center_size,
                    0.50..=2.00,
                    "x",
                );
                ui.add_space(4.0);
                hairline_slider(ui, "s_scale", "Overall Scale", &mut self.cfg.scale, 1.00, 0.70..=1.50, "x");
                if !matches!(self.cfg.style, ReticleStyle::AcogBdc | ReticleStyle::SvdSniper) {
                    ui.add_space(4.0);
                    hairline_slider(
                        ui,
                        "s_gap",
                        "Center Gap",
                        &mut self.cfg.center_gap,
                        preset_def.center_gap,
                        0.0..=40.0,
                        "px",
                    );
                }
            });
        }

        ui.add_space(8.0);

        surface_card(ui, tr("Scope Extras"), None, |ui| {
            ios_switch_row(
                ui,
                "s_clear",
                tr("Clear Lens Glass"),
                Some("Removes vanilla dirt and frost from scope glass"),
                &mut self.install_clear_glass,
            );
            hairline_sep(ui);
            ios_switch_row(
                ui,
                "s_brands",
                tr("Real-Brand Markings"),
                Some("Adds EOTech & Vortex markings to 3D optic housings"),
                &mut self.install_real_brands,
            );
        });
    }

}

impl eframe::App for BesoOpticsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if zdr_loader::preload_pending() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        match self.update_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(status)) => {
                self.update_status = Some(status);
                self.update_rx = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.update_status = Some(UpdateStatus::OfflineOrError("Update check failed".into()));
                self.update_rx = None;
            }
            Some(Err(TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            None => {}
        }

        if self.tab == ActiveTab::Sandbox && self.nav_page == NavPage::Designer && !ctx.wants_keyboard_input() {
            let (undo, redo) = ctx.input(|i| {
                let ctrl = i.modifiers.ctrl || i.modifiers.command;
                let z = ctrl && i.key_pressed(egui::Key::Z) && !i.modifiers.shift;
                let y = ctrl && (i.key_pressed(egui::Key::Y) || (i.key_pressed(egui::Key::Z) && i.modifiers.shift));
                (z, y)
            });
            if undo {
                self.sandbox_history.undo(&mut self.sandbox_cfg.canvas);
            } else if redo {
                self.sandbox_history.redo(&mut self.sandbox_cfg.canvas);
            }
        }

        if let Some(rx) = &self.worker_rx {
            if let Ok(done) = rx.try_recv() {
                self.busy = false;
                self.worker_rx = None;
                match done {
                    WorkerDone::Applied { summary, elapsed_ms } => {
                        self.refresh_diagnostics();
                        self.set_toast(STATUS_OK, format!("{summary} ({elapsed_ms} ms)"), false);
                    }
                    WorkerDone::ViseInstalled { summary, elapsed_ms } => {
                        self.refresh_diagnostics();
                        self.set_toast(STATUS_OK, format!("{summary} ({elapsed_ms} ms)"), false);
                    }
                    WorkerDone::Exported { path, elapsed_ms } => {
                        self.set_toast(
                            STATUS_OK,
                            format!("Exported in {elapsed_ms} ms -> {}", path.display()),
                            false,
                        );
                    }
                    WorkerDone::Failed(err) => self.set_toast(STATUS_ERR, err, false),
                }
            } else {
                ctx.request_repaint();
            }
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.into_iter().next() {
            let ext = first
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "zmt" {
                match cache_vanilla_wsp_if_valid(&first) {
                    Some(cached) => {
                        self.wsp_source_path = Some(cached);
                        self.tab = ActiveTab::Holo;
                        self.refresh_diagnostics();
                        self.set_toast(STATUS_OK, "Verified & cached vanilla .zmt globally.", false);
                    }
                    None => self.set_toast(
                        STATUS_ERR,
                        "Invalid .zmt — failed GTA VI PSIN parameter hash check.",
                        false,
                    ),
                }
            } else if ext == "beso" {
                match SandboxConfig::load_from_file(&first) {
                    Ok(loaded) => {
                        self.sandbox_cfg = loaded;
                        self.tab = ActiveTab::Sandbox;
                        self.set_toast(STATUS_OK, format!("Loaded preset {}", first.display()), false);
                    }
                    Err(e) => self.set_toast(STATUS_ERR, e, false),
                }
            } else {
                let ctx_clone = ctx.clone();
                self.load_png_from_path(&ctx_clone, first);
            }
        }

        self.refresh_previews_if_needed(ctx);
        self.draw_footer(ctx);
        self.draw_nav_rail(ctx);

        let tp = pal();
        if self.nav_page != NavPage::Settings {
            egui::SidePanel::right("beso_right_preview")
                .exact_width(356.0)
                .resizable(false)
                .frame(
                    egui::Frame::NONE
                        .fill(tp.bg_app)
                        .stroke(Stroke::new(1.0_f32, HAIRLINE))
                        .inner_margin(egui::Margin {
                            left: 14,
                            right: 14,
                            top: 12,
                            bottom: 10,
                        }),
                )
                .show(ctx, |ui| {
                    self.draw_preview_sidebar(ui);
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tp.bg_app).inner_margin(egui::Margin::symmetric(18, 12)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("main_workspace_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.nav_page {
                        NavPage::Crosshairs => self.draw_crosshairs_page(ui),
                        NavPage::Designer => self.draw_designer_page(ui),
                        NavPage::Settings => {
                            let max_w = ui.available_width().min(720.0);
                            ui.set_max_width(max_w);
                            self.draw_settings_inspector(ui);
                            ui.add_space(12.0);
                        }
                    });
            });

        let toast_visible = self
            .toast
            .as_ref()
            .map(|t| t.sticky || t.created_at.elapsed().as_secs_f32() < 4.0)
            .unwrap_or(false);
        let toast_anim = ctx.animate_bool_with_time(Id::new("beso_toast_vis"), toast_visible, ANIM_SECS);
        if let Some(t) = &self.toast {
            paint_toast(ctx, t.color, &t.text, toast_anim);
            if toast_visible || toast_anim > 0.01 {
                ctx.request_repaint();
            }
        }
        self.draw_update_toast(ctx);
    }
}

impl BesoOpticsApp {
    fn draw_update_toast(&mut self, ctx: &egui::Context) {
        if self.update_toast_dismissed {
            return;
        }
        let Some(UpdateStatus::UpdateAvailable { latest_tag, url, notes }) = self.update_status.clone() else {
            return;
        };
        let tp = pal();
        let scr = ctx.screen_rect();
        let toast_w = 316.0_f32.min((scr.width() - 48.0).max(220.0));
        egui::Area::new(Id::new("besooptics_update_toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-14.0, -64.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(tp.bg_card)
                    .stroke(Stroke::new(1.0_f32, tp.accent))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(toast_w);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                self.update_toast_dismissed = true;
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("New Update Available · {latest_tag}"))
                                        .size(12.5)
                                        .strong()
                                        .color(tp.text_primary),
                                )
                                .truncate(),
                            );
                        });
                        ui.add_space(4.0);
                        let body = if notes.is_empty() {
                            "A newer release is ready on GitHub.".to_string()
                        } else {
                            notes
                        };
                        egui::ScrollArea::vertical()
                            .id_salt("upd_toast_notes")
                            .max_height(84.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.label(RichText::new(body).size(11.0).color(tp.text_secondary));
                            });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if primary_button(ui, "btn_toast_dl_upd", "Download Update ↗", true, Vec2::new(140.0, 26.0)) {
                                open_url_in_browser(&url);
                            }
                            if secondary_button(ui, "btn_toast_later", "Later", true, Vec2::new(68.0, 26.0)) {
                                self.update_toast_dismissed = true;
                            }
                        });
                    });
            });
    }
}

fn deploy_scope_image_to_runners(
    reticle_img: &RgbaImage,
    runners: &[PathBuf],
    presets_dir: &Path,
    install_glass: bool,
    install_brands: bool,
) -> Result<String, String> {
    let reticle_bytes = dgtex::encode_scope_reticle_dgtex(reticle_img);
    let mut total_ports = 0usize;

    for runner in runners {
        let target_dir = runner.join("mods").join("textures").join("custom-optics");
        fs::create_dir_all(&target_dir).map_err(|e| format!("Failed creating target dir: {e}"))?;

        if let Ok(rd) = fs::read_dir(&target_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.ends_with(".dgtex") && !ALL_HOLO_FILENAMES.contains(&name) {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }

        fs::write(target_dir.join("scope_reticle_custom.dgtex"), &reticle_bytes)
            .map_err(|e| format!("Failed writing scope reticle: {e}"))?;

        if install_glass {
            let src = presets_dir.join("optional_clear_glass").join("scope_glass_crystal_clear.dgtex");
            if src.is_file() {
                let _ = fs::copy(&src, target_dir.join("scope_glass_crystal_clear.dgtex"));
            }
        }
        if install_brands {
            let brands_dir = presets_dir.join("optional_real_brands");
            if let Ok(rd) = fs::read_dir(&brands_dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("dgtex") {
                        if let Some(name) = p.file_name() {
                            let _ = fs::copy(&p, target_dir.join(name));
                        }
                    }
                }
            }
        }
        total_ports += 1;
    }

    Ok(format!("Updated all scopes on {total_ports} port(s)"))
}

fn deploy_holo_files_to_runners(
    encoded_files: &[(&'static str, Vec<u8>)],
    cfg: &HoloConfig,
    runners: &[PathBuf],
    wsp_src: Option<&Path>,
) -> Result<String, String> {
    let patched_wsp = if let Some(src_path) = wsp_src {
        let vanilla_bytes = fs::read(src_path).map_err(|e| format!("Failed reading {}: {e}", src_path.display()))?;
        let patched = patch_weapon_surface_presets(
            &vanilla_bytes,
            cfg.color,
            cfg.hot_core,
            cfg.brightness,
            cfg.optic_scale,
        )?;
        Some((vanilla_bytes, patched))
    } else {
        None
    };

    for runner in runners {
        let target_tex_dir = runner.join("mods").join("textures").join("custom-optics");
        fs::create_dir_all(&target_tex_dir).map_err(|e| format!("Failed creating texture dir: {e}"))?;

        for name in ALL_HOLO_FILENAMES {
            let p = target_tex_dir.join(name);
            if p.exists() {
                let _ = fs::remove_file(p);
            }
        }
        for (filename, bytes) in encoded_files {
            fs::write(target_tex_dir.join(filename), bytes).map_err(|e| format!("Failed writing {filename}: {e}"))?;
        }

        // Clean up any old CustomOpticsLive plugin files left from earlier installs
        for stale in [
            runner.join("menyooStuff").join("plugins").join("CustomOpticsLive.dll"),
            runner.join("plugins").join("CustomOpticsLive.asi"),
            runner.join("scripts").join("CustomOpticsLive.asi"),
            runner.join("mods").join("custom-optics-live.ini"),
        ] {
            if stale.is_file() {
                let _ = fs::remove_file(stale);
            }
        }

        if let Some((vanilla_bytes, patched)) = &patched_wsp {
            let target_wsp_dir = runner.join("mods").join("platform").join("data");
            fs::create_dir_all(&target_wsp_dir).map_err(|e| format!("Failed creating VFS data dir: {e}"))?;
            let backup = target_wsp_dir.join("weapon_surface_presets.zmt.vanilla");
            if !backup.is_file() {
                let _ = fs::write(&backup, vanilla_bytes);
            }
            fs::write(target_wsp_dir.join("weapon_surface_presets.zmt"), patched)
                .map_err(|e| format!("Failed writing weapon_surface_presets.zmt: {e}"))?;
        }
    }

    let zmt_note = if patched_wsp.is_some() {
        format!("Color + {:.2}x size", cfg.optic_scale)
    } else {
        "Shape only".into()
    };
    Ok(format!(
        "Applied {} red-dot/holo sight(s) to {} port(s) · {zmt_note}",
        encoded_files.len(),
        runners.len()
    ))
}

fn style_chip_grid<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id_salt: &str,
    all: &[T],
    current: T,
    label_fn: fn(T) -> &'static str,
    mut on_select: impl FnMut(T),
) {
    let tp = pal();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for (i, &item) in all.iter().enumerate() {
            let active = item == current;
            let text = label_fn(item);
            let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(11.5), Color32::WHITE);
            let w = (galley.size().x + 18.0).max(68.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 27.0), Sense::click());
            let sel_t = ui.ctx().animate_bool_with_time(Id::new((id_salt, i)), active, ANIM_SECS);
            let fill = if active {
                lerp_color(tp.bg_input, tp.accent, sel_t)
            } else if resp.hovered() {
                tp.bg_input_hover
            } else {
                tp.bg_input
            };
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(7), fill);
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                FontId::proportional(11.5),
                if active {
                    lerp_color(tp.text_secondary, tp.accent_fg, sel_t)
                } else if resp.hovered() {
                    tp.text_primary
                } else {
                    tp.text_secondary
                },
            );
            if resp.clicked() && !active {
                on_select(item);
            }
        }
    });
}

fn draw_png_transform_section(
    ui: &mut egui::Ui,
    prefix: &str,
    tf: &mut PngTransform,
    src: Option<&RgbaImage>,
    default_scale: f32,
    crop_open: &mut bool,
) {
    hairline_slider(ui, &format!("{prefix}_sc"), "Image Zoom", &mut tf.scale, default_scale, 0.15..=3.0, "x");
    ui.add_space(4.0);
    hairline_slider(ui, &format!("{prefix}_ox"), "Move Left / Right", &mut tf.offset_x, 0.0, -0.50..=0.50, "");
    ui.add_space(4.0);
    hairline_slider(ui, &format!("{prefix}_oy"), "Move Up / Down", &mut tf.offset_y, 0.0, -0.50..=0.50, "");

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if secondary_button(ui, &format!("{prefix}_auto"), "Auto-Crop & Center", true, Vec2::new(126.0, 26.0)) {
            if let Some(img) = src {
                *tf = auto_crop_transform(img, tf.bg_cutoff, default_scale);
            }
        }
        if secondary_button(ui, &format!("{prefix}_rst"), "Reset", true, Vec2::new(62.0, 26.0)) {
            *tf = PngTransform {
                scale: default_scale,
                ..Default::default()
            };
        }
    });

    ui.add_space(6.0);
    collapsible_section(ui, &format!("{prefix}_crop_acc"), "Crop Edges & Background Cleanup", crop_open, |ui| {
        ui.columns(2, |cols| {
            hairline_slider(&mut cols[0], &format!("{prefix}_cl"), "Left", &mut tf.crop_l, 0.0, 0.0..=0.90, "");
            hairline_slider(&mut cols[1], &format!("{prefix}_cr"), "Right", &mut tf.crop_r, 0.0, 0.0..=0.90, "");
        });
        ui.add_space(4.0);
        ui.columns(2, |cols| {
            hairline_slider(&mut cols[0], &format!("{prefix}_ct"), "Top", &mut tf.crop_t, 0.0, 0.0..=0.90, "");
            hairline_slider(&mut cols[1], &format!("{prefix}_cb"), "Bottom", &mut tf.crop_b, 0.0, 0.0..=0.90, "");
        });
        ui.add_space(4.0);
        let mut cut_f = tf.bg_cutoff as f32;
        hairline_slider(ui, &format!("{prefix}_bg"), "Background Cutoff", &mut cut_f, 0.0, 0.0..=128.0, "");
        tf.bg_cutoff = cut_f.round().clamp(0.0, 128.0) as u8;
    });
}

fn settings_file_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("BesoOptics");
        let _ = fs::create_dir_all(&dir);
        return dir.join("settings.ini");
    }
    PathBuf::from("besooptics-settings.ini")
}

fn load_app_settings() -> AppSettings {
    let mut s = AppSettings::default();
    if let Ok(txt) = fs::read_to_string(settings_file_path()) {
        for line in txt.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                match k.trim() {
                    "theme" => s.theme = UiTheme::from_key(v),
                    "lang" => s.lang = Lang::from_key(v),
                    "default_3d" => s.default_3d = v.trim() != "0",
                    _ => {}
                }
            }
        }
    }
    s
}

fn save_app_settings(s: &AppSettings) {
    let txt = format!(
        "theme={}\nlang={}\ndefault_3d={}\n",
        s.theme.key(),
        s.lang.key(),
        s.default_3d as u8
    );
    let _ = fs::write(settings_file_path(), txt);
}

fn detect_all_runners() -> Vec<DetectedPort> {
    let mut candidates: Vec<(&str, PathBuf)> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local);
        candidates.push(("VODKA Continued", base.join("VODKA")));
        candidates.push(("VODKA Continued", base.join(r"Programs\VODKA")));
        candidates.push(("VODKA Continued", base.join("VODKA Continued")));
        candidates.push(("VODKA Continued", base.join("vodka-continued")));
        candidates.push(("VODKA RDNA", base.join("vodka-rdna")));
        candidates.push(("Tequila", base.join("Tequila")));
        candidates.push(("Victory", base.join("Victory")));
        candidates.push(("LARP", base.join("larp")));
        candidates.push(("Darner", base.join("darner")));
        candidates.push(("Suspect", base.join("Suspect")));
        candidates.push(("Coroq", base.join("Coroq")));
        candidates.push(("Kelvaroq", base.join("Kelvaroq")));
        candidates.push(("Pengvin", base.join("Pengvin")));
        candidates.push(("CNF", base.join("CNF")));
    }
    for drive in ["C", "D", "E", "A", "B"] {
        for (label, sub) in [
            ("Tequila", "Games\\Tequila"),
            ("Tequila", "Tequila"),
            ("VODKA Continued", "Games\\VODKA"),
            ("VODKA Continued", "Games\\VODKA Continued"),
            ("Victory", "Games\\Victory"),
        ] {
            candidates.push((label, PathBuf::from(format!("{drive}:\\{sub}"))));
        }
    }

    let mut found: Vec<DetectedPort> = Vec::new();
    for (label, p) in candidates {
        if (p.join("mods").is_dir() || p.join("plugins").is_dir() || p.join("menyooStuff").is_dir())
            && !found.iter().any(|x| x.path == p)
        {
            found.push(DetectedPort {
                name: label.into(),
                path: p,
            });
        }
    }
    found
}

fn locate_presets_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let adjacent = dir.join("presets");
            if adjacent.is_dir() {
                return adjacent;
            }
            let dev = dir.join("..").join("..").join("..").join("release-files").join("presets");
            if dev.is_dir() {
                return dev;
            }
        }
    }
    PathBuf::from("presets")
}

fn installed_dgtex_count(runner: &Path) -> usize {
    let dir = runner.join("mods").join("textures").join("custom-optics");
    fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("dgtex"))
                .count()
        })
        .unwrap_or(0)
}

fn underline_tab(ui: &mut egui::Ui, id: &str, label: &str, active: bool) -> bool {
    let tp = pal();
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(12.5), Color32::WHITE);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 22.0, 30.0), Sense::click());
    let _ = id;
    let p = ui.painter();
    if resp.hovered() && !active {
        p.rect_filled(r, CornerRadius::same(6), tp.bg_input);
    }
    p.text(
        Pos2::new(r.center().x, r.center().y - 1.0),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if active {
            tp.text_primary
        } else if resp.hovered() {
            tp.text_primary
        } else {
            tp.text_secondary
        },
    );
    if active {
        p.rect_filled(
            Rect::from_min_max(Pos2::new(r.left() + 8.0, r.bottom() - 2.0), Pos2::new(r.right() - 8.0, r.bottom())),
            CornerRadius::same(1),
            tp.accent,
        );
    }
    resp.clicked()
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("BesoOptics — GTA VI 3D Scope, Holo & Crosshair Studio")
            .with_inner_size([1200.0, 720.0])
            .with_min_inner_size([980.0, 600.0])
            .with_icon(logo::build_window_icon())
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "BesoOptics",
        options,
        Box::new(|cc| Ok(Box::new(BesoOpticsApp::new(cc)))),
    )
}
