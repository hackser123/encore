//! What each page of the menu shows.

use super::theme::*;
use super::widgets::*;
use super::{Cmd, Cx, Page, tool_of};
use crate::engine::{App, KeySlot, Pick, Tool};
use crate::finder::Frame as Pic;
use crate::model::Button;
use crate::model::*;
use crate::win;
use egui::*;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub fn show(ui: &mut Ui, page: Page, cx: &mut Cx) {
    match page {
        Page::Home => home(ui, cx),
        Page::Clicker => clicker(ui, cx),
        Page::Keys => keys(ui, cx),
        Page::Macros => super::macros::show(ui, cx),
        Page::Hunter => hunter(ui, cx),
        Page::Games => games(ui, cx),
        Page::Settings => settings(ui, cx),
    }
}

/// Title, Start button and a sentence about the page.
fn head(ui: &mut Ui, title: &str, about: &str, page: Page, cx: &mut Cx) {
    let (r, _) = ui.allocate_exact_size(vec2(534.0, 56.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 5.0, r.top() + 31.0), Align2::LEFT_CENTER, title, fb(27.0), ink());
    if let Some(t) = tool_of(page) {
        let b = Rect::from_min_size(pos2(r.right() - 137.0, r.top() + 10.0), vec2(137.0, 41.0));
        let on = cx.app.running(t);
        if start_button(ui, b, ("Start", "Stop"), on).clicked() {
            cx.cmds.push(if on { Cmd::Stop(t) } else { Cmd::Start(t) });
        }
    }
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.add_space(5.0);
        ui.vertical(|ui| text(ui, about, f(13.5), soft()));
    });
}

/// Controls side by side, each under its own label.
pub fn columns(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        add(ui);
    });
    ui.add_space(12.0);
}

pub fn labeled(ui: &mut Ui, s: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.x = 8.0;
        label(ui, s);
        add(ui);
    });
}

pub const BUTTONS: [(Button, &str); 3] = [(Button::Left, "Left"), (Button::Middle, "Middle"), (Button::Right, "Right")];

pub fn ms(v: u32) -> String {
    format!("{v} ms")
}

pub fn times(v: u32) -> String {
    if v == 0 { "Forever".into() } else { v.to_string() }
}

// ---- Home ----

fn home(ui: &mut Ui, cx: &mut Cx) {
    let game = cx.cfg.active_game().map(|g| g.name.clone());
    let about = match &game {
        Some(g) => format!("Show it once, it does the rest. Using the setup for {g}."),
        None => "Show it once, it does the rest. Pick a tool, set it up and press Start.".into(),
    };
    head(ui, "Home", &about, Page::Home, cx);
    section(ui, "Tools");
    let s = cx.cfg.setup();
    let on = |n: usize, one: &str, many: &str| match n {
        0 => format!("No {many} yet"),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    };
    let rows = [
        (Page::Hunter, icon::SEARCH, "Screen hunter", on(s.hunter.targets.iter().filter(|t| t.enabled).count(), "target", "targets")),
        (Page::Clicker, icon::MOUSE, "Auto clicker", format!("Every {} ms", s.clicker.interval_ms)),
        (Page::Keys, icon::KEYBOARD, "Key repeat", on(s.keys.iter().filter(|k| k.enabled).count(), "key", "keys")),
        (
            Page::Macros,
            icon::REPEAT,
            "Macros",
            cx.cfg.macros.iter().find(|m| Some(m.id) == cx.cfg.chosen_macro).map(|m| m.name.clone()).unwrap_or("No macros yet".into()),
        ),
    ];
    card(ui, |ui| {
        for (i, (page, ic, name, about)) in rows.into_iter().enumerate() {
            if i > 0 {
                gap(ui);
            }
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                ui.painter().rect_filled(r, 11.0, glass(26));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, ic, fi(16.0), accent_text());
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.set_width(230.0);
                    text(ui, name, f(14.0), ink());
                    ui.add_space(1.0);
                    text(ui, about, f(12.0), dim());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let t = tool_of(page).expect("only tools are listed");
                    let running = cx.app.running(t);
                    if button(ui, if running { "Stop" } else { "Start" }, Kind::Accent).clicked() {
                        cx.cmds.push(if running { Cmd::Stop(t) } else { Cmd::Start(t) });
                    }
                    if button(ui, "Set up", Kind::Plain).clicked() {
                        cx.cmds.push(Cmd::Go(page));
                    }
                });
            });
        }
    });
    section(ui, "Since you opened the app");
    card(ui, |ui| {
        ui.horizontal(|ui| {
            for (n, s) in [(cx.app.clicks.load(Relaxed), "Clicks"), (cx.app.found.load(Relaxed), "Objects found")] {
                ui.vertical(|ui| {
                    ui.set_width(180.0);
                    text(ui, n.to_string(), fb(24.0), ink());
                    text(ui, s, f(12.5), dim());
                });
            }
        });
    });
    hint(ui, "Check your game's rules before you use this.");
}

