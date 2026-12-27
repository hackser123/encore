//! The macro list and the macro editor.

use super::pages::{BUTTONS, columns, labeled, ms, times};
use super::theme::*;
use super::widgets::*;
use super::{Cmd, Cx};
use crate::engine::{App, KeySlot, Pick, Tool};
use crate::model::Button;
use crate::model::*;
use egui::*;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

/// What the editor remembers between frames. The macro itself lives in the settings.
#[derive(Default)]
pub struct Editor {
    pub open: Option<u64>,
    chosen: BTreeSet<usize>,
    /// Where a Shift selection starts.
    anchor: usize,
    undo: Vec<Vec<Act>>,
    /// Bring the settings of the chosen action into view.
    reveal: bool,
    timing: bool,
    timing_by: i32,
}

impl Editor {
    pub fn edit(&mut self, id: u64) {
        *self = Editor { open: Some(id), timing_by: 10, ..Default::default() };
    }
}

pub fn show(ui: &mut Ui, cx: &mut Cx) {
    match cx.editor.open.and_then(|id| cx.cfg.macros.iter().position(|m| m.id == id)) {
        Some(i) => editor(ui, cx, i),
        None => list(ui, cx),
    }
}

// ---- the list ----

fn list(ui: &mut Ui, cx: &mut Cx) {
    let (r, _) = ui.allocate_exact_size(vec2(534.0, 56.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 5.0, r.top() + 31.0), Align2::LEFT_CENTER, "Macros", fb(27.0), ink());
    let armed = cx.app.armed.load(Relaxed);
    let b = Rect::from_min_size(pos2(r.right() - 137.0, r.top() + 10.0), vec2(137.0, 41.0));
    if start_button(ui, b, ("Turn on", "Turn off"), armed).clicked() {
        cx.cmds.push(Cmd::Arm(!armed));
    }
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.add_space(5.0);
        ui.vertical(|ui| {
            text(
                ui,
                format!("Record or build a series of actions. While macros are on, each one starts by its own trigger. {} turns them on and off.", key_name(cx.cfg.settings.key_arm)),
                f(13.5),
                soft(),
            )
        });
    });
    section(ui, "Your macros");
    let mut remove = None;
    let mut open = None;
    let mut copy = None;
    let playing = cx.app.running(Tool::Macro);
    let chosen = cx.cfg.chosen_macro;
    card(ui, |ui| {
        if cx.cfg.macros.is_empty() {
            let key = key_name(cx.cfg.settings.key_record);
            let s = format!("Press Record, do it once in your game, then press {key}. Or press New and add keys, clicks, waits and text yourself.");
            text(ui, s, f(13.5), soft());
            ui.add_space(14.0);
        }
        for m in cx.cfg.macros.iter_mut() {
            let on = playing && chosen == Some(m.id);
            let line = ui.scope_builder(UiBuilder::new().id_salt(m.id).sense(Sense::click()), |ui| {
                ui.horizontal(|ui| {
                    *cx.changed |= toggle(ui, &mut m.enabled);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.set_width(250.0);
                        text(ui, &m.name, f(14.0), ink());
                        ui.add_space(1.0);
                        text(ui, format!("{}, {}", m.trigger.label(), count(m.steps.len())), f(12.0), dim());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, icon::DELETE, "Delete", true).clicked() {
                            remove = Some(m.id);
                        }
                        if button(ui, "Edit", Kind::Plain).clicked() {
                            open = Some(m.id);
                        }
                        if button(ui, if on { "Stop" } else { "Play" }, Kind::Accent).clicked() {
                            cx.cmds.push(if on { Cmd::Stop(Tool::Macro) } else { Cmd::Play(m.id) });
                        }
                    });
                });
            });
            let items = [
                (icon::EDIT, "Edit"),
                (icon::PLAY, if on { "Stop" } else { "Play" }),
                (icon::COPY, "Duplicate"),
                (icon::SAVE, "Export"),
                ("", ""),
                (icon::DELETE, "Delete"),
            ];
            match right_click(&line.response, &items) {
                Some(0) => open = Some(m.id),
                Some(1) => cx.cmds.push(if on { Cmd::Stop(Tool::Macro) } else { Cmd::Play(m.id) }),
                Some(2) => copy = Some(m.id),
                Some(3) => cx.cmds.push(Cmd::ExportMacros(Some(m.id))),
                Some(_) => remove = Some(m.id),
                None => {}
            }
            gap(ui);
        }
        ui.horizontal(|ui| {
            if button(ui, "Record", Kind::Accent).clicked() {
                cx.cmds.push(Cmd::Record(None));
            }
            if button(ui, "New", Kind::Accent).clicked() {
                let m = Macro::new(cx.cfg.free_macro_name());
                open = Some(m.id);
                cx.cfg.macros.push(m);
                *cx.changed = true;
            }
            if button(ui, "Import", Kind::Plain).clicked() {
                cx.cmds.push(Cmd::ImportMacros);
            }
            if !cx.cfg.macros.is_empty() && button(ui, "Export all", Kind::Plain).clicked() {
                cx.cmds.push(Cmd::ExportMacros(None));
            }
        });
    });
    if let Some(i) = copy.and_then(|id| cx.cfg.macros.iter().position(|m| m.id == id)) {
        let m = &cx.cfg.macros[i];
        // Without the trigger: two macros on one key would play together.
        let m = Macro { id: new_id(), name: format!("{} copy", m.name), trigger: Trigger::None, ..m.clone() };
        cx.cfg.macros.insert(i + 1, m);
        *cx.changed = true;
    }
    if let Some(id) = remove {
        cx.cfg.macros.retain(|m| m.id != id);
        if cx.cfg.chosen_macro == Some(id) {
            cx.cfg.chosen_macro = cx.cfg.macros.last().map(|m| m.id);
        }
        *cx.changed = true;
    }
    if let Some(id) = open {
        cx.editor.edit(id);
        cx.cfg.chosen_macro = Some(id);
    }
    hint(ui, &format!("{} plays the macro you opened or played last, without its trigger.", key_name(cx.cfg.settings.key_toggle)));
    recording(ui, cx, None);
}

