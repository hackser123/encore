//! What is drawn over the game: the frozen, dimmed picture for boxing an
//! object or picking a colour, the "Test on screen" result, and the small
//! click-through labels shown while something runs.

use crate::finder::{Frame, Rect};
use crate::win;
use crossbeam_channel::{Sender, unbounded};
use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::Duration;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const ACCENT: [u8; 3] = [0xF2, 0xA9, 0x4B];
const INK: [u8; 3] = [0x2A, 0x20, 0x12];

#[derive(Clone, Debug)]
pub struct Tag {
    pub rect: Rect,
    pub label: String,
    pub point: Option<(i32, i32)>,
}

pub enum Mode {
    Box,
    Color,
    Point,
    /// Shows what was found until a click or a key.
    Results(Vec<Tag>),
}

#[derive(Debug)]
pub enum Outcome {
    Cancelled,
    Box(Rect),
    Color([u8; 3], (i32, i32)),
    Point(i32, i32),
}

// ---- drawing ----

fn font(bold: bool) -> &'static fontdue::Font {
    static F: [OnceLock<fontdue::Font>; 2] = [const { OnceLock::new() }; 2];
    F[bold as usize].get_or_init(|| {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let names: &[&str] = if bold { &["seguisb.ttf", "segoeui.ttf", "arial.ttf"] } else { &["segoeui.ttf", "arial.ttf"] };
        names
            .iter()
            .filter_map(|n| std::fs::read(format!("{dir}\\Fonts\\{n}")).ok())
            .find_map(|b| fontdue::Font::from_bytes(b, fontdue::FontSettings::default()).ok())
            .expect("Segoe UI or Arial")
    })
}

/// A picture in Windows' B, G, R, A order. Colours are handed to tiny-skia with
/// red and blue swapped, so nothing has to be converted afterwards.
struct Canvas<'a> {
    w: i32,
    h: i32,
    px: &'a mut [u8],
}

fn paint(c: [u8; 3], a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c[2], c[1], c[0], a));
    p.anti_alias = true;
    p
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.5523;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
}

impl Canvas<'_> {
    fn pixmap(&mut self) -> Option<PixmapMut<'_>> {
        PixmapMut::from_bytes(self.px, self.w as u32, self.h as u32)
    }

    fn fill(&mut self, r: Rect, radius: f32, c: [u8; 3], a: u8) {
        if let (Some(p), Some(mut m)) = (rounded(r.x as f32, r.y as f32, r.w as f32, r.h as f32, radius), self.pixmap()) {
            m.fill_path(&p, &paint(c, a), FillRule::Winding, Transform::identity(), None);
        }
    }

    fn outline(&mut self, r: Rect, radius: f32, width: f32, c: [u8; 3], a: u8) {
        if let (Some(p), Some(mut m)) = (rounded(r.x as f32, r.y as f32, r.w as f32, r.h as f32, radius), self.pixmap()) {
            m.stroke_path(&p, &paint(c, a), &Stroke { width, ..Default::default() }, Transform::identity(), None);
        }
    }

    fn dot(&mut self, x: i32, y: i32, r: f32, c: [u8; 3]) {
        if let (Some(p), Some(mut m)) = (PathBuilder::from_circle(x as f32, y as f32, r), self.pixmap()) {
            m.fill_path(&p, &paint(c, 255), FillRule::Winding, Transform::identity(), None);
        }
    }

    fn text(&mut self, x: i32, y: i32, size: f32, bold: bool, c: [u8; 3], s: &str) {
        let f = font(bold);
        let base = y as f32 + f.horizontal_line_metrics(size).map(|m| m.ascent).unwrap_or(size);
        let mut pen = x as f32;
        for ch in s.chars() {
            let (m, cov) = f.rasterize(ch, size);
            let (gx, gy) = ((pen + m.xmin as f32).round() as i32, (base - m.ymin as f32 - m.height as f32).round() as i32);
            for (i, &a) in cov.iter().enumerate() {
                let (px, py) = (gx + (i % m.width) as i32, gy + (i / m.width) as i32);
                if a == 0 || px < 0 || py < 0 || px >= self.w || py >= self.h {
                    continue;
                }
                let d = &mut self.px[((py * self.w + px) * 4) as usize..][..4];
                let a = a as u32;
                for (k, v) in [c[2], c[1], c[0], 255].into_iter().enumerate() {
                    d[k] = ((v as u32 * a + d[k] as u32 * (255 - a)) / 255) as u8;
                }
            }
            pen += m.advance_width;
        }
    }
}

