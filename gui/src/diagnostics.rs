//! Built-in Troubleshooting, Health Diagnostics & 1-Click "You Do It" Auto-Fixer
//! for GTA VI runners (VODKA Continued, Darner, Tequila, Victory, LARP, Suspect, Coroq, Kelvaroq, Pengvin, CNF, VISE).
//!
//! Runs read-only checks on the active runner folder and provides safe 1-click fixes:
//! - 1-click VISE auto-installer (GitHub `letilav0/VISE` with SHA-256 verification + offline local-port clone fallback)
//! - Re-enabling `xinput1_4.dll.off` and rolling back `xinput1_4.dll.pre-vise.bak`
//! - Auto-finding vanilla `weapon_surface_presets.zmt` across detected ports
//! - Cleaning stale `CustomOpticsLive.*` files, verifying `.dgtex` headers, and copying a plain-text support report.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use crate::holo::validate_vanilla_wsp_bytes;

pub const VISE_RELEASES_URL: &str = "https://github.com/letilav0/VISE/releases/latest";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckSeverity {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickFix {
    InstallVise,
    EnableXinputProxy,
    CleanStaleLivePlugin,
    AutoFindZmt,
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
    pub has_xinput_backup: bool,
    pub running_game: Option<String>,
}

impl DiagnosticReport {
    pub fn has_issues(&self) -> bool {
        self.items
            .iter()
            .any(|i| matches!(i.severity, CheckSeverity::Warn | CheckSeverity::Error))
    }

    pub fn has_auto_fixes(&self) -> bool {
        self.items.iter().any(|i| {
            matches!(
                i.fix,
                Some(
                    QuickFix::InstallVise
                        | QuickFix::EnableXinputProxy
                        | QuickFix::CleanStaleLivePlugin
                        | QuickFix::AutoFindZmt
                )
            )
        })
    }

    pub fn format_support_report(&self, runner: &Path) -> String {
        let mut out = format!(
            "BesoOptics v{} Diagnostic Report\nRunner: {}\nActive .dgtex: {}\n",
            env!("CARGO_PKG_VERSION"),
            runner.display(),
            self.active_dgtex_count
        );
        if let Some(proc_name) = &self.running_game {
            out.push_str(&format!("Running Game Process: {proc_name}\n"));
        }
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

/// Detect whether a GTA VI runner process is currently open (instant Win32 snapshot, zero subprocess stall).
pub fn detect_running_runner() -> Option<String> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
        const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;

        #[repr(C)]
        struct ProcessEntry32W {
            dw_size: u32,
            cnt_usage: u32,
            th32_process_id: u32,
            th32_default_heap_id: usize,
            th32_module_id: u32,
            cnt_threads: u32,
            th32_parent_process_id: u32,
            pc_pri_class_base: i32,
            dw_flags: u32,
            sz_exe_file: [u16; 260],
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
            fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
            fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
            fn CloseHandle(h_object: *mut c_void) -> i32;
        }

        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return None;
        }

        let mut entry: ProcessEntry32W = unsafe { std::mem::zeroed() };
        entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
        let mut found = None;

        if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
            loop {
                let len = entry.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(260);
                let name = String::from_utf16_lossy(&entry.sz_exe_file[..len]).to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "vodka.exe"
                        | "darner.exe"
                        | "darner-native.exe"
                        | "tequila.exe"
                        | "victory.exe"
                        | "larp.exe"
                ) {
                    found = Some(name);
                    break;
                }
                if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                    break;
                }
            }
        }
        unsafe { CloseHandle(snap) };
        found
    }
    #[cfg(not(windows))]
    {
        None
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
    let running_game = detect_running_runner();
    let has_xinput_backup = runner.join("xinput1_4.dll.pre-vise.bak").is_file();

    if let Some(proc_name) = &running_game {
        items.push(DiagnosticItem {
            title: "Game Currently Running".into(),
            detail: format!("{proc_name} is open — close GTA VI before installing VISE or applying changes."),
            severity: CheckSeverity::Warn,
            fix: None,
        });
    }

    // 1. Runner folder check
    if !runner.is_dir() {
        items.push(DiagnosticItem {
            title: "Game Folder".into(),
            detail: "Runner folder does not exist — click Browse to select VODKA Continued, Darner, Tequila, Victory, LARP, Suspect, Coroq, Kelvaroq, Pengvin, or CNF.".into(),
            severity: CheckSeverity::Error,
            fix: None,
        });
        return DiagnosticReport {
            items,
            detected_game_data_rpf,
            active_dgtex_count: 0,
            has_xinput_backup,
            running_game,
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
            detail: if has_xinput_backup {
                "xinput1_4.dll is active (pre-VISE backup saved)".into()
            } else {
                "xinput1_4.dll is active".into()
            },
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
            title: "VISE Loader Proxy Missing".into(),
            detail: "xinput1_4.dll not found — click You Do It to auto-install VISE safely.".into(),
            severity: CheckSeverity::Warn,
            fix: Some(QuickFix::InstallVise),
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
            fix: Some(QuickFix::InstallVise),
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
            fix: Some(QuickFix::InstallVise),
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
                .map(|r| format!("Not cached yet — click You Do It to scan ports, or extract from {}.", r.display()))
                .unwrap_or_else(|| "Not cached yet — click You Do It to scan ports, or pick vanilla weapon_surface_presets.zmt.".into());
            items.push(DiagnosticItem {
                title: "Vanilla .zmt Not Cached".into(),
                detail: hint,
                severity: CheckSeverity::Warn,
                fix: Some(QuickFix::AutoFindZmt),
            });
        }
    }

    // 6. Stale CustomOpticsLive plugin check
    let stale_files = find_stale_live_plugins(runner);
    if !stale_files.is_empty() {
        items.push(DiagnosticItem {
            title: "Old Live Plugin Found".into(),
            detail: format!("{} leftover CustomOpticsLive file(s) found — remove to avoid trainer crashes.", stale_files.len()),
            severity: CheckSeverity::Warn,
            fix: Some(QuickFix::CleanStaleLivePlugin),
        });
    }

    // 7. Installed .dgtex integrity check
    let tex_dir = runner.join("mods").join("textures").join("custom-optics");
    let mut active_dgtex_count = 0usize;
    let mut bad_dgtex_count = 0usize;
    if let Ok(rd) = fs::read_dir(&tex_dir) {
        for entry in rd.filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("dgtex") {
                active_dgtex_count += 1;
                let ok = fs::read(&p)
                    .map(|b| {
                        b.len() >= 512
                            && &b[..4] == b"DGTX"
                            && u32::from_le_bytes([b[4], b[5], b[6], b[7]]) == 2
                    })
                    .unwrap_or(false);
                if !ok {
                    bad_dgtex_count += 1;
                }
            }
        }
    }
    if bad_dgtex_count > 0 {
        items.push(DiagnosticItem {
            title: "Corrupted .dgtex File(s)".into(),
            detail: format!("{bad_dgtex_count} installed .dgtex file(s) failed header validation — re-apply your optics."),
            severity: CheckSeverity::Error,
            fix: None,
        });
    }

    DiagnosticReport {
        items,
        detected_game_data_rpf,
        active_dgtex_count,
        has_xinput_backup,
        running_game,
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

/// Roll back `xinput1_4.dll` to its `.pre-vise.bak` backup if a runner has trouble booting with VISE.
pub fn rollback_vise_xinput(runner: &Path) -> Result<String, String> {
    let bak = runner.join("xinput1_4.dll.pre-vise.bak");
    let active = runner.join("xinput1_4.dll");
    if !bak.is_file() {
        return Err("No xinput1_4.dll.pre-vise.bak backup found in this runner folder.".into());
    }
    fs::copy(&bak, &active).map_err(|e| format!("Could not restore xinput1_4.dll backup (close GTA VI first): {e}"))?;
    Ok("Restored pre-VISE xinput1_4.dll backup — restart GTA VI.".into())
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

/// Check whether `dir` has a complete, healthy VISE installation we can clone offline.
pub fn has_complete_vise(dir: &Path) -> bool {
    dir.join("xinput1_4.dll").is_file()
        && dir.join("vise_core.dll").is_file()
        && dir.join("plugins").join("vise-textures.asi").is_file()
        && dir.join("plugins").join("vise-vfs.asi").is_file()
        && dir.join("profiles").join("1.0.2.1.json").is_file()
}

fn copy_dir_recursive_preserve(src: &Path, dst: &Path, preserve_names: &[&str]) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("Dir entry error: {e}"))?;
        let name = entry.file_name();
        let name_lossy = name.to_string_lossy();
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        if src_path.is_dir() {
            copy_dir_recursive_preserve(&src_path, &dst_path, preserve_names)?;
        } else {
            if preserve_names.iter().any(|p| p.eq_ignore_ascii_case(&name_lossy)) && dst_path.is_file() {
                continue;
            }
            fs::copy(&src_path, &dst_path)
                .map_err(|e| format!("Failed copying {} -> {} (close GTA VI first): {e}", src_path.display(), dst_path.display()))?;
        }
    }
    Ok(())
}