// ---- Auto clicker ----

fn clicker(ui: &mut Ui, cx: &mut Cx) {
    head(ui, "Auto clicker", "Clicks again and again, wherever the mouse is or at one fixed spot.", Page::Clicker, cx);
    section(ui, "How to click");
    let c = &mut cx.cfg.setup_mut().clicker;
    let mut ch = false;
    card(ui, |ui| {
        columns(ui, |ui| {
            labeled(ui, "Mouse button", 229.0, |ui| ch |= segmented(ui, &mut c.button, &BUTTONS));
            labeled(ui, "Click interval", 160.0, |ui| ch |= stepper(ui, &mut c.interval_ms, 1..=3_600_000, 10, ms));
        });
        columns(ui, |ui| {
            let kinds = [(ClickKind::Single, "Single"), (ClickKind::Double, "Double"), (ClickKind::Hold, "Hold")];
            labeled(ui, "Kind of click", 229.0, |ui| ch |= segmented(ui, &mut c.kind, &kinds));
            labeled(ui, "How many times", 160.0, |ui| ch |= stepper(ui, &mut c.count, 0..=1_000_000, 10, times));
        });
        let about = match c.kind {
            ClickKind::Hold => "Keeps the button pressed until you stop it.".to_string(),
            _ => format!("About {:.1} clicks a second.", 1000.0 / c.interval_ms.max(1) as f32 * if c.kind == ClickKind::Double { 2.0 } else { 1.0 }),
        };
        text(ui, about, f(12.5), dim());
    });
    section(ui, "Where to click");
    card(ui, |ui| {
        let (title, fixed) = match c.point {
            Some((x, y)) => (format!("At {x}, {y}"), true),
            None => ("Wherever the mouse is".to_string(), false),
        };
        row(ui, &title, "", |ui| {
            if button(ui, "Choose spot", Kind::Plain).clicked() {
                cx.cmds.push(Cmd::Pick(Pick::ClickPoint));
            }
            if fixed && button(ui, "Follow mouse", Kind::Plain).clicked() {
                c.point = None;
                ch = true;
            }
        });
    });
    hint(ui, "It waits while the mouse is over this menu, so you can always reach Stop.");
    *cx.changed |= ch;
}

// ---- Key repeat ----

fn keys(ui: &mut Ui, cx: &mut Cx) {
    head(ui, "Key repeat", "Presses keys on a timer, or holds them down. Useful for abilities and for staying on the move.", Page::Keys, cx);
    section(ui, "Keys");
    let mut remove = None;
    let mut ask = None;
    let choosing = cx.choosing;
    let items = &mut cx.cfg.setup_mut().keys;
    let n = items.len();
    card(ui, |ui| {
        if n == 0 {
            text(ui, "Add a key, then choose which one it is and how often to press it.", f(13.5), soft());
            ui.add_space(14.0);
        }
        for k in items.iter_mut() {
            ui.push_id(k.id, |ui| {
                ui.horizontal(|ui| {
                    let slot = KeySlot::Repeat(k.id);
                    let waiting = choosing == Some(slot);
                    if key_button(ui, &key_name(k.vk), waiting).clicked() {
                        ask = Some(if waiting { Cmd::CancelKey } else { Cmd::Key(slot) });
                    }
                    *cx.changed |= segmented(ui, &mut k.hold, &[(false, "Tap"), (true, "Hold")]);
                    if !k.hold {
                        *cx.changed |= stepper(ui, &mut k.interval_ms, 10..=3_600_000, 50, ms);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icon::DELETE, "Remove", true).clicked() {
                            remove = Some(k.id);
                        }
                        *cx.changed |= toggle(ui, &mut k.enabled);
                    });
                });
            });
            gap(ui);
        }
        if button(ui, "Add key", Kind::Accent).clicked() {
            let k = KeyItem::default();
            // Straight to choosing, which is always the next thing to do.
            ask = Some(Cmd::Key(KeySlot::Repeat(k.id)));
            items.push(k);
            *cx.changed = true;
        }
    });
    if let Some(id) = remove {
        items.retain(|k| k.id != id);
        *cx.changed = true;
    }
    cx.cmds.extend(ask);
    hint(ui, "Keys are only pressed while another window is in front, never into this menu.");
}

