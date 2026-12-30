//! Built-in Troubleshooting & Health Diagnostics for GTA VI runners (VODKA, Tequila, VISE).
//!
//! Runs read-only checks on the active runner folder and provides safe 1-click fixes
//! (re-enabling `xinput1_4.dll.off`, cleaning stale `CustomOpticsLive.*` files, opening mods folder,
//! and copying a plain-text support report).

use std::fs;
use std::path::{Path, PathBuf};

use crate::holo::validate_vanilla_wsp_bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckSeverity {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickFix {
    EnableXinputProxy,
    CleanStaleLivePlugin,
    OpenViseReleases,
    SelectZmtFile,
}

#[derive(Debug, Clone)]
pub struct DiagnosticItem {
    pub title: String,
    pub detail: String,
    pub severity: CheckSeverity,
    pub fix: Option<QuickFix>,
}

#[derive(Debug, Clone)]
pub struct DiagnosticReport {
    pub items: Vec<DiagnosticItem>,
    pub detected_game_data_rpf: Option<PathBuf>,
    pub active_dgtex_count: usize,
}

impl DiagnosticReport {
    pub fn has_issues(&self) -> bool {
        self.items
            .iter()
            .any(|i| matches!(i.severity, CheckSeverity::Warn | CheckSeverity::Error))
    }

    pub fn format_support_report(&self, runner: &Path) -> String {
        let mut out = format!(
            "BesoOptics v{} Diagnostic Report\nRunner: {}\nActive .dgtex: {}\n",
            env!("CARGO_PKG_VERSION"),
            runner.display(),
            self.active_dgtex_count
        );
        if let Some(rpf) = &self.detected_game_data_rpf {
            out.push_str(&format!("Detected data.rpf: {}\n", rpf.display()));
        }
        out.push_str("Checks:\n");
        for item in &self.items {
            let tag = match item.severity {
                CheckSeverity::Ok => "[OK]  ",
                CheckSeverity::Warn => "[WARN]",
                CheckSeverity::Error => "[ERR] ",
            };
            out.push_str(&format!("  {tag} {}: {}\n", item.title, item.detail));
        }
        out
    }
}

/// Inspect VODKA's `%APPDATA%\app.skuza.vodka\launcher-config.json` to locate the user's GTA VI `data.rpf`.
pub fn detect_gta6_data_rpf() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let cfg_path = PathBuf::from(appdata).join("app.skuza.vodka").join("launcher-config.json");
    let text = fs::read_to_string(cfg_path).ok()?;
    let key = "\"gameDir\"";
    let pos = text.find(key)?;
    let rest = &text[pos + key.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start().strip_prefix('"')?;
    let mut raw = String::new();
    let mut esc = false;
    for ch in after.chars() {
        if esc {
            raw.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            break;
        } else {
            raw.push(ch);
        }
    }
    if raw.is_empty() {
        return None;
    }
    let rpf = PathBuf::from(raw).join("data.rpf");
    if rpf.is_file() {
        Some(rpf)
    } else {
        None
    }
}

pub fn run_diagnostics(runner: &Path, wsp_path: Option<&Path>) -> DiagnosticReport {
    let mut items = Vec::new();
    let detected_game_data_rpf = detect_gta6_data_rpf();

    // 1. Runner folder check
    if !runner.is_dir() {
        items.push(DiagnosticItem {
            title: "Game Folder".into(),
            detail: "Runner folder does not exist — click Browse to select VODKA or Tequila.".into(),
            severity: CheckSeverity::Error,
            fix: None,
        });
        return DiagnosticReport {
            items,
            detected_game_data_rpf,
            active_dgtex_count: 0,
        };
    }

    items.push(DiagnosticItem {
        title: "Game Folder".into(),
        detail: format!("Found {}", runner.display()),
        severity: CheckSeverity::Ok,
        fix: None,
    });

    // 2. Entry proxy (`xinput1_4.dll` vs `.off`)
    let xinput_on = runner.join("xinput1_4.dll").is_file();
    let xinput_off = runner.join("xinput1_4.dll.off").is_file();
    if xinput_on {
        items.push(DiagnosticItem {
            title: "VISE Loader Proxy".into(),
            detail: "xinput1_4.dll is active".into(),
            severity: CheckSeverity::Ok,
            fix: None,
        });
    } else if xinput_off {
        items.push(DiagnosticItem {
            title: "VISE Loader Proxy Disabled".into(),
            detail: "xinput1_4.dll.off found — textures won't load until re-enabled.".into(),
            severity: CheckSeverity::Error,
            fix: Some(QuickFix::EnableXinputProxy),
        });
    } else {
        items.push(DiagnosticItem {
            title: "VISE Loader Proxy".into(),
            detail: "xinput1_4.dll not found — install VISE if reticles don't appear in-game.".into(),
            severity: CheckSeverity::Warn,
            fix: Some(QuickFix::OpenViseReleases),
        });
    }

    // 3. Texture loader (`vise-textures.asi` / `texswap.asi`)
    let has_tex = runner.join("plugins").join("vise-textures.asi").is_file()
        || runner.join("plugins").join("texswap.asi").is_file()
        || runner.join("mods").join("texswap.asi").is_file()
        || runner.join("scripts").join("texswap.asi").is_file();
    if has_tex {
        items.push(DiagnosticItem {
            title: "Texture Loader".into(),
            detail: "vise-textures.asi / texswap.asi installed".into(),
            severity: CheckSeverity::Ok,
            fix: None,
        });
    } else {
        items.push(DiagnosticItem {
            title: "Texture Loader Missing".into(),
            detail: "Install VISE (vise-textures.asi) so GTA VI loads custom .dgtex optics.".into(),
            severity: CheckSeverity::Error,
            fix: Some(QuickFix::OpenViseReleases),
        });
    }

    // 4. VFS loader (`vise-vfs.asi`)
    let has_vfs = runner.join("plugins").join("vise-vfs.asi").is_file();
    if has_vfs {
        items.push(DiagnosticItem {
            title: "VFS Loader (Colors & Scale)".into(),
            detail: "vise-vfs.asi installed".into(),
            severity: CheckSeverity::Ok,
            fix: None,
        });
    } else {
        items.push(DiagnosticItem {
            title: "VFS Loader Missing".into(),
            detail: "Shapes work, but add vise-vfs.asi for custom red-dot RGB & optical scale.".into(),
            severity: CheckSeverity::Warn,
            fix: Some(QuickFix::OpenViseReleases),
        });
    }

    // 5. Vanilla `weapon_surface_presets.zmt` cache & hash validation
    match wsp_path {
        Some(p) if p.is_file() => match fs::read(p).ok().and_then(|b| validate_vanilla_wsp_bytes(&b).ok()) {
            Some(()) => items.push(DiagnosticItem {
                title: "Vanilla .zmt Cache".into(),
                detail: format!("Verified PSIN (26 hashes OK) · {}", p.file_name().unwrap_or_default().to_string_lossy()),
                severity: CheckSeverity::Ok,
                fix: None,
            }),
            None => items.push(DiagnosticItem {
                title: "Invalid .zmt File".into(),
                detail: "File failed GTA VI 1.0.2.1 PSIN hash check — select a clean vanilla .zmt.".into(),
                severity: CheckSeverity::Error,
                fix: Some(QuickFix::SelectZmtFile),
            }),
        },
        _ => {
            let hint = detected_game_data_rpf
                .as_ref()
                .map(|r| format!("Not cached yet. Extract from {} once, then drop it onto BesoOptics.", r.display()))
                .unwrap_or_else(|| "Not cached yet — select vanilla weapon_surface_presets.zmt for custom RGB & scale.".into());
            items.push(DiagnosticItem {
                title: "Vanilla .zmt Not Cached".into(),
                detail: hint,
                severity: CheckSeverity::Warn,
                fix: Some(QuickFix::SelectZmtFile),
            });
        }
    }

    // 6. Stale CustomOpticsLive plugin check
    let stale_files = find_stale_live_plugins(runner);
    if !stale_files.is_empty() {
        items.push(DiagnosticItem {
            title: "Old Live Plugin Found".into(),
            detail: format!("{} leftover CustomOpticsLive file(s) found — remove to avoid trainer issues.", stale_files.len()),
            severity: CheckSeverity::Warn,
            fix: Some(QuickFix::CleanStaleLivePlugin),
        });
    }

    let tex_dir = runner.join("mods").join("textures").join("custom-optics");
    let active_dgtex_count = fs::read_dir(&tex_dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("dgtex"))
                .count()
        })
        .unwrap_or(0);

    DiagnosticReport {
        items,
        detected_game_data_rpf,
        active_dgtex_count,
    }
}

