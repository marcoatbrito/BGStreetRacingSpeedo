//! Reads controllers for the editor, and keeps the game from acting on input while it is open.
//!
//! The host turns raw input, polled keys, XInput pads and PlayStation pads (read as HID files)
//! into the title's controller. Patching those imports of the host alone leaves the rest of
//! Windows, and our own reads of the same keys, untouched. Pads are not opened a second time:
//! we look at what the host reads, before hiding it.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};

use crate::win::iat::{find_iat_slot, hook_iat};

const RID_INPUT: u32 = 0x1000_0003;
const RIM_TYPEMOUSE: u32 = 0;
const RIM_TYPEKEYBOARD: u32 = 1;
const RI_KEY_BREAK: u16 = 1;
const WM_KEYUP: u32 = 0x0101;
const WM_SYSKEYUP: u32 = 0x0105;
/// `RI_MOUSE_*_DOWN` of the five buttons; each button's `_UP` is the next bit.
const MOUSE_DOWNS: u16 = 0x0155;

// Offsets in the x64 `RAWINPUT`, whose header is 24 bytes.
const MOUSE_FLAGS: usize = 24;
const MOUSE_BUTTONS: usize = 28;
const MOUSE_WHEEL: usize = 30;
const MOUSE_MOTION: usize = 36;
const MOUSE_END: usize = 48;
const KEY_FLAGS: usize = 26;
const KEY_MESSAGE: usize = 32;
const KEY_END: usize = 40;

/// `XINPUT_STATE`: a packet number, then the 12-byte pad.
type PadState = [u8; 16];
type RawInputFn = unsafe extern "system" fn(*mut c_void, u32, *mut u8, *mut u32, u32) -> u32;
type KeyStateFn = unsafe extern "system" fn(i32) -> i16;
type PadStateFn = unsafe extern "system" fn(u32, *mut PadState) -> u32;

static BLOCKED: AtomicBool = AtomicBool::new(false);
static ORIG_RAW: AtomicUsize = AtomicUsize::new(0);
static ORIG_KEY: AtomicUsize = AtomicUsize::new(0);
static ORIG_PAD: AtomicUsize = AtomicUsize::new(0);

/// Pad buttons, numbered as in `XINPUT_GAMEPAD`. Directions also cover the left stick.
pub const UP: u32 = 0x1_0001;
pub const DOWN: u32 = 0x2_0002;
pub const LEFT: u32 = 0x4_0004;
pub const RIGHT: u32 = 0x8_0008;
pub const LB: u32 = 0x0100;
pub const A: u32 = 0x1000;
pub const B: u32 = 0x2000;
const VIEW: u32 = 0x0020;
const L3: u32 = 0x0040;
const R3: u32 = 0x0080;
const START: u32 = 0x0010;
const RB: u32 = 0x0200;
const X: u32 = 0x4000;
const Y: u32 = 0x8000;
const BUTTONS: u32 = 0xffff;
const STICK: u32 = 0xf_0000;
/// Opens and closes the editor.
pub const OPEN: u32 = R3 | VIEW;

/// One pad: the four XInput users, then up to four PlayStation pads.
struct Source {
    bits: AtomicU32,
    hidden: AtomicBool,
}
const XINPUT_PADS: usize = 4;
static SOURCES: [Source; 8] = [const {
    Source {
        bits: AtomicU32::new(0),
        hidden: AtomicBool::new(false),
    }
}; 8];

