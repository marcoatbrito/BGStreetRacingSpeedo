mod dial;
mod telemetry;
mod win {
    pub mod d3d12_overlay;
    pub mod ffi;
    pub mod fg_overlay;
    pub mod iat;
    pub mod input;
    pub mod raster {
        pub use crate::dial::street::{Frame, SpeedoCanvas};
    }
}
use win::{d3d12_overlay, ffi};
const VERSION: &str = env!("CARGO_PKG_VERSION");
fn log(msg: &str) {
    unsafe { host_log(0, msg.as_ptr(), msg.len()) }
}
// Only numeric primitives are read from the local game.
fn read_mem<T: Copy>(addr: usize) -> Option<T> {
    let mut v = std::mem::MaybeUninit::<T>::uninit();
    unsafe {
        if host_read(addr, v.as_mut_ptr().cast(), size_of::<T>()) {
            Some(v.assume_init())
        } else {
            None
        }
    }
}
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

static DLL_MODULE: AtomicUsize = AtomicUsize::new(0);
static LOG_FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn dll_module() -> *mut c_void {
    DLL_MODULE.load(Ordering::Acquire) as *mut c_void
}

// game_scarlett_master.exe 1.0.2.1 fingerprint: image size and version signature.
const GAME_CHECK_RVA: usize = 0x0519_9c60;
const GAME_CHECK_BYTES: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];

fn init_log(dir: &Path) {
    let path = dir.join("bgstreesracingspeedo.log");
    if let Ok(f) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        && let Ok(mut g) = LOG_FILE.lock()
    {
        *g = Some(f);
    }
}

/// `2026-12-17T04:55:47.490Z ` (UTC, same clock as other mods' logs for side-by-side reading).
fn utc_stamp() -> String {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = d.as_secs();
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z ",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        d.subsec_millis()
    )
}

unsafe extern "C" fn host_log(_ctx: usize, ptr: *const u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    if let Ok(mut g) = LOG_FILE.lock()
        && let Some(f) = g.as_mut()
    {
        let _ = f.write_all(utc_stamp().as_bytes());
        let _ = f.write_all(bytes);
        let _ = f.write_all(b"\n");
        let _ = f.flush();
    }
}

unsafe extern "C" fn host_read(addr: usize, out: *mut u8, len: usize) -> bool {
    if addr < 0x10000 || out.is_null() || len == 0 {
        return false;
    }
    let mut read = 0usize;
    unsafe {
        ffi::ReadProcessMemory(
            ffi::GetCurrentProcess(),
            addr as *const c_void,
            out.cast::<c_void>(),
            len,
            &mut read,
        ) != 0
            && read == len
    }
}

