//! What comes from Windows: keyboard, pad, front window and safe reads of our own memory.

#![cfg_attr(feature = "bench", allow(dead_code))]

use crate::bridge::{Outside, PadState, UiTable};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> *mut c_void;
    fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
    fn GetClassNameW(window: *mut c_void, name: *mut u16, fits: i32) -> i32;
    fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
    fn MapVirtualKeyW(key: u32, to: u32) -> u32;
    fn GetKeyboardLayout(row: u32) -> *mut c_void;
    fn ToUnicodeEx(key: u32, code: u32, state: *const u8, text: *mut u16, fits: i32, marks: u32, keyboard: *mut c_void) -> i32;
    fn SendInput(count_of: u32, inputs: *const Input, text_size: i32) -> u32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> *mut c_void;
    fn ReadProcessMemory(process: *mut c_void, pos: *const c_void, to: *mut c_void, text_size: usize, read_count: *mut usize) -> i32;
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

/// A function of a DLL that is already in the game. It loads nothing.
fn function(dll: &str, name: &'static [u8]) -> usize {
    let w: Vec<u16> = dll.encode_utf16().chain([0]).collect();
    unsafe {
        let m = GetModuleHandleW(w.as_ptr());
        if m.is_null() { 0 } else { GetProcAddress(m, name.as_ptr()) as usize }
    }
}

fn key(t: u8) -> bool {
    unsafe { GetAsyncKeyState(t as i32) < 0 }
}

/// The window of the game has the keyboard. Other mods open windows of their own in the same process, and what is typed there
/// is not for this one.
fn in_front() -> bool {
    const GAME: [u16; 15] = wide(b"sgaWindowClass");
    let (mut p, mut name) = (0, [0; 32]);
    unsafe {
        let j = GetForegroundWindow();
        if j.is_null() || GetWindowThreadProcessId(j, &mut p) == 0 || p != GetCurrentProcessId() {
            return false;
        }
        let n = GetClassNameW(j, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        // Where the game calls its window something else, any of the process will do.
        name[..n] == GAME[..GAME.len() - 1] || FindWindowW(GAME.as_ptr(), std::ptr::null()).is_null()
    }
}
const fn wide<const N: usize, const M: usize>(text: &[u8; N]) -> [u16; M] {
    let (mut to, mut i) = ([0; M], 0);
    while i < N {
        to[i] = text[i] as u16;
        i += 1;
    }
    to
}

fn memory(pos: u64, to: &mut [u8]) -> bool {
    let mut read_count = 0;
    if !(0x1_0000..0x7FFF_FFFF_0000).contains(&pos) {
        return false;
    }
    // A bad address returns false instead of crashing the game.
    let r = unsafe { ReadProcessMemory(GetCurrentProcess(), pos as *const c_void, to.as_mut_ptr() as *mut c_void, to.len(), &mut read_count) };
    r != 0 && read_count == to.len()
}

/// One of the four places for a pad; without an answer, the next question goes to the next place.
fn pad() -> Option<PadState> {
    #[repr(C)]
    #[derive(Default)]
    struct State {
        packet: u32,
        buttons: u16,
        triggers: [u8; 2],
        sticks: [i16; 4],
    }
    static F: AtomicUsize = AtomicUsize::new(0);
    static PLACE: AtomicU32 = AtomicU32::new(0);
    // VISE's own DLL also tells the real pad from the one made out of the keyboard.
    static REAL: AtomicUsize = AtomicUsize::new(0);
    if F.load(Relaxed) == 0 {
        let real = function("xinput1_4.dll", b"vise_xinput_get_raw_state\0");
        let common = ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"].iter().map(|d| function(d, b"XInputGetState\0")).find(|f| *f != 0);
        REAL.store(real, Relaxed);
        F.store(if real != 0 { real } else { common.unwrap_or(1) }, Relaxed);
    }
    let f = F.load(Relaxed);
    if f <= 1 {
        return None;
    }
    let f: extern "system" fn(u32, *mut State) -> u32 = unsafe { std::mem::transmute(f) };
    let mut e = State::default();
    let place = PLACE.load(Relaxed);
    if f(place, &mut e) != 0 {
        PLACE.store((place + 1) % 4, Relaxed);
        return None;
    }
    Some(PadState { buttons: e.buttons, stick: [e.sticks[0], e.sticks[1]], real: REAL.load(Relaxed) != 0 })
}

fn ui_table(t: &mut UiTable) -> bool {
    let f = function("vise_core.dll", b"vise_core_get_gameui_api\0");
    if f == 0 {
        return false;
    }
    let f: extern "C" fn(*mut UiTable, u32) -> i32 = unsafe { std::mem::transmute(f) };
    f(t, std::mem::size_of::<UiTable>() as u32) == 1
}

/// The Windows INPUT, with the largest of its variants: 40 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Input {
    kind: u32,
    data: InputData,
}
/// For the mouse it is `dx, dy, which, flags, time, extra`; for the keyboard, `key | code << 16, flags, time, _,
/// extra`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct InputData {
    a: [u32; 5],
    extra: usize,
}

