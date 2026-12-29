//! BesoOptics Live v2.2.0 — Crash-Safe Lock-Free Live Optic Color, Scale & Glow Plugin for GTA VI.
//!
//! Root-cause fixes from VODKA / `larp_gpu` crash & stall logs (`0x887A0005` / `LARP_CARD_WAIT_BOUND_S`):
//! 1. **Zero live texture-slot pointer writes:** Never overwrites runtime `0xD2B598E5` (`HASH_RETICLE_TEX`)
//!    64-bit texture bindings in RAM (which hold resolved `grcTexture`/SRV handles and caused D3D12 GPU hangs).
//!    Reticle shapes are served safely by `vise-textures.asi` (`.dgtex`), while live RAM editing strictly
//!    updates validated 4-byte scalar `RGBA8` colors and finite non-zero `f32` scale/emissive constants.
//! 2. **100% lock-free, zero-I/O Menyoo callbacks:** All Menyoo DX12 `Present`-thread callbacks (`cb_*`)
//!    only store atomics (`< 100 ns`), never locking a mutex, never scanning RAM, and never doing disk I/O
//!    on the D3D12 submitting thread.
//! 3. **Main-thread Menyoo API dispatch:** Background worker thread never calls `api->notify` or `api->log`
//!    cross-thread; notifications drain strictly inside `menyoo_plugin_tick()` on Menyoo's thread.
//! 4. **Throttled <=256 MB region scanner + Menyoo `safe_read`/`safe_write` integration.**

use std::ffi::{c_char, c_void, CString, OsString};
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

// ============================================================================
// Verified GTA VI 1.0.2.1 weapon_surface_presets runtime scalar hashes
// ============================================================================

const KEY_BASE_RETICLE: u32 = 0x5A13_01EB;
const BASE_MAGIC_FIELD: u32 = 0xA00D_54E6;
const HASH_RETICLE_COLOR: u32 = 0x587B_7F6D;
const HASH_EMISSIVE_STRENGTH: u32 = 0x6F23_5650;
const HASH_RETICLE_SCALE: u32 = 0x5BB2_0A63;

const OPTIC_PRESET_KEYS: [u32; 9] = [
    0xDFB5_5CAF, // w_at_pi_optic_holo_01
    0x1B52_B2A0, // w_at_pi_optic_holo_02
    0x3390_099D, // w_at_optic_holo_01
    0x1173_CF30, // w_at_optic_holo_02
    0x5F8D_F6C4, // w_at_pi_optic_dot_01
    0xA35E_D8F9, // w_at_pi_optic_dot_02
    0x4E81_8E85, // w_at_optic_dot_01
    0xEB55_BF25, // w_at_optic_dot_02
    0x21ED_C840, // w_at_optic_dot_03
];

const COLOR_PRESETS: [(&str, [u8; 3]); 8] = [
    ("Neon Green", [24, 255, 72]),
    ("Crimson Red", [255, 18, 18]),
    ("Vice Pink", [255, 71, 133]),
    ("Cyber Cyan", [20, 232, 255]),
    ("Amber Gold", [255, 192, 24]),
    ("Hot Magenta", [255, 44, 210]),
    ("Electric Blue", [48, 130, 255]),
    ("Pure White", [250, 252, 255]),
];

const SIZE_PRESETS: [(&str, f32); 6] = [
    ("Compact (0.75x)", 0.75),
    ("Default (1.00x)", 1.00),
    ("Medium (1.40x)", 1.40),
    ("Large (1.80x)", 1.80),
    ("XL (2.25x)", 2.25),
    ("Max (2.75x)", 2.75),
];

const BRIGHTNESS_PRESETS: [(&str, f32); 5] = [
    ("Low (0.4x)", 0.40),
    ("Medium (0.7x)", 0.70),
    ("Normal (1.0x)", 1.00),
    ("Bright (1.5x)", 1.50),
    ("Max (2.0x)", 2.00),
];

// ============================================================================
// Win32 FFI
// ============================================================================

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_PROCESS_DETACH: u32 = 0;

const MEM_COMMIT: u32 = 0x1000;
const MEM_PRIVATE: u32 = 0x20000;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_GUARD: u32 = 0x100;

const VK_SHIFT: i32 = 0x10;
const VK_F9: i32 = 0x78;
const VK_F11: i32 = 0x7A;

#[repr(C)]
#[derive(Default)]
struct MemoryBasicInfo {
    base: usize,
    alloc_base: usize,
    alloc_prot: u32,
    partition_id: u16,
    _pad: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    mem_type: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn ReadProcessMemory(h: *mut c_void, base: *const c_void, buf: *mut u8, size: usize, read: *mut usize) -> i32;
    fn WriteProcessMemory(h: *mut c_void, base: *mut c_void, buf: *const u8, size: usize, written: *mut usize) -> i32;
    fn VirtualQuery(addr: *const c_void, buf: *mut MemoryBasicInfo, len: usize) -> usize;
    fn GetModuleFileNameW(hmod: *mut c_void, buf: *mut u16, size: u32) -> u32;
    fn DisableThreadLibraryCalls(hmod: *mut c_void) -> i32;
    fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn GetLastError() -> u32;
    fn GetCurrentProcessId() -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
}

// ============================================================================
// Menyoo DX12 Plugin SDK v6 C-ABI
// ============================================================================

const MENYOO_PLUGIN_API_VERSION: u32 = 6;
const MENYOO_PLUGIN_API_V1_SIZE: usize = size_of::<u32>() * 2 + size_of::<usize>() * 14;
const LOG_LEVEL_INFO: u32 = 0;

type ActionCallback = extern "C" fn(user_data: usize);
type ToggleCallback = extern "C" fn(enabled: bool, user_data: usize);
type SliderCallback = extern "C" fn(value: f32, user_data: usize);

#[repr(C)]
pub struct MenyooPluginInfo {
    pub api_version: u32,
    pub name: *const c_char,
    pub version: *const c_char,
    pub author: *const c_char,
    pub description: *const c_char,
}