fn text_size(size: f32, bold: bool, s: &str) -> (i32, i32) {
    let f = font(bold);
    let w: f32 = s.chars().map(|c| f.metrics(c, size).advance_width).sum();
    let h = f.horizontal_line_metrics(size).map(|m| m.ascent - m.descent).unwrap_or(size);
    (w.ceil() as i32, h.ceil() as i32)
}

/// The rounded frame, the centre dot and the label under it.
fn draw_tag(c: &mut Canvas, t: &Tag, k: f32) {
    let label = label_rect(t, k, Rect::new(0, 0, c.w, c.h));
    c.outline(t.rect, 5.0 * k, 2.5 * k, ACCENT, 255);
    if let Some((x, y)) = t.point {
        c.dot(x, y, 3.5 * k, [0xFF, 0x7A, 0x66]);
    }
    c.fill(label, 5.0 * k, ACCENT, 255);
    c.text(label.x + (7.0 * k) as i32, label.y + (2.0 * k) as i32, 13.0 * k, false, INK, &t.label);
}

fn label_rect(t: &Tag, k: f32, within: Rect) -> Rect {
    let (w, h) = text_size(13.0 * k, false, &t.label);
    let (w, h) = (w + (14.0 * k) as i32, h + (5.0 * k) as i32);
    let mut y = t.rect.y + t.rect.h + (4.0 * k) as i32;
    if y + h > within.y + within.h {
        y = t.rect.y - h - (4.0 * k) as i32;
    }
    Rect::new(t.rect.x.min(within.x + within.w - w).max(within.x), y, w, h)
}

fn pill_size(k: f32, s: &str) -> (i32, i32) {
    let (w, h) = text_size(14.0 * k, true, s);
    (w + (32.0 * k) as i32, h + (14.0 * k) as i32)
}

fn draw_pill(c: &mut Canvas, x: i32, y: i32, k: f32, s: &str) {
    let (w, h) = pill_size(k, s);
    let r = Rect::new(x, y, w, h);
    c.fill(r, h as f32 / 2.0, [0x20, 0x25, 0x1F], 235);
    c.outline(Rect::new(x + 1, y + 1, w - 2, h - 2), h as f32 / 2.0, 1.2, ACCENT, 190);
    c.text(x + (16.0 * k) as i32, y + (6.0 * k) as i32, 14.0 * k, true, [0xF4, 0xF2, 0xEC], s);
}

// ---- the frozen screen ----

struct Freeze {
    mode: Mode,
    frame: Frame,
    /// The same picture, darkened.
    dim: Vec<u8>,
    buf: Vec<u8>,
    k: f32,
    hint: String,
    mouse: (i32, i32),
    from: Option<(i32, i32)>,
    done: Option<Outcome>,
}

impl Freeze {
    fn drag(&self) -> Option<Rect> {
        let (ax, ay) = self.from?;
        let (bx, by) = self.mouse;
        Some(Rect::new(ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs()))
    }

    fn color_at(&self, x: i32, y: i32) -> [u8; 3] {
        let mut s = [0u32; 3];
        let mut n = 0;
        for yy in (y - 1).max(0)..(y + 2).min(self.frame.h as i32) {
            for xx in (x - 1).max(0)..(x + 2).min(self.frame.w as i32) {
                let c = self.frame.rgb(xx as usize, yy as usize);
                (0..3).for_each(|k| s[k] += c[k] as u32);
                n += 1;
            }
        }
        s.map(|v| (v / n.max(1)) as u8)
    }