/// Copy VISE core files from a verified source directory (extracted bundle or healthy local port) into `dst`.
/// Safely backs up any non-VISE `xinput1_4.dll` and preserves user configs & existing `ViceHook.dll`.
fn copy_vise_from_source(src_root: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;

    // Backup pre-existing xinput1_4.dll once if VISE wasn't already installed here
    let dst_xinput = dst.join("xinput1_4.dll");
    let dst_bak = dst.join("xinput1_4.dll.pre-vise.bak");
    if dst_xinput.is_file() && !dst.join("vise_core.dll").is_file() && !dst_bak.is_file() {
        let _ = fs::copy(&dst_xinput, &dst_bak);
    }

    // Core binaries (always update)
    for file in ["xinput1_4.dll", "vise_core.dll", "vise-bundle.json"] {
        let s = src_root.join(file);
        if s.is_file() {
            fs::copy(&s, dst.join(file))
                .map_err(|e| format!("Failed installing {file} (close GTA VI first): {e}"))?;
        }
    }

    // Optional files: install only if absent so we never clobber user config or Darner/Kerosene ViceHook.dll
    for file in ["vise.ini", "ViceHook.dll"] {
        let s = src_root.join(file);
        let d = dst.join(file);
        if s.is_file() && !d.is_file() {
            let _ = fs::copy(&s, &d);
        }
    }

    // Profiles (required for 1.0.2.1 native/pattern binding)
    if src_root.join("profiles").is_dir() {
        copy_dir_recursive_preserve(&src_root.join("profiles"), &dst.join("profiles"), &[])?;
    }

    // Bundled plugins (preserve user .ini / settings JSON)
    let src_plugins = src_root.join("plugins");
    let dst_plugins = dst.join("plugins");
    fs::create_dir_all(&dst_plugins).map_err(|e| format!("Failed creating plugins dir: {e}"))?;
    for asi in [
        "vise-textures.asi",
        "vise-vfs.asi",
        "vise-luau.asi",
        "vise-menu.asi",
        "vise-mnk.asi",
    ] {
        let s = src_plugins.join(asi);
        if s.is_file() {
            fs::copy(&s, dst_plugins.join(asi))
                .map_err(|e| format!("Failed installing {asi} (close GTA VI first): {e}"))?;
        }
    }
    if src_plugins.join("locales").is_dir() {
        copy_dir_recursive_preserve(&src_plugins.join("locales"), &dst_plugins.join("locales"), &[])?;
    }

    // Ensure BesoOptics mod folders exist
    let _ = fs::create_dir_all(dst.join("mods").join("textures").join("custom-optics"));
    let _ = fs::create_dir_all(dst.join("mods").join("platform").join("data"));
    Ok(())
}