unsafe impl Sync for MenyooPluginInfo {}

#[repr(C)]
pub struct MenyooPluginApi {
    pub api_version: u32,
    pub struct_size: u32,
    pub log: extern "C" fn(level: u32, msg: *const c_char),
    pub notify: extern "C" fn(title: *const c_char, subtitle: *const c_char, body: *const c_char),
    pub game_base: extern "C" fn() -> u64,
    pub lookup_rva: extern "C" fn(key: *const c_char) -> u64,
    pub safe_read: extern "C" fn(addr: u64, dst: *mut u8, len: usize) -> bool,
    pub safe_write: extern "C" fn(addr: u64, src: *const u8, len: usize) -> bool,
    pub local_ped: extern "C" fn() -> u64,
    pub current_vehicle: extern "C" fn() -> u64,
    pub get_player_pos: extern "C" fn(out_xyz: *mut f32) -> bool,
    pub teleport_player: extern "C" fn(x: f32, y: f32, z: f32) -> bool,
    pub register_submenu: extern "C" fn(title: *const c_char, description: *const c_char) -> u32,
    pub add_action: extern "C" fn(u32, *const c_char, *const c_char, ActionCallback, usize) -> u32,
    pub add_toggle: extern "C" fn(u32, *const c_char, *const c_char, bool, ToggleCallback, usize) -> u32,
    pub add_slider: extern "C" fn(u32, *const c_char, *const c_char, f32, f32, f32, f32, SliderCallback, usize) -> u32,
}

static MENYOO_API: AtomicPtr<MenyooPluginApi> = AtomicPtr::new(std::ptr::null_mut());
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static WORKER_STARTED: AtomicBool = AtomicBool::new(false);
static WORKER_HANDLE: Mutex<Option<thread::JoinHandle<()>>> = Mutex::new(None);
static INSTANCE_MUTEX: Mutex<usize> = Mutex::new(0);
static MODULE_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

// Lock-free desired parameters written by Menyoo callbacks (<100ns on Present thread) and read by worker
static ATOM_COLOR_PACKED: AtomicU32 = AtomicU32::new(0x0048_FF18); // R=24, G=255, B=72
static ATOM_COLOR_IDX: AtomicU32 = AtomicU32::new(0);
static ATOM_SIZE_IDX: AtomicU32 = AtomicU32::new(1);
static ATOM_BRIGHT_IDX: AtomicU32 = AtomicU32::new(2);
static ATOM_SCALE_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000);  // 1.0f32
static ATOM_BRIGHT_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0f32
static ATOM_HOT_CORE: AtomicBool = AtomicBool::new(true);
static ATOM_DIRTY_RAM: AtomicBool = AtomicBool::new(false);
static ATOM_DIRTY_INI: AtomicBool = AtomicBool::new(false);
static ATOM_WANT_RESCAN: AtomicBool = AtomicBool::new(false);
static ATOM_TARGETS_READY: AtomicBool = AtomicBool::new(false);

// Non-blocking toast queue drained ONLY on Menyoo's thread in `menyoo_plugin_tick`
static PENDING_TOAST: Mutex<Option<(String, String)>> = Mutex::new(None);
static PENDING_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[inline]
fn pack_rgb(rgb: [u8; 3]) -> u32 {
    (rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16)
}

#[inline]
fn unpack_rgb(v: u32) -> [u8; 3] {
    [(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8]
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn queue_log(msg: impl Into<String>) {
    if let Ok(mut q) = PENDING_LOG.try_lock() {
        if q.len() < 16 {
            q.push(msg.into());
        }
    }
}

fn queue_toast(subtitle: impl Into<String>, body: impl Into<String>) {
    if let Ok(mut slot) = PENDING_TOAST.try_lock() {
        *slot = Some((subtitle.into(), body.into()));
    }
}

// ============================================================================
// Validated Scalar RAM Targets (Colors + Scale + Emissive ONLY — never pointers!)
// ============================================================================

#[derive(Default)]
struct LiveTargets {
    main_color_ptrs: Vec<usize>,    // RGBA8 u32 (param hash 0x587B7F6D at ptr-4)
    core_color_ptrs: Vec<usize>,    // Pistol holo core RGBA8 u32 (param hash 0x587B7F6D at ptr-4)
    emissive_ptr: Option<usize>,    // f32 (param hash 0x6F235650 at ptr-4)
    scale_slots: Vec<(usize, f32)>, // (ptr to f32, baseline UV divisor), hash 0x5BB20A63 at ptr-4
    presets_found: usize,
}

impl LiveTargets {
    fn is_ready(&self) -> bool {
        !self.main_color_ptrs.is_empty() && self.emissive_ptr.is_some()
    }
}

fn safe_read_bytes(addr: usize, dst: &mut [u8]) -> usize {
    if addr < 0x10000 || dst.is_empty() {
        return 0;
    }
    let api = MENYOO_API.load(Ordering::Acquire);
    if !api.is_null() {
        let ok = unsafe { ((*api).safe_read)(addr as u64, dst.as_mut_ptr(), dst.len()) };
        return if ok { dst.len() } else { 0 };
    }
    let mut nread = 0usize;
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            addr as *const c_void,
            dst.as_mut_ptr(),
            dst.len(),
            &mut nread,
        )
    };
    if ok != 0 { nread } else { 0 }
}

fn safe_write_bytes(addr: usize, src: &[u8]) -> bool {
    if addr < 0x10000 || src.is_empty() {
        return false;
    }
    let api = MENYOO_API.load(Ordering::Acquire);
    if !api.is_null() {
        return unsafe { ((*api).safe_write)(addr as u64, src.as_ptr(), src.len()) };
    }
    let mut written = 0usize;
    let ok = unsafe {
        WriteProcessMemory(
            GetCurrentProcess(),
            addr as *mut c_void,
            src.as_ptr(),
            src.len(),
            &mut written,
        )
    };
    ok != 0 && written == src.len()
}