impl Source {
    /// Records what is pressed and tells whether to hide it from the game. A pad stays hidden
    /// until its buttons are up, so the press that closes the editor does nothing in the game.
    fn update(&self, bits: u32) -> bool {
        self.bits.store(bits, Relaxed);
        if BLOCKED.load(Relaxed) || bits & OPEN == OPEN {
            self.hidden.store(true, Relaxed);
        } else if bits & BUTTONS == 0 {
            self.hidden.store(false, Relaxed);
        }
        self.hidden.load(Relaxed)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Pad {
    pub bits: u32,
    pub playstation: bool,
}

/// Everything pressed on any pad.
pub fn pad() -> Pad {
    let bits = |pads: &[Source]| pads.iter().fold(0, |b, s| b | s.bits.load(Relaxed));
    let (xinput, playstation) = SOURCES.split_at(XINPUT_PADS);
    let ps = bits(playstation);
    Pad {
        bits: bits(xinput) | ps,
        playstation: ps != 0,
    }
}

/// The left stick as a direction; `x` and `y` run from -1 to 1, up being positive.
fn stick(x: f32, y: f32) -> u32 {
    let dir = if x.abs().max(y.abs()) < 0.6 {
        0
    } else if x.abs() > y.abs() {
        if x > 0. { RIGHT } else { LEFT }
    } else if y > 0. {
        UP
    } else {
        DOWN
    };
    dir & STICK
}

/// While `on`, the game sees no new input. Releases still reach it, so nothing stays held.
pub fn block(on: bool) {
    BLOCKED.store(on, Relaxed);
}

/// Turns presses into releases, and removes mouse motion and wheel steps.
fn quiet_raw(raw: &mut [u8]) {
    let word = |raw: &[u8], at: usize| u16::from_le_bytes([raw[at], raw[at + 1]]);
    if raw.len() < KEY_END {
        return;
    }
    match u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) {
        RIM_TYPEMOUSE if raw.len() >= MOUSE_END => {
            let buttons = word(raw, MOUSE_BUTTONS);
            let ups = buttons & (MOUSE_DOWNS << 1) | (buttons & MOUSE_DOWNS) << 1;
            raw[MOUSE_BUTTONS..MOUSE_WHEEL].copy_from_slice(&ups.to_le_bytes());
            raw[MOUSE_WHEEL..MOUSE_WHEEL + 2].fill(0);
            // Relative motion of zero, also for devices that report absolute positions.
            raw[MOUSE_FLAGS..MOUSE_FLAGS + 2].fill(0);
            raw[MOUSE_MOTION..MOUSE_MOTION + 8].fill(0);
        }
        RIM_TYPEKEYBOARD => {
            let flags = word(raw, KEY_FLAGS) | RI_KEY_BREAK;
            raw[KEY_FLAGS..KEY_FLAGS + 2].copy_from_slice(&flags.to_le_bytes());
            // WM_KEYDOWN and WM_SYSKEYDOWN each sit one below their release.
            let message = word(raw, KEY_MESSAGE) as u32 | 1;
            if matches!(message, WM_KEYUP | WM_SYSKEYUP) {
                raw[KEY_MESSAGE..KEY_END - 4].copy_from_slice(&message.to_le_bytes());
            }
        }
        _ => {}
    }
}

fn xinput_bits(state: &PadState) -> u32 {
    let axis = |at: usize| i16::from_le_bytes([state[at], state[at + 1]]) as f32 / 32767.;
    u16::from_le_bytes([state[4], state[5]]) as u32 | stick(axis(8), axis(10))
}

/// Where a PlayStation report keeps its sticks (4 bytes), triggers (2) and buttons (3).
fn report_layout(report: &[u8], dualsense: bool) -> Option<(usize, usize, usize)> {
    let at = match (dualsense, *report.first()?) {
        (true, 0x31) => (2, 6, 9),
        // Over USB. Over Bluetooth a DualSense starts out with the DualShock 4's short report.
        (true, 0x01) if report.len() == 64 => (1, 5, 8),
        (_, 0x01) => (1, 8, 5),
        (false, 0x11) => (3, 10, 7),
        _ => return None,
    };
    (report.len() >= at.0 + 4 && report.len() >= at.1 + 2 && report.len() >= at.2 + 3).then_some(at)
}

fn report_bits(report: &[u8], (sticks, _, buttons): (usize, usize, usize)) -> u32 {
    const HAT: [u32; 8] = [
        UP,
        UP | RIGHT,
        RIGHT,
        DOWN | RIGHT,
        DOWN,
        DOWN | LEFT,
        LEFT,
        UP | LEFT,
    ];
    let hat = HAT.get((report[buttons] & 15) as usize).unwrap_or(&0) & BUTTONS;
    let mut bits = hat;
    for (byte, mask, button) in [
        (0, 0x10, X),
        (0, 0x20, A),
        (0, 0x40, B),
        (0, 0x80, Y),
        (1, 0x01, LB),
        (1, 0x02, RB),
        (1, 0x10, VIEW),
        (1, 0x20, START),
        (1, 0x40, L3),
        (1, 0x80, R3),
        // The touchpad's click, which the host treats as View as well.
        (2, 0x02, VIEW),
    ] {
        if report[buttons + byte] & mask != 0 {
            bits |= button;
        }
    }
    let axis = |v: u8| (v as f32 - 127.5) / 127.5;
    bits | stick(axis(report[sticks]), -axis(report[sticks + 1]))
}

/// A PlayStation pad at rest. The host does not check the Bluetooth report's checksum.
fn quiet_report(report: &mut [u8], (sticks, triggers, buttons): (usize, usize, usize)) {
    report[sticks..sticks + 4].fill(0x80);
    report[triggers..triggers + 2].fill(0);
    // Hat centred; the third byte's upper bits are a counter or unused.
    report[buttons] = 8;
    report[buttons + 1] = 0;
    report[buttons + 2] &= !7;
}

/// A PlayStation pad the current thread reads; the host gives each one its own thread.
#[derive(Clone, Copy)]
struct Reader {
    handle: *mut c_void,
    /// Whether it is a DualSense, or `None` for any other file.
    dualsense: Option<bool>,
    source: usize,
    /// The read under way.
    overlapped: *mut c_void,
    buffer: *mut u8,
    len: u32,
}
static NEXT_SOURCE: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static READER: Cell<Option<Reader>> = const { Cell::new(None) };
}

