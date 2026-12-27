//! The menu window.

mod macros;
mod pages;
pub mod theme;
pub mod widgets;

use crate::engine::{App, KeySlot, Pick, Tool};
use crate::model::{Config, key_name};
use crate::win;
use egui::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;
use theme::*;

pub const SIZE: Vec2 = vec2(840.0, 630.0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Home,
    Clicker,
    Keys,
    Macros,
    Hunter,
    Games,
    Settings,
}

const PAGES: [(Page, &str, &str); 7] = [
    (Page::Home, icon::HOME, "Home"),
    (Page::Clicker, icon::MOUSE, "Auto clicker"),
    (Page::Keys, icon::KEYBOARD, "Key repeat"),
    (Page::Macros, icon::REPEAT, "Macros"),
    (Page::Hunter, icon::SEARCH, "Screen hunter"),
    (Page::Games, icon::GAME, "Games"),
    (Page::Settings, icon::SETTINGS, "Settings"),
];

fn tool_of(p: Page) -> Option<Tool> {
    match p {
        Page::Clicker => Some(Tool::Clicker),
        Page::Keys => Some(Tool::Keys),
        Page::Macros => Some(Tool::Macro),
        Page::Hunter => Some(Tool::Hunter),
        _ => None,
    }
}

/// Things to do once the settings are no longer locked.
pub enum Cmd {
    Start(Tool),
    Stop(Tool),
    Pick(Pick),
    /// Into this macro, or a new one.
    Record(Option<u64>),
    Play(u64),
    Arm(bool),
    StopAll,
    ImportMacros,
    ExportMacros(Option<u64>),
    Key(KeySlot),
    CancelKey,
    Go(Page),
    Import,
    Export,
    AddGame,
    Background,
    NoBackground,
}

pub struct Ui_ {
    pub app: Arc<App>,
    page: Page,
    /// Pictures of the targets, by target id.
    thumbs: HashMap<u64, TextureHandle>,
    glassed: bool,
    /// The background picture and the file it came from.
    back: Option<(String, Option<TextureHandle>)>,
    editor: macros::Editor,
}

/// What a page may use while it is drawn.
pub struct Cx<'a> {
    pub app: &'a App,
    pub cfg: &'a mut Config,
    pub cmds: &'a mut Vec<Cmd>,
    pub changed: &'a mut bool,
    pub choosing: Option<KeySlot>,
    pub thumbs: &'a mut HashMap<u64, TextureHandle>,
    pub editor: &'a mut macros::Editor,
}

impl Cx<'_> {
    fn key(&mut self, ui: &mut Ui, slot: KeySlot, vk: u16) {
        let waiting = self.choosing == Some(slot);
        if widgets::key_button(ui, &key_name(vk), waiting).clicked() {
            self.cmds.push(if waiting { Cmd::CancelKey } else { Cmd::Key(slot) });
        }
    }
}

impl Ui_ {
    pub fn new(cc: &eframe::CreationContext<'_>, app: Arc<App>) -> Self {
        theme::install(&cc.egui_ctx);
        app.begin(cc.egui_ctx.clone());
        Ui_ { app, page: Page::Hunter, thumbs: HashMap::new(), glassed: false, back: None, editor: macros::Editor::default() }
    }

    fn run(&mut self, c: Cmd, ctx: &Context) {
        let app = &self.app;
        match c {
            Cmd::Start(t) => app.start(t),
            Cmd::Stop(t) => app.stop(t),
            Cmd::Pick(p) => app.pick(p),
            Cmd::Record(into) => app.start_recording(into),
            Cmd::Play(id) => {
                app.cfg.lock().chosen_macro = Some(id);
                app.start(Tool::Macro);
            }
            Cmd::Arm(on) => app.arm(on),
            Cmd::StopAll => app.stop_all(),
            Cmd::ImportMacros => macros::import(app.clone()),
            Cmd::ExportMacros(id) => macros::export(app.clone(), id),
            Cmd::Key(s) => app.choose_key(s),
            Cmd::CancelKey => app.cancel_choose(),
            Cmd::Go(p) => self.go(p),
            Cmd::Import => pages::import(app.clone()),
            Cmd::Export => pages::export(app.clone()),
            Cmd::AddGame => pages::add_game(app),
            Cmd::Background => pages::choose_background(app.clone()),
            Cmd::NoBackground => pages::set_background(app, None),
        }
        ctx.request_repaint();
    }