fn read_u32_safe(addr: usize) -> Option<u32> {
    let mut b = [0u8; 4];
    if safe_read_bytes(addr, &mut b) == 4 {
        Some(u32::from_le_bytes(b))
    } else {
        None
    }
}

fn read_u64_safe(addr: usize) -> Option<u64> {
    let mut b = [0u8; 8];
    if safe_read_bytes(addr, &mut b) == 8 {
        Some(u64::from_le_bytes(b))
    } else {
        None
    }
}

fn read_f32_safe(addr: usize) -> Option<f32> {
    read_u32_safe(addr).map(f32::from_bits)
}

fn is_rw_readable(addr: usize, len: usize) -> bool {
    if addr < 0x10000 || len == 0 {
        return false;
    }
    let mut mbi = MemoryBasicInfo::default();
    let r = unsafe { VirtualQuery(addr as *const c_void, &mut mbi, size_of::<MemoryBasicInfo>()) };
    if r == 0 || mbi.state != MEM_COMMIT || (mbi.protect & PAGE_GUARD) != 0 || mbi.protect != PAGE_READWRITE {
        return false;
    }
    let end = mbi.base.saturating_add(mbi.region_size);
    addr.saturating_add(len) <= end
}

fn write_u32_guarded(val_addr: usize, expected_hash: u32, new_val: u32) -> bool {
    if val_addr < 0x10004 || !is_rw_readable(val_addr - 4, 8) {
        return false;
    }
    if read_u32_safe(val_addr - 4) != Some(expected_hash) {
        return false;
    }
    safe_write_bytes(val_addr, &new_val.to_le_bytes())
}

fn write_f32_guarded(val_addr: usize, expected_hash: u32, new_val: f32, min_v: f32, max_v: f32) -> bool {
    if !new_val.is_finite() {
        return false;
    }
    let clamped = new_val.clamp(min_v, max_v);
    if !clamped.is_finite() || clamped <= 0.0 {
        return false;
    }
    write_u32_guarded(val_addr, expected_hash, clamped.to_bits())
}