/// Whether `handle` is a DualSense or a DualShock 4, or `None` for anything else.
fn playstation_pad(handle: *mut c_void) -> Option<bool> {
    #[repr(C)]
    struct Attributes {
        size: u32,
        vendor: u16,
        product: u16,
        version: u16,
    }
    #[link(name = "hid")]
    unsafe extern "system" {
        fn HidD_GetAttributes(device: *mut c_void, attributes: *mut Attributes) -> u8;
    }
    let mut a = Attributes {
        size: size_of::<Attributes>() as u32,
        vendor: 0,
        product: 0,
        version: 0,
    };
    if unsafe { HidD_GetAttributes(handle, &mut a) } == 0 || a.vendor != 0x054c {
        return None;
    }
    match a.product {
        0x0ce6 | 0x0df2 => Some(true),
        0x05c4 | 0x09cc | 0x0ba0 => Some(false),
        _ => None,
    }
}

type ReadFn = unsafe extern "system" fn(*mut c_void, *mut u8, u32, *mut u32, *mut c_void) -> i32;
type ResultFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u32, u32, i32) -> i32;
static ORIG_READ: AtomicUsize = AtomicUsize::new(0);
static ORIG_RESULT: AtomicUsize = AtomicUsize::new(0);

/// Notes where the host wants the report; `hk_read_result` sees it arrive.
unsafe extern "system" fn hk_read(
    handle: *mut c_void,
    buffer: *mut u8,
    len: u32,
    read: *mut u32,
    overlapped: *mut c_void,
) -> i32 {
    let orig: ReadFn = unsafe { std::mem::transmute(ORIG_READ.load(Acquire)) };
    // All of our work comes before the call, whose last error the host looks at.
    let known = READER.get().filter(|r| r.handle == handle);
    let mut reader = known.unwrap_or_else(|| Reader {
        handle,
        dualsense: playstation_pad(handle),
        source: 0,
        overlapped,
        buffer,
        len,
    });
    if known.is_none() && reader.dualsense.is_some() {
        let pads = SOURCES.len() - XINPUT_PADS;
        reader.source = XINPUT_PADS + NEXT_SOURCE.fetch_add(1, Relaxed) % pads;
    }
    (reader.overlapped, reader.buffer, reader.len) = (overlapped, buffer, len);
    READER.set(Some(reader));
    unsafe { orig(handle, buffer, len, read, overlapped) }
}

unsafe extern "system" fn hk_read_result(
    handle: *mut c_void,
    overlapped: *mut c_void,
    read: *mut u32,
    timeout: u32,
    alertable: i32,
) -> i32 {
    let orig: ResultFn = unsafe { std::mem::transmute(ORIG_RESULT.load(Acquire)) };
    let ok = unsafe { orig(handle, overlapped, read, timeout, alertable) };
    // Nothing below may change the last error: the host tells a timeout from a lost pad by it.
    if let Some(reader) = READER.get()
        && reader.handle == handle
        && reader.overlapped == overlapped
        && !overlapped.is_null()
        && !reader.buffer.is_null()
        && let Some(dualsense) = reader.dualsense
    {
        let source = &SOURCES[reader.source];
        if ok == 0 {
            source.bits.store(0, Relaxed);
        } else if let Some(&n) = unsafe { read.as_ref() }
            && n <= reader.len
        {
            let report = unsafe { std::slice::from_raw_parts_mut(reader.buffer, n as usize) };
            if let Some(at) = report_layout(report, dualsense)
                && source.update(report_bits(report, at))
            {
                quiet_report(report, at);
            }
        }
    }
    ok
}

/// A pad at rest. The packet number changes too, or the host could skip the state as already seen.
fn quiet_pad(state: &mut PadState) {
    state[3] ^= 0x80;
    state[4..].fill(0);
}