fn count(n: usize) -> String {
    if n == 1 { "1 action".into() } else { format!("{n} actions") }
}

/// What to record. Shared by the list and the editor.
fn recording(ui: &mut Ui, cx: &mut Cx, into: Option<u64>) {
    section(ui, "Recording");
    let s = &mut cx.cfg.settings;
    let mut ch = false;
    card(ui, |ui| {
        columns(ui, |ui| {
            for (name, on) in [
                ("Movement", &mut s.record_moves),
                ("Mouse buttons", &mut s.record_buttons),
                ("Keys", &mut s.record_keys),
                ("Delays", &mut s.record_delays),
            ] {
                labeled(ui, name, 108.0, |ui| ch |= toggle(ui, on));
            }
        });
        labeled(ui, "Save the mouse as", 300.0, |ui| {
            ch |= segmented(ui, &mut s.record_relative, &[(false, "Exact position"), (true, "Distance moved")]);
        });
        gap(ui);
        row(ui, "Follow the game window", "Positions stay right if the window has moved.", |ui| ch |= toggle(ui, &mut s.follow_window));
        if let Some(id) = into {
            gap(ui);
            let about = format!("{} finishes. The new actions go at the end.", key_name(s.key_record));
            row(ui, "Record into this macro", &about, |ui| {
                if button(ui, "Record", Kind::Accent).clicked() {
                    cx.cmds.push(Cmd::Record(Some(id)));
                }
            });
        }
    });
    *cx.changed |= ch;
}

// ---- the editor ----

const NEW: [(&str, &str); 8] = [
    (icon::KEYBOARD, "Keyboard key"),
    (icon::MOUSE, "Mouse button"),
    (icon::MOVE, "Move the mouse"),
    (icon::CLOCK, "Wait"),
    (icon::TEXT, "Type text"),
    (icon::SCROLL, "Scroll"),
    (icon::SEARCH, "Find an object"),
    (icon::WINDOW, "Wait for a window"),
];

fn fresh(i: usize, target: u64) -> Act {
    match i {
        0 => Act::Key { vk: 0x45, how: How::Press },
        1 => Act::Click { button: Button::Left, how: How::Press, at: At::Here, x: 0, y: 0 },
        2 => Act::Move { x: 0, y: 0, add: false },
        3 => Act::Wait { ms: 100, max: 0 },
        4 => Act::Text { text: String::new(), instant: true },
        5 => Act::Wheel { delta: -120 },
        6 => Act::Find { target, click: true, timeout_s: 5, stop: true },
        _ => Act::Window { title: String::new(), focus: true, timeout_s: 10 },
    }
}

fn describe(a: &Act, targets: &[(u64, String)]) -> (&'static str, String) {
    let verb = |h: &How| match h {
        How::Press => "Press",
        How::Down => "Hold down",
        How::Up => "Let go of",
    };
    let by = |x: &i32, y: &i32| format!("by {x}, {y}");
    match a {
        Act::Move { x, y, add } => (icon::MOVE, if *add { format!("Move {}", by(x, y)) } else { format!("Move to {x}, {y}") }),
        Act::Click { button, how, at, x, y } => {
            let b = match button {
                Button::Left => "left mouse",
                Button::Middle => "middle mouse",
                Button::Right => "right mouse",
            };
            let at = match at {
                At::Here => String::new(),
                At::Pos => format!(" at {x}, {y}"),
                At::Add => format!(" after moving {}", by(x, y)),
            };
            (icon::MOUSE, format!("{} {b}{at}", verb(how)))
        }
        Act::Wheel { delta } => (icon::SCROLL, format!("Scroll {} {}", if *delta > 0 { "up" } else { "down" }, (delta.abs() + 119) / 120)),
        Act::Key { vk, how } => (icon::KEYBOARD, format!("{} {}", verb(how), key_name(*vk))),
        Act::Wait { ms, max } => (icon::CLOCK, if max > ms { format!("Wait {ms} to {max} ms") } else { format!("Wait {ms} ms") }),
        Act::Text { text, .. } => (icon::TEXT, format!("Type \"{}\"", text.chars().take(40).collect::<String>())),
        Act::Find { target, click, .. } => {
            let n = targets.iter().find(|t| t.0 == *target).map(|t| t.1.as_str()).unwrap_or("(choose a target)");
            (icon::SEARCH, format!("Find {n}{}", if *click { " and click it" } else { "" }))
        }
        Act::Window { title, focus, .. } => {
            let t = if title.is_empty() { "(type a title)" } else { title };
            (icon::WINDOW, if *focus { format!("Bring \"{t}\" to the front") } else { format!("Wait for \"{t}\"") })
        }
    }
}