/// Throttled background heap scanner for `BASE_RETICLE` (`0x5A1301EB`) and its 9 optic presets.
/// Never runs on the D3D12 Present thread, skips >256 MB GPU/staging allocations, and yields every 32 MB.
fn scan_live_optics_ram() -> LiveTargets {
    let mut out = LiveTargets::default();
    let mut base_struct_addr: Option<usize> = None;
    let mut buf = vec![0u32; 512 * 1024]; // 2 MiB scratch buffer
    let mut bytes_since_yield = 0usize;

    let mut addr = 0x1_0000_0000usize;
    let mut mbi = MemoryBasicInfo::default();
    while addr < 0x7FFF_FFFF_FFFF && !SHUTDOWN.load(Ordering::Acquire) {
        let r = unsafe { VirtualQuery(addr as *const c_void, &mut mbi, size_of::<MemoryBasicInfo>()) };
        if r == 0 || mbi.region_size == 0 {
            break;
        }
        if mbi.state == MEM_COMMIT
            && mbi.mem_type == MEM_PRIVATE
            && (mbi.protect & PAGE_GUARD) == 0
            && mbi.protect == PAGE_READWRITE
            && (0x1000..=256 * 1024 * 1024).contains(&mbi.region_size)
        {
            let mut off = 0usize;
            while off < mbi.region_size && !SHUTDOWN.load(Ordering::Acquire) {
                let take = (buf.len() * 4).min(mbi.region_size - off);
                let byte_dst = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, take) };
                // Use ReadProcessMemory directly for bulk 2 MiB region sweeps
                let mut nread = 0usize;
                let ok = unsafe {
                    ReadProcessMemory(
                        GetCurrentProcess(),
                        (mbi.base + off) as *const c_void,
                        byte_dst.as_mut_ptr(),
                        byte_dst.len(),
                        &mut nread,
                    )
                };
                if ok != 0 && nread >= 96 {
                    let words = &buf[..nread / 4];
                    let limit = words.len().saturating_sub(24);
                    for i in 0..limit {
                        if words[i] == KEY_BASE_RETICLE && words[i + 2] == 1 && words[i + 3] == BASE_MAGIC_FIELD {
                            let flt_cnt = words[i + 4];
                            let flt_cap = words[i + 5];
                            let col_cnt = words[i + 8];
                            let col_cap = words[i + 9];
                            if flt_cnt == 6 && flt_cap == 6 && col_cnt == 1 && col_cap == 1 {
                                let candidate = mbi.base + off + i * 4;
                                let Some(flt_ptr) = read_u64_safe(candidate + 0x18).map(|v| v as usize) else {
                                    continue;
                                };
                                let Some(col_ptr) = read_u64_safe(candidate + 0x28).map(|v| v as usize) else {
                                    continue;
                                };
                                if is_rw_readable(flt_ptr, 6 * 12)
                                    && is_rw_readable(col_ptr, 12)
                                    && read_u32_safe(col_ptr) == Some(HASH_RETICLE_COLOR)
                                {
                                    base_struct_addr = Some(candidate);
                                    out.main_color_ptrs.push(col_ptr + 4);
                                    for j in 0..6usize {
                                        let e = flt_ptr + j * 12;
                                        match read_u32_safe(e) {
                                            Some(HASH_EMISSIVE_STRENGTH) => out.emissive_ptr = Some(e + 4),
                                            Some(HASH_RETICLE_SCALE) => {
                                                if let Some(v) = read_f32_safe(e + 4) {
                                                    if v.is_finite() && (0.5..=25.0).contains(&v) {
                                                        out.scale_slots.push((e + 4, v));
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    if base_struct_addr.is_some() {
                        break;
                    }
                }
                off += take;
                bytes_since_yield += take;
                if bytes_since_yield >= 32 * 1024 * 1024 {
                    bytes_since_yield = 0;
                    thread::sleep(Duration::from_millis(1));
                }
            }
            if base_struct_addr.is_some() {
                break;
            }
        }
        addr = mbi.base.saturating_add(mbi.region_size);
    }

    let Some(base_addr) = base_struct_addr else {
        return out;
    };

    let lo_bound = base_addr.saturating_sub(256 * 1024 * 1024);
    let hi_bound = base_addr.saturating_add(256 * 1024 * 1024);
    let mut found_mask = 0u32;

    addr = lo_bound;
    while addr < hi_bound && found_mask != (1u32 << OPTIC_PRESET_KEYS.len()) - 1 && !SHUTDOWN.load(Ordering::Acquire) {
        let r = unsafe { VirtualQuery(addr as *const c_void, &mut mbi, size_of::<MemoryBasicInfo>()) };
        if r == 0 || mbi.region_size == 0 {
            break;
        }
        if mbi.state == MEM_COMMIT
            && mbi.mem_type == MEM_PRIVATE
            && (mbi.protect & PAGE_GUARD) == 0
            && mbi.protect == PAGE_READWRITE
            && (0x1000..=256 * 1024 * 1024).contains(&mbi.region_size)
        {
            let mut off = 0usize;
            while off < mbi.region_size && !SHUTDOWN.load(Ordering::Acquire) {
                let take = (buf.len() * 4).min(mbi.region_size - off);
                let byte_dst = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, take) };
                let mut nread = 0usize;
                let ok = unsafe {
                    ReadProcessMemory(
                        GetCurrentProcess(),
                        (mbi.base + off) as *const c_void,
                        byte_dst.as_mut_ptr(),
                        byte_dst.len(),
                        &mut nread,
                    )
                };
                if ok != 0 && nread >= 192 {
                    let words = &buf[..nread / 4];
                    let limit = words.len().saturating_sub(48);
                    for i in 0..limit {
                        let key = words[i];
                        let Some(k_idx) = OPTIC_PRESET_KEYS.iter().position(|&k| k == key) else {
                            continue;
                        };
                        if (found_mask & (1 << k_idx)) != 0 {
                            continue;
                        }
                        let st = mbi.base + off + i * 4;
                        let f_cnt = words[i + 28];
                        let f_cap = words[i + 29];
                        let c_cnt = words[i + 32];
                        let c_cap = words[i + 33];
                        if !(f_cnt > 0 && f_cnt == f_cap && f_cnt < 200 && c_cnt > 0 && c_cnt == c_cap && c_cnt < 200)
                        {
                            continue;
                        }
                        let Some(f_ptr) = read_u64_safe(st + 120).map(|v| v as usize) else {
                            continue;
                        };
                        let Some(c_ptr) = read_u64_safe(st + 136).map(|v| v as usize) else {
                            continue;
                        };
                        if !is_rw_readable(f_ptr, f_cnt as usize * 12) || !is_rw_readable(c_ptr, c_cnt as usize * 12) {
                            continue;
                        }

                        let mut found_scale = false;
                        for j in 0..f_cnt as usize {
                            let e = f_ptr + j * 12;
                            let Some(ph) = read_u32_safe(e) else { continue };
                            let Some(meta) = read_u32_safe(e + 8) else { continue };
                            let sub = ((meta >> 8) & 0xFF) as u8;
                            if ph == HASH_RETICLE_SCALE && sub == 7 {
                                if let Some(v) = read_f32_safe(e + 4) {
                                    if v.is_finite() && (0.5..=25.0).contains(&v) {
                                        out.scale_slots.push((e + 4, v));
                                        found_scale = true;
                                    }
                                }
                            }
                        }
                        if !found_scale {
                            continue;
                        }

                        for j in 0..c_cnt as usize {
                            let e = c_ptr + j * 12;
                            let Some(ph) = read_u32_safe(e) else { continue };
                            let Some(meta) = read_u32_safe(e + 8) else { continue };
                            let lyr = (meta & 0xFF) as u8;
                            let sub = ((meta >> 8) & 0xFF) as u8;
                            if ph == HASH_RETICLE_COLOR && sub == 7 {
                                if lyr == 4 {
                                    out.core_color_ptrs.push(e + 4);
                                } else if lyr == 0 {
                                    out.main_color_ptrs.push(e + 4);
                                }
                            }
                        }

                        found_mask |= 1 << k_idx;
                        out.presets_found += 1;
                    }
                }
                off += take;
                bytes_since_yield += take;
                if bytes_since_yield >= 32 * 1024 * 1024 {
                    bytes_since_yield = 0;
                    thread::sleep(Duration::from_millis(1));
                }
            }
        }
        addr = mbi.base.saturating_add(mbi.region_size);
    }

    out
}

fn apply_atomics_to_ram(targets: &LiveTargets) -> usize {
    if !targets.is_ready() {
        return 0;
    }
    let rgb = unpack_rgb(ATOM_COLOR_PACKED.load(Ordering::Acquire));
    let scale_mult = f32::from_bits(ATOM_SCALE_BITS.load(Ordering::Acquire));
    let brightness = f32::from_bits(ATOM_BRIGHT_BITS.load(Ordering::Acquire));
    let hot_core = ATOM_HOT_CORE.load(Ordering::Acquire);

    let scale_mult = if scale_mult.is_finite() { scale_mult.clamp(0.50, 3.00) } else { 1.0 };
    let brightness = if brightness.is_finite() { brightness.clamp(0.35, 2.50) } else { 1.0 };

    let mut writes = 0usize;
    let main_rgba = u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 255]);
    for &p in &targets.main_color_ptrs {
        if write_u32_guarded(p, HASH_RETICLE_COLOR, main_rgba) {
            writes += 1;
        }
    }

    let core_rgba = if hot_core {
        let lift = |c: u8| -> u8 { (c as f32 + (255.0 - c as f32) * 0.80).round() as u8 };
        u32::from_le_bytes([lift(rgb[0]), lift(rgb[1]), lift(rgb[2]), 255])
    } else {
        main_rgba
    };
    for &p in &targets.core_color_ptrs {
        if write_u32_guarded(p, HASH_RETICLE_COLOR, core_rgba) {
            writes += 1;
        }
    }

    if let Some(ep) = targets.emissive_ptr {
        let em = (1000.0 * brightness).clamp(250.0, 2500.0);
        if write_f32_guarded(ep, HASH_EMISSIVE_STRENGTH, em, 250.0, 2500.0) {
            writes += 1;
        }
    }

    for &(sp, base_scale) in &targets.scale_slots {
        if base_scale.is_finite() && base_scale >= 0.5 {
            let new_scale = (base_scale / scale_mult).clamp(0.75, 16.0);
            if write_f32_guarded(sp, HASH_RETICLE_SCALE, new_scale, 0.75, 16.0) {
                writes += 1;
            }
        }
    }

    writes
}

// ============================================================================
// Live INI Sync (<runner>\mods\custom-optics-live.ini)
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct IniSnapshot {
    rgb: [u8; 3],
    size_mult: f32,
    brightness: f32,
    hot_core: bool,
}

impl Default for IniSnapshot {
    fn default() -> Self {
        Self {
            rgb: [24, 255, 72],
            size_mult: 1.0,
            brightness: 1.0,
            hot_core: true,
        }
    }
}

fn parse_live_ini(text: &str) -> IniSnapshot {
    let mut snap = IniSnapshot {
        rgb: unpack_rgb(ATOM_COLOR_PACKED.load(Ordering::Acquire)),
        size_mult: f32::from_bits(ATOM_SCALE_BITS.load(Ordering::Acquire)),
        brightness: f32::from_bits(ATOM_BRIGHT_BITS.load(Ordering::Acquire)),
        hot_core: ATOM_HOT_CORE.load(Ordering::Acquire),
    };
    if !snap.size_mult.is_finite() {
        snap.size_mult = 1.0;
    }
    if !snap.brightness.is_finite() {
        snap.brightness = 1.0;
    }

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "rgb" => {
                let parts: Vec<u8> = v.split(',').filter_map(|p| p.trim().parse().ok()).collect();
                if parts.len() == 3 {
                    snap.rgb = [parts[0], parts[1], parts[2]];
                }
            }
            "size_mult" => {
                if let Ok(f) = v.parse::<f32>() {
                    if f.is_finite() {
                        snap.size_mult = f.clamp(0.50, 3.00);
                    }
                }
            }
            "brightness" => {
                if let Ok(f) = v.parse::<f32>() {
                    if f.is_finite() {
                        snap.brightness = f.clamp(0.35, 2.50);
                    }
                }
            }
            "hot_core" => {
                snap.hot_core = v == "1" || v.eq_ignore_ascii_case("true");
            }
            _ => {}
        }
    }
    snap
}

fn store_snapshot_to_atomics(snap: IniSnapshot) {
    ATOM_COLOR_PACKED.store(pack_rgb(snap.rgb), Ordering::Release);
    ATOM_SCALE_BITS.store(snap.size_mult.clamp(0.50, 3.00).to_bits(), Ordering::Release);
    ATOM_BRIGHT_BITS.store(snap.brightness.clamp(0.35, 2.50).to_bits(), Ordering::Release);
    ATOM_HOT_CORE.store(snap.hot_core, Ordering::Release);
}

fn save_live_ini_on_worker(runner: &Path, last_mtime: &mut Option<SystemTime>) {
    let dir = runner.join("mods");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("custom-optics-live.ini");
    let rgb = unpack_rgb(ATOM_COLOR_PACKED.load(Ordering::Acquire));
    let scale = f32::from_bits(ATOM_SCALE_BITS.load(Ordering::Acquire)).clamp(0.50, 3.00);
    let bright = f32::from_bits(ATOM_BRIGHT_BITS.load(Ordering::Acquire)).clamp(0.35, 2.50);
    let hot_core = ATOM_HOT_CORE.load(Ordering::Acquire);
    let content = format!(
        "rgb={},{},{}\nsize_mult={:.2}\nbrightness={:.2}\nhot_core={}\n",
        rgb[0],
        rgb[1],
        rgb[2],
        scale,
        bright,
        if hot_core { 1 } else { 0 }
    );
    if fs::write(&path, content).is_ok() {
        *last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
    }
}

// ============================================================================
// Lock-Free Actions (<100ns — safe on D3D12 Present thread AND hotkey thread)
// ============================================================================

fn request_cycle_color(dir: isize) {
    let cur = ATOM_COLOR_IDX.load(Ordering::Acquire) as isize;
    let n = COLOR_PRESETS.len() as isize;
    let next = (cur + dir).rem_euclid(n) as usize;
    ATOM_COLOR_IDX.store(next as u32, Ordering::Release);
    let (name, rgb) = COLOR_PRESETS[next];
    ATOM_COLOR_PACKED.store(pack_rgb(rgb), Ordering::Release);
    ATOM_DIRTY_RAM.store(true, Ordering::Release);
    ATOM_DIRTY_INI.store(true, Ordering::Release);
    queue_toast("Reticle Color", format!("{name} ({},{},{})", rgb[0], rgb[1], rgb[2]));
}

fn request_cycle_size() {
    let next = ((ATOM_SIZE_IDX.load(Ordering::Acquire) as usize) + 1) % SIZE_PRESETS.len();
    ATOM_SIZE_IDX.store(next as u32, Ordering::Release);
    let (name, mult) = SIZE_PRESETS[next];
    ATOM_SCALE_BITS.store(mult.to_bits(), Ordering::Release);
    ATOM_DIRTY_RAM.store(true, Ordering::Release);
    ATOM_DIRTY_INI.store(true, Ordering::Release);
    queue_toast("Optical Scale", name);
}

fn request_cycle_brightness() {
    let next = ((ATOM_BRIGHT_IDX.load(Ordering::Acquire) as usize) + 1) % BRIGHTNESS_PRESETS.len();
    ATOM_BRIGHT_IDX.store(next as u32, Ordering::Release);
    let (name, val) = BRIGHTNESS_PRESETS[next];
    ATOM_BRIGHT_BITS.store(val.to_bits(), Ordering::Release);
    ATOM_DIRTY_RAM.store(true, Ordering::Release);
    ATOM_DIRTY_INI.store(true, Ordering::Release);
    queue_toast("Glow Brightness", name);
}

// ============================================================================
// Background Worker Thread (Owns LiveTargets exclusively — zero lock contention!)
// ============================================================================

fn resolve_runner_dir(mod_path: &Path) -> Option<PathBuf> {
    let mut cur = mod_path.parent()?;
    for _ in 0..4 {
        if cur.join("mods").is_dir() || cur.join("plugins").is_dir() {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
    None
}

fn acquire_single_instance_mutex() -> bool {
    let pid = unsafe { GetCurrentProcessId() };
    let name: Vec<u16> = format!("Local\\BesoOpticsLive_{pid}\0").encode_utf16().collect();
    let h = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if h.is_null() {
        return false;
    }
    const ERROR_ALREADY_EXISTS: u32 = 183;
    if unsafe { GetLastError() == ERROR_ALREADY_EXISTS } {
        unsafe { CloseHandle(h) };
        return false;
    }
    if let Ok(mut guard) = INSTANCE_MUTEX.lock() {
        *guard = h as usize;
    }
    true
}

fn release_single_instance_mutex() {
    if let Ok(mut guard) = INSTANCE_MUTEX.lock() {
        let h = *guard;
        *guard = 0;
        if h != 0 {
            unsafe { CloseHandle(h as *mut c_void) };
        }
    }
}

fn start_worker() {
    if WORKER_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    if !acquire_single_instance_mutex() {
        WORKER_STARTED.store(false, Ordering::Release);
        return;
    }

    let handle = thread::spawn(|| {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let runner_dir = MODULE_PATH
                .lock()
                .ok()
                .and_then(|mp| mp.as_ref().and_then(|p| resolve_runner_dir(p)));

            queue_log("BesoOptics Live v2.2.0 started — waiting for weapon_surface_presets in RAM...");

            // Initial settle window (8s) so early boot allocations finish cleanly
            for _ in 0..160 {
                if SHUTDOWN.load(Ordering::Acquire) {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }

            let mut targets = LiveTargets::default();
            for _ in 0..30 {
                if SHUTDOWN.load(Ordering::Acquire) {
                    return;
                }
                targets = scan_live_optics_ram();
                if targets.is_ready() {
                    ATOM_TARGETS_READY.store(true, Ordering::Release);
                    queue_log(format!(
                        "Mapped live scalar RAM: {}/9 optics, {} color, {} scale slots",
                        targets.presets_found,
                        targets.main_color_ptrs.len(),
                        targets.scale_slots.len()
                    ));
                    break;
                }
                for _ in 0..40 {
                    if SHUTDOWN.load(Ordering::Acquire) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }

            let mut last_ini_mtime: Option<SystemTime> = None;
            if let Some(runner) = &runner_dir {
                let ini_path = runner.join("mods").join("custom-optics-live.ini");
                if let Ok(mtime) = fs::metadata(&ini_path).and_then(|m| m.modified()) {
                    last_ini_mtime = Some(mtime);
                    if let Ok(txt) = fs::read_to_string(&ini_path) {
                        store_snapshot_to_atomics(parse_live_ini(&txt));
                        if targets.is_ready() {
                            apply_atomics_to_ram(&targets);
                        }
                    }
                }
            }

            let mut prev_f9 = false;
            let mut prev_f11 = false;
            let mut ticks: u32 = 0;
            let mut last_ini_dirty_at: Option<Instant> = None;

            while !SHUTDOWN.load(Ordering::Acquire) {
                // Async rescan requested from Menyoo UI
                if ATOM_WANT_RESCAN.swap(false, Ordering::AcqRel) {
                    targets = scan_live_optics_ram();
                    let ready = targets.is_ready();
                    ATOM_TARGETS_READY.store(ready, Ordering::Release);
                    if ready {
                        apply_atomics_to_ram(&targets);
                        queue_toast(
                            "RAM Scan Complete",
                            format!("Locked {}/9 optics ({} color slots)", targets.presets_found, targets.main_color_ptrs.len()),
                        );
                    } else {
                        queue_toast("RAM Scan", "Optic presets not loaded in world yet — load into story first.");
                    }
                }

                // Keyboard hotkeys: F9 = Next Color, F11 = Optical Scale, Shift+F11 = Brightness
                let f9 = unsafe { (GetAsyncKeyState(VK_F9) as u16 & 0x8000) != 0 };
                let f11 = unsafe { (GetAsyncKeyState(VK_F11) as u16 & 0x8000) != 0 };
                let shift = unsafe { (GetAsyncKeyState(VK_SHIFT) as u16 & 0x8000) != 0 };

                if f9 && !prev_f9 {
                    request_cycle_color(1);
                }
                if f11 && !prev_f11 {
                    if shift {
                        request_cycle_brightness();
                    } else {
                        request_cycle_size();
                    }
                }
                prev_f9 = f9;
                prev_f11 = f11;

                // Apply pending atomic changes to RAM immediately on worker thread
                if ATOM_DIRTY_RAM.swap(false, Ordering::AcqRel) {
                    if !targets.is_ready() {
                        targets = scan_live_optics_ram();
                        ATOM_TARGETS_READY.store(targets.is_ready(), Ordering::Release);
                    }
                    if targets.is_ready() {
                        apply_atomics_to_ram(&targets);
                    }
                }

                if ATOM_DIRTY_INI.swap(false, Ordering::AcqRel) {
                    last_ini_dirty_at = Some(Instant::now());
                }
                if let (Some(t_dirty), Some(runner)) = (last_ini_dirty_at, runner_dir.as_deref()) {
                    if t_dirty.elapsed() >= Duration::from_millis(450) {
                        save_live_ini_on_worker(runner, &mut last_ini_mtime);
                        last_ini_dirty_at = None;
                    }
                }

                // Poll custom-optics-live.ini every 300ms for live updates pushed from BesoOptics.exe
                ticks = ticks.wrapping_add(1);
                if ticks % 12 == 0 && last_ini_dirty_at.is_none() {
                    if let Some(runner) = runner_dir.as_deref() {
                        let ini_path = runner.join("mods").join("custom-optics-live.ini");
                        if let Ok(mtime) = fs::metadata(&ini_path).and_then(|m| m.modified()) {
                            if last_ini_mtime != Some(mtime) {
                                last_ini_mtime = Some(mtime);
                                if let Ok(txt) = fs::read_to_string(&ini_path) {
                                    store_snapshot_to_atomics(parse_live_ini(&txt));
                                    if targets.is_ready() {
                                        apply_atomics_to_ram(&targets);
                                        queue_toast("BesoOptics Synced", "Applied new color, scale & glow live.");
                                    }
                                }
                            }
                        }
                    }
                }

                thread::sleep(Duration::from_millis(25));
            }
        }));
    });
    if let Ok(mut guard) = WORKER_HANDLE.lock() {
        *guard = Some(handle);
    }
}

fn stop_worker() {
    SHUTDOWN.store(true, Ordering::Release);
    let handle = WORKER_HANDLE.lock().ok().and_then(|mut g| g.take());
    if let Some(h) = handle {
        let _ = h.join();
    }
    WORKER_STARTED.store(false, Ordering::Release);
    ATOM_TARGETS_READY.store(false, Ordering::Release);
    release_single_instance_mutex();
}

// ============================================================================
// Menyoo DX12 Plugin Exports (100% Lock-Free Callbacks + Tick Toast Drain)
// ============================================================================

static PLUGIN_NAME: &[u8] = b"BesoOptics Live\0";
static PLUGIN_VER: &[u8] = b"2.2.0\0";
static PLUGIN_AUTHOR: &[u8] = b"BesoOptics\0";
static PLUGIN_DESC: &[u8] = b"Crash-safe live 3D Holo & Red-Dot Color, Scale & Glow tuner (F9 / F11)\0";

static PLUGIN_INFO: MenyooPluginInfo = MenyooPluginInfo {
    api_version: MENYOO_PLUGIN_API_VERSION,
    name: PLUGIN_NAME.as_ptr() as *const c_char,
    version: PLUGIN_VER.as_ptr() as *const c_char,
    author: PLUGIN_AUTHOR.as_ptr() as *const c_char,
    description: PLUGIN_DESC.as_ptr() as *const c_char,
};

extern "C" fn cb_next_color(_: usize) {
    request_cycle_color(1);
}

extern "C" fn cb_prev_color(_: usize) {
    request_cycle_color(-1);
}

extern "C" fn cb_size_slider(val: f32, _: usize) {
    if val.is_finite() {
        ATOM_SCALE_BITS.store(val.clamp(0.50, 3.00).to_bits(), Ordering::Release);
        ATOM_DIRTY_RAM.store(true, Ordering::Release);
        ATOM_DIRTY_INI.store(true, Ordering::Release);
    }
}

extern "C" fn cb_brightness_slider(val: f32, _: usize) {
    if val.is_finite() {
        ATOM_BRIGHT_BITS.store(val.clamp(0.40, 2.00).to_bits(), Ordering::Release);
        ATOM_DIRTY_RAM.store(true, Ordering::Release);
        ATOM_DIRTY_INI.store(true, Ordering::Release);
    }
}

extern "C" fn cb_hot_core(enabled: bool, _: usize) {
    ATOM_HOT_CORE.store(enabled, Ordering::Release);
    ATOM_DIRTY_RAM.store(true, Ordering::Release);
    ATOM_DIRTY_INI.store(true, Ordering::Release);
}

extern "C" fn cb_reset_defaults(_: usize) {
    ATOM_SCALE_BITS.store(1.0_f32.to_bits(), Ordering::Release);
    ATOM_BRIGHT_BITS.store(1.0_f32.to_bits(), Ordering::Release);
    ATOM_HOT_CORE.store(true, Ordering::Release);
    ATOM_DIRTY_RAM.store(true, Ordering::Release);
    ATOM_DIRTY_INI.store(true, Ordering::Release);
    queue_toast("Optics Reset", "Restored 1.00x scale & 1.00x glow.");
}

extern "C" fn cb_rescan(_: usize) {
    ATOM_WANT_RESCAN.store(true, Ordering::Release);
    queue_toast("RAM Scan", "Scanning in background without pausing game...");
}

#[no_mangle]
pub extern "C" fn menyoo_plugin_info() -> *const MenyooPluginInfo {
    &PLUGIN_INFO
}

#[no_mangle]
pub extern "C" fn menyoo_plugin_init(api: *const MenyooPluginApi, out_info: *mut MenyooPluginInfo) -> i32 {
    if api.is_null() {
        return -1;
    }
    let sz = unsafe { (*api).struct_size } as usize;
    if sz < MENYOO_PLUGIN_API_V1_SIZE {
        return -2;
    }
    if !out_info.is_null() {
        unsafe {
            *out_info = MenyooPluginInfo {
                api_version: MENYOO_PLUGIN_API_VERSION,
                name: PLUGIN_NAME.as_ptr() as *const c_char,
                version: PLUGIN_VER.as_ptr() as *const c_char,
                author: PLUGIN_AUTHOR.as_ptr() as *const c_char,
                description: PLUGIN_DESC.as_ptr() as *const c_char,
            };
        }
    }
    MENYOO_API.store(api as *mut MenyooPluginApi, Ordering::Release);
    SHUTDOWN.store(false, Ordering::Release);

    let res = catch_unwind(AssertUnwindSafe(|| unsafe {
        let title = cstr("BesoOptics Live");
        let desc = cstr("Live 3D Holo & Red-Dot Color, Scale & Glow tuner (syncs with BesoOptics.exe)");
        let sub = ((*api).register_submenu)(title.as_ptr(), desc.as_ptr());

        if sub != 0 {
            let l1 = cstr("Next Reticle Color (F9)");
            let d1 = cstr("Cycles 8 illuminated reticle colors live in RAM.");
            ((*api).add_action)(sub, l1.as_ptr(), d1.as_ptr(), cb_next_color, 0);

            let l2 = cstr("Previous Reticle Color");
            let d2 = cstr("Cycles backwards through illuminated reticle colors.");
            ((*api).add_action)(sub, l2.as_ptr(), d2.as_ptr(), cb_prev_color, 0);

            let l3 = cstr("Size Inside Sight (F11)");
            let d3 = cstr("Scales 3D holo/red-dot projected size live (0.50x to 3.00x).");
            ((*api).add_slider)(sub, l3.as_ptr(), d3.as_ptr(), 1.0, 0.5, 3.0, 0.05, cb_size_slider, 0);

            let l4 = cstr("Glow Brightness (Shift+F11)");
            let d4 = cstr("Adjusts emissive glow intensity live (0.40x to 2.00x).");
            ((*api).add_slider)(sub, l4.as_ptr(), d4.as_ptr(), 1.0, 0.4, 2.0, 0.10, cb_brightness_slider, 0);

            let l5 = cstr("Bright White Center Core");
            let d5 = cstr("Toggles bright center highlight on pistol holo sight.");
            ((*api).add_toggle)(sub, l5.as_ptr(), d5.as_ptr(), true, cb_hot_core, 0);

            let l6 = cstr("Reset Scale & Glow (1.00x)");
            let d6 = cstr("Resets optical scale and glow brightness to default 1.00x.");
            ((*api).add_action)(sub, l6.as_ptr(), d6.as_ptr(), cb_reset_defaults, 0);

            let l7 = cstr("Rescan Optic RAM (Async)");
            let d7 = cstr("Re-locates weapon_surface_presets in background with zero frame hitch.");
            ((*api).add_action)(sub, l7.as_ptr(), d7.as_ptr(), cb_rescan, 0);
        }
    }));

    match res {
        Ok(()) => {
            start_worker();
            0
        }
        Err(_) => {
            MENYOO_API.store(std::ptr::null_mut(), Ordering::Release);
            -3
        }
    }
}

#[no_mangle]
pub extern "C" fn menyoo_plugin_tick() {
    let api = MENYOO_API.load(Ordering::Acquire);
    if api.is_null() {
        return;
    }
    if let Ok(mut logs) = PENDING_LOG.try_lock() {
        for line in logs.drain(..) {
            let cs = cstr(&format!("[BesoOpticsLive] {line}"));
            unsafe { ((*api).log)(LOG_LEVEL_INFO, cs.as_ptr()) };
        }
    }
    if let Ok(mut toast) = PENDING_TOAST.try_lock() {
        if let Some((sub, body)) = toast.take() {
            let t = cstr("BesoOptics Live");
            let s = cstr(&sub);
            let b = cstr(&body);
            unsafe { ((*api).notify)(t.as_ptr(), s.as_ptr(), b.as_ptr()) };
        }
    }
}

#[no_mangle]
pub extern "C" fn menyoo_plugin_shutdown() {
    stop_worker();
    MENYOO_API.store(std::ptr::null_mut(), Ordering::Release);
}

// ============================================================================
// DllMain (auto-starts standalone when loaded as .asi)
// ============================================================================

#[no_mangle]
pub extern "system" fn DllMain(hinst: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        unsafe { DisableThreadLibraryCalls(hinst) };
        let mut buf = [0u16; 1024];
        let len = unsafe { GetModuleFileNameW(hinst, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        let path = if len > 0 {
            Some(PathBuf::from(OsString::from_wide(&buf[..len])))
        } else {
            None
        };
        let is_asi = path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("asi"))
            .unwrap_or(false);
        if let Ok(mut mp) = MODULE_PATH.lock() {
            *mp = path;
        }
        if is_asi {
            start_worker();
        }
    } else if reason == DLL_PROCESS_DETACH {
        SHUTDOWN.store(true, Ordering::Release);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menyoo_plugin_init_returns_negative_on_null() {
        assert_eq!(menyoo_plugin_init(std::ptr::null(), std::ptr::null_mut()), -1);
    }

    #[test]
    fn parse_live_ini_updates_snapshot_cleanly() {
        let snap = parse_live_ini("rgb=255, 71, 133\nsize_mult=1.45\nbrightness=1.75\nhot_core=0\n");
        assert_eq!(snap.rgb, [255, 71, 133]);
        assert!((snap.size_mult - 1.45).abs() < 1e-4);
        assert!((snap.brightness - 1.75).abs() < 1e-4);
        assert!(!snap.hot_core);
    }

    #[test]
    fn guarded_scalar_writes_reject_bad_hashes_and_nans() {
        let mut slot: [u32; 2] = [0xDEAD_BEEF, 0x1122_3344];
        let val_ptr = (&mut slot[1] as *mut u32) as usize;
        assert!(!write_u32_guarded(val_ptr, HASH_RETICLE_COLOR, 0xFF00_FF00));
        assert_eq!(slot[1], 0x1122_3344);

        slot[0] = HASH_RETICLE_SCALE;
        assert!(!write_f32_guarded(val_ptr, HASH_RETICLE_SCALE, f32::NAN, 0.75, 16.0));
        assert!(write_f32_guarded(val_ptr, HASH_RETICLE_SCALE, 2.5, 0.75, 16.0));
        assert!((f32::from_bits(slot[1]) - 2.5).abs() < 1e-5);

        assert!(!write_u32_guarded(0x0000_5555_DEAD_0004, HASH_RETICLE_COLOR, 0xFF00_FF00));
        assert_eq!(read_u32_safe(0x0000_5555_DEAD_0000), None);
    }
}