fn input(t: u8, code: u16, down: bool) -> Input {
    const MOUSE: u32 = 0;
    const KEYBOARD: u32 = 1;
    const FREE: u32 = 2;
    const EXTENDED: u32 = 1;
    // The mouse buttons: the flag to press, the one to release is twice that, and which of the two side ones.
    let of_mouse = match t {
        0x01 => Some((0x02, 0)),
        0x02 => Some((0x08, 0)),
        0x04 => Some((0x20, 0)),
        0x05 | 0x06 => Some((0x80, t as u32 - 4)),
        _ => None,
    };
    if let Some((badge, which)) = of_mouse {
        return Input { kind: MOUSE, data: InputData { a: [0, 0, which, if down { badge } else { badge * 2 }, 0], extra: 0 } };
    }
    let extended = matches!(t, 0x21..=0x28 | 0x2D | 0x2E | 0x6F | 0xA3 | 0xA5);
    let marks = if extended { EXTENDED } else { 0 } | if down { 0 } else { FREE };
    Input { kind: KEYBOARD, data: InputData { a: [t as u32 | (code as u32) << 16, marks, 0, 0, 0], extra: 0 } }
}

fn tap(t: u8, down: bool) {
    unsafe {
        let e = input(t, MapVirtualKeyW(t as u32, 0) as u16, down);
        SendInput(1, &e, std::mem::size_of::<Input>() as i32);
    }
}

fn letter(t: u8, shift: bool, alt_gr: bool) -> Option<(char, bool)> {
    /// It only asks: it does not touch the accent Windows keeps for the window.
    const UNCHANGED: u32 = 4;
    let mut state = [0u8; 256];
    state[0x10] = if shift { 0x80 } else { 0 };
    // Windows takes AltGr as Ctrl and Alt together.
    [state[0x11], state[0x12]] = [if alt_gr { 0x80 } else { 0 }; 2];
    // Caps Lock on: the lowest bit.
    state[0x14] = unsafe { GetKeyState(0x14) } as u8 & 1;
    let mut text = [0u16; 8];
    let n = unsafe {
        let keyboard = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()));
        ToUnicodeEx(t as u32, MapVirtualKeyW(t as u32, 0), state.as_ptr(), text.as_mut_ptr(), text.len() as i32, UNCHANGED, keyboard)
    };
    char::from_u32(text[0] as u32).filter(|c| n != 0 && !c.is_control()).map(|c| (c, n < 0))
}

