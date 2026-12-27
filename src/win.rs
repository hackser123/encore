//! Thin wrappers over the Windows calls: capture, input and windows.

use crate::finder::{Frame, Rect};
use crate::model::Button;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::ffi::c_void;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PWSTR;

pub fn hwnd(h: isize) -> HWND {
    HWND(h as *mut c_void)
}

/// Makes every coordinate in the process a real pixel.
pub fn init_process() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::Media::timeBeginPeriod(1);
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Copies part of the screen. The mouse pointer is not included.
pub fn capture(r: Rect) -> Option<Frame> {
    if r.w <= 0 || r.h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = bitmap_info(r.w, r.h);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let mut out = None;
        if let Ok(bmp) = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, bmp.into());
            if BitBlt(dc, 0, 0, r.w, r.h, Some(screen), r.x, r.y, SRCCOPY).is_ok() {
                let _ = GdiFlush();
                let n = (r.w * r.h * 4) as usize;
                let px = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
                out = Some(Frame { w: r.w as usize, h: r.h as usize, px });
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}

pub fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

// ---- windows ----

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn window_pid(h: isize) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    pid
}

pub fn is_ours(h: isize) -> bool {
    h != 0 && window_pid(h) == std::process::id()
}

pub fn is_open(h: isize) -> bool {
    h != 0 && unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}

pub fn is_visible(h: isize) -> bool {
    h != 0 && unsafe { IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool() }
}

pub fn class_name(h: isize) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd(h), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The desktop and taskbar are never something to click in.
pub fn is_shell(h: isize) -> bool {
    matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

pub fn window_title(h: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn window_exe(h: isize) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, window_pid(h)).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let path = ok.then(|| String::from_utf16_lossy(&buf[..n as usize]))?;
        path.rsplit(['\\', '/']).next().map(str::to_string)
    }
}

/// The inside of a window, without its title bar, in screen pixels.
pub fn client_rect(h: isize) -> Option<Rect> {
    if !is_visible(h) {
        return None;
    }
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd(h), &mut r).ok()?;
        let mut p = POINT::default();
        let _ = ClientToScreen(hwnd(h), &mut p);
        let r = Rect::new(p.x, p.y, r.right, r.bottom).intersect(&virtual_screen());
        (r.w > 8 && r.h > 8).then_some(r)
    }
}

pub fn window_rect(h: isize) -> Option<Rect> {
    if !is_visible(h) {
        return None;
    }
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd(h), &mut r).ok()? };
    Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

pub fn virtual_screen() -> Rect {
    unsafe {
        Rect::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

/// The monitor a window is on, or the one under the mouse.
pub fn monitor_rect(h: isize) -> Rect {
    unsafe {
        let m = if is_open(h) {
            MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST)
        } else {
            let (x, y) = cursor();
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST)
        };
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let r = i.rcMonitor;
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}

/// Shows the window, or minimizes it so that its taskbar button stays.
pub fn show_window(h: isize, show: bool) {
    unsafe {
        // Without the animation: it would end up in the screenshots taken right after.
        let off = windows::core::BOOL(1);
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd(h),
            windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
            &off as *const _ as *const _,
            size_of_val(&off) as u32,
        );
        if show && cfg!(test) {
            // Tests must not take the focus from the user or from each other.
            let _ = ShowWindow(hwnd(h), SW_SHOWNOACTIVATE);
        } else if show {
            let _ = ShowWindow(hwnd(h), if IsIconic(hwnd(h)).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(hwnd(h));
        } else {
            let _ = ShowWindow(hwnd(h), SW_MINIMIZE);
        }
    }
}

pub fn focus(h: isize) {
    if is_open(h) {
        unsafe {
            let _ = SetForegroundWindow(hwnd(h));
        }
    }
}

/// True when a click at this spot would land on one of our own windows.
pub fn point_is_ours(x: i32, y: i32) -> bool {
    unsafe {
        let w = WindowFromPoint(POINT { x, y });
        is_ours(GetAncestor(w, GA_ROOT).0 as isize)
    }
}

pub fn find_window(title: &str) -> isize {
    let t = wide(title);
    unsafe { FindWindowW(None, windows::core::PCWSTR(t.as_ptr())).map(|h| h.0 as isize).unwrap_or(0) }
}

/// False when another copy is already running.
pub fn claim_single_instance(name: &str) -> bool {
    let n = wide(name);
    unsafe {
        let m = CreateMutexW(None, true, windows::core::PCWSTR(n.as_ptr()));
        let first = m.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS;
        // The handle stays open on purpose, for as long as the app runs.
        std::mem::forget(m);
        first
    }
}

// ---- input ----

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    Key(u16),
    Button(Button),
}

/// What we are pressing right now, so stopping can always let go of it.
static HELD: Mutex<Option<HashSet<Held>>> = Mutex::new(None);

fn set_held(k: Held, down: bool) {
    let mut g = HELD.lock();
    let set = g.get_or_insert_default();
    if down {
        set.insert(k);
    } else {
        set.remove(&k);
    }
}

pub fn release_all() {
    let all: Vec<Held> = HELD.lock().take().unwrap_or_default().into_iter().collect();
    for k in all {
        match k {
            Held::Key(vk) => key(vk, false),
            Held::Button(b) => button(b, false),
        }
    }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Tests write down what would be sent, so they never touch the real mouse or keyboard.
#[cfg(test)]
pub mod sent {
    pub static LOG: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());
    pub static DOWN: parking_lot::Mutex<Vec<u16>> = parking_lot::Mutex::new(Vec::new());
    pub fn take() -> Vec<String> {
        std::mem::take(&mut LOG.lock())
    }
}