    fn draw(&mut self) {
        let k = self.k;
        let (w, h) = (self.frame.w as i32, self.frame.h as i32);
        let drag = self.drag();
        let (mx, my) = self.mouse;
        let color = self.color_at(mx, my);
        self.buf.copy_from_slice(&self.dim);
        let full = Rect::new(0, 0, w, h);
        if matches!(self.mode, Mode::Color) {
            self.buf.copy_from_slice(&self.frame.px);
        }
        if let (Mode::Box, Some(r)) = (&self.mode, drag) {
            // The chosen part is shown at full brightness.
            let r = r.intersect(&full);
            for y in r.y..r.y + r.h {
                let i = ((y * w + r.x) * 4) as usize;
                let n = (r.w * 4) as usize;
                self.buf[i..i + n].copy_from_slice(&self.frame.px[i..i + n]);
            }
        }
        let mut c = Canvas { w, h, px: &mut self.buf };
        match &self.mode {
            Mode::Box => {
                if let Some(r) = drag {
                    c.outline(r, 5.0 * k, 2.5 * k, ACCENT, 255);
                    let s = format!("{} x {}", r.w, r.h);
                    draw_tag(&mut c, &Tag { rect: r, label: s, point: None }, k);
                }
            }
            Mode::Color => {
                let (bw, bh) = ((150.0 * k) as i32, (64.0 * k) as i32);
                let x = if mx + bw + 24 > w { mx - bw - 20 } else { mx + 20 };
                let y = if my + bh + 24 > h { my - bh - 20 } else { my + 20 };
                c.fill(Rect::new(x, y, bw, bh), 12.0 * k, [0x20, 0x25, 0x1F], 240);
                let sw = (44.0 * k) as i32;
                let pad = (10.0 * k) as i32;
                c.fill(Rect::new(x + pad, y + pad, sw, sw), 8.0 * k, color, 255);
                let hex = format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]);
                c.text(x + pad * 2 + sw, y + (22.0 * k) as i32, 14.0 * k, true, [0xF4, 0xF2, 0xEC], &hex);
            }
            Mode::Point => {
                if let (Some(p), Some(mut m)) = (PathBuilder::from_circle(mx as f32, my as f32, 14.0 * k), c.pixmap()) {
                    let s = Stroke { width: 2.5 * k, ..Default::default() };
                    m.stroke_path(&p, &paint(ACCENT, 255), &s, Transform::identity(), None);
                }
                c.dot(mx, my, 3.0 * k, [0xFF, 0x7A, 0x66]);
            }
            Mode::Results(tags) => tags.iter().for_each(|t| draw_tag(&mut c, t, k)),
        }
        // Out of the way once the user is busy dragging.
        if drag.is_none() {
            let (pw, _) = pill_size(k, &self.hint);
            draw_pill(&mut c, (w - pw) / 2, (24.0 * k) as i32, k, &self.hint);
        }
    }
}

thread_local! {
    static FREEZE: RefCell<Option<Freeze>> = const { RefCell::new(None) };
}