/// Offline fallback: if GitHub is unreachable, clone VISE locally from another healthy detected port.
pub fn try_clone_vise_from_local_port(targets: &[PathBuf], all_detected: &[PathBuf]) -> Result<String, String> {
    let donor = all_detected
        .iter()
        .find(|p| has_complete_vise(p) && !targets.iter().any(|t| t == *p))
        .ok_or_else(|| "No other local port with VISE installed was found for offline fallback.".to_owned())?;

    let mut installed = 0usize;
    for dst in targets {
        if dst.is_dir() {
            copy_vise_from_source(donor, dst)?;
            installed += 1;
        }
    }
    if installed == 0 {
        return Err("No valid target game folder selected.".into());
    }
    let donor_name = donor
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| donor.display().to_string());
    Ok(format!(
        "Cloned VISE locally from {donor_name} to {installed} port(s) (offline fallback) — restart GTA VI."
    ))
}

#[cfg(windows)]
fn download_and_extract_vise_bundle() -> Result<(String, PathBuf, PathBuf), String> {
    let work = std::env::temp_dir().join(format!("beso_vise_install_{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("Failed creating temp dir: {e}"))?;

    // Uses curl.exe (fast, built into Windows 10/11) with Invoke-WebRequest fallback,
    // and falls back to pinned v1.2.2 if GitHub API is rate-limited.
    let ps_script = r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$work = $env:BESO_VISE_WORK
$ver = '1.2.2'
$zipUrl = 'https://github.com/letilav0/VISE/releases/download/v1.2.2/VISE-Runner-Bundle-1.2.2-windows-x64.zip'
$sumUrl = 'https://github.com/letilav0/VISE/releases/download/v1.2.2/SHA256SUMS.txt'
try {
    $rel = Invoke-RestMethod -Uri 'https://api.github.com/repos/letilav0/VISE/releases/latest' -Headers @{'User-Agent'='BesoOptics'} -TimeoutSec 8
    $t = ($rel.tag_name -replace '^v','')
    $z = $rel.assets | Where-Object { $_.name -like 'VISE-Runner-Bundle-*-windows-x64.zip' } | Select-Object -First 1
    $s = $rel.assets | Where-Object { $_.name -eq 'SHA256SUMS.txt' } | Select-Object -First 1
    if ($z -and $s) { $ver = $t; $zipUrl = $z.browser_download_url; $sumUrl = $s.browser_download_url }
} catch {}

$zipPath = Join-Path $work 'vise.zip'
$sumPath = Join-Path $work 'SHA256SUMS.txt'
$curl = Get-Command curl.exe -ErrorAction SilentlyContinue
if ($curl) {
    & curl.exe -fsSL --connect-timeout 10 --max-time 90 $zipUrl -o $zipPath
    if ($LASTEXITCODE -ne 0) { throw "curl failed downloading VISE bundle ($LASTEXITCODE)" }
    & curl.exe -fsSL --connect-timeout 10 --max-time 20 $sumUrl -o $sumPath
    if ($LASTEXITCODE -ne 0) { throw "curl failed downloading SHA256SUMS.txt ($LASTEXITCODE)" }
} else {
    Invoke-WebRequest -Uri $zipUrl -OutFile $zipPath -TimeoutSec 90
    Invoke-WebRequest -Uri $sumUrl -OutFile $sumPath -TimeoutSec 20
}

$actual = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$sums = (Get-Content $sumPath -Raw).ToLowerInvariant()
if (-not $sums.Contains($actual)) {
    throw "SHA-256 verification failed for VISE bundle ($actual)"
}

$ext = Join-Path $work 'extracted'
Expand-Archive -Path $zipPath -DestinationPath $ext -Force
$core = Get-ChildItem $ext -Recurse -Filter 'vise_core.dll' | Select-Object -First 1
if (-not $core) { throw 'Extracted VISE bundle is missing vise_core.dll' }
Write-Output "VISE_VER=$ver"
Write-Output "VISE_ROOT=$($core.DirectoryName)"
"#;

    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps_script])
        .env("BESO_VISE_WORK", &work)
        .creation_flags(CREATE_NO_WINDOW);
    let output = cmd
        .output()
        .map_err(|e| format!("Failed launching PowerShell downloader: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let _ = fs::remove_dir_all(&work);
        return Err(if stderr.is_empty() {
            "VISE download failed (check internet/firewall).".into()
        } else {
            stderr.lines().next().unwrap_or("VISE download failed").to_owned()
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut ver = String::from("latest");
    let mut root: Option<PathBuf> = None;
    for line in stdout.lines() {
        if let Some(v) = line.strip_prefix("VISE_VER=") {
            ver = v.trim().to_owned();
        } else if let Some(r) = line.strip_prefix("VISE_ROOT=") {
            root = Some(PathBuf::from(r.trim()));
        }
    }
    let root = root.ok_or_else(|| {
        let _ = fs::remove_dir_all(&work);
        "Could not locate extracted VISE root.".to_owned()
    })?;
    Ok((ver, root, work))
}

/// 1-click "You Do It" VISE installer with SHA-256 verification and automatic offline local-port fallback.
pub fn install_vise_to_runners(targets: &[PathBuf], all_detected: &[PathBuf]) -> Result<String, String> {
    if let Some(proc_name) = detect_running_runner() {
        return Err(format!("Close {proc_name} first, then click You Do It again."));
    }
    let valid_targets: Vec<PathBuf> = targets.iter().filter(|p| p.is_dir()).cloned().collect();
    if valid_targets.is_empty() {
        return Err("Select a valid GTA VI runner folder first.".into());
    }

    #[cfg(windows)]
    {
        match download_and_extract_vise_bundle() {
            Ok((ver, src_root, work_dir)) => {
                let mut res = Ok(());
                for dst in &valid_targets {
                    if let Err(e) = copy_vise_from_source(&src_root, dst) {
                        res = Err(e);
                        break;
                    }
                }
                let _ = fs::remove_dir_all(&work_dir);
                res?;
                Ok(format!(
                    "Installed VISE v{ver} (SHA-256 verified) to {} port(s) — restart GTA VI.",
                    valid_targets.len()
                ))
            }
            Err(net_err) => {
                // Automatic offline fallback: clone VISE from another healthy port on this PC
                match try_clone_vise_from_local_port(&valid_targets, all_detected) {
                    Ok(msg) => Ok(msg),
                    Err(_) => Err(format!(
                        "Auto-install failed ({net_err}). Use 'Get VISE Manually' in Settings → Troubleshooting."
                    )),
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = all_detected;
        Err("1-click VISE auto-install is supported on Windows only.".into())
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
    let _ = Command::new("explorer.exe").arg(target).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_detects_xinput_off_stale_plugin_and_bad_dgtex() {
        let tmp = std::env::temp_dir().join("beso_diag_unit_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("plugins")).unwrap();
        fs::create_dir_all(tmp.join("menyooStuff").join("plugins")).unwrap();
        fs::create_dir_all(tmp.join("mods").join("textures").join("custom-optics")).unwrap();
        fs::write(tmp.join("xinput1_4.dll.off"), b"stub").unwrap();
        fs::write(tmp.join("plugins").join("vise-textures.asi"), b"stub").unwrap();
        fs::write(tmp.join("menyooStuff").join("plugins").join("CustomOpticsLive.dll"), b"stub").unwrap();
        fs::write(tmp.join("mods").join("textures").join("custom-optics").join("broken.dgtex"), b"BAD").unwrap();
        let mut valid_dgtex = vec![0u8; 512];
        valid_dgtex[..4].copy_from_slice(b"DGTX");
        valid_dgtex[4..8].copy_from_slice(&2u32.to_le_bytes());
        fs::write(
            tmp.join("mods").join("textures").join("custom-optics").join("good.dgtex"),
            &valid_dgtex,
        )
        .unwrap();

        let rep = run_diagnostics(&tmp, None);
        assert_eq!(rep.active_dgtex_count, 2);
        assert!(rep.has_issues());
        assert!(rep.has_auto_fixes());
        assert!(rep.items.iter().any(|i| i.fix == Some(QuickFix::EnableXinputProxy)));
        assert!(rep.items.iter().any(|i| i.fix == Some(QuickFix::CleanStaleLivePlugin)));
        assert!(rep
            .items
            .iter()
            .any(|i| i.title.contains("Corrupted .dgtex") && i.detail.starts_with("1 installed")));

        fs::remove_file(tmp.join("mods").join("textures").join("custom-optics").join("broken.dgtex")).unwrap();
        let rep_clean = run_diagnostics(&tmp, None);
        assert_eq!(rep_clean.active_dgtex_count, 1);
        assert!(!rep_clean.items.iter().any(|i| i.title.contains("Corrupted .dgtex")));

        fix_enable_xinput(&tmp).unwrap();
        fix_clean_stale_live_plugins(&tmp).unwrap();
        assert!(tmp.join("xinput1_4.dll").is_file());
        assert!(find_stale_live_plugins(&tmp).is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn offline_clone_fallback_and_xinput_rollback_work() {
        let base = std::env::temp_dir().join("beso_vise_clone_unit_test");
        let _ = fs::remove_dir_all(&base);
        let donor = base.join("VODKA");
        let target = base.join("darner");
        fs::create_dir_all(donor.join("plugins")).unwrap();
        fs::create_dir_all(donor.join("profiles")).unwrap();
        fs::create_dir_all(&target).unwrap();

        fs::write(donor.join("xinput1_4.dll"), b"vise-proxy").unwrap();
        fs::write(donor.join("vise_core.dll"), b"vise-core").unwrap();
        fs::write(donor.join("plugins").join("vise-textures.asi"), b"tex").unwrap();
        fs::write(donor.join("plugins").join("vise-vfs.asi"), b"vfs").unwrap();
        fs::write(donor.join("profiles").join("1.0.2.1.json"), b"{}").unwrap();
        // Pre-existing non-VISE xinput1_4.dll in target must be backed up
        fs::write(target.join("xinput1_4.dll"), b"orig-proxy").unwrap();

        let msg = try_clone_vise_from_local_port(&[target.clone()], &[donor.clone(), target.clone()]).unwrap();
        assert!(msg.contains("offline fallback"));
        assert!(has_complete_vise(&target));
        assert_eq!(fs::read(target.join("xinput1_4.dll")).unwrap(), b"vise-proxy");
        assert_eq!(fs::read(target.join("xinput1_4.dll.pre-vise.bak")).unwrap(), b"orig-proxy");

        rollback_vise_xinput(&target).unwrap();
        assert_eq!(fs::read(target.join("xinput1_4.dll")).unwrap(), b"orig-proxy");

        let _ = fs::remove_dir_all(&base);
    }
}
