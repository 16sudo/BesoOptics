//! Zero-dependency Windows WinHTTP GitHub Release update checker (`16sudo/BesoOptics`).
//!
//! Runs on a background thread with 3s timeouts, never blocks startup, and fails silently offline.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_RELEASES_URL: &str = "https://github.com/16sudo/BesoOptics/releases/latest";
pub const REPO_ISSUES_URL: &str = "https://github.com/16sudo/BesoOptics/issues/new/choose";

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    UpToDate { latest_tag: String },
    UpdateAvailable { latest_tag: String, url: String, notes: String },
    OfflineOrError(String),
}

fn auto_update_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("BesoOptics").join("auto_update.txt")
}

pub fn load_auto_update() -> bool {
    match fs::read_to_string(auto_update_path()) {
        Ok(s) => parse_auto_update(&s),
        Err(_) => true,
    }
}

fn parse_auto_update(s: &str) -> bool {
    let t = s.trim();
    !(t.eq_ignore_ascii_case("0") || t.eq_ignore_ascii_case("false") || t.eq_ignore_ascii_case("off"))
}

pub fn save_auto_update(enabled: bool) {
    let p = auto_update_path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(p, if enabled { "1" } else { "0" });
}

pub fn spawn_update_check() -> Receiver<UpdateStatus> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let res = check_latest_release();
        let _ = tx.send(res);
    });
    rx
}

fn check_latest_release() -> UpdateStatus {
    #[cfg(windows)]
    {
        match winhttp_get_json("api.github.com", "/repos/16sudo/BesoOptics/releases/latest") {
            Ok(body) => parse_release_response(&body, CURRENT_VERSION),
            Err(e) => UpdateStatus::OfflineOrError(e),
        }
    }
    #[cfg(not(windows))]
    {
        UpdateStatus::OfflineOrError("Update check supported on Windows only".into())
    }
}

pub fn parse_release_response(json_body: &str, current_ver: &str) -> UpdateStatus {
    let Some(tag) = extract_json_string(json_body, "tag_name") else {
        if let Some(msg) = extract_json_string(json_body, "message") {
            let msg = msg.trim();
            if !msg.is_empty() {
                if msg.to_ascii_lowercase().contains("rate limit") {
                    return UpdateStatus::OfflineOrError(
                        "GitHub API rate limit reached — try again later".into(),
                    );
                }
                return UpdateStatus::OfflineOrError(format!("GitHub API: {msg}"));
            }
        }
        return UpdateStatus::OfflineOrError("No release tag found".into());
    };
    let url = extract_json_string(json_body, "html_url")
        .filter(|u| {
            let lower = u.to_ascii_lowercase();
            lower.starts_with("https://") || lower.starts_with("http://")
        })
        .unwrap_or_else(|| REPO_RELEASES_URL.to_owned());
    let notes = format_changelog_preview(&extract_json_string(json_body, "body").unwrap_or_default());

    match (parse_semver(&tag), parse_semver(current_ver)) {
        (Some(latest), Some(cur)) if latest > cur => UpdateStatus::UpdateAvailable { latest_tag: tag, url, notes },
        (Some(_), Some(_)) => UpdateStatus::UpToDate { latest_tag: tag },
        _ => UpdateStatus::OfflineOrError(format!("Unrecognized version tag: {tag}")),
    }
}

pub fn format_changelog_preview(raw: &str) -> String {
    const MAX_LINES: usize = 5;
    const MAX_CHARS: usize = 280;
    let mut lines: Vec<String> = Vec::new();
    let mut total_chars = 0usize;
    for line in raw.lines() {
        let cleaned = line.trim().trim_start_matches('#').trim().replace("**", "");
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        let remaining = MAX_CHARS.saturating_sub(total_chars);
        if lines.len() >= MAX_LINES || remaining == 0 {
            ellipsize_last(&mut lines);
            break;
        }
        let count = trimmed.chars().count();
        if count > remaining {
            let take = remaining.saturating_sub(1);
            let mut cut: String = trimmed.chars().take(take).collect();
            cut = cut.trim_end().to_owned();
            cut.push('…');
            lines.push(cut);
            break;
        }
        total_chars += count;
        lines.push(trimmed.to_owned());
    }
    lines.join("\n")
}

fn ellipsize_last(lines: &mut [String]) {
    if let Some(last) = lines.last_mut() {
        if !last.ends_with('…') {
            last.push('…');
        }
    }
}

