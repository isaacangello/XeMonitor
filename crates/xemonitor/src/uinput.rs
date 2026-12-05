//! Injetor de teclado via /dev/uinput (Linux) — porta de `src/uinput.zig`.
//! Cria um dispositivo virtual de teclado e emite eventos EV_KEY/EV_SYN,
//! sem dependência de ydotool/xdotool.

#![cfg(target_os = "linux")]

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::OnceLock;

// ---- ioctls (_IOC do kernel; UINPUT_IOCTL_BASE = 'U' = 85) ----
const fn ioc(dir: u32, nr: u32, size: u32) -> u32 {
    ((dir & 0x3) << 30) | (b'U' as u32) << 8 | nr | (size << 16)
}
const UI_DEV_CREATE: u32 = ioc(0, 1, 0);
const UI_DEV_DESTROY: u32 = ioc(0, 2, 0);
const UI_SET_EVBIT: u32 = ioc(1, 100, 4);
const UI_SET_KEYBIT: u32 = ioc(1, 101, 4);
const UI_DEV_SETUP: u32 = ioc(1, 3, std::mem::size_of::<UinputSetup>() as u32);

// ---- linux/input.h ----
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const SYN_REPORT: u16 = 0;

const KEY_ESC: u16 = 1;
const KEY_BACKSPACE: u16 = 14;
const KEY_TAB: u16 = 15;
const KEY_ENTER: u16 = 28;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_SPACE: u16 = 57;