unsafe extern "system" fn freeze_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
    let handled = FREEZE.with(|f| {
        // Some calls below send messages back here; those go to the default.
        let Ok(mut f) = f.try_borrow_mut() else { return false };
        let Some(s) = f.as_mut() else { return false };
        match msg {
            WM_MOUSEMOVE => {
                s.mouse = at;
                if !matches!(s.mode, Mode::Results(_)) {
                    unsafe {
                        let _ = InvalidateRect(Some(h), None, false);
                    }
                }
            }
            WM_LBUTTONDOWN => {
                s.mouse = at;
                match s.mode {
                    Mode::Box => {
                        s.from = Some(at);
                        unsafe { SetCapture(h) };
                    }
                    Mode::Color => s.done = Some(Outcome::Color(s.color_at(at.0, at.1), at)),
                    Mode::Point => s.done = Some(Outcome::Point(at.0, at.1)),
                    Mode::Results(_) => s.done = Some(Outcome::Cancelled),
                }
            }
            WM_LBUTTONUP => {
                s.mouse = at;
                if let Some(r) = s.drag() {
                    let r = r.clamp_to(s.frame.w as i32, s.frame.h as i32);
                    s.from = None;
                    // A plain click is not a box: let them try again.
                    if r.w >= 8 && r.h >= 8 {
                        s.done = Some(Outcome::Box(r));
                    }
                    unsafe {
                        let _ = InvalidateRect(Some(h), None, false);
                    }
                }
            }
            WM_RBUTTONDOWN | WM_CLOSE => s.done = Some(Outcome::Cancelled),
            WM_KEYDOWN if wp.0 == 0x1B || matches!(s.mode, Mode::Results(_)) => s.done = Some(Outcome::Cancelled),
            WM_ERASEBKGND => {}
            WM_PAINT => unsafe {
                s.draw();
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let (w, hh) = (s.frame.w as i32, s.frame.h as i32);
                let info = win::bitmap_info(w, hh);
                SetDIBitsToDevice(
                    dc,
                    0,
                    0,
                    w as u32,
                    hh as u32,
                    0,
                    0,
                    0,
                    hh as u32,
                    s.buf.as_ptr() as *const _,
                    &info,
                    DIB_RGB_COLORS,
                );
                let _ = EndPaint(h, &ps);
            },
            _ => return false,
        }
        true
    });
    if handled {
        return LRESULT(if msg == WM_ERASEBKGND { 1 } else { 0 });
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

fn register(class: PCWSTR, proc: WNDPROC, cursor: PCWSTR) {
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: GetModuleHandleW(None).map(Into::into).unwrap_or_default(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, cursor).unwrap_or_default(),
            ..Default::default()
        };
        // Registering twice fails harmlessly.
        RegisterClassW(&wc);
    }
}

fn scale_for(h: i32) -> f32 {
    (h as f32 / 1080.0).clamp(1.0, 2.5)
}

/// Freezes `screen`, lets the user do one thing on it and waits for the answer.
/// Everything in the answer is in screen pixels. `frame` must be a capture of `screen`.
pub fn freeze(screen: Rect, frame: Frame, mode: Mode, hint: &str) -> Outcome {
    let mode = match mode {
        Mode::Results(tags) => Mode::Results(
            tags.into_iter()
                .map(|t| Tag {
                    rect: t.rect.offset(-screen.x, -screen.y),
                    point: t.point.map(|(x, y)| (x - screen.x, y - screen.y)),
                    label: t.label,
                })
                .collect(),
        ),
        m => m,
    };
    let mut frame = frame;
    frame.px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    let mut dim = frame.px.clone();
    dim.chunks_exact_mut(4).for_each(|p| (0..3).for_each(|k| p[k] = (p[k] as u32 * 60 / 100) as u8));
    let (cx, cy) = win::cursor();
    let state = Freeze {
        mode,
        buf: dim.clone(),
        dim,
        frame,
        k: scale_for(screen.h),
        hint: hint.to_string(),
        mouse: (cx - screen.x, cy - screen.y),
        from: None,
        done: None,
    };
    FREEZE.with(|f| *f.borrow_mut() = Some(state));
    let class = w!("EncoreFreeze");
    register(class, Some(freeze_proc), IDC_CROSS);
    let out = unsafe {
        let Ok(h) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            w!("Encore picker"),
            WS_POPUP,
            screen.x,
            screen.y,
            screen.w,
            screen.h,
            None,
            None,
            None,
            None,
        ) else {
            return Outcome::Cancelled;
        };
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(h));
        SetTimer(Some(h), 1, 30, None);
        let mut esc_was_down = win::key_is_down(0x1B);
        let mut msg = MSG::default();
        let out = loop {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                break Outcome::Cancelled;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            // Works even if Windows refused to give this window the keyboard.
            let esc = win::key_is_down(0x1B);
            if esc && !esc_was_down {
                break Outcome::Cancelled;
            }
            esc_was_down = esc;
            if let Some(o) = FREEZE.with(|f| f.borrow_mut().as_mut().and_then(|s| s.done.take())) {
                break o;
            }
        };
        let _ = ReleaseCapture();
        let _ = DestroyWindow(h);
        out
    };
    FREEZE.with(|f| *f.borrow_mut() = None);
    match out {
        Outcome::Box(r) => Outcome::Box(r.offset(screen.x, screen.y)),
        Outcome::Color(c, (x, y)) => Outcome::Color(c, (x + screen.x, y + screen.y)),
        Outcome::Point(x, y) => Outcome::Point(x + screen.x, y + screen.y),
        o => o,
    }
}