pub fn find_stale_live_plugins(runner: &Path) -> Vec<PathBuf> {
    [
        runner.join("menyooStuff").join("plugins").join("CustomOpticsLive.dll"),
        runner.join("menyooStuff").join("plugins").join("CustomOpticsLive.dll.disabled"),
        runner.join("plugins").join("CustomOpticsLive.asi"),
        runner.join("scripts").join("CustomOpticsLive.asi"),
        runner.join("mods").join("custom-optics-live.ini"),
    ]
    .into_iter()
    .filter(|p| p.is_file())
    .collect()
}

pub fn fix_enable_xinput(runner: &Path) -> Result<String, String> {
    let off = runner.join("xinput1_4.dll.off");
    let on = runner.join("xinput1_4.dll");
    if !off.is_file() {
        return Err("xinput1_4.dll.off not found".into());
    }
    fs::rename(&off, &on).map_err(|e| format!("Could not re-enable xinput1_4.dll: {e}"))?;
    Ok("Re-enabled xinput1_4.dll — restart GTA VI.".into())
}

pub fn fix_clean_stale_live_plugins(runner: &Path) -> Result<String, String> {
    let files = find_stale_live_plugins(runner);
    let mut removed = 0usize;
    let mut locked = 0usize;
    for p in files {
        if fs::remove_file(&p).is_ok() {
            removed += 1;
        } else {
            locked += 1;
        }
    }
    if locked > 0 {
        Err(format!("Removed {removed}, but {locked} file(s) are locked by running GTA VI — close game and retry."))
    } else {
        Ok(format!("Cleaned {removed} leftover live plugin file(s)."))
    }
}