/// One line of the list: a single action, or a recorded mouse path.
fn lines(steps: &[Act]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < steps.len() {
        let is_move = |a: &Act| matches!(a, Act::Move { .. });
        let mut j = i + 1;
        if is_move(&steps[i]) {
            let (mut k, mut moves) = (i + 1, 1);
            while k < steps.len() && (is_move(&steps[k]) || matches!(steps[k], Act::Wait { .. })) {
                if is_move(&steps[k]) {
                    moves += 1;
                    // The wait after the last movement stays a line of its own.
                    j = k + 1;
                }
                k += 1;
            }
            if moves < 4 {
                j = i + 1;
            }
        }
        out.push(i..j);
        i = j;
    }
    out
}

fn editor(ui: &mut Ui, cx: &mut Cx, index: usize) {
    let targets: Vec<(u64, String)> = cx.cfg.setup().hunter.targets.iter().map(|t| (t.id, t.name.clone())).collect();
    let choosing = cx.choosing;
    let playing = cx.app.running(Tool::Macro);
    let ed = &mut *cx.editor;
    let m = &mut cx.cfg.macros[index];
    let id = m.id;
    // The list may have become shorter since the last frame.
    ed.chosen.retain(|i| *i < m.steps.len());
    let mut ch = false;

    let (r, _) = ui.allocate_exact_size(vec2(534.0, 56.0), Sense::hover());
    let mut top = ui.new_child(UiBuilder::new().max_rect(r.translate(vec2(0.0, 2.0))).layout(Layout::left_to_right(Align::Center)));
    if icon_button(&mut top, icon::BACK, "All macros", true).clicked() {
        ed.open = None;
    }
    ch |= field(&mut top, &mut m.name, 280.0);
    let b = Rect::from_min_size(pos2(r.right() - 137.0, r.top() + 10.0), vec2(137.0, 41.0));
    if start_button(ui, b, ("Test", "Stop"), playing).clicked() {
        cx.cmds.push(if playing { Cmd::Stop(Tool::Macro) } else { Cmd::Play(id) });
    }

    section(ui, "Actions");
    card(ui, |ui| {
        let mut op = tools(ui, ed, m);
        ui.add_space(8.0);
        op = steps(ui, ed, m, &targets).or(op);
        if let Some(op) = op {
            let new_key = if let Op::Add(0, at) = op { Some(at) } else { None };
            ch |= apply(ed, m, op, targets.first().map(|t| t.0).unwrap_or(0));
            ed.reveal = true;
            // The next key pressed becomes the key of the new action.
            if let Some(at) = new_key {
                cx.cmds.push(Cmd::Key(KeySlot::Step(id, at)));
            }
        }
        if ed.chosen.len() == 1 {
            let i = *ed.chosen.first().expect("one is chosen");
            ui.add_space(14.0);
            let panel = ui.push_id(("step", i), |ui| {
                ch |= step(ui, &mut m.steps[i], &targets, choosing == Some(KeySlot::Step(id, i)), id, i, cx.cmds);
            });
            if std::mem::take(&mut ed.reveal) {
                panel.response.scroll_to_me(None);
            }
        }
    });
    let total = m.length_ms() as f32 / 1000.0;
    hint(ui, &format!("{}, {total:.1} s. Right-click an action for its menu. Ctrl and Shift choose several.", count(m.steps.len())));

    section(ui, "Trigger");
    card(ui, |ui| ch |= trigger(ui, m, choosing == Some(KeySlot::Trigger(id)), cx.cmds));
    if m.trigger != Trigger::None && !cx.app.armed.load(Relaxed) {
        hint(ui, &format!("Macros are off. Press {} or Turn on in the list to let triggers work.", key_name(cx.cfg.settings.key_arm)));
    }

    section(ui, "Playing");
    let m = &mut cx.cfg.macros[index];
    card(ui, |ui| {
        columns(ui, |ui| {
            labeled(ui, "How many times", 160.0, |ui| ch |= stepper(ui, &mut m.repeat, 0..=100_000, 1, times));
            labeled(ui, "Speed", 160.0, |ui| ch |= stepper(ui, &mut m.speed, 10..=1000, 10, |v| format!("{v} %")));
        });
        text(ui, "Hold, toggle and color triggers repeat it for as long as they are active.", f(12.5), dim());
    });
    *cx.changed |= ch;
    recording(ui, cx, Some(id));
    ui.add_space(12.0);
    if button(ui, "Export this macro", Kind::Plain).clicked() {
        cx.cmds.push(Cmd::ExportMacros(Some(id)));
    }
}