    fn load_back(&mut self, ctx: &Context, name: Option<&str>) {
        if self.back.as_ref().map(|b| b.0.as_str()) == name {
            return;
        }
        self.back = name.map(|n| {
            let tex = image::open(crate::model::config_path().with_file_name(n)).ok().map(|i| {
                let i = i.to_rgba8();
                let size = [i.width() as usize, i.height() as usize];
                ctx.load_texture("background", ColorImage::from_rgba_unmultiplied(size, &i), TextureOptions::LINEAR)
            });
            if tex.is_none() {
                self.app.say("The background picture is missing");
            }
            (n.to_string(), tex)
        });
    }

    fn go(&mut self, p: Page) {
        // Pressing Macros again leaves the editor.
        if self.page == p {
            self.editor.open = None;
        }
        self.page = p;
        self.app.cancel_choose();
        if let Some(t) = tool_of(p) {
            self.app.last_tool.store(t as u8, Relaxed);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, cfg: &Config, cmds: &mut Vec<Cmd>) {
        let r = Rect::from_min_max(pos2(12.0, 12.0), pos2(255.0, SIZE.y - 13.0));
        ui.painter().rect(r, 20.0, panel(24), Stroke::new(1.0_f32, glass(44)), StrokeKind::Inside);
        logo(ui.painter(), pos2(47.0, 42.0), 1.0);
        let g = ui.painter().layout_no_wrap(crate::APP_NAME.into(), fb(18.5), ink());
        let w = g.size().x;
        ui.painter().galley(pos2(69.0, 42.0 - g.size().y / 2.0), g, ink());
        ui.painter().text(pos2(69.0 + w + 9.0, 43.5), Align2::LEFT_CENTER, crate::VERSION, f(12.0), soft());

        for (i, (page, ic, name)) in PAGES.iter().enumerate() {
            let r = Rect::from_min_size(pos2(23.0, 74.0 + 46.2 * i as f32), vec2(221.0, 44.0));
            let resp = ui.interact(r, ui.id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, self.page == *page, *name));
            let on = self.page == *page;
            let t = ui.ctx().animate_bool(resp.id, on);
            let a = 58.0 * t + if resp.hovered() { 16.0 * (1.0 - t) } else { 0.0 };
            ui.painter().rect_filled(r, 13.0, glass(a as u8));
            let c = r.left_center();
            ui.painter().text(c + vec2(24.0, 0.0), Align2::CENTER_CENTER, *ic, fi(17.0), if on { accent_text() } else { soft() });
            ui.painter().text(c + vec2(48.0, -0.5), Align2::LEFT_CENTER, *name, f(14.5), ink());
            if tool_of(*page).is_some_and(|t| self.app.running(t)) {
                ui.painter().circle_filled(r.right_center() - vec2(18.0, 0.0), 4.0, accent());
            }
            if resp.clicked() {
                cmds.push(Cmd::Go(*page));
            }
        }
        let s = &cfg.settings;
        let help = format!(
            "{} hides and shows the menu.\n{} stops everything.",
            key_name(s.key_menu),
            key_name(s.key_stop)
        );
        let g = ui.painter().layout(help, f(12.5), soft(), 200.0);
        ui.painter().galley(pos2(36.0, r.bottom() - 16.0 - g.size().y), g, soft());
    }

    fn top_bar(&self, ui: &mut Ui, cfg: &Config) {
        let bar = Rect::from_min_max(pos2(260.0, 0.0), pos2(SIZE.x, 58.0));
        let drag = ui.interact(bar, ui.id().with("drag"), Sense::click_and_drag());
        let side = ui.interact(Rect::from_min_max(pos2(0.0, 0.0), pos2(255.0, 70.0)), ui.id().with("drag2"), Sense::click_and_drag());
        if drag.drag_started_by(PointerButton::Primary) || side.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        // What is going on, or the latest message for a few seconds.
        let note = self.app.note.lock().clone().filter(|(_, t)| t.elapsed() < Duration::from_secs(5));
        let mut running: Vec<String> = Tool::ALL.iter().filter(|t| self.app.running(**t)).map(|t| t.name().into()).collect();
        running.extend(self.app.active_macros(cfg));
        let (s, dot) = if let Some((s, t)) = note {
            ui.ctx().request_repaint_after(Duration::from_secs(5).saturating_sub(t.elapsed()));
            (s, accent())
        } else if !running.is_empty() {
            let mut s = format!("{} running", running.join(" + "));
            if self.app.running(Tool::Hunter) && running.len() == 1 {
                let h = self.app.hunting.lock();
                if !h.is_empty() {
                    s = h.clone();
                }
            }
            (s, Color32::from_rgb(0x7F, 0xD1, 0x7A))
        } else if self.app.armed.load(Relaxed) {
            ("Macros on".to_string(), accent())
        } else {
            ("Ready".to_string(), soft())
        };
        let g = ui.painter().layout_no_wrap(s, fb(13.0), ink());
        let r = Rect::from_center_size(pos2(544.0, 29.0), vec2(g.size().x + 50.0, 36.0));
        ui.painter().rect_filled(r, 18.0, panel(34));
        ui.painter().circle_filled(r.left_center() + vec2(18.0, 0.0), 4.0, dot);
        ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, ink());