// ---- Screen hunter ----

fn hunter(ui: &mut Ui, cx: &mut Cx) {
    head(
        ui,
        "Screen hunter",
        "Watches the screen, finds the object you teach it and clicks it. For repetitive jobs such as mining gold.",
        Page::Hunter,
        cx,
    );
    section(ui, "What to look for");
    let n = cx.cfg.setup().hunter.targets.len();
    let mut swap = None;
    let mut remove = None;
    card(ui, |ui| {
        if n == 0 {
            text(
                ui,
                "Open your game, then press Add image and draw a box over the object. If the object has a distinct color, Add color is faster.",
                f(13.5),
                soft(),
            );
            ui.add_space(18.0);
        }
        for i in 0..n {
            let id = cx.cfg.setup().hunter.targets[i].id;
            ui.push_id(id, |ui| target(ui, cx, i, n, &mut swap, &mut remove));
            ui.add_space(4.0);
            divider(ui);
            ui.add_space(13.0);
        }
        ui.horizontal(|ui| {
            if button(ui, "Add image", Kind::Accent).clicked() {
                cx.cmds.push(Cmd::Pick(Pick::AddImage));
            }
            if button(ui, "Add color", Kind::Accent).clicked() {
                cx.cmds.push(Cmd::Pick(Pick::AddColor));
            }
            if n > 0 && button(ui, "Test on screen", Kind::Plain).clicked() {
                cx.cmds.push(Cmd::Pick(Pick::Test));
            }
        });
    });
    let h = &mut cx.cfg.setup_mut().hunter;
    if let Some((a, b)) = swap {
        h.targets.swap(a, b);
        *cx.changed = true;
    }
    if let Some(i) = remove {
        h.targets.remove(i);
        *cx.changed = true;
    }
    hint(ui, "The top one is searched first; if it is not found, the next one is tried.");
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if button(ui, "Import", Kind::Plain).clicked() {
            cx.cmds.push(Cmd::Import);
        }
        if n > 0 && button(ui, "Export", Kind::Plain).clicked() {
            cx.cmds.push(Cmd::Export);
        }
    });

    section(ui, "Search area");
    card(ui, |ui| {
        let title = match h.area {
            None => "The whole front window".to_string(),
            Some(a) => format!("Part of the window, {:.0}% x {:.0}%", a.w * 100.0, a.h * 100.0),
        };
        row(ui, &title, "", |ui| {
            if button(ui, "Draw area", Kind::Plain).clicked() {
                cx.cmds.push(Cmd::Pick(Pick::Area));
            }
            if h.area.is_some() && button(ui, "Whole", Kind::Plain).clicked() {
                h.area = None;
                *cx.changed = true;
            }
        });
    });
    hint(ui, "A smaller area is faster and avoids clicking things like menu buttons. Walking targets are searched in the whole window.");

    section(ui, "If nothing is found");
    let (fallback, vk) = (h.fallback, h.fallback_key);
    let waiting = cx.choosing == Some(KeySlot::Fallback);
    card(ui, |ui| {
        columns(ui, |ui| {
            labeled(ui, "What to do", 229.0, |ui| {
                let opts = Fallback::ALL.map(|x| (x, x.label().to_string()));
                *cx.changed |= dropdown(ui, &mut h.fallback, &opts, 229.0);
            });
            if fallback != Fallback::Wait {
                labeled(ui, "After", 160.0, |ui| {
                    *cx.changed |= stepper(ui, &mut h.fallback_after_s, 1..=600, 1, |v| format!("{v} s"));
                });
            }
        });
        if fallback == Fallback::Key {
            label(ui, "Key");
            if key_button(ui, &key_name(vk), waiting).clicked() {
                cx.cmds.push(if waiting { Cmd::CancelKey } else { Cmd::Key(KeySlot::Fallback) });
            }
        }
    });
}