#[repr(C)]
#[derive(Clone, Copy)]
struct InputEvent {
    tv_sec: i64,
    tv_usec: i64,
    r#type: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

struct KeyPress {
    key: u16,
    shift: bool,
}

const LETTER_KEYS: [u16; 26] = [
    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44,
];

const DIGIT_KEYS: [u16; 10] = [11, 2, 3, 4, 5, 6, 7, 8, 9, 10];

fn key_for_char(ch: u8) -> Option<KeyPress> {
    if ch.is_ascii_lowercase() {
        return Some(KeyPress { key: LETTER_KEYS[(ch - b'a') as usize], shift: false });
    }
    if ch.is_ascii_uppercase() {
        return Some(KeyPress { key: LETTER_KEYS[(ch - b'A') as usize], shift: true });
    }
    if ch.is_ascii_digit() {
        return Some(KeyPress { key: DIGIT_KEYS[(ch - b'0') as usize], shift: false });
    }
    Some(match ch {
        b' ' => KeyPress { key: KEY_SPACE, shift: false },
        b'`' => KeyPress { key: 41, shift: false },
        b'~' => KeyPress { key: 41, shift: true },
        b'-' => KeyPress { key: 12, shift: false },
        b'_' => KeyPress { key: 12, shift: true },
        b'=' => KeyPress { key: 13, shift: false },
        b'+' => KeyPress { key: 13, shift: true },
        b'[' => KeyPress { key: 26, shift: false },
        b'{' => KeyPress { key: 26, shift: true },
        b']' => KeyPress { key: 27, shift: false },
        b'}' => KeyPress { key: 27, shift: true },
        b'\\' => KeyPress { key: 43, shift: false },
        b'|' => KeyPress { key: 43, shift: true },
        b';' => KeyPress { key: 39, shift: false },
        b':' => KeyPress { key: 39, shift: true },
        b'\'' => KeyPress { key: 40, shift: false },
        b'"' => KeyPress { key: 40, shift: true },
        b',' => KeyPress { key: 51, shift: false },
        b'<' => KeyPress { key: 51, shift: true },
        b'.' => KeyPress { key: 52, shift: false },
        b'>' => KeyPress { key: 52, shift: true },
        b'/' => KeyPress { key: 53, shift: false },
        b'?' => KeyPress { key: 53, shift: true },
        b'!' => KeyPress { key: 2, shift: true },
        b'@' => KeyPress { key: 3, shift: true },
        b'#' => KeyPress { key: 4, shift: true },
        b'$' => KeyPress { key: 5, shift: true },
        b'%' => KeyPress { key: 6, shift: true },
        b'^' => KeyPress { key: 7, shift: true },
        b'&' => KeyPress { key: 8, shift: true },
        b'*' => KeyPress { key: 9, shift: true },
        b'(' => KeyPress { key: 10, shift: true },
        b')' => KeyPress { key: 11, shift: true },
        _ => return None,
    })
}

static G_FD: AtomicI32 = AtomicI32::new(-1);
static INIT_LOCK: OnceLock<()> = OnceLock::new();

fn add_event(events: &mut Vec<InputEvent>, ev_type: u16, code: u16, value: i32) {
    events.push(InputEvent { tv_sec: 0, tv_usec: 0, r#type: ev_type, code, value });
}

fn flush_events(events: &mut Vec<InputEvent>) -> bool {
    let fd = G_FD.load(Ordering::Relaxed);
    if fd < 0 {
        return false;
    }
    if events.is_empty() {
        return true;
    }
    let bytes = unsafe {
        std::slice::from_raw_parts(events.as_ptr() as *const u8, events.len() * std::mem::size_of::<InputEvent>())
    };
    let mut off = 0;
    while off < bytes.len() {
        let n = unsafe { libc::write(fd, bytes[off..].as_ptr() as *const libc::c_void, bytes.len() - off) };
        if n <= 0 {
            return false;
        }
        off += n as usize;
    }
    events.clear();
    true
}

fn emit_key(key: u16) -> bool {
    let mut events = Vec::with_capacity(4);
    add_event(&mut events, EV_KEY, key, 1);
    add_event(&mut events, EV_SYN, SYN_REPORT, 0);
    add_event(&mut events, EV_KEY, key, 0);
    add_event(&mut events, EV_SYN, SYN_REPORT, 0);
    flush_events(&mut events)
}

fn emit_shifted(key: u16) -> bool {
    let mut events = Vec::with_capacity(8);
    add_event(&mut events, EV_KEY, KEY_LEFTSHIFT, 1);
    add_event(&mut events, EV_SYN, SYN_REPORT, 0);
    add_event(&mut events, EV_KEY, key, 1);
    add_event(&mut events, EV_SYN, SYN_REPORT, 0);
    add_event(&mut events, EV_KEY, key, 0);
    add_event(&mut events, EV_SYN, SYN_REPORT, 0);
    add_event(&mut events, EV_KEY, KEY_LEFTSHIFT, 0);
    add_event(&mut events, EV_SYN, SYN_REPORT, 0);
    flush_events(&mut events)
}

fn ioctl_ok(fd: i32, request: u32, arg: u32) -> bool {
    unsafe { libc::ioctl(fd, request as libc::c_ulong, arg as libc::c_ulong) == 0 }
}

fn ioctl_ptr(fd: i32, request: u32, arg: *const std::ffi::c_void) -> bool {
    unsafe { libc::ioctl(fd, request as libc::c_ulong, arg) == 0 }
}

/// Abre /dev/uinput e registra o dispositivo de teclado (lazy, idempotente).
pub fn init() -> Result<(), &'static str> {
    if G_FD.load(Ordering::Relaxed) >= 0 {
        return Ok(());
    }
    // Serializa a init entre threads.
    let _guard = INIT_LOCK.get_or_init(|| ());
    if G_FD.load(Ordering::Relaxed) >= 0 {
        return Ok(());
    }

    let path = b"/dev/uinput\0";
    let fd = unsafe {
        libc::open(path.as_ptr() as *const libc::c_char, libc::O_WRONLY | libc::O_NONBLOCK)
    };
    if fd < 0 {
        return Err("UinputOpen");
    }

    if !ioctl_ok(fd, UI_SET_EVBIT, EV_KEY as u32) || !ioctl_ok(fd, UI_SET_EVBIT, EV_SYN as u32) {
        unsafe { libc::close(fd) };
        return Err("UinputIoctl");
    }

    for &k in LETTER_KEYS.iter().chain(DIGIT_KEYS.iter()) {
        if !ioctl_ok(fd, UI_SET_KEYBIT, k as u32) {
            unsafe { libc::close(fd) };
            return Err("UinputIoctl");
        }
    }
    for &k in &[
        2u16, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 26, 27, 39, 40, 41, 43, 51, 52, 53,
        KEY_SPACE, KEY_ENTER, KEY_TAB, KEY_BACKSPACE, KEY_ESC, KEY_LEFTSHIFT,
    ] {
        if !ioctl_ok(fd, UI_SET_KEYBIT, k as u32) {
            unsafe { libc::close(fd) };
            return Err("UinputIoctl");
        }
    }

    let mut setup: UinputSetup = unsafe { std::mem::zeroed() };
    setup.id = InputId { bustype: 0x11, vendor: 0xfeed, product: 0x0001, version: 1 }; // BUS_USB
    setup.name[..9].copy_from_slice(b"xemonitor");
    if !ioctl_ptr(fd, UI_DEV_SETUP, &setup as *const UinputSetup as *const std::ffi::c_void) {
        unsafe { libc::close(fd) };
        return Err("UinputIoctl");
    }
    if !ioctl_ok(fd, UI_DEV_CREATE, 0) {
        unsafe { libc::close(fd) };
        return Err("UinputIoctl");
    }

    G_FD.store(fd, Ordering::Relaxed);
    Ok(())
}

/// Destrói o dispositivo virtual (chamado na saída do processo).
pub fn deinit() {
    let fd = G_FD.swap(-1, Ordering::Relaxed);
    if fd >= 0 {
        unsafe {
            libc::ioctl(fd, UI_DEV_DESTROY as libc::c_ulong, 0);
            libc::close(fd);
        }
    }
}

/// Digita texto. Caracteres fora do layout US básico são ignorados.
pub fn type_text(text: &[u8]) -> Result<(), &'static str> {
    init()?;
    for &ch in text {
        match ch {
            b'\n' | b'\r' => {
                if !emit_key(KEY_ENTER) {
                    return Err("UinputWrite");
                }
            }
            b'\t' => {
                if !emit_key(KEY_TAB) {
                    return Err("UinputWrite");
                }
            }
            0x7f | 0x08 => {
                if !emit_key(KEY_BACKSPACE) {
                    return Err("UinputWrite");
                }
            }
            0x1b => {
                if !emit_key(KEY_ESC) {
                    return Err("UinputWrite");
                }
            }
            _ => {
                let Some(kp) = key_for_char(ch) else { continue };
                let ok = if kp.shift { emit_shifted(kp.key) } else { emit_key(kp.key) };
                if !ok {
                    return Err("UinputWrite");
                }
            }
        }
    }
    Ok(())
}

pub fn press_enter() -> Result<(), &'static str> {
    init()?;
    if !emit_key(KEY_ENTER) {
        return Err("UinputWrite");
    }
    Ok(())
}