        for (x, ic, tip) in [(769.0, icon::MINIMIZE, "Minimize"), (809.0, icon::CLOSE, "Close")] {
            let r = Rect::from_center_size(pos2(x, 29.0), vec2(34.0, 32.0));
            let resp = ui.interact(r, ui.id().with(tip), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
            if resp.hovered() {
                ui.painter().rect_filled(r, 9.0, glass(34));
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, ic, fi(11.0), ink());
            if resp.clicked() {
                ui.ctx().send_viewport_cmd(if tip == "Close" { ViewportCommand::Close } else { ViewportCommand::Minimized(true) });
            }
        }
    }
}

/// The middle part of a picture that fills a space without stretching it.
pub fn cover(pic: Vec2, space: Vec2) -> Rect {
    let k = (space.x / pic.x).max(space.y / pic.y);
    let half = vec2(space.x / (pic.x * k), space.y / (pic.y * k)) / 2.0;
    Rect::from_min_max(pos2(0.5, 0.5) - half, pos2(0.5, 0.5) + half)
}

/// The musical repeat sign: play it again.
pub fn logo(p: &Painter, c: Pos2, k: f32) {
    let bar = |x: f32, w: f32| {
        p.rect_filled(Rect::from_center_size(c + vec2(x * k, 0.0), vec2(w * k, 21.0 * k)), w * k / 2.0, accent_text());
    };
    bar(6.5, 4.6);
    bar(0.5, 2.2);
    p.circle_filled(c + vec2(-5.5 * k, -4.4 * k), 2.3 * k, accent_text());
    p.circle_filled(c + vec2(-5.5 * k, 4.4 * k), 2.3 * k, accent_text());
}

impl eframe::App for Ui_ {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if !self.glassed {
            self.glassed = true;
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = frame.window_handle()
                && let RawWindowHandle::Win32(h) = h.as_raw()
            {
                self.app.menu.store(h.hwnd.get(), Relaxed);
                theme::glass_window(h.hwnd.get());
            }
        }
        let app = self.app.clone();
        let mut cmds = Vec::new();
        let mut changed = false;
        {
            let mut cfg = app.cfg.lock();
            let choosing = *app.choosing.lock();
            let on_top = cfg.settings.on_top;
            theme::apply(ctx, &cfg.settings.theme);
            self.load_back(ctx, cfg.settings.theme.image.as_deref());
            CentralPanel::default().frame(Frame::new()).show(ctx, |ui| {
                let a = (cfg.settings.opacity.clamp(40, 100) as f32 * 2.55) as u8;
                let full = ui.max_rect();
                if let Some((_, Some(t))) = &self.back {
                    ui.painter().image(t.id(), full, cover(t.size_vec2(), full.size()), Color32::from_white_alpha(a));
                    let veil = 1.0 - cfg.settings.theme.image_strength.min(100) as f32 / 100.0;
                    ui.painter().rect_filled(full, 0.0, background().gamma_multiply(veil * a as f32 / 255.0));
                } else {
                    ui.painter().rect_filled(full, 0.0, background().gamma_multiply(a as f32 / 255.0));
                }
                self.top_bar(ui, &cfg);
                self.sidebar(ui, &cfg, &mut cmds);

                let body = Rect::from_min_max(pos2(281.0, 60.0), pos2(SIZE.x - 6.0, SIZE.y - 4.0));
                let page = self.page;
                let mut ui = ui.new_child(UiBuilder::new().max_rect(body).id_salt(page as u8));
                ScrollArea::vertical().id_salt((page as u8, self.editor.open)).auto_shrink(false).show(&mut ui, |ui| {
                    ui.set_width(534.0);
                    let mut cx = Cx {
                        app: &app,
                        cfg: &mut cfg,
                        cmds: &mut cmds,
                        changed: &mut changed,
                        choosing,
                        thumbs: &mut self.thumbs,
                        editor: &mut self.editor,
                    };
                    pages::show(ui, page, &mut cx);
                    ui.add_space(24.0);
                });
            });
            if ctx.data(|d| d.get_temp::<bool>(Id::new("top"))) != Some(on_top) {
                ctx.data_mut(|d| d.insert_temp(Id::new("top"), on_top));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }));
            }
        }
        if changed {
            app.dirty.store(true, Relaxed);
        }
        for c in cmds {
            self.run(c, ctx);
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.app.stop_all();
        win::release_all();
        self.app.save_if_needed();
    }
}