fn dll_path() -> PathBuf {
    let hmod = dll_module();
    let mut buf = [0u16; 512];
    let n = unsafe { ffi::GetModuleFileNameW(hmod, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0 && n < buf.len() {
        return PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("bgstreesracingspeedo.dll")
}

unsafe fn is_game_image(base: usize) -> bool {
    let mut hdr = [0u8; 0x400];
    if !unsafe { host_read(base, hdr.as_mut_ptr(), hdr.len()) } {
        return false;
    }
    if hdr[0] != b'M' || hdr[1] != b'Z' {
        return false;
    }
    let pe = u32::from_le_bytes([hdr[0x3c], hdr[0x3d], hdr[0x3e], hdr[0x3f]]) as usize;
    // SizeOfImage is at NT headers + 0x50.
    if pe + 0x54 > hdr.len() || &hdr[pe..pe + 4] != b"PE\0\0" {
        return false;
    }
    if hdr[pe + 0x50..pe + 0x54] != 0x0b06_d000u32.to_le_bytes() {
        return false;
    }
    let mut sig = [0u8; 8];
    if !unsafe { host_read(base + GAME_CHECK_RVA, sig.as_mut_ptr(), sig.len()) } {
        return false;
    }
    sig == GAME_CHECK_BYTES
}

/// Finds the title image. With `loaded_only`, a match must be a module the Windows loader
/// knows by that base: another mod's copy of the image can match by content and be freed later.
unsafe fn find_game(loaded_only: bool) -> Option<usize> {
    let mut addr = 0x10000usize;
    let mut info: ffi::MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let info_len = size_of::<ffi::MEMORY_BASIC_INFORMATION>();
    while addr < 0x7FFF_FFFF_0000 {
        if unsafe { ffi::VirtualQuery(addr as *const c_void, &mut info, info_len) } == 0 {
            break;
        }
        let base = info.base_address as usize;
        let size = info.region_size;
        if info.state == ffi::MEM_COMMIT
            && (info.protect & (ffi::PAGE_NOACCESS | ffi::PAGE_GUARD)) == 0
            && size >= 0x1000
            && unsafe { is_game_image(base) }
            && (!loaded_only || unsafe { d3d12_overlay::module_from_addr(base) } == base)
        {
            return Some(base);
        }
        let next = base.saturating_add(size);
        if next <= addr {
            break;
        }
        addr = next;
    }
    None
}

fn contains_ascii_ci(haystack: &[u8], needle_xor: &[u8]) -> bool {
    let n = needle_xor.len();
    if n == 0 || haystack.len() < n {
        return false;
    }
    haystack.windows(n).any(|w| {
        w.iter()
            .zip(needle_xor.iter())
            .all(|(&a, &b)| a.to_ascii_lowercase() == (b ^ 0x5A))
    })
}

unsafe fn is_unsupported_host(host_base: usize) -> bool {
    // Check host executable filename only (never parent directories or APPDATA).
    let mut buf = [0u16; 512];
    let n =
        unsafe { ffi::GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0 && n < buf.len() {
        let s = String::from_utf16_lossy(&buf[..n]);
        if let Some(fname) = Path::new(&s).file_name().and_then(|f| f.to_str()) {
            let b = fname.as_bytes();
            if contains_ascii_ci(b, &[0x3D, 0x33, 0x37, 0x20, 0x20, 0x23])
                || contains_ascii_ci(b, &[0x3D, 0x36, 0x33, 0x37, 0x20, 0x20, 0x23])
            {
                return true;
            }
        }
    }
    // Check mapped host PE image for specific unsupported launcher build banners.
    if host_base == 0 {
        return false;
    }
    let mut hdr = [0u8; 0x200];
    if !unsafe { host_read(host_base, hdr.as_mut_ptr(), hdr.len()) }
        || hdr[0] != b'M'
        || hdr[1] != b'Z'
    {
        return false;
    }
    let pe = u32::from_le_bytes([hdr[0x3c], hdr[0x3d], hdr[0x3e], hdr[0x3f]]) as usize;
    if pe + 0x54 > hdr.len() || &hdr[pe..pe + 4] != b"PE\0\0" {
        return false;
    }
    let image_size = u32::from_le_bytes([
        hdr[pe + 0x50],
        hdr[pe + 0x51],
        hdr[pe + 0x52],
        hdr[pe + 0x53],
    ]) as usize;
    let scan_len = image_size.min(64 * 1024 * 1024);
    const BANNERS: &[&[u8]] = &[
        &[
            0x3D, 0x33, 0x37, 0x20, 0x20, 0x23, 0x7A, 0x38, 0x2F, 0x33, 0x36, 0x3E,
        ],
        &[
            0x36, 0x3B, 0x28, 0x2A, 0x7A, 0x77, 0x7A, 0x3D, 0x33, 0x37, 0x20, 0x20, 0x23,
        ],
        &[
            0x36, 0x3B, 0x28, 0x2A, 0x7A, 0x77, 0x7A, 0x3D, 0x36, 0x33, 0x37, 0x20, 0x20, 0x23,
        ],
    ];
    const CHUNK: usize = 65536;
    const OVERLAP: usize = 32;
    let mut page = vec![0u8; CHUNK + OVERLAP];
    let mut off = 0usize;
    while off < scan_len {
        let take = (scan_len - off).min(CHUNK + OVERLAP);
        if unsafe { host_read(host_base + off, page.as_mut_ptr(), take) } {
            let slice = &page[..take];
            if BANNERS.iter().any(|b| contains_ascii_ci(slice, b)) {
                return true;
            }
        }
        off += CHUNK;
    }
    false
}

unsafe extern "system" fn worker_main(_param: *mut c_void) -> u32 {
    let _ = std::panic::catch_unwind(|| unsafe { run_worker() });
    0
}

unsafe fn run_worker() {
    let self_dll = dll_path();
    let mod_dir = self_dll
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    init_log(&mod_dir);

    let host_base = unsafe { ffi::GetModuleHandleW(null()) } as usize;
    if unsafe { is_unsupported_host(host_base) } {
        crate::log(&format!(
            "bgstreesracingspeedo v{VERSION}: unsupported host launcher; mod disabled"
        ));
        return;
    }
    let dxgi_ok = if host_base != 0 {
        unsafe { d3d12_overlay::install(host_base, 0) }
    } else {
        false
    };
    crate::log(&format!(
        "bgstreesracingspeedo v{VERSION} (Windows plugin) init: dir={} dxgi={dxgi_ok}",
        mod_dir.display()
    ));
    if host_base != 0 {
        unsafe { win::input::install(host_base) };
    }

    // Wait up to 60s for LARP/VODKA to map game_scarlett_master.exe 1.0.2.1.
    let mut game_base = 0usize;
    for attempt in 0..600 {
        // A host that maps the title without the loader is accepted after 10s.
        if let Some(b) = unsafe { find_game(attempt < 100) } {
            game_base = b;
            break;
        }
        unsafe { ffi::Sleep(100) };
    }
    if game_base == 0 {
        crate::log(
            "bgstreesracingspeedo: game_scarlett_master.exe 1.0.2.1 not found within 60s; hooks inactive",
        );
        return;
    }
    let loaded = unsafe { d3d12_overlay::module_from_addr(game_base) } == game_base;
    crate::log(&format!(
        "bgstreesracingspeedo: game found at {game_base:#x} (loader module={loaded})"
    ));
    d3d12_overlay::set_game_base(game_base);

    crate::log("Street speedometer loaded");
    crate::dial::street::controls(&mod_dir);
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    module: *mut c_void,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    if reason == ffi::DLL_PROCESS_ATTACH {
        DLL_MODULE.store(module as usize, Ordering::Release);
        unsafe {
            ffi::DisableThreadLibraryCalls(module);
            let h = ffi::CreateThread(null_mut(), 0, worker_main, null_mut(), 0, null_mut());
            if !h.is_null() {
                ffi::CloseHandle(h);
            }
        }
    }
    1
}

#[test]
fn detects_supported_image_only() {
    let mut mock = vec![0u8; GAME_CHECK_RVA + 8];
    mock[..2].copy_from_slice(b"MZ");
    mock[0x3c] = 0x80;
    mock[0x80..0x84].copy_from_slice(b"PE\0\0");
    mock[0xd0..0xd4].copy_from_slice(&0x0b06_d000u32.to_le_bytes());
    mock[GAME_CHECK_RVA..].copy_from_slice(&GAME_CHECK_BYTES);
    assert!(unsafe { is_game_image(mock.as_ptr() as usize) });
    mock[0xd0] = 1;
    assert!(!unsafe { is_game_image(mock.as_ptr() as usize) });
}