unsafe extern "system" fn hk_raw_input(
    input: *mut c_void,
    command: u32,
    data: *mut u8,
    size: *mut u32,
    header: u32,
) -> u32 {
    let orig: RawInputFn = unsafe { std::mem::transmute(ORIG_RAW.load(Acquire)) };
    let copied = unsafe { orig(input, command, data, size, header) };
    if BLOCKED.load(Relaxed) && command == RID_INPUT && !data.is_null() && copied != u32::MAX {
        quiet_raw(unsafe { std::slice::from_raw_parts_mut(data, copied as usize) });
    }
    copied
}

unsafe extern "system" fn hk_key_state(key: i32) -> i16 {
    let orig: KeyStateFn = unsafe { std::mem::transmute(ORIG_KEY.load(Acquire)) };
    // Always asked, so a press made in the editor is not reported as new once it closes.
    let state = unsafe { orig(key) };
    if BLOCKED.load(Relaxed) { 0 } else { state }
}

unsafe extern "system" fn hk_pad_state(user: u32, state: *mut PadState) -> u32 {
    let orig: PadStateFn = unsafe { std::mem::transmute(ORIG_PAD.load(Acquire)) };
    let result = unsafe { orig(user, state) };
    if let Some(source) = SOURCES[..XINPUT_PADS].get(user as usize) {
        match unsafe { state.as_mut() } {
            Some(state) if result == 0 => {
                if source.update(xinput_bits(state)) {
                    quiet_pad(state);
                }
            }
            _ => source.bits.store(0, Relaxed),
        }
    }
    result
}

/// Stores the import's target before patching it, so a call right after always has one.
unsafe fn hook(host: usize, dll: &str, name: &str, ours: usize, orig: &AtomicUsize) -> bool {
    unsafe {
        let Some(slot) = find_iat_slot(host, dll, name) else {
            return false;
        };
        orig.store((slot as *const usize).read_volatile(), Release);
        hook_iat(host, dll, name, ours).is_some()
    }
}

