//! Watches the keyboard and mouse for hotkeys, recording and choosing keys.
//! The hook callbacks only post events; the engine acts on them.

use crate::model::Button;
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Event {
    Menu,
    Stop,
    Toggle,
    Record,
    Arm,
    /// The next key the user pressed while a key was being chosen.
    Chosen(u16),
    /// Any key or mouse button, while macros wait for their triggers.
    Pressed(u16, bool),
    Input(Instant, Raw),
}

/// What the user did while recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Raw {
    Move(i32, i32),
    Button(Button, bool, i32, i32),
    Wheel(i32),
    Key(u16, bool),
}

pub static KEY_MENU: AtomicU16 = AtomicU16::new(0);
pub static KEY_STOP: AtomicU16 = AtomicU16::new(0);
pub static KEY_TOGGLE: AtomicU16 = AtomicU16::new(0);
pub static KEY_RECORD: AtomicU16 = AtomicU16::new(0);
pub static KEY_ARM: AtomicU16 = AtomicU16::new(0);
/// The next key press is taken as an answer instead of reaching anything else.
pub static CHOOSING: AtomicBool = AtomicBool::new(false);
/// While choosing: also accept mouse buttons, and let Ctrl, Shift and Alt lead a combination.
pub static CHOOSING_COMBO: AtomicBool = AtomicBool::new(false);
/// Report every key, for macro triggers.
pub static WATCHING: AtomicBool = AtomicBool::new(false);
pub static WATCHING_MOUSE: AtomicBool = AtomicBool::new(false);
pub static RECORDING: AtomicBool = AtomicBool::new(false);

static OUT: OnceLock<Sender<Event>> = OnceLock::new();
static DOWN: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

fn post(e: Event) {
    if let Some(s) = OUT.get() {
        let _ = s.send(e);
    }
}

fn is_hotkey(vk: u16) -> bool {
    [&KEY_MENU, &KEY_STOP, &KEY_TOGGLE, &KEY_RECORD, &KEY_ARM].iter().any(|k| k.load(Relaxed) == vk)
}

fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0xA0..=0xA5)
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        // Our own key presses must never trigger our own hotkeys.
        if (cfg!(feature = "test-input") || !k.flags.contains(LLKHF_INJECTED)) && k.vkCode < 256 {
            let vk = k.vkCode as u16;
            let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let repeat = DOWN[vk as usize].swap(down, Relaxed) && down;
            if down && !repeat {
                let lead = CHOOSING_COMBO.load(Relaxed) && is_modifier(vk);
                if !lead && CHOOSING.swap(false, Relaxed) {
                    post(Event::Chosen(vk));
                    return LRESULT(1);
                }
                for (key, e) in [
                    (&KEY_STOP, Event::Stop),
                    (&KEY_MENU, Event::Menu),
                    (&KEY_TOGGLE, Event::Toggle),
                    (&KEY_RECORD, Event::Record),
                    (&KEY_ARM, Event::Arm),
                ] {
                    if key.load(Relaxed) == vk {
                        post(e);
                        break;
                    }
                }
            }
            // A modifier let go on its own is the answer itself.
            if !down && CHOOSING_COMBO.load(Relaxed) && is_modifier(vk) && CHOOSING.swap(false, Relaxed) {
                post(Event::Chosen(vk));
            }
            if WATCHING.load(Relaxed) && !repeat && !is_hotkey(vk) {
                post(Event::Pressed(vk, down));
            }
            if RECORDING.load(Relaxed) && !repeat && !is_hotkey(vk) {
                post(Event::Input(Instant::now(), Raw::Key(vk, down)));
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wants_mouse() {
        let m = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        if cfg!(feature = "test-input") || m.flags & LLMHF_INJECTED == 0 {
            let (x, y) = (m.pt.x, m.pt.y);
            let side = if m.mouseData >> 16 == 1 { 5 } else { 6 };
            let key = match w.0 as u32 {
                WM_LBUTTONDOWN => Some((1, true)),
                WM_LBUTTONUP => Some((1, false)),
                WM_RBUTTONDOWN => Some((2, true)),
                WM_RBUTTONUP => Some((2, false)),
                WM_MBUTTONDOWN => Some((4, true)),
                WM_MBUTTONUP => Some((4, false)),
                WM_XBUTTONDOWN => Some((side, true)),
                WM_XBUTTONUP => Some((side, false)),
                _ => None,
            };
            if let Some((vk, down)) = key {
                // A plain left click in our own menu is how choosing is called off.
                let ours = vk == 1 && crate::win::point_is_ours(x, y);
                if down && !ours && CHOOSING_COMBO.load(Relaxed) && CHOOSING.swap(false, Relaxed) {
                    post(Event::Chosen(vk));
                    return LRESULT(1);
                }
                if WATCHING_MOUSE.load(Relaxed) {
                    post(Event::Pressed(vk, down));
                }
            }
            let b = |button, down| Some(Raw::Button(button, down, x, y));
            let act = match w.0 as u32 {
                WM_MOUSEMOVE => Some(Raw::Move(x, y)),
                WM_LBUTTONDOWN => b(Button::Left, true),
                WM_LBUTTONUP => b(Button::Left, false),
                WM_MBUTTONDOWN => b(Button::Middle, true),
                WM_MBUTTONUP => b(Button::Middle, false),
                WM_RBUTTONDOWN => b(Button::Right, true),
                WM_RBUTTONUP => b(Button::Right, false),
                WM_MOUSEWHEEL => Some(Raw::Wheel((m.mouseData >> 16) as i16 as i32)),
                _ => None,
            };
            if let (Some(a), true) = (act, RECORDING.load(Relaxed)) {
                post(Event::Input(Instant::now(), a));
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

fn wants_mouse() -> bool {
    RECORDING.load(Relaxed) || WATCHING_MOUSE.load(Relaxed) || (CHOOSING.load(Relaxed) && CHOOSING_COMBO.load(Relaxed))
}

/// Starts the hook thread and returns what it hears.
pub fn start() -> Receiver<Event> {
    let (tx, rx) = unbounded();
    let _ = OUT.set(tx);
    std::thread::Builder::new()
        .name("hooks".into())
        .spawn(|| unsafe {
            let _kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
            let mut mouse: Option<HHOOK> = None;
            // The mouse is only watched when something needs it: watching costs a little on every movement.
            SetTimer(None, 0, 30, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                match (wants_mouse(), mouse) {
                    (true, None) => mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0).ok(),
                    (false, Some(h)) => {
                        let _ = UnhookWindowsHookEx(h);
                        mouse = None;
                    }
                    _ => {}
                }
                DispatchMessageW(&msg);
            }
        })
        .expect("hook thread");
    rx
}
