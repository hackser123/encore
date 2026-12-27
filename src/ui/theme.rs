//! Colours, fonts and the see-through window background.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::cell::Cell;
use std::sync::Arc;

/// The colours in use, worked out from the two the user picks.
#[derive(Clone, Copy, PartialEq)]
struct Palette {
    background: Color32,
    accent: Color32,
    light: bool,
    /// There is a picture behind everything.
    picture: bool,
}

thread_local! {
    static NOW: Cell<Palette> = const {
        Cell::new(Palette { background: Color32::BLACK, accent: Color32::WHITE, light: false, picture: false })
    };
}

fn luma(c: Color32) -> f32 {
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
}

fn pick(dark: Color32, light: Color32) -> Color32 {
    if NOW.get().light { light } else { dark }
}

pub fn background() -> Color32 {
    NOW.get().background
}
pub fn accent() -> Color32 {
    NOW.get().accent
}
/// The accent for words and icons, kept readable against the background.
pub fn accent_text() -> Color32 {
    let p = NOW.get();
    let gap = (luma(p.accent) - luma(p.background)).abs();
    if gap > 0.3 {
        p.accent
    } else {
        p.accent.lerp_to_gamma(if p.light { Color32::BLACK } else { Color32::WHITE }, 0.55 - gap)
    }
}
pub fn on_accent() -> Color32 {
    if luma(NOW.get().accent) > 0.5 { Color32::from_rgb(0x2C, 0x20, 0x10) } else { Color32::WHITE }
}
pub fn ink() -> Color32 {
    pick(Color32::from_rgb(0xEE, 0xED, 0xE8), Color32::from_rgb(0x1C, 0x1E, 0x1C))
}
pub fn soft() -> Color32 {
    pick(Color32::from_rgb(0xC6, 0xC7, 0xC0), Color32::from_rgb(0x3A, 0x3D, 0x3A))
}
pub fn dim() -> Color32 {
    pick(Color32::from_rgb(0x9C, 0x9F, 0x96), Color32::from_rgb(0x58, 0x5C, 0x58))
}
pub fn danger() -> Color32 {
    pick(Color32::from_rgb(0xF0, 0x7E, 0x6A), Color32::from_rgb(0xB0, 0x34, 0x22))
}

/// A see-through layer at a given strength: white on dark themes, black on light ones.
pub fn glass(a: u8) -> Color32 {
    if NOW.get().light { Color32::from_black_alpha(a) } else { Color32::from_white_alpha(a) }
}

/// The fill of cards and the sidebar. Over a picture it is mostly solid, so
/// words stay readable whatever the picture is.
pub fn panel(a: u8) -> Color32 {
    let p = NOW.get();
    if !p.picture {
        return glass(a);
    }
    let c = p.background.lerp_to_gamma(if p.light { Color32::BLACK } else { Color32::WHITE }, a as f32 / 255.0);
    c.gamma_multiply(0.74)
}

/// Switches to the user's colours. Cheap when nothing changed.
pub fn apply(ctx: &egui::Context, t: &crate::model::Theme) {
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let background = rgb(t.background);
    let p = Palette { background, accent: rgb(t.accent), light: luma(background) > 0.55, picture: t.image.is_some() };
    if NOW.replace(p) == p {
        return;
    }
    ctx.style_mut(|s| {
        s.visuals.override_text_color = Some(ink());
        s.visuals.window_fill = background.lerp_to_gamma(if p.light { Color32::WHITE } else { Color32::GRAY }, 0.1);
        s.visuals.selection.bg_fill = accent().gamma_multiply(0.45);
        s.visuals.text_cursor.stroke.color = accent_text();
        s.visuals.widgets.inactive.fg_stroke.color = soft();
        s.visuals.widgets.active.fg_stroke.color = soft();
        s.visuals.widgets.hovered.fg_stroke.color = soft();
    });
}

pub fn semi() -> FontFamily {
    FontFamily::Name("semi".into())
}

pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

pub fn f(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn fb(size: f32) -> FontId {
    FontId::new(size, semi())
}

pub fn fi(size: f32) -> FontId {
    FontId::new(size, icons())
}

pub mod icon {
    pub const HOME: &str = "\u{E80F}";
    pub const MOUSE: &str = "\u{E962}";
    pub const KEYBOARD: &str = "\u{E92E}";
    pub const REPEAT: &str = "\u{E895}";
    pub const SEARCH: &str = "\u{E721}";
    pub const GAME: &str = "\u{E7FC}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const DELETE: &str = "\u{E74D}";
    pub const UP: &str = "\u{E70E}";
    pub const DOWN: &str = "\u{E70D}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const MINIMIZE: &str = "\u{E921}";
    pub const BACK: &str = "\u{E72B}";
    pub const EDIT: &str = "\u{E70F}";
    pub const PLAY: &str = "\u{E768}";
    pub const COPY: &str = "\u{E8C8}";
    pub const CLOCK: &str = "\u{E823}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const SAVE: &str = "\u{E74E}";
    pub const CLEAR: &str = "\u{E894}";
    pub const MOVE: &str = "\u{E7C2}";
    pub const TEXT: &str = "\u{E8D2}";
    pub const WINDOW: &str = "\u{E737}";
    pub const SCROLL: &str = "\u{EC8F}";
    pub const CHECK: &str = "\u{E73E}";
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut add = |name: &str, files: &[&str], family: FontFamily| {
        let mut list = fallback.clone();
        if let Some(b) = files.iter().find_map(|f| std::fs::read(format!("{dir}\\Fonts\\{f}")).ok()) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(b)));
            list.insert(0, name.into());
        }
        fonts.families.insert(family, list);
    };
    add("segoe", &["segoeui.ttf"], FontFamily::Proportional);
    add("segoe-semi", &["seguisb.ttf", "segoeuib.ttf", "segoeui.ttf"], semi());
    add("segoe-icons", &["SegoeIcons.ttf", "segmdl2.ttf"], icons());
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 0.0);
        s.interaction.selectable_labels = false;
        s.animation_time = 0.14;
        s.visuals.panel_fill = Color32::TRANSPARENT;
        s.visuals.menu_corner_radius = 12.into();
        s.visuals.extreme_bg_color = Color32::TRANSPARENT;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.spacing.scroll.bar_width = 5.0;
        s.spacing.scroll.floating_width = 5.0;
        s.spacing.scroll.floating_allocated_width = 0.0;
        s.spacing.scroll.foreground_color = true;
        s.spacing.scroll.dormant_handle_opacity = 0.45;
        s.spacing.scroll.active_handle_opacity = 0.6;
        s.spacing.scroll.interact_handle_opacity = 0.8;
        s.spacing.scroll.dormant_background_opacity = 0.0;
        s.spacing.scroll.active_background_opacity = 0.0;
        s.spacing.scroll.interact_background_opacity = 0.0;
    });
}

/// Rounded corners and a blurred view of what is behind the window.
pub fn glass_window(h: isize) {
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{s, w};
    unsafe {
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            crate::win::hwnd(h),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const _,
            size_of_val(&round) as u32,
        );
        // The only way to keep the blur while another window has the focus.
        #[repr(C)]
        struct Accent {
            state: u32,
            flags: u32,
            color: u32,
            animation: u32,
        }
        #[repr(C)]
        struct Data {
            attribute: u32,
            data: *mut Accent,
            size: usize,
        }
        type Set = unsafe extern "system" fn(isize, *mut Data) -> i32;
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return };
        if let Some(p) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) {
            let set: Set = std::mem::transmute(p);
            let mut a = Accent { state: 4, flags: 0, color: 0x01_1F_25_20, animation: 0 };
            set(h, &mut Data { attribute: 19, data: &mut a, size: size_of::<Accent>() });
        }
    }
}