/// Patches the host's input imports. Call once.
pub unsafe fn install(host: usize) {
    let raw = hk_raw_input as *const () as usize;
    let key = hk_key_state as *const () as usize;
    let pad = hk_pad_state as *const () as usize;
    let read = hk_read as *const () as usize;
    let done = hk_read_result as *const () as usize;
    let (raw, key, pad, playstation) = unsafe {
        (
            hook(host, "user32.dll", "GetRawInputData", raw, &ORIG_RAW),
            hook(host, "user32.dll", "GetAsyncKeyState", key, &ORIG_KEY),
            hook(host, "xinput1_4.dll", "XInputGetState", pad, &ORIG_PAD),
            hook(host, "kernel32.dll", "ReadFile", read, &ORIG_READ)
                && hook(
                    host,
                    "kernel32.dll",
                    "GetOverlappedResultEx",
                    done,
                    &ORIG_RESULT,
                ),
        )
    };
    crate::log(&format!(
        "bgstreesracingspeedo: input hooks raw={raw} keys={key} pads={pad} playstation={playstation}"
    ));
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Held by tests that set or depend on `BLOCKED`.
    static BLOCKED_TURN: Mutex<()> = Mutex::new(());

    #[test]
    fn keyboard_presses_become_releases() {
        for (down, up) in [(0x100u32, WM_KEYUP), (0x104, WM_SYSKEYUP)] {
            // Tab, then an extended key (E0) such as an arrow.
            for (vkey, flags) in [(0x09u16, 0u16), (0x25, 2)] {
                let mut raw = [0u8; MOUSE_END];
                raw[0] = 1;
                raw[KEY_FLAGS..28].copy_from_slice(&flags.to_le_bytes());
                raw[30..32].copy_from_slice(&vkey.to_le_bytes());
                raw[KEY_MESSAGE..36].copy_from_slice(&down.to_le_bytes());
                let mut want = raw;
                want[KEY_FLAGS] |= 1;
                want[KEY_MESSAGE..36].copy_from_slice(&up.to_le_bytes());
                quiet_raw(&mut raw);
                assert_eq!(raw, want);
                // A release passes unchanged.
                quiet_raw(&mut raw);
                assert_eq!(raw, want);
            }
        }
    }

    #[test]
    fn mouse_keeps_only_releases() {
        let mut raw = [0u8; MOUSE_END];
        raw[MOUSE_FLAGS] = 1;
        // Left down, right up and a wheel step in one report.
        raw[MOUSE_BUTTONS..MOUSE_WHEEL].copy_from_slice(&0x0409u16.to_le_bytes());
        raw[MOUSE_WHEEL..32].copy_from_slice(&120u16.to_le_bytes());
        raw[MOUSE_MOTION..44].fill(7);
        quiet_raw(&mut raw);
        let mut want = [0u8; MOUSE_END];
        want[MOUSE_BUTTONS] = 0x0a;
        assert_eq!(raw, want);
    }

    #[test]
    fn other_reports_are_left_alone() {
        let mut hid = [9u8; 64];
        hid[..4].copy_from_slice(&2u32.to_le_bytes());
        let before = hid;
        quiet_raw(&mut hid);
        assert_eq!(hid, before);
        quiet_raw(&mut [1, 0, 0, 0]);
        quiet_raw(&mut []);
    }

    #[test]
    fn pad_rests_with_a_new_packet() {
        let mut state: PadState = [5; 16];
        quiet_pad(&mut state);
        assert_eq!(state[..4], [5, 5, 5, 0x85]);
        assert_eq!(state[4..], [0; 12]);
    }

    #[test]
    fn pads_agree_on_buttons() {
        // Down-right on the hat, Cross, L1, R3, touchpad click; left stick pushed up.
        let want = (DOWN | RIGHT) & BUTTONS | A | LB | OPEN | UP & STICK;
        for (dualsense, id, len, at) in [
            (true, 0x31, 78, (2, 6, 9)),
            (true, 0x31, 547, (2, 6, 9)),
            (true, 0x01, 64, (1, 5, 8)),
            (true, 0x01, 78, (1, 8, 5)),
            (false, 0x01, 64, (1, 8, 5)),
            (false, 0x11, 78, (3, 10, 7)),
        ] {
            let mut r = vec![0u8; len];
            r[0] = id;
            assert_eq!(report_layout(&r, dualsense), Some(at));
            r[at.0..at.0 + 4].copy_from_slice(&[0x80, 0x00, 0x20, 0xf0]);
            r[at.1..at.1 + 2].copy_from_slice(&[200, 90]);
            r[at.2..at.2 + 3].copy_from_slice(&[0x23, 0x81, 0xfa]);
            assert_eq!(report_bits(&r, at), want);
            quiet_report(&mut r, at);
            assert_eq!(report_bits(&r, at), 0);
            assert_eq!(r[at.1..at.1 + 2], [0, 0]);
            assert_eq!(r[at.2 + 2], 0xf8);
        }
        assert_eq!(report_layout(&[0x31; 11], true), None);
        assert_eq!(report_layout(&[0x05; 64], true), None);
        assert_eq!(report_layout(&[], false), None);

        let mut x: PadState = [0; 16];
        x[4..6].copy_from_slice(&0x11aau16.to_le_bytes());
        x[10..12].copy_from_slice(&i16::MAX.to_le_bytes());
        assert_eq!(xinput_bits(&x), want);
        x[8..10].copy_from_slice(&i16::MIN.to_le_bytes());
        assert_eq!(xinput_bits(&x) & STICK, LEFT & STICK);
        quiet_pad(&mut x);
        assert_eq!(xinput_bits(&x), 0);
    }

    #[test]
    fn closing_press_stays_hidden() {
        let _turn = BLOCKED_TURN.lock();
        let s = Source {
            bits: AtomicU32::new(0),
            hidden: AtomicBool::new(false),
        };
        assert!(!s.update(R3));
        // The shortcut is hidden at once, before the editor has opened.
        assert!(s.update(OPEN));
        assert!(s.update(VIEW));
        assert!(!s.update(0));
        assert!(!s.update(B | UP));
        // Held through the closing of the editor, a button stays hidden; a stick does not count.
        s.hidden.store(true, Relaxed);
        assert!(s.update(B));
        assert!(s.update(B | UP & STICK));
        assert!(!s.update(UP & STICK));
        assert!(!s.update(B));
    }

    #[test]
    fn hooks_a_real_import() {
        let _turn = BLOCKED_TURN.lock();
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetAsyncKeyState(key: i32) -> i16;
        }
        unsafe {
            GetAsyncKeyState(0x07);
            let exe = crate::win::ffi::GetModuleHandleW(std::ptr::null()) as usize;
            let ours = hk_key_state as *const () as usize;
            assert!(hook(exe, "user32.dll", "GetAsyncKeyState", ours, &ORIG_KEY));
            let slot = find_iat_slot(exe, "user32.dll", "GetAsyncKeyState").unwrap();
            assert_eq!((slot as *const usize).read_volatile(), ours);
            assert_ne!(ORIG_KEY.load(Acquire), ours);
            // Goes through our hook to the real function without crashing.
            GetAsyncKeyState(0x07);
            block(true);
            assert_eq!(GetAsyncKeyState(0x07), 0);
            block(false);
        }
    }
}