#[cfg(test)]
fn send(_: &[INPUT]) {}

/// Notes one action for the tests.
macro_rules! note {
    ($($t:tt)*) => {
        #[cfg(test)]
        sent::LOG.lock().push(format!($($t)*));
    };
}

#[cfg(not(test))]
fn send(inputs: &[INPUT]) {
    unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
}

fn mouse_input(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

pub fn move_to(x: i32, y: i32) {
    note!("to {x},{y}");
    if cfg!(test) {
        return;
    }
    let v = virtual_screen();
    let norm = |p: i32, o: i32, len: i32| (((p - o) as i64 * 65536 + 32768) / len.max(1) as i64) as i32;
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    send(&[mouse_input(norm(x, v.x, v.w), norm(y, v.y, v.h), 0, flags)]);
    // Rounding can be a pixel off on large desktops.
    if cursor() != (x, y) {
        unsafe {
            let _ = SetCursorPos(x, y);
        }
    }
}

/// Moves by an amount. Games that turn the camera only listen to this kind.
pub fn move_by(dx: i32, dy: i32) {
    note!("by {dx},{dy}");
    send(&[mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE)]);
}

/// Some games only notice where the pointer is after a relative movement.
pub fn move_for_game(x: i32, y: i32) {
    move_to(x, y);
    move_by(1, 0);
    move_by(-1, 0);
}

pub fn button(b: Button, down: bool) {
    note!("{b:?} {}", if down { "down" } else { "up" });
    let f = match (b, down) {
        (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (Button::Left, false) => MOUSEEVENTF_LEFTUP,
        (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        (Button::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (Button::Right, false) => MOUSEEVENTF_RIGHTUP,
    };
    set_held(Held::Button(b), down);
    // "Left" means the physical left action even for left-handed setups.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 };
    let f = match f {
        MOUSEEVENTF_LEFTDOWN if swapped => MOUSEEVENTF_RIGHTDOWN,
        MOUSEEVENTF_LEFTUP if swapped => MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_RIGHTDOWN if swapped => MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_RIGHTUP if swapped => MOUSEEVENTF_LEFTUP,
        f => f,
    };
    send(&[mouse_input(0, 0, 0, f)]);
}

pub fn wheel(delta: i32) {
    note!("wheel {delta}");
    send(&[mouse_input(0, 0, delta, MOUSEEVENTF_WHEEL)]);
}

fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5B | 0x5C | 0x6F | 0x90 | 0xA3 | 0xA5)
}

/// Sends scan codes, which is what most games read.
pub fn key(vk: u16, down: bool) {
    note!("{vk} {}", if down { "down" } else { "up" });
    set_held(Held::Key(vk), down);
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    let mut flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    if scan != 0 {
        flags |= KEYEVENTF_SCANCODE;
    }
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    send(&[INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }]);
}

/// Types one character, whatever the keyboard layout is.
pub fn type_char(c: char) {
    note!("type {c}");
    if c == '\n' {
        key(0x0D, true);
        key(0x0D, false);
        return;
    }
    let mut buf = [0u16; 2];
    for &unit in c.encode_utf16(&mut buf).iter() {
        for up in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
            send(&[INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE | up, time: 0, dwExtraInfo: 0 },
                },
            }]);
        }
    }
}

/// The first visible window whose title contains `part`, ignoring capitals.
pub fn window_containing(part: &str) -> Option<isize> {
    struct Find {
        part: String,
        hit: isize,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> windows::core::BOOL {
        let f = unsafe { &mut *(l.0 as *mut Find) };
        let w = h.0 as isize;
        if unsafe { IsWindowVisible(h).as_bool() } && !is_ours(w) && window_title(w).to_lowercase().contains(&f.part) {
            f.hit = w;
            return false.into();
        }
        true.into()
    }
    if part.trim().is_empty() {
        return None;
    }
    let mut f = Find { part: part.trim().to_lowercase(), hit: 0 };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
    }
    (f.hit != 0).then_some(f.hit)
}

pub fn bring_to_front(h: isize) {
    unsafe {
        if IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd(h));
    }
}

pub fn pixel(x: i32, y: i32) -> Option<[u8; 3]> {
    capture(Rect::new(x, y, 1, 1)).map(|f| f.rgb(0, 0))
}

pub fn layout_key_name(vk: u16) -> String {
    unsafe {
        let c = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) & 0x7FFF;
        match char::from_u32(c) {
            Some(c) if c > ' ' => c.to_uppercase().collect(),
            _ => format!("Key {vk}"),
        }
    }
}

pub fn key_is_down(vk: u16) -> bool {
    #[cfg(test)]
    return sent::DOWN.lock().contains(&vk);
    #[cfg(not(test))]
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_away_but_still_on_the_taskbar() {
        unsafe {
            let h = CreateWindowExW(
                WS_EX_NOACTIVATE,
                windows::core::w!("STATIC"),
                windows::core::w!("Encore test"),
                WS_OVERLAPPEDWINDOW,
                -3000,
                -3000,
                200,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let id = h.0 as isize;
            assert!(is_visible(id));
            show_window(id, false);
            // Windows keeps a taskbar button for a window that is shown but minimized.
            assert!(!is_visible(id) && IsWindowVisible(h).as_bool() && IsIconic(h).as_bool());
            show_window(id, true);
            assert!(is_visible(id));
            let _ = DestroyWindow(h);
        }
    }
}