pub fn open_folder_in_explorer(dir: &Path) {
    let target = if dir.is_dir() {
        dir.to_path_buf()
    } else if let Some(parent) = dir.parent() {
        parent.to_path_buf()
    } else {
        return;
    };
    let _ = std::process::Command::new("explorer.exe").arg(target).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_detects_xinput_off_and_stale_plugin() {
        let tmp = std::env::temp_dir().join("beso_diag_unit_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("plugins")).unwrap();
        fs::create_dir_all(tmp.join("menyooStuff").join("plugins")).unwrap();
        fs::write(tmp.join("xinput1_4.dll.off"), b"stub").unwrap();
        fs::write(tmp.join("plugins").join("vise-textures.asi"), b"stub").unwrap();
        fs::write(tmp.join("menyooStuff").join("plugins").join("CustomOpticsLive.dll"), b"stub").unwrap();

        let rep = run_diagnostics(&tmp, None);
        assert!(rep.has_issues());
        assert!(rep.items.iter().any(|i| i.fix == Some(QuickFix::EnableXinputProxy)));
        assert!(rep.items.iter().any(|i| i.fix == Some(QuickFix::CleanStaleLivePlugin)));

        fix_enable_xinput(&tmp).unwrap();
        fix_clean_stale_live_plugins(&tmp).unwrap();
        assert!(tmp.join("xinput1_4.dll").is_file());
        assert!(find_stale_live_plugins(&tmp).is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }
}