/// Something to do with the list of actions.
enum Op {
    /// Puts a new action (a line of `NEW`) at this place.
    Add(usize, usize),
    Duplicate,
    Up,
    Down,
    Remove,
    Clear,
    Undo,
    Waits(i32),
}

/// The buttons above the list. Those with icons work on the chosen actions.
fn tools(ui: &mut Ui, ed: &mut Editor, m: &Macro) -> Option<Op> {
    let any = !ed.chosen.is_empty();
    let some = !m.steps.is_empty();
    // New actions go after the chosen ones, or at the end.
    let after = ed.chosen.last().map(|i| i + 1).unwrap_or(m.steps.len());
    let mut op = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, name) in [(0, "+ Key"), (1, "+ Click"), (3, "+ Wait"), (4, "+ Text")] {
            if button(ui, name, Kind::Accent).clicked() {
                op = Some(Op::Add(i, after));
            }
        }
        if let Some(i) = menu(ui, "More", &NEW) {
            op = Some(Op::Add(i, after));
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (ic, tip, on, o) in [
            (icon::COPY, "Duplicate", any, Op::Duplicate),
            (icon::UP, "Move up", any, Op::Up),
            (icon::DOWN, "Move down", any, Op::Down),
            (icon::DELETE, "Remove", any, Op::Remove),
            (icon::UNDO, "Undo", !ed.undo.is_empty(), Op::Undo),
            (icon::CLEAR, "Clear everything", some, Op::Clear),
        ] {
            if icon_button(ui, ic, tip, on).clicked() {
                op = Some(o);
            }
        }
        if icon_button(ui, icon::CLOCK, "Adjust all waits", some).clicked() {
            ed.timing = !ed.timing;
        }
    });
    if any && ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(Key::Delete)) {
        op = Some(Op::Remove);
    }
    if ed.timing && some {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let which = if ed.chosen.len() > 1 { "Change the chosen waits by" } else { "Change every wait by" };
            ui.label(RichText::new(which).font(f(13.0)).color(soft()));
            number(ui, &mut ed.timing_by);
            ui.label(RichText::new("ms").font(f(13.0)).color(soft()));
            if button(ui, "Add", Kind::Accent).clicked() {
                op = Some(Op::Waits(ed.timing_by));
            }
            if button(ui, "Subtract", Kind::Accent).clicked() {
                op = Some(Op::Waits(ed.timing_by.saturating_neg()));
            }
        });
    }
    op
}

/// Carries out `op`. True if the macro changed.
fn apply(ed: &mut Editor, m: &mut Macro, op: Op, target: u64) -> bool {
    if let Op::Undo = op {
        let Some(old) = ed.undo.pop() else { return false };
        m.steps = old;
        ed.chosen.clear();
        return true;
    }
    let before = m.steps.clone();
    match op {
        Op::Add(what, at) => {
            let at = at.min(m.steps.len());
            m.steps.insert(at, fresh(what, target));
            ed.chosen = BTreeSet::from([at]);
            ed.anchor = at;
        }
        Op::Duplicate => {
            let copies: Vec<Act> = ed.chosen.iter().map(|&i| m.steps[i].clone()).collect();
            let after = ed.chosen.last().map(|i| i + 1).unwrap_or(0);
            let n = copies.len();
            m.steps.splice(after..after, copies);
            ed.chosen = (after..after + n).collect();
        }
        Op::Up | Op::Down => {
            shift_steps(&mut m.steps, &mut ed.chosen, matches!(op, Op::Up));
        }
        Op::Remove => {
            let next = ed.chosen.first().copied().unwrap_or(0);
            let mut i = 0;
            m.steps.retain(|_| {
                i += 1;
                !ed.chosen.contains(&(i - 1))
            });
            // Leaves the next one chosen, so several can be removed in a row.
            ed.chosen = if next < m.steps.len() { BTreeSet::from([next]) } else { BTreeSet::new() };
        }
        Op::Clear => {
            m.steps.clear();
            ed.chosen.clear();
        }
        Op::Waits(by) => {
            let c = &ed.chosen;
            adjust_waits(&mut m.steps, |i| c.len() < 2 || c.contains(&i), by);
        }
        Op::Undo => {}
    }
    if m.steps == before {
        return false;
    }
    ed.undo.push(before);
    // Enough to get out of any mistake without growing forever.
    if ed.undo.len() > 50 {
        ed.undo.remove(0);
    }
    true
}