// ---- the click-through layer ----

#[derive(Default, Clone)]
pub struct Live {
    pub screen: Rect,
    pub pill: Option<String>,
    pub tags: Vec<Tag>,
}

/// Shows labels above everything without taking clicks. An empty `Live` hides it.
pub fn live(l: Live) {
    static TX: OnceLock<Sender<Live>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = unbounded::<Live>();
        std::thread::spawn(move || unsafe {
            let class = w!("EncoreLive");
            register(class, Some(live_proc), IDC_ARROW);
            let Ok(h) = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                class,
                w!("Encore labels"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            ) else {
                return;
            };
            loop {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                match rx.recv_timeout(Duration::from_millis(40)) {
                    // Only the newest state matters.
                    Ok(l) => show_live(h, &rx.try_iter().last().unwrap_or(l)),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(_) => return,
                }
            }
        });
        tx
    });
    let _ = tx.send(l);
}

unsafe extern "system" fn live_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, w, l) }
}

fn show_live(h: HWND, l: &Live) {
    let k = scale_for(l.screen.h);
    let mut area: Option<Rect> = None;
    let mut add = |r: Rect| {
        area = Some(match area {
            None => r,
            Some(a) => {
                let (x, y) = (a.x.min(r.x), a.y.min(r.y));
                Rect::new(x, y, (a.x + a.w).max(r.x + r.w) - x, (a.y + a.h).max(r.y + r.h) - y)
            }
        })
    };
    // Drawn a little outside the match so the finder never sees its own frame.
    let tags: Vec<Tag> = l
        .tags
        .iter()
        .map(|t| Tag { rect: Rect::new(t.rect.x - 5, t.rect.y - 5, t.rect.w + 10, t.rect.h + 10), point: None, label: t.label.clone() })
        .collect();
    for t in &tags {
        add(Rect::new(t.rect.x - 4, t.rect.y - 4, t.rect.w + 8, t.rect.h + 8));
        add(label_rect(t, k, l.screen));
    }
    let pill = l.pill.as_ref().map(|s| {
        let (w, hh) = pill_size(k, s);
        Rect::new(l.screen.x + (l.screen.w - w) / 2, l.screen.y + (10.0 * k) as i32, w, hh)
    });
    if let Some(p) = pill {
        add(p);
    }
    unsafe {
        let Some(a) = area.map(|a| a.intersect(&win::virtual_screen())).filter(|a| a.w > 0 && a.h > 0) else {
            let _ = ShowWindow(h, SW_HIDE);
            return;
        };
        let mut px = vec![0u8; (a.w * a.h * 4) as usize];
        let mut c = Canvas { w: a.w, h: a.h, px: &mut px };
        for t in &tags {
            draw_tag(&mut c, &Tag { rect: t.rect.offset(-a.x, -a.y), point: None, label: t.label.clone() }, k);
        }
        if let (Some(p), Some(s)) = (pill, &l.pill) {
            draw_pill(&mut c, p.x - a.x, p.y - a.y, k, s);
        }
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = win::bitmap_info(a.w, a.h);
        let mut bits = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
            let old = SelectObject(dc, bmp.into());
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                h,
                Some(screen),
                Some(&POINT { x: a.x, y: a.y }),
                Some(&SIZE { cx: a.w, cy: a.h }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}