fn target(ui: &mut Ui, cx: &mut Cx, i: usize, n: usize, swap: &mut Option<(usize, usize)>, remove: &mut Option<usize>) {
    let choosing = cx.choosing;
    let macros: Vec<(Option<u64>, String)> = cx.cfg.macros.iter().map(|m| (Some(m.id), m.name.clone())).collect();
    let t = &mut cx.cfg.setup_mut().hunter.targets[i];
    let mut ch = false;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(60.0, 60.0), Sense::hover());
        ui.painter().rect_filled(r, 13.0, glass(34));
        thumb(ui, r.shrink(4.0), t, cx.thumbs);
        ui.add_space(8.0);
        ch |= field(ui, &mut t.name, 250.0);
        ui.add_space(2.0);
        ch |= toggle(ui, &mut t.enabled);
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.x = 1.0;
        if icon_button(ui, icon::UP, "Search earlier", i > 0).clicked() {
            *swap = Some((i, i - 1));
        }
        if icon_button(ui, icon::DOWN, "Search later", i + 1 < n).clicked() {
            *swap = Some((i, i + 1));
        }
        if icon_button(ui, icon::DELETE, "Remove", true).clicked() {
            *remove = Some(i);
        }
    });
    ui.add_space(14.0);
    let color = matches!(t.look, Look::Color(_));
    columns(ui, |ui| {
        labeled(ui, "When found", 229.0, |ui| {
            let opts = WhenFound::ALL.map(|x| (x, x.label().to_string()));
            ch |= dropdown(ui, &mut t.when_found, &opts, 229.0);
        });
        labeled(ui, "Minimum similarity (%)", 206.0, |ui| ch |= slider(ui, &mut t.similarity, 50..=99, 160.0));
    });
    let clicks = !matches!(t.when_found, WhenFound::PressKey | WhenFound::Point | WhenFound::Macro);
    columns(ui, |ui| {
        if clicks {
            labeled(ui, "Mouse button", 229.0, |ui| ch |= segmented(ui, &mut t.button, &BUTTONS));
        }
        if t.when_found == WhenFound::PressKey {
            labeled(ui, "Key", 229.0, |ui| {
                let slot = KeySlot::Target(t.id);
                let waiting = choosing == Some(slot);
                if key_button(ui, &key_name(t.key), waiting).clicked() {
                    cx.cmds.push(if waiting { Cmd::CancelKey } else { Cmd::Key(slot) });
                }
            });
        }
        if t.when_found == WhenFound::Macro {
            labeled(ui, "Macro", 229.0, |ui| {
                if macros.is_empty() {
                    if button(ui, "Make a macro", Kind::Accent).clicked() {
                        cx.cmds.push(Cmd::Go(Page::Macros));
                    }
                } else {
                    ch |= dropdown(ui, &mut t.macro_id, &macros, 229.0);
                }
            });
        }
        let name = if t.when_found == WhenFound::UntilGone { "Click interval" } else { "Wait afterwards" };
        labeled(ui, name, 160.0, |ui| ch |= stepper(ui, &mut t.interval_ms, 10..=60_000, 10, ms));
    });
    if t.when_found == WhenFound::UntilGone {
        columns(ui, |ui| {
            labeled(ui, "Give up after", 160.0, |ui| ch |= stepper(ui, &mut t.give_up_s, 1..=600, 1, |v| format!("{v} s")));
            labeled(ui, "Move closer if it won't break", 220.0, |ui| ch |= toggle(ui, &mut t.move_closer));
        });
    }
    columns(ui, |ui| {
        if t.when_found == WhenFound::Macro {
            labeled(ui, "Put the mouse on it first", 229.0, |ui| ch |= toggle(ui, &mut t.aim));
        }
        if color {
            labeled(ui, "Smallest patch", 160.0, |ui| ch |= stepper(ui, &mut t.min_size, 2..=400, 2, |v| format!("{v} px")));
        } else {
            labeled(ui, "Also search other sizes", 220.0, |ui| ch |= toggle(ui, &mut t.other_sizes));
        }
    });
    ui.add_space(12.0);
    *cx.changed |= ch;
}