const STEP_MENU: [(&str, &str); 12] = [
    (icon::EDIT, "Edit"),
    (icon::COPY, "Duplicate"),
    (icon::UP, "Move up"),
    (icon::DOWN, "Move down"),
    ("", ""),
    (icon::CLOCK, "Add a wait before"),
    (icon::CLOCK, "Add a wait after"),
    (icon::KEYBOARD, "Add a key after"),
    (icon::MOUSE, "Add a click after"),
    (icon::TEXT, "Add text after"),
    ("", ""),
    (icon::DELETE, "Delete"),
];

fn steps(ui: &mut Ui, ed: &mut Editor, m: &Macro, targets: &[(u64, String)]) -> Option<Op> {
    let mut op = None;
    let lines = lines(&m.steps);
    Frame::new().fill(glass(14)).corner_radius(11).inner_margin(6).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if lines.is_empty() {
            ui.set_min_height(56.0);
            ui.centered_and_justified(|ui| ui.label(RichText::new("No actions yet").font(f(13.0)).color(dim())));
            return;
        }
        // One extra line of height keeps the list from filling the whole page.
        ScrollArea::vertical().id_salt("steps").max_height(232.0).auto_shrink([false, true]).show_rows(ui, 29.0, lines.len(), |ui, rows| {
            for (n, range) in lines[rows.clone()].iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 29.0), Sense::click());
                let on = range.clone().all(|i| ed.chosen.contains(&i));
                if on || resp.hovered() {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 8.0, glass(if on { 48 } else { 18 }));
                }
                let (ic, s) = if range.len() > 1 {
                    let part = &m.steps[range.clone()];
                    let moves = part.iter().filter(|a| matches!(a, Act::Move { .. })).count();
                    let secs = part.iter().map(wait_of).sum::<u64>() as f32 / 1000.0;
                    (icon::MOVE, format!("Mouse path, {moves} points, {secs:.1} s"))
                } else {
                    describe(&m.steps[range.start], targets)
                };
                let y = r.center().y;
                ui.painter().text(pos2(r.left() + 32.0, y), Align2::RIGHT_CENTER, (rows.start + n + 1).to_string(), f(11.5), dim());
                ui.painter().text(pos2(r.left() + 52.0, y), Align2::CENTER_CENTER, ic, fi(13.0), if on { accent_text() } else { soft() });
                ui.painter().text(pos2(r.left() + 70.0, y), Align2::LEFT_CENTER, &s, f(13.0), ink());
                resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, on, s.as_str()));
                // A right click works on this line, or on all chosen ones if it is among them.
                if resp.secondary_clicked() && !on {
                    ed.chosen = range.clone().collect();
                    ed.anchor = range.start;
                }
                if let Some(k) = right_click(&resp, &STEP_MENU) {
                    let (first, after) = (range.start, range.end);
                    match k {
                        0 => {
                            ed.chosen = range.clone().collect();
                            ed.reveal = true;
                        }
                        1 => op = Some(Op::Duplicate),
                        2 => op = Some(Op::Up),
                        3 => op = Some(Op::Down),
                        5 => op = Some(Op::Add(3, first)),
                        6 => op = Some(Op::Add(3, after)),
                        7 => op = Some(Op::Add(0, after)),
                        8 => op = Some(Op::Add(1, after)),
                        9 => op = Some(Op::Add(4, after)),
                        _ => op = Some(Op::Remove),
                    }
                }
                if resp.clicked() {
                    let mods = ui.input(|i| i.modifiers);
                    if mods.shift {
                        let (a, b) = (ed.anchor.min(range.start), ed.anchor.max(range.end - 1));
                        ed.chosen = (a..=b.min(m.steps.len() - 1)).collect();
                    } else if mods.command {
                        for i in range.clone() {
                            if on { ed.chosen.remove(&i) } else { ed.chosen.insert(i) };
                        }
                        ed.anchor = range.start;
                    } else {
                        ed.chosen = if on && ed.chosen.len() == range.len() { BTreeSet::new() } else { range.clone().collect() };
                        ed.anchor = range.start;
                    }
                }
            }
        });
    });
    op
}

const HOW: [(How, &str); 3] = [(How::Press, "Press"), (How::Down, "Down"), (How::Up, "Up")];