pub fn parse_semver(s: &str) -> Option<(u32, u32, u32)> {
    let clean = s.trim().trim_start_matches(['v', 'V']);
    let core = clean.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = json.find(&needle)?;
    let rest = &json[start + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    let after_quote = after_colon.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = after_quote.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                let esc = chars.next()?;
                match esc {
                    'n' => out.push('\n'),
                    'r' => {}
                    't' | 'b' | 'f' => out.push(' '),
                    'u' => {
                        let code = read_hex4(&mut chars)?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            let mut look = chars.clone();
                            let low = (look.next() == Some('\\') && look.next() == Some('u'))
                                .then(|| read_hex4(&mut look))
                                .flatten();
                            if let Some(low) = low.filter(|l| (0xDC00..=0xDFFF).contains(l)) {
                                chars = look;
                                let cp = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                            } else {
                                out.push('\u{FFFD}');
                            }
                        } else {
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                    }
                    other => out.push(other),
                }
            }
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

fn read_hex4(chars: &mut std::str::Chars<'_>) -> Option<u32> {
    let mut value = 0u32;
    for _ in 0..4 {
        let c = chars.next()?;
        value = value * 16 + c.to_digit(16)?;
    }
    Some(value)
}

#[cfg(windows)]
pub fn open_url_in_browser(url: &str) {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> *mut c_void;
    }
    let op: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = std::ffi::OsStr::new(url).encode_wide().chain(Some(0)).collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        );
    }
}

#[cfg(not(windows))]
pub fn open_url_in_browser(_url: &str) {}