/// The keys written by the test tools (ferramentas/bancada.py) in a memory shared by name: one byte per key, not zero when
/// it is down. The keyboard of whoever is using the computer does not reach the mod, and the mod presses nothing in it.
#[cfg(feature = "bench")]
mod bench {
    use super::*;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenFileMappingA(access: u32, inherits: i32, name: *const u8) -> *mut c_void;
        fn MapViewOfFile(mapping: *mut c_void, access: u32, high: u32, low: u32, size: usize) -> *mut c_void;
    }
    const READS: u32 = 4;
    static KEYS: AtomicUsize = AtomicUsize::new(0);
    static ASKED: AtomicUsize = AtomicUsize::new(0);

    pub fn key(t: u8) -> bool {
        let mut at = KEYS.load(Relaxed);
        if at == 0 && ASKED.fetch_add(1, Relaxed) % 512 == 0 {
            // The handle stays open: without one, the name would disappear between two uses of the tools.
            let mapping = unsafe { OpenFileMappingA(READS, 0, b"Local\\vicecrew_bench\0".as_ptr()) };
            if !mapping.is_null() {
                at = unsafe { MapViewOfFile(mapping, READS, 0, 0, 256) } as usize;
                KEYS.store(at, Relaxed);
            }
        }
        at != 0 && unsafe { std::ptr::read_volatile((at as *const u8).add(t as usize)) != 0 }
    }
    pub fn in_front() -> bool {
        true
    }
    pub fn pad() -> Option<PadState> {
        None
    }
    pub fn tap(_: u8, _: bool) {}
}

/// The test tools (ferramentas/recarregar.py) are about to swap the plugin with the game open. VISE unloads it from outside
/// a frame, where the game cannot be called: the people, icons and prompts would stay behind.
#[cfg(feature = "rehearsal")]
pub fn asked_to_leave() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenFileMappingA(access: u32, inherits: i32, name: *const u8) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const READS: u32 = 4;
    let mapping = unsafe { OpenFileMappingA(READS, 0, b"Local\\vicecrew_leave\0".as_ptr()) };
    if !mapping.is_null() {
        unsafe { CloseHandle(mapping) };
    }
    !mapping.is_null()
}

#[cfg(not(feature = "bench"))]
pub const ACTUAL: Outside = Outside { key, pad, in_front, ui_table, memory, tap, letter };
#[cfg(feature = "bench")]
pub const ACTUAL: Outside = Outside { key: bench::key, pad: bench::pad, in_front: bench::in_front, ui_table, memory, tap: bench::tap, letter };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_reads_what_exists_and_refuses_the_rest() {
        let v = [1u8, 2, 3, 4];
        let mut d = [0u8; 4];
        assert!(memory(v.as_ptr() as u64, &mut d) && d == v);
        assert!(!memory(8, &mut d));
        assert!(!memory(0x7FFF_0000_0010, &mut d));
        let mut t = UiTable::EMPTY;
        assert!(!ui_table(&mut t), "without VISE there is no table");
    }

    #[test]
    fn the_letter_comes_from_this_players_keyboard() {
        assert_eq!([letter(0x41, false, false), letter(0x41, true, false), letter(0x37, false, false)], [Some(('a', false)), Some(('A', false)), Some(('7', false))]);
        assert_eq!(letter(0x26, false, false), None, "an arrow does not write");
        // Asking for an accent twice gives the same: nothing was kept.
        let all_of = || (0xBA..=0xE2).map(|t| letter(t, false, false)).collect::<Vec<_>>();
        assert_eq!(all_of(), all_of());
        println!("signs of this keyboard: {:?}", all_of().into_iter().flatten().collect::<Vec<_>>());
    }

    /// It only builds: the test must not press anything on anyone's computer.
    #[test]
    fn the_tap_has_the_shape_windows_expects() {
        use std::mem::{offset_of, size_of};
        assert_eq!((size_of::<Input>(), offset_of!(Input, data), offset_of!(InputData, extra)), (40, 8, 24));
        assert_eq!(input(0xA2, 0x1D, true), Input { kind: 1, data: InputData { a: [0x001D_00A2, 0, 0, 0, 0], extra: 0 } });
        assert_eq!(input(0xA2, 0x1D, false).data.a[1], 2);
        assert_eq!(input(0x25, 0x4B, false).data.a[1], 3, "the arrow is not the one on the numeric keypad");
        assert_eq!(input(0x06, 0, false), Input { kind: 0, data: InputData { a: [0, 0, 2, 0x100, 0], extra: 0 } });
    }
}