fn thumb(ui: &Ui, r: Rect, t: &Target, thumbs: &mut std::collections::HashMap<u64, TextureHandle>) {
    if let Look::Color([a, b, c]) = t.look {
        ui.painter().rect_filled(r, 9.0, Color32::from_rgb(a, b, c));
        return;
    }
    if !thumbs.contains_key(&t.id) {
        let Some(f) = t.look.frame() else { return };
        let img = ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.to_rgba());
        let opts = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
        thumbs.insert(t.id, ui.ctx().load_texture(format!("target{}", t.id), img, opts));
    }
    let tex = &thumbs[&t.id];
    let s = tex.size_vec2();
    let uv = super::cover(s, r.size());
    Image::new((tex.id(), s)).uv(uv).corner_radius(9).paint_at(ui, r);
}

/// Adds pictures, or a file made with Export.
pub fn import(app: Arc<App>) {
    std::thread::spawn(move || {
        let Some(files) = rfd::FileDialog::new()
            .set_title("Import targets")
            .add_filter("Pictures and exported targets", &["png", "jpg", "jpeg", "bmp", "json"])
            .pick_files()
        else {
            return;
        };
        let (mut n, mut bad) = (0, 0);
        for p in files {
            let json = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
            if json {
                let list = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str::<Vec<Target>>(&s).ok());
                let Some(list) = list else {
                    bad += 1;
                    continue;
                };
                for mut t in list {
                    // The same file can be imported twice.
                    t.id = new_id();
                    app.cfg.lock().setup_mut().hunter.targets.push(t);
                    n += 1;
                }
                continue;
            }
            let pic = image::open(&p).ok().map(|i| Pic::from_image(&i)).filter(|f| f.w >= 4 && f.h >= 4);
            let Some(pic) = pic else {
                bad += 1;
                continue;
            };
            let mut c = app.cfg.lock();
            let h = &mut c.setup_mut().hunter;
            let id = h.add(Look::from_frame(&pic));
            if let (Some(t), Some(name)) = (h.targets.iter_mut().find(|t| t.id == id), p.file_stem()) {
                t.name = name.to_string_lossy().chars().take(60).collect();
            }
            n += 1;
        }
        app.dirty.store(true, Relaxed);
        app.say(match (n, bad) {
            (0, _) => "That file could not be read".to_string(),
            (1, 0) => "Imported 1 target".to_string(),
            (n, 0) => format!("Imported {n} targets"),
            (n, b) => format!("Imported {n}, could not read {b}"),
        });
    });
}

pub fn export(app: Arc<App>) {
    let list = app.cfg.lock().setup().hunter.targets.clone();
    std::thread::spawn(move || {
        let Some(p) = rfd::FileDialog::new().set_title("Export targets").add_filter("Targets", &["json"]).set_file_name("targets.json").save_file()
        else {
            return;
        };
        let ok = serde_json::to_string(&list).map_err(std::io::Error::from).and_then(|s| std::fs::write(p, s));
        app.say(match ok {
            Ok(()) => "Exported".to_string(),
            Err(e) => format!("Could not export: {e}"),
        });
    });
}

// ---- Games ----

fn games(ui: &mut Ui, cx: &mut Cx) {
    head(ui, "Games", "Keeps a separate setup for each game, and loads it when that game comes to the front.", Page::Games, cx);
    section(ui, "Setups");
    let mut ch = false;
    let mut remove = None;
    let front = win::window_exe(cx.app.game.load(Relaxed)).unwrap_or_default();
    let title = win::window_title(cx.app.game.load(Relaxed));
    let busy = cx.app.any_running();
    let active = &mut cx.cfg.active;
    let list = &mut cx.cfg.games;
    card(ui, |ui| {
        row(ui, "Everything else", "Used when no game below is chosen.", |ui| {
            if active.is_none() {
                text(ui, "In use", fb(13.0), accent_text());
            } else if button(ui, "Use", Kind::Plain).clicked() && !busy {
                *active = None;
                ch = true;
            }
        });
        for g in list.iter_mut() {
            gap(ui);
            ui.push_id(g.id, |ui| {
                ui.horizontal(|ui| {
                    ch |= field(ui, &mut g.name, 230.0);
                    let near = g.exe.eq_ignore_ascii_case(&front);
                    text(ui, if near { "Open now" } else { "" }, f(12.5), dim());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icon::DELETE, "Delete this setup", !busy).clicked() {
                            remove = Some(g.id);
                        }
                        if *active == Some(g.id) {
                            text(ui, "In use", fb(13.0), accent_text());
                        } else if button(ui, "Use", Kind::Plain).clicked() && !busy {
                            *active = Some(g.id);
                            ch = true;
                        }
                    });
                });
                ui.add_space(8.0);
                row(ui, "Load by itself", &format!("When {} comes to the front.", g.exe), |ui| ch |= toggle(ui, &mut g.auto));
            });
        }
        gap(ui);
        let known = list.iter().any(|g| g.exe.eq_ignore_ascii_case(&front));
        let about = if front.is_empty() {
            "Open your game first, then come back here.".to_string()
        } else if known {
            format!("{front} already has a setup.")
        } else {
            format!("Last window in front: {}", if title.is_empty() { &front } else { &title })
        };
        row(ui, "Add a game", &about, |ui| {
            if !front.is_empty() && !known && button(ui, "Add this game", Kind::Accent).clicked() {
                cx.cmds.push(Cmd::AddGame);
            }
        });
    });
    if let Some(id) = remove {
        list.retain(|g| g.id != id);
        if *active == Some(id) {
            *active = None;
        }
        ch = true;
    }
    hint(ui, "A new game starts with a copy of the setup in use now. Changes on the other pages are kept for the setup that is in use. Macros are shared.");
    *cx.changed |= ch;
}