#[cfg(windows)]
fn winhttp_get_json(host: &str, path: &str) -> Result<String, String> {
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
    const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(
            ua: *const u16,
            access_type: u32,
            proxy: *const u16,
            proxy_bypass: *const u16,
            flags: u32,
        ) -> *mut c_void;
        fn WinHttpSetTimeouts(
            handle: *mut c_void,
            resolve_ms: i32,
            connect_ms: i32,
            send_ms: i32,
            recv_ms: i32,
        ) -> i32;
        fn WinHttpConnect(session: *mut c_void, server: *const u16, port: u16, reserved: u32) -> *mut c_void;
        fn WinHttpOpenRequest(
            connect: *mut c_void,
            verb: *const u16,
            object_name: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept_types: *const *const u16,
            flags: u32,
        ) -> *mut c_void;
        fn WinHttpAddRequestHeaders(request: *mut c_void, headers: *const u16, len: u32, modifiers: u32) -> i32;
        fn WinHttpSendRequest(
            request: *mut c_void,
            headers: *const u16,
            headers_len: u32,
            optional: *const c_void,
            optional_len: u32,
            total_len: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
        fn WinHttpQueryDataAvailable(request: *mut c_void, available: *mut u32) -> i32;
        fn WinHttpReadData(request: *mut c_void, buf: *mut u8, to_read: u32, read: *mut u32) -> i32;
        fn WinHttpCloseHandle(handle: *mut c_void) -> i32;
    }

    let wide = |s: &str| -> Vec<u16> { std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect() };

    struct HandleGuard(*mut c_void);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    let ua = wide(&format!("BesoOptics/{CURRENT_VERSION}"));
    let session = HandleGuard(unsafe {
        WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err("WinHttpOpen failed".into());
    }
    unsafe { WinHttpSetTimeouts(session.0, 3000, 3000, 3000, 3000) };

    let host_w = wide(host);
    let conn = HandleGuard(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0) });
    if conn.0.is_null() {
        return Err("WinHttpConnect failed".into());
    }

    let verb = wide("GET");
    let path_w = wide(path);
    let req = HandleGuard(unsafe {
        WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if req.0.is_null() {
        return Err("WinHttpOpenRequest failed".into());
    }

    let hdr = wide("Accept: application/vnd.github+json\r\n");
    unsafe { WinHttpAddRequestHeaders(req.0, hdr.as_ptr(), (hdr.len() - 1) as u32, WINHTTP_ADDREQ_FLAG_ADD) };

    if unsafe { WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) } == 0 {
        return Err("Offline or request timed out".into());
    }
    if unsafe { WinHttpReceiveResponse(req.0, std::ptr::null_mut()) } == 0 {
        return Err("No response from GitHub".into());
    }

    let mut data = Vec::new();
    const MAX_BODY: usize = 256 * 1024;
    loop {
        let mut avail = 0u32;
        if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) } == 0 {
            return Err("Connection lost while reading response".into());
        }
        if avail == 0 {
            break;
        }
        if data.len() >= MAX_BODY {
            break;
        }
        let to_read = (avail as usize).min(MAX_BODY - data.len());
        let mut chunk = vec![0u8; to_read];
        let mut read = 0u32;
        if unsafe { WinHttpReadData(req.0, chunk.as_mut_ptr(), to_read as u32, &mut read) } == 0 {
            return Err("Connection lost while reading response".into());
        }
        if read == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..read as usize]);
    }

    String::from_utf8(data).map_err(|_| "Invalid UTF-8 from GitHub API".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_and_tag_parsing() {
        assert_eq!(parse_semver("v2.3.0"), Some((2, 3, 0)));
        assert_eq!(parse_semver("2.4.1-beta"), Some((2, 4, 1)));
        assert!(parse_semver("v2.4.0") > parse_semver("2.3.0"));
        assert!(parse_semver("v2.3.0") == parse_semver("2.3.0"));

        let sample = r###"{"tag_name":"v2.4.0","html_url":"https://github.com/16sudo/BesoOptics/releases/tag/v2.4.0","body":"## What's New\r\n- **Real 3D optics**\n- Faster caching"}"###;
        match parse_release_response(sample, "2.3.0") {
            UpdateStatus::UpdateAvailable { latest_tag, url, notes } => {
                assert_eq!(latest_tag, "v2.4.0");
                assert!(url.contains("v2.4.0"));
                assert!(notes.contains("Real 3D optics") && notes.contains("Faster caching"));
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }

        match parse_release_response(sample, "2.4.0") {
            UpdateStatus::UpToDate { latest_tag } => assert_eq!(latest_tag, "v2.4.0"),
            other => panic!("expected UpToDate, got {other:?}"),
        }
    }

    #[test]
    fn changelog_preview_truncates_without_dropping_content() {
        let long = "A".repeat(400);
        let preview = format_changelog_preview(&long);
        assert_eq!(preview.chars().count(), 280);
        assert!(preview.ends_with('…'));

        let many = (1..=8).map(|i| format!("- Change {i}")).collect::<Vec<_>>().join("\n");
        let preview = format_changelog_preview(&many);
        assert_eq!(preview.lines().count(), 5);
        assert!(preview.ends_with('…'));
        assert!(preview.contains("Change 5"));
        assert!(!preview.contains("Change 6"));

        assert_eq!(format_changelog_preview("  \n### \n"), "");
        assert_eq!(format_changelog_preview("## What's New\r\n- **Fix**"), "What's New\n- Fix");
    }

    #[test]
    fn rate_limit_and_malformed_release_errors_are_descriptive() {
        let rate_limited = r#"{"message":"API rate limit exceeded for 1.2.3.4.","documentation_url":"https://docs.github.com"}"#;
        match parse_release_response(rate_limited, "3.1.0") {
            UpdateStatus::OfflineOrError(msg) => assert!(msg.contains("rate limit")),
            other => panic!("expected OfflineOrError, got {other:?}"),
        }
        match parse_release_response(r#"{"message":"Not Found"}"#, "3.1.0") {
            UpdateStatus::OfflineOrError(msg) => assert_eq!(msg, "GitHub API: Not Found"),
            other => panic!("expected OfflineOrError, got {other:?}"),
        }
        match parse_release_response(r#"{"tag_name":"v3.2.0","html_url":"javascript:alert(1)","body":"- Fix \u2014 thing\n- **Bold**"}"#, "3.1.0") {
            UpdateStatus::UpdateAvailable { url, notes, .. } => {
                assert_eq!(url, REPO_RELEASES_URL);
                assert!(notes.contains('—'));
                assert!(notes.contains("- Bold"));
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }
    }

    #[test]
    fn auto_update_flag_parsing_accepts_only_explicit_off_values() {
        assert!(!parse_auto_update("0"));
        assert!(!parse_auto_update("false"));
        assert!(!parse_auto_update(" OFF "));
        assert!(parse_auto_update("1"));
        assert!(parse_auto_update(""));
        assert!(parse_auto_update("yes"));
    }
}