/// The settings of the chosen action.
fn step(ui: &mut Ui, a: &mut Act, targets: &[(u64, String)], waiting: bool, id: u64, i: usize, cmds: &mut Vec<Cmd>) -> bool {
    let mut ch = false;
    let xy = |ui: &mut Ui, x: &mut i32, y: &mut i32, pick: bool, cmds: &mut Vec<Cmd>| {
        let mut ch = false;
        labeled(ui, if pick { "Position (x, y)" } else { "Distance (x, y)" }, 270.0, |ui| {
            ui.horizontal(|ui| {
                ch |= number(ui, x);
                ch |= number(ui, y);
                if pick && button(ui, "Choose", Kind::Plain).clicked() {
                    cmds.push(Cmd::Pick(Pick::StepPos(id, i)));
                }
            });
        });
        ch
    };
    match a {
        Act::Key { vk, how } => columns(ui, |ui| {
            labeled(ui, "Key", 120.0, |ui| {
                if key_button(ui, &key_name(*vk), waiting).clicked() {
                    cmds.push(if waiting { Cmd::CancelKey } else { Cmd::Key(KeySlot::Step(id, i)) });
                }
            });
            labeled(ui, "What it does", 229.0, |ui| ch |= segmented(ui, how, &HOW));
        }),
        Act::Click { button, how, at, x, y } => {
            columns(ui, |ui| {
                labeled(ui, "Mouse button", 229.0, |ui| ch |= segmented(ui, button, &BUTTONS));
                labeled(ui, "What it does", 229.0, |ui| ch |= segmented(ui, how, &HOW));
            });
            columns(ui, |ui| {
                let opts = [(At::Here, "Where the mouse is".to_string()), (At::Pos, "At a position".into()), (At::Add, "After moving by".into())];
                labeled(ui, "Where", 200.0, |ui| ch |= dropdown(ui, at, &opts, 200.0));
                if *at != At::Here {
                    ch |= xy(ui, x, y, *at == At::Pos, cmds);
                }
            });
        }
        Act::Move { x, y, add } => {
            columns(ui, |ui| {
                let opts = [(false, "To a position".to_string()), (true, "By a distance".into())];
                labeled(ui, "How to move", 200.0, |ui| ch |= dropdown(ui, add, &opts, 200.0));
                ch |= xy(ui, x, y, !*add, cmds);
            });
        }
        Act::Wait { ms: a, max } => columns(ui, |ui| {
            labeled(ui, if *max > 0 { "At least" } else { "Wait" }, 160.0, |ui| ch |= stepper(ui, a, 0..=3_600_000, 10, ms));
            let mut vary = *max > 0;
            if vary {
                labeled(ui, "At most", 160.0, |ui| ch |= stepper(ui, max, 1..=3_600_000, 10, ms));
            }
            labeled(ui, "Vary it", 90.0, |ui| {
                if toggle(ui, &mut vary) {
                    *max = if vary { *a + 50 } else { 0 };
                    ch = true;
                }
            });
        }),
        Act::Text { text, instant } => {
            columns(ui, |ui| {
                labeled(ui, "Text to type", 360.0, |ui| ch |= long_field(ui, text, 360.0));
                labeled(ui, "Type instantly", 110.0, |ui| ch |= toggle(ui, instant));
            });
            if !*instant {
                super::widgets::text(ui, "Types letter by letter, for games that miss fast typing.", f(12.5), dim());
            }
        }
        Act::Wheel { delta } => columns(ui, |ui| {
            let mut up = *delta > 0;
            let mut n = (delta.unsigned_abs() / 120).max(1);
            labeled(ui, "Direction", 160.0, |ui| ch |= segmented(ui, &mut up, &[(true, "Up"), (false, "Down")]));
            labeled(ui, "Notches", 160.0, |ui| ch |= stepper(ui, &mut n, 1..=100, 1, |v| v.to_string()));
            if ch {
                *delta = n as i32 * if up { 120 } else { -120 };
            }
        }),
        Act::Find { target, click, timeout_s, stop } => {
            if targets.is_empty() {
                super::widgets::text(ui, "Teach the Screen hunter an object first; then choose it here.", f(13.0), soft());
                ui.add_space(10.0);
            }
            columns(ui, |ui| {
                labeled(ui, "Object", 200.0, |ui| ch |= dropdown(ui, target, targets, 200.0));
                labeled(ui, "Look for", 160.0, |ui| ch |= stepper(ui, timeout_s, 0..=3600, 1, |v| format!("{v} s")));
            });
            columns(ui, |ui| {
                labeled(ui, "Click it", 100.0, |ui| ch |= toggle(ui, click));
                labeled(ui, "Stop the macro if it is not found", 240.0, |ui| ch |= toggle(ui, stop));
            });
        }
        Act::Window { title, focus, timeout_s } => {
            columns(ui, |ui| {
                labeled(ui, "Title contains", 220.0, |ui| ch |= field(ui, title, 220.0));
                labeled(ui, "Wait up to", 160.0, |ui| ch |= stepper(ui, timeout_s, 0..=3600, 1, |v| format!("{v} s")));
                labeled(ui, "To front", 70.0, |ui| ch |= toggle(ui, focus));
            });
        }
    }
    ch
}