pub fn add_game(app: &App) {
    let h = app.game.load(Relaxed);
    let Some(exe) = win::window_exe(h) else { return };
    let title = win::window_title(h);
    let name = if title.is_empty() { exe.trim_end_matches(".exe").to_string() } else { title.chars().take(40).collect() };
    let mut c = app.cfg.lock();
    let g = Game { id: new_id(), name, exe, auto: true, setup: c.setup().clone() };
    c.active = Some(g.id);
    c.games.push(g);
    app.dirty.store(true, Relaxed);
}

// ---- Settings ----

fn settings(ui: &mut Ui, cx: &mut Cx) {
    head(ui, "Settings", "Hotkeys work everywhere, also while your game is in front.", Page::Settings, cx);
    section(ui, "Hotkeys");
    let s = cx.cfg.settings.clone();
    let last = cx.app.last_tool();
    card(ui, |ui| {
        let what = format!("Controls the tool you opened last: {}.", if last == Tool::Macro { "Macros" } else { last.name() });
        let rows = [
            ("Hide and show the menu", "", KeySlot::Menu, s.key_menu),
            ("Stop everything", "Also lets go of any key or button being held.", KeySlot::Stop, s.key_stop),
            ("Start and stop", what.as_str(), KeySlot::Toggle, s.key_toggle),
            ("Record a macro", "Press it again to finish.", KeySlot::Record, s.key_record),
            ("Macros on and off", "While on, macros start by their own triggers.", KeySlot::Arm, s.key_arm),
        ];
        for (i, (title, about, slot, vk)) in rows.into_iter().enumerate() {
            if i > 0 {
                gap(ui);
            }
            row(ui, title, about, |ui| cx.key(ui, slot, vk));
        }
    });
    let s = &mut cx.cfg.settings;
    let mut ch = false;
    section(ui, "Theme");
    card(ui, |ui| {
        let t = &mut s.theme;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (name, back, front) in PRESETS {
                let on = t.background == back && t.accent == front;
                if preset(ui, name, back, front, on).clicked() {
                    (t.background, t.accent) = (back, front);
                    ch = true;
                }
            }
        });
        gap(ui);
        row(ui, "Background color", "Text turns dark by itself on light colors.", |ui| ch |= color(ui, &mut t.background));
        gap(ui);
        row(ui, "Button color", "", |ui| ch |= color(ui, &mut t.accent));
        gap(ui);
        let about = if t.image.is_some() { "Shown behind every page." } else { "Use one of your own pictures behind the menu." };
        row(ui, "Background image", about, |ui| {
            let s = if t.image.is_some() { "Change" } else { "Choose image" };
            if button(ui, s, Kind::Accent).clicked() {
                cx.cmds.push(Cmd::Background);
            }
            if t.image.is_some() && button(ui, "Remove", Kind::Plain).clicked() {
                cx.cmds.push(Cmd::NoBackground);
            }
        });
        if t.image.is_some() {
            gap(ui);
            row(ui, "Image strength (%)", "Lower blends it into the background color.", |ui| {
                ch |= slider(ui, &mut t.image_strength, 5..=100, 140.0);
            });
        }
    });
    section(ui, "While something runs");
    card(ui, |ui| {
        row(ui, "Hide the menu on start", "", |ui| ch |= toggle(ui, &mut s.hide_on_start));
        gap(ui);
        row(ui, "Show a reminder at the top", "Says what is running and how to stop it.", |ui| ch |= toggle(ui, &mut s.show_status));
        gap(ui);
        row(ui, "Show boxes while hunting", "Draws a frame around everything it finds. A little slower.", |ui| ch |= toggle(ui, &mut s.show_boxes));
        gap(ui);
        row(ui, "Wait before starting", "Time for the game to come to the front.", |ui| ch |= stepper(ui, &mut s.start_delay_ms, 0..=10_000, 100, ms));
    });
    section(ui, "Menu");
    card(ui, |ui| {
        row(ui, "Keep the menu above other windows", "", |ui| ch |= toggle(ui, &mut s.on_top));
        gap(ui);
        row(ui, "Background strength (%)", "Lower shows more of the game behind it.", |ui| ch |= slider(ui, &mut s.opacity, 40..=100, 140.0));
    });
    hint(ui, "If a game runs as administrator, start this app as administrator too, or Windows blocks its clicks.");
    *cx.changed |= ch;
}