fn trigger(ui: &mut Ui, m: &mut Macro, waiting: bool, cmds: &mut Vec<Cmd>) -> bool {
    let mut ch = false;
    let id = m.id;
    let mut kind = match m.trigger {
        Trigger::None => 0,
        Trigger::Key { .. } => 1,
        Trigger::Pixel { .. } => 2,
    };
    columns(ui, |ui| {
        labeled(ui, "Started by", 270.0, |ui| {
            if segmented(ui, &mut kind, &[(0, "Nothing"), (1, "Key"), (2, "Color")]) {
                m.trigger = match kind {
                    0 => Trigger::None,
                    1 => Trigger::Key { vk: 0, ctrl: false, shift: false, alt: false, when: When::Pressed },
                    _ => Trigger::Pixel { x: 0, y: 0, color: [255; 3], matches: true, tolerance: 10 },
                };
                ch = true;
            }
        });
    });
    let keys = m.trigger.keys();
    match &mut m.trigger {
        Trigger::None => {
            text(ui, "Only plays when you press Play or Test.", f(12.5), dim());
        }
        Trigger::Key { vk, when, .. } => {
            columns(ui, |ui| {
                labeled(ui, "Key or mouse button", 190.0, |ui| {
                    let name = if *vk == 0 { "Choose".to_string() } else { keys };
                    if key_button(ui, &name, waiting).clicked() {
                        cmds.push(if waiting { Cmd::CancelKey } else { Cmd::Key(KeySlot::Trigger(id)) });
                    }
                });
                let opts = [(When::Pressed, "Once"), (When::Hold, "While held"), (When::Toggle, "On and off")];
                labeled(ui, "How it plays", 270.0, |ui| ch |= segmented(ui, when, &opts));
            });
            let about = match when {
                When::Pressed => "One press plays it once, or as often as set below.",
                When::Hold => "Repeats while the key is held.",
                When::Toggle => "One press starts it, the next press stops it.",
            };
            text(ui, format!("{about} Combinations such as Shift + E work too."), f(12.5), dim());
        }
        Trigger::Pixel { x, y, color: c, matches, tolerance } => {
            columns(ui, |ui| {
                labeled(ui, "Position (x, y)", 270.0, |ui| {
                    ui.horizontal(|ui| {
                        ch |= number(ui, x);
                        ch |= number(ui, y);
                        if button(ui, "Choose", Kind::Accent).clicked() {
                            cmds.push(Cmd::Pick(Pick::Pixel(id)));
                        }
                    });
                });
                labeled(ui, "Color", 120.0, |ui| ch |= color(ui, c));
            });
            columns(ui, |ui| {
                labeled(ui, "Plays while the color", 229.0, |ui| {
                    ch |= segmented(ui, matches, &[(true, "Matches"), (false, "Is different")]);
                });
                labeled(ui, "Allowed difference", 160.0, |ui| ch |= stepper(ui, tolerance, 0..=255, 1, |v| v.to_string()));
            });
        }
    }
    ch
}

// ---- files ----

pub fn import(app: Arc<App>) {
    std::thread::spawn(move || {
        let Some(files) = rfd::FileDialog::new().set_title("Import macros").add_filter("Macros", &["json"]).pick_files() else { return };
        let (mut n, mut bad) = (0, 0);
        for p in files {
            match std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str::<Vec<Macro>>(&s).ok()) {
                Some(list) => {
                    for mut m in list {
                        m.id = new_id();
                        app.cfg.lock().macros.push(m);
                        n += 1;
                    }
                }
                None => bad += 1,
            }
        }
        app.dirty.store(true, Relaxed);
        app.say(if bad > 0 { format!("Imported {n}, {bad} files could not be read") } else { format!("Imported {n}") });
    });
}

pub fn export(app: Arc<App>, id: Option<u64>) {
    let list: Vec<Macro> = app.cfg.lock().macros.iter().filter(|m| id.is_none_or(|i| i == m.id)).cloned().collect();
    std::thread::spawn(move || {
        let Some(p) = rfd::FileDialog::new().set_title("Export macros").add_filter("Macros", &["json"]).set_file_name("macros.json").save_file() else {
            return;
        };
        let ok = serde_json::to_string_pretty(&list).map_err(std::io::Error::from).and_then(|s| std::fs::write(p, s));
        app.say(ok.map(|_| "Exported".to_string()).unwrap_or_else(|e| format!("Could not export: {e}")));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page with a pretend mouse.
    struct Page {
        ctx: Context,
        app: Arc<App>,
        editor: Editor,
        cmds: Vec<Cmd>,
        shapes: Vec<epaint::ClippedShape>,
    }

    impl Page {
        fn new(cfg: Config) -> Page {
            let ctx = Context::default();
            crate::ui::theme::install(&ctx);
            let mut p = Page { ctx, app: App::new(cfg), editor: Editor::default(), cmds: Vec::new(), shapes: Vec::new() };
            p.frame(vec![]);
            p.frame(vec![]);
            p
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(560.0, 2000.0))), events, ..Default::default() };
            let out = self.ctx.clone().run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let mut cfg = self.app.cfg.lock();
                    let mut cx = Cx {
                        app: &self.app,
                        cfg: &mut cfg,
                        cmds: &mut self.cmds,
                        changed: &mut false,
                        choosing: None,
                        thumbs: &mut Default::default(),
                        editor: &mut self.editor,
                    };
                    show(ui, &mut cx);
                });
            });
            self.shapes = out.shapes;
        }

        fn find(&self, s: &str) -> Option<Pos2> {
            fn look(shape: &Shape, s: &str) -> Option<Pos2> {
                match shape {
                    Shape::Text(t) if t.galley.text() == s => Some(t.visual_bounding_rect().center()),
                    Shape::Vec(v) => v.iter().find_map(|x| look(x, s)),
                    _ => None,
                }
            }
            // The last one drawn is on top.
            self.shapes.iter().rev().find_map(|c| look(&c.shape, s))
        }

        fn press(&mut self, s: &str, button: PointerButton) {
            let pos = self.find(s).unwrap_or_else(|| panic!("{s} is not on the page"));
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }]);
            }
            for _ in 0..3 {
                self.frame(vec![]);
            }
        }

        fn click(&mut self, s: &str) {
            self.press(s, PointerButton::Primary);
        }

        fn menu(&mut self, on: &str, item: &str) {
            self.press(on, PointerButton::Secondary);
            self.click(item);
        }

        fn steps(&self, i: usize) -> Vec<String> {
            self.app.cfg.lock().macros[i].steps.iter().map(|a| describe(a, &[]).1).collect()
        }
    }

    #[test]
    fn making_a_macro_without_recording() {
        let mut p = Page::new(Config::default());
        p.click("New");
        p.click("+ Key");
        assert!(matches!(p.cmds.pop(), Some(Cmd::Key(KeySlot::Step(_, 0)))), "asks for the key at once");
        p.click("+ Wait");
        p.click("+ Text");
        p.click("+ Click");
        assert_eq!(p.steps(0), ["Press E", "Wait 100 ms", "Type \"\"", "Press left mouse"]);
        assert!(matches!(p.app.cfg.lock().macros[0].steps[2], Act::Text { instant: true, .. }));

        p.menu("Press E", "Add a wait before");
        assert_eq!(p.steps(0)[..2], ["Wait 100 ms", "Press E"]);
        p.menu("Press E", "Duplicate");
        p.menu("Type \"\"", "Delete");
        assert_eq!(p.steps(0), ["Wait 100 ms", "Press E", "Press E", "Wait 100 ms", "Press left mouse"]);
        p.menu("Press left mouse", "Move up");
        assert_eq!(p.steps(0)[3..], ["Press left mouse", "Wait 100 ms"]);
        p.menu("Press left mouse", "Edit");
        assert!(p.find("Where the mouse is").is_some(), "its settings are shown");
    }

    #[test]
    fn right_click_in_the_list() {
        let mut cfg = Config::default();
        let mut m = Macro::new("Mine".into());
        m.steps = vec![fresh(3, 0)];
        cfg.macros = vec![m];
        let mut p = Page::new(cfg);
        p.menu("Mine", "Duplicate");
        assert_eq!(p.app.cfg.lock().macros[1].name, "Mine copy");
        p.menu("Mine copy", "Delete");
        assert_eq!(p.app.cfg.lock().macros.len(), 1);
        p.menu("Mine", "Edit");
        assert!(p.editor.open.is_some());
    }

    #[test]
    fn building_by_hand() {
        let mut ed = Editor::default();
        let mut m = Macro::new("a".into());
        let kinds = |m: &Macro| m.steps.iter().map(|a| describe(a, &[]).1).collect::<Vec<_>>();
        apply(&mut ed, &mut m, Op::Add(0, 0), 0);
        apply(&mut ed, &mut m, Op::Add(3, 1), 0);
        apply(&mut ed, &mut m, Op::Add(3, 0), 0);
        assert_eq!(kinds(&m), ["Wait 100 ms", "Press E", "Wait 100 ms"]);
        ed.chosen = BTreeSet::from([1]);
        apply(&mut ed, &mut m, Op::Duplicate, 0);
        apply(&mut ed, &mut m, Op::Down, 0);
        assert_eq!(kinds(&m), ["Wait 100 ms", "Press E", "Wait 100 ms", "Press E"]);
        assert!(!apply(&mut ed, &mut m, Op::Down, 0), "already last");
        apply(&mut ed, &mut m, Op::Remove, 0);
        apply(&mut ed, &mut m, Op::Waits(-30), 0);
        assert_eq!(kinds(&m), ["Wait 70 ms", "Press E", "Wait 70 ms"]);
        apply(&mut ed, &mut m, Op::Clear, 0);
        for _ in 0..3 {
            apply(&mut ed, &mut m, Op::Undo, 0);
        }
        assert_eq!(m.steps.len(), 4);
    }

    #[test]
    fn long_paths_fold_into_one_line() {
        let mv = Act::Move { x: 1, y: 1, add: false };
        let w = Act::Wait { ms: 10, max: 0 };
        let k = Act::Key { vk: 65, how: How::Press };
        let path = [&k, &mv, &w, &mv, &w, &mv, &w, &mv, &w, &k].map(|a| a.clone());
        assert_eq!(lines(&path), [0..1, 1..8, 8..9, 9..10]);
        assert_eq!(lines(&path[..5]).len(), 5);
    }
}