const PRESETS: [(&str, [u8; 3], [u8; 3]); 6] = [
    ("Gold", [0x1F, 0x24, 0x1E], [0xF2, 0xA9, 0x4B]),
    ("Ocean", [0x12, 0x20, 0x30], [0x4F, 0xC3, 0xE8]),
    ("Grape", [0x22, 0x18, 0x30], [0xB6, 0x8C, 0xF5]),
    ("Cherry", [0x2A, 0x16, 0x1A], [0xF4, 0x72, 0x7F]),
    ("Night", [0x0C, 0x0D, 0x10], [0x72, 0xD5, 0x8C]),
    ("Paper", [0xEF, 0xEC, 0xE4], [0xD9, 0x7A, 0x2B]),
];

pub fn choose_background(app: Arc<App>) {
    std::thread::spawn(move || {
        let Some(p) = rfd::FileDialog::new()
            .set_title("Choose a background image")
            .add_filter("Pictures", &["png", "jpg", "jpeg", "bmp"])
            .pick_file()
        else {
            return;
        };
        set_background(&app, Some(&p));
    });
}

/// Keeps its own copy, so moving or deleting the original does no harm.
pub fn set_background(app: &App, from: Option<&std::path::Path>) {
    let dir = config_path();
    let name = match from {
        None => None,
        Some(p) => {
            let Ok(mut pic) = image::open(p) else {
                app.say("That picture could not be read");
                return;
            };
            // Twice the window is sharp on any screen and quick to load.
            if pic.width() > 1680 || pic.height() > 1260 {
                pic = pic.resize_to_fill(1680, 1260, image::imageops::FilterType::Triangle);
            }
            let name = format!("background-{}.png", new_id());
            let to = dir.with_file_name(&name);
            let saved = std::fs::create_dir_all(to.parent().unwrap_or(&to))
                .map_err(image::ImageError::IoError)
                .and_then(|_| pic.to_rgb8().save(&to));
            if let Err(e) = saved {
                app.say(format!("Could not save the picture: {e}"));
                return;
            }
            Some(name)
        }
    };
    let old = std::mem::replace(&mut app.cfg.lock().settings.theme.image, name);
    // Only ever our own copy in our own folder.
    if let Some(o) = old.filter(|o| o.starts_with("background-") && !o.contains(['/', '\\'])) {
        let _ = std::fs::remove_file(dir.with_file_name(o));
    }
    app.dirty.store(true, Relaxed);
    app.repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_is_copied_and_replaced() {
        let dir = std::env::temp_dir().join(format!("encore-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The only test that touches the settings folder.
        unsafe { std::env::set_var("ENCORE_DATA", dir.join("data")) };
        let src = dir.join("mine.png");
        image::RgbImage::from_pixel(3000, 1000, image::Rgb([9, 8, 7])).save(&src).unwrap();
        let app = App::new(Config::default());
        set_background(&app, Some(&src));
        let first = app.cfg.lock().settings.theme.image.clone().unwrap();
        let first = config_path().with_file_name(first);
        assert_eq!(image::image_dimensions(&first).unwrap(), (1680, 1260));
        set_background(&app, Some(&dir.join("missing.png")));
        assert!(first.exists(), "a bad file must not lose the old one");
        set_background(&app, None);
        assert!(!first.exists() && src.exists());
        assert!(app.cfg.lock().settings.theme.image.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
