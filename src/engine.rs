//! Runs the tools. Every tool has its own thread, and one controller thread
//! reacts to hotkeys, so everything keeps working while the menu is hidden.

use crate::finder::{self, Hit, Rect, Template};
use crate::hooks::{self, Event, Raw};
use crate::model::*;
use crate::overlay::{self, Live, Mode, Outcome, Tag};
use crate::win;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Clicker,
    Keys,
    Macro,
    Hunter,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Clicker, Tool::Keys, Tool::Macro, Tool::Hunter];
    pub fn name(self) -> &'static str {
        match self {
            Tool::Clicker => "Auto clicker",
            Tool::Keys => "Key repeat",
            Tool::Macro => "Macro",
            Tool::Hunter => "Screen hunter",
        }
    }
}

/// Jobs that take over the screen for a moment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    AddImage,
    AddColor,
    Area,
    ClickPoint,
    Test,
    /// A position for one step of a macro.
    StepPos(u64, usize),
    /// The pixel a macro waits for.
    Pixel(u64),
}

/// Who asked for a key.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum KeySlot {
    Repeat(u64),
    Target(u64),
    Fallback,
    Menu,
    Stop,
    Toggle,
    Record,
    Arm,
    Step(u64, usize),
    Trigger(u64),
}

struct Run {
    stop: AtomicBool,
    on: AtomicBool,
    /// Separates one run from the next, so an old thread cannot end a new run.
    turn: AtomicU64,
}

pub struct App {
    pub cfg: Mutex<Config>,
    pub dirty: AtomicBool,
    pub clicks: AtomicU64,
    pub found: AtomicU64,
    /// Our own main window.
    pub menu: AtomicIsize,
    /// The last window in front that was not ours: the game.
    pub game: AtomicIsize,
    pub recording: AtomicBool,
    pub picking: AtomicBool,
    /// Which tool the start/stop key controls: the one last opened or used.
    pub last_tool: AtomicU8,
    pub choosing: Mutex<Option<KeySlot>>,
    /// A short message for the user, and when it appeared.
    pub note: Mutex<Option<(String, Instant)>>,
    pub hunting: Mutex<String>,
    runs: [Run; 4],
    /// Macros react to their triggers.
    pub armed: AtomicBool,
    /// Macros set off by a trigger, with the switch that ends each one.
    active: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    /// The macro a recording is added to; `None` makes a new one.
    record_into: Mutex<Option<u64>>,
    record: Mutex<Vec<(Instant, Raw)>>,
    ctx: OnceLock<egui::Context>,
}

/// Sleeps, but gives up quickly when `stop` is set. False means stop.
fn nap(stop: &AtomicBool, ms: u64) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if stop.load(Relaxed) {
            return false;
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(Duration::from_millis(10)));
    }
}

impl App {
    pub fn new(cfg: Config) -> Arc<App> {
        let app = Arc::new(App {
            cfg: Mutex::new(cfg),
            dirty: AtomicBool::new(false),
            clicks: AtomicU64::new(0),
            found: AtomicU64::new(0),
            menu: AtomicIsize::new(0),
            game: AtomicIsize::new(0),
            recording: AtomicBool::new(false),
            picking: AtomicBool::new(false),
            last_tool: AtomicU8::new(Tool::Hunter as u8),
            choosing: Mutex::new(None),
            note: Mutex::new(None),
            hunting: Mutex::new(String::new()),
            runs: std::array::from_fn(|_| Run { stop: AtomicBool::new(false), on: AtomicBool::new(false), turn: AtomicU64::new(0) }),
            armed: AtomicBool::new(false),
            active: Mutex::new(HashMap::new()),
            record_into: Mutex::new(None),
            record: Mutex::new(Vec::new()),
            ctx: OnceLock::new(),
        });
        app.sync_hotkeys();
        app
    }

    /// Starts listening. Kept apart from `new` so tests need no hooks.
    pub fn begin(self: &Arc<App>, ctx: egui::Context) {
        let _ = self.ctx.set(ctx);
        let rx = hooks::start();
        let app = self.clone();
        std::thread::Builder::new()
            .name("controller".into())
            .spawn(move || {
                loop {
                    match rx.recv_timeout(Duration::from_millis(if app.armed.load(Relaxed) { 30 } else { 150 })) {
                        Ok(e) => app.on_event(e),
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                        Err(_) => return,
                    }
                    app.watch_front();
                    app.watch_pixels();
                    app.save_if_needed();
                }
            })
            .expect("controller thread");
    }

    /// Saving happens here rather than in the menu, which sleeps while hidden.
    pub fn save_if_needed(&self) {
        if self.dirty.swap(false, Relaxed) {
            let c = self.cfg.lock().clone();
            if let Err(e) = c.save() {
                self.say(format!("Could not save your settings: {e}"));
            }
        }
    }

    pub fn repaint(&self) {
        if let Some(c) = self.ctx.get() {
            c.request_repaint();
        }
    }

    pub fn say(&self, s: impl Into<String>) {
        *self.note.lock() = Some((s.into(), Instant::now()));
        self.repaint();
    }

    pub fn sync_hotkeys(&self) {
        let c = self.cfg.lock();
        hooks::KEY_MENU.store(c.settings.key_menu, Relaxed);
        hooks::KEY_STOP.store(c.settings.key_stop, Relaxed);
        hooks::KEY_TOGGLE.store(c.settings.key_toggle, Relaxed);
        hooks::KEY_RECORD.store(c.settings.key_record, Relaxed);
        hooks::KEY_ARM.store(c.settings.key_arm, Relaxed);
    }

    pub fn choose_key(&self, slot: KeySlot) {
        *self.choosing.lock() = Some(slot);
        hooks::CHOOSING_COMBO.store(matches!(slot, KeySlot::Trigger(_)), Relaxed);
        hooks::CHOOSING.store(true, Relaxed);
    }

    pub fn cancel_choose(&self) {
        hooks::CHOOSING.store(false, Relaxed);
        *self.choosing.lock() = None;
    }

    fn on_event(self: &Arc<App>, e: Event) {
        match e {
            Event::Stop => {
                self.stop_all();
                if self.recording.load(Relaxed) {
                    self.stop_recording();
                }
            }
            Event::Menu if !self.picking.load(Relaxed) => {
                let m = self.menu.load(Relaxed);
                if win::is_visible(m) { self.hide_menu() } else { self.show_menu() }
            }
            Event::Toggle if !self.picking.load(Relaxed) && !self.recording.load(Relaxed) => {
                if self.any_running() { self.stop_all() } else { self.start(self.last_tool()) }
            }
            Event::Record if !self.picking.load(Relaxed) => {
                if self.recording.load(Relaxed) { self.stop_recording() } else { self.start_recording(None) }
            }
            Event::Arm if !self.recording.load(Relaxed) => self.arm(!self.armed.load(Relaxed)),
            Event::Pressed(vk, down) => return self.on_trigger_key(vk, down),
            Event::Chosen(vk) => self.key_chosen(vk),
            Event::Input(t, a) => {
                let mut r = self.record.lock();
                // 100 positions a second is plenty for a smooth replay.
                if let (Raw::Move(..), Some((last, Raw::Move(..)))) = (a, r.last())
                    && t.duration_since(*last) < Duration::from_millis(10)
                {
                    return;
                }
                r.push((t, a));
            }
            _ => {}
        }
        self.repaint();
    }

    fn key_chosen(&self, vk: u16) {
        let Some(slot) = self.choosing.lock().take() else { return };
        // Esc backs out, as everywhere else.
        if vk == 0x1B {
            return;
        }
        {
            let mut c = self.cfg.lock();
            let s = &mut c.settings;
            let hot = [KeySlot::Menu, KeySlot::Stop, KeySlot::Toggle, KeySlot::Record, KeySlot::Arm];
            let keys = [s.key_menu, s.key_stop, s.key_toggle, s.key_record, s.key_arm];
            // One key doing two jobs would make one of them unreachable, and a tool
            // must not press the user's stop key.
            if let Some(i) = keys.iter().position(|k| *k == vk)
                && hot[i] != slot
            {
                drop(c);
                self.say(format!("{} is already used as a hotkey", key_name(vk)));
                return;
            }
            match slot {
                KeySlot::Menu => s.key_menu = vk,
                KeySlot::Stop => s.key_stop = vk,
                KeySlot::Toggle => s.key_toggle = vk,
                KeySlot::Record => s.key_record = vk,
                KeySlot::Arm => s.key_arm = vk,
                KeySlot::Step(id, i) => {
                    if let Some(Act::Key { vk: k, .. }) =
                        c.macros.iter_mut().find(|m| m.id == id).and_then(|m| m.steps.get_mut(i))
                    {
                        *k = vk;
                    }
                }
                KeySlot::Trigger(id) => {
                    let down = |a: u16, b: u16| vk != a && vk != b && win::key_is_down(a);
                    let (c1, s1, a1) = (down(0x11, 0xA2) && vk != 0xA3, down(0x10, 0xA0) && vk != 0xA1, down(0x12, 0xA4) && vk != 0xA5);
                    if let Some(m) = c.macros.iter_mut().find(|m| m.id == id) {
                        let when = if let Trigger::Key { when, .. } = m.trigger { when } else { When::Pressed };
                        m.trigger = Trigger::Key { vk, ctrl: c1, shift: s1, alt: a1, when };
                    }
                }
                KeySlot::Fallback => c.setup_mut().hunter.fallback_key = vk,
                KeySlot::Repeat(id) => {
                    if let Some(k) = c.setup_mut().keys.iter_mut().find(|k| k.id == id) {
                        k.vk = vk;
                    }
                }
                KeySlot::Target(id) => {
                    if let Some(t) = c.setup_mut().hunter.targets.iter_mut().find(|t| t.id == id) {
                        t.key = vk;
                    }
                }
            }
        }
        self.dirty.store(true, Relaxed);
        self.sync_hotkeys();
    }

    /// Remembers the game window and loads its setup when it comes to the front.
    fn watch_front(&self) {
        let f = win::foreground();
        if f == 0 || win::is_ours(f) || win::is_shell(f) || !win::is_visible(f) {
            return;
        }
        if self.game.swap(f, Relaxed) == f || self.any_running() {
            return;
        }
        let Some(exe) = win::window_exe(f) else { return };
        let mut c = self.cfg.lock();
        // Other windows leave the choice alone: alt-tabbing to a browser is not a new game.
        let Some(g) = c.games.iter().find(|g| g.auto && g.exe.eq_ignore_ascii_case(&exe)) else { return };
        let (id, name) = (g.id, g.name.clone());
        if c.active != Some(id) {
            c.active = Some(id);
            drop(c);
            self.dirty.store(true, Relaxed);
            self.say(format!("Loaded the setup for {name}"));
        }
    }

    pub fn show_menu(&self) {
        win::show_window(self.menu.load(Relaxed), true);
        self.repaint();
    }

    pub fn hide_menu(&self) {
        win::show_window(self.menu.load(Relaxed), false);
        win::focus(self.game.load(Relaxed));
    }

    // ---- starting and stopping ----

    pub fn last_tool(&self) -> Tool {
        Tool::ALL[self.last_tool.load(Relaxed) as usize % 4]
    }

    pub fn running(&self, t: Tool) -> bool {
        self.runs[t as usize].on.load(Relaxed)
    }

    pub fn any_running(&self) -> bool {
        self.runs.iter().any(|r| r.on.load(Relaxed)) || !self.active.lock().is_empty()
    }

    pub fn stop(&self, t: Tool) {
        self.runs[t as usize].stop.store(true, Relaxed);
    }

    pub fn stop_all(&self) {
        self.runs.iter().for_each(|r| r.stop.store(true, Relaxed));
        // Otherwise a color trigger would start again at once.
        self.arm(false);
        // The threads let go of their keys too, but this is the panic button.
        win::release_all();
    }

    /// Why a tool cannot start, in words for the user.
    fn problem(&self, t: Tool) -> Option<&'static str> {
        let c = self.cfg.lock();
        let s = c.setup();
        match t {
            Tool::Clicker => None,
            Tool::Keys => (!s.keys.iter().any(|k| k.enabled)).then_some("Add a key first"),
            Tool::Macro => (!c.macros.iter().any(|m| Some(m.id) == c.chosen_macro && !m.steps.is_empty()))
                .then_some("Record a macro or add actions first"),
            Tool::Hunter => (!s.hunter.targets.iter().any(|t| t.enabled)).then_some("Add an image or a color first"),
        }
    }

    pub fn start(self: &Arc<App>, t: Tool) {
        if self.running(t) || self.recording.load(Relaxed) || self.picking.load(Relaxed) {
            return;
        }
        if let Some(p) = self.problem(t) {
            self.say(p);
            return;
        }
        self.last_tool.store(t as u8, Relaxed);
        let run = &self.runs[t as usize];
        run.stop.store(false, Relaxed);
        run.on.store(true, Relaxed);
        let turn = run.turn.fetch_add(1, Relaxed) + 1;
        let cfg = self.cfg.lock().clone();
        let app = self.clone();
        std::thread::Builder::new()
            .name(t.name().into())
            .spawn(move || {
                if cfg.settings.hide_on_start {
                    app.hide_menu();
                } else {
                    win::focus(app.game.load(Relaxed));
                }
                app.show_status(&cfg, Vec::new());
                let run = &app.runs[t as usize];
                if nap(&run.stop, cfg.settings.start_delay_ms as u64) {
                    match t {
                        Tool::Clicker => app.run_clicker(&cfg, &run.stop),
                        Tool::Keys => app.run_keys(&cfg, &run.stop),
                        Tool::Macro => app.run_macro(&cfg, &run.stop),
                        Tool::Hunter => app.run_hunter(&cfg, &run.stop),
                    }
                }
                if run.turn.load(Relaxed) == turn {
                    run.on.store(false, Relaxed);
                }
                if !app.any_running() {
                    win::release_all();
                    app.idle_status();
                }
                app.repaint();
            })
            .expect("tool thread");
        self.repaint();
    }

    fn show_status(&self, cfg: &Config, tags: Vec<Tag>) {
        if !cfg.settings.show_status && !cfg.settings.show_boxes {
            return;
        }
        let names: Vec<&str> = Tool::ALL.iter().filter(|t| self.running(**t)).map(|t| t.name()).collect();
        if names.is_empty() {
            return;
        }
        let pill = format!("{} running, {} stops it", names.join(" + "), key_name(cfg.settings.key_stop));
        overlay::live(Live {
            screen: win::monitor_rect(self.game.load(Relaxed)),
            pill: cfg.settings.show_status.then_some(pill),
            tags: if cfg.settings.show_boxes { tags } else { Vec::new() },
        });
    }

    // ---- triggers ----

    /// Turns macro triggers on or off. Off also ends the macros they started.
    pub fn arm(&self, on: bool) {
        self.armed.store(on, Relaxed);
        self.sync_triggers();
        if !on {
            self.active.lock().values().for_each(|s| s.store(true, Relaxed));
        }
        if !self.any_running() && !self.recording.load(Relaxed) {
            self.idle_status();
        }
        self.repaint();
    }

    fn sync_triggers(&self) {
        let on = self.armed.load(Relaxed);
        let mouse = on && self.cfg.lock().macros.iter().any(|m| m.enabled && matches!(m.trigger, Trigger::Key { vk: 1..=6, .. }));
        hooks::WATCHING.store(on, Relaxed);
        hooks::WATCHING_MOUSE.store(mouse, Relaxed);
    }

    fn idle_status(&self) {
        let c = self.cfg.lock();
        if self.armed.load(Relaxed) && c.settings.show_status {
            overlay::live(Live {
                screen: win::monitor_rect(self.game.load(Relaxed)),
                pill: Some(format!("Macros on, {} turns them off", key_name(c.settings.key_arm))),
                tags: Vec::new(),
            });
        } else {
            overlay::live(Live::default());
        }
    }

    /// Triggers rest while the user is busy in our own menu.
    fn triggers_ready(&self) -> bool {
        self.armed.load(Relaxed)
            && !self.picking.load(Relaxed)
            && !self.recording.load(Relaxed)
            && !win::is_ours(win::foreground())
    }

    fn end_active(&self, id: u64) -> bool {
        self.active.lock().get(&id).map(|s| s.store(true, Relaxed)).is_some()
    }

    fn on_trigger_key(self: &Arc<App>, vk: u16, down: bool) {
        let list: Vec<(u64, When, bool)> = self
            .cfg
            .lock()
            .macros
            .iter()
            .filter(|m| m.enabled)
            .filter_map(|m| match m.trigger {
                Trigger::Key { vk: k, ctrl, shift, alt, when } if k == vk => {
                    let held = |on: bool, k| !on || win::key_is_down(k);
                    Some((m.id, when, held(ctrl, 0x11) && held(shift, 0x10) && held(alt, 0x12)))
                }
                _ => None,
            })
            .collect();
        for (id, when, combo) in list {
            match (when, down) {
                // Letting go always ends a held macro, whatever is in front by now.
                (When::Hold, false) => {
                    self.end_active(id);
                }
                (_, true) if combo && self.triggers_ready() => {
                    let playing = self.active.lock().contains_key(&id);
                    match when {
                        When::Toggle if playing => {
                            self.end_active(id);
                        }
                        // Pressing again while it plays changes nothing.
                        _ if playing => {}
                        _ => self.set_off(id, when != When::Pressed),
                    }
                }
                _ => {}
            }
        }
    }

    fn watch_pixels(self: &Arc<App>) {
        if !self.armed.load(Relaxed) {
            return;
        }
        // Picks up edits made while macros are on.
        self.sync_triggers();
        {
            // A macro that was turned off or deleted must not go on playing.
            let c = self.cfg.lock();
            for (id, stop) in self.active.lock().iter() {
                if !c.macros.iter().any(|m| m.id == *id && m.enabled) {
                    stop.store(true, Relaxed);
                }
            }
        }
        let list: Vec<(u64, Trigger)> = self
            .cfg
            .lock()
            .macros
            .iter()
            .filter(|m| m.enabled && matches!(m.trigger, Trigger::Pixel { .. }))
            .map(|m| (m.id, m.trigger))
            .collect();
        for (id, t) in list {
            let Trigger::Pixel { x, y, color, matches, tolerance } = t else { continue };
            let Some(now) = win::pixel(x, y) else { continue };
            let same = (0..3).all(|k| now[k].abs_diff(color[k]) as u32 <= tolerance);
            if same == matches && self.triggers_ready() {
                if !self.active.lock().contains_key(&id) {
                    self.set_off(id, true);
                }
            } else {
                self.end_active(id);
            }
        }
    }

    /// Plays a macro because of its trigger, next to whatever else is running.
    fn set_off(self: &Arc<App>, id: u64, forever: bool) {
        let cfg = self.cfg.lock().clone();
        let Some(mut m) = cfg.macros.iter().find(|m| m.id == id).cloned() else { return };
        if m.steps.is_empty() {
            return;
        }
        if forever {
            m.repeat = 0;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.active.lock().insert(id, stop.clone());
        let app = self.clone();
        std::thread::spawn(move || {
            app.play(&cfg, &m, &stop);
            app.active.lock().remove(&id);
            app.repaint();
        });
        self.repaint();
    }

    /// Names of the macros that are playing because of a trigger.
    pub fn active_macros(&self, cfg: &Config) -> Vec<String> {
        let a = self.active.lock();
        cfg.macros.iter().filter(|m| a.contains_key(&m.id)).map(|m| m.name.clone()).collect()
    }

    fn click(&self, b: Button, hold_ms: u64) {
        win::button(b, true);
        std::thread::sleep(Duration::from_millis(hold_ms));
        win::button(b, false);
        self.clicks.fetch_add(1, Relaxed);
    }

    // ---- tools ----

    fn run_clicker(&self, cfg: &Config, stop: &AtomicBool) {
        let c = &cfg.setup().clicker;
        let mut left = if c.count == 0 { u32::MAX } else { c.count };
        // Very fast clicking needs shorter presses to keep up.
        let press = (c.interval_ms as u64 / 3).clamp(1, 20);
        let mut next = Instant::now();
        while left > 0 && !stop.load(Relaxed) {
            if let Some((x, y)) = c.point {
                win::move_for_game(x, y);
            }
            let (x, y) = win::cursor();
            // Lets the user reach the Stop button.
            if win::point_is_ours(x, y) {
                win::release_all();
                next = Instant::now();
                nap(stop, 50);
                continue;
            }
            match c.kind {
                ClickKind::Hold => {
                    win::button(c.button, true);
                    self.clicks.fetch_add(1, Relaxed);
                    while !stop.load(Relaxed) && !win::point_is_ours(win::cursor().0, win::cursor().1) {
                        nap(stop, 20);
                    }
                    win::button(c.button, false);
                    continue;
                }
                ClickKind::Single => self.click(c.button, press),
                ClickKind::Double => {
                    self.click(c.button, press);
                    nap(stop, press);
                    self.click(c.button, press);
                }
            }
            if c.count > 0 {
                left -= 1;
            }
            next += Duration::from_millis(c.interval_ms.max(1) as u64);
            let now = Instant::now();
            if next < now {
                next = now;
            } else {
                nap(stop, (next - now).as_millis() as u64);
            }
        }
    }

    fn run_keys(&self, cfg: &Config, stop: &AtomicBool) {
        let keys: Vec<&KeyItem> = cfg.setup().keys.iter().filter(|k| k.enabled).collect();
        let mut due: Vec<Instant> = vec![Instant::now(); keys.len()];
        let mut holding = false;
        while !stop.load(Relaxed) {
            // Never type into our own menu.
            if win::is_ours(win::foreground()) {
                if holding {
                    keys.iter().filter(|k| k.hold).for_each(|k| win::key(k.vk, false));
                    holding = false;
                }
                nap(stop, 50);
                continue;
            }
            if !holding {
                keys.iter().filter(|k| k.hold).for_each(|k| win::key(k.vk, true));
                holding = true;
            }
            for (k, d) in keys.iter().zip(due.iter_mut()).filter(|(k, _)| !k.hold) {
                if Instant::now() >= *d {
                    self.tap(k.vk);
                    *d = Instant::now() + Duration::from_millis(k.interval_ms.max(10) as u64);
                }
            }
            nap(stop, 5);
        }
        keys.iter().filter(|k| k.hold).for_each(|k| win::key(k.vk, false));
    }

    fn tap(&self, vk: u16) {
        win::key(vk, true);
        std::thread::sleep(Duration::from_millis(30));
        win::key(vk, false);
    }

    fn run_macro(&self, cfg: &Config, stop: &AtomicBool) {
        if let Some(m) = cfg.macros.iter().find(|m| Some(m.id) == cfg.chosen_macro) {
            self.play(cfg, m, stop);
        }
    }

    /// How far the game has moved since the macro was made.
    fn shift_of(&self, m: &Macro, follow: bool) -> (i32, i32) {
        match (follow, m.origin, win::client_rect(self.game.load(Relaxed))) {
            (true, Some((ox, oy)), Some(r)) => (r.x - ox, r.y - oy),
            _ => (0, 0),
        }
    }

    fn play(&self, cfg: &Config, m: &Macro, stop: &AtomicBool) {
        let mut held: Vec<Raw> = Vec::new();
        let mut round = 0;
        while !stop.load(Relaxed) && (m.repeat == 0 || round < m.repeat) {
            if !self.play_once(cfg, m, stop, &mut held) {
                break;
            }
            round += 1;
            // A macro without waits must not spin.
            nap(stop, 10);
        }
        // Only what this macro still holds: others may be playing too.
        for h in held {
            match h {
                Raw::Key(vk, _) => win::key(vk, false),
                Raw::Button(b, ..) => win::button(b, false),
                _ => {}
            }
        }
    }

    /// False when stopped, by the user or by a step.
    fn play_once(&self, cfg: &Config, m: &Macro, stop: &AtomicBool, held: &mut Vec<Raw>) -> bool {
        let (sx, sy) = self.shift_of(m, cfg.settings.follow_window);
        let speed = m.speed.clamp(10, 1000) as f64 / 100.0;
        // Counted from the start, so small delays never add up.
        let mut next = Instant::now();
        for s in &m.steps {
            if stop.load(Relaxed) {
                return false;
            }
            match s {
                Act::Wait { ms, max } => {
                    let ms = if max > ms { ms + random(max - ms + 1) } else { *ms };
                    next += Duration::from_secs_f64(ms as f64 / 1000.0 / speed);
                    let left = next.saturating_duration_since(Instant::now());
                    if !nap(stop, left.as_millis() as u64) {
                        return false;
                    }
                }
                Act::Move { x, y, add: true } => win::move_by(*x, *y),
                Act::Move { x, y, add: false } => win::move_to(x + sx, y + sy),
                Act::Click { button, how, at, x, y } => {
                    match at {
                        At::Here => {}
                        At::Pos => win::move_for_game(x + sx, y + sy),
                        At::Add => win::move_by(*x, *y),
                    }
                    if *how != How::Up {
                        win::button(*button, true);
                        held.push(Raw::Button(*button, true, 0, 0));
                        self.clicks.fetch_add(1, Relaxed);
                    }
                    if *how == How::Press {
                        // A wait that follows counts from the release.
                        next += Duration::from_millis(20);
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    if *how != How::Down {
                        win::button(*button, false);
                        held.retain(|h| !matches!(h, Raw::Button(b, ..) if b == button));
                    }
                }
                Act::Wheel { delta } => win::wheel(*delta),
                Act::Key { vk, how } => {
                    if *how != How::Up {
                        win::key(*vk, true);
                        held.push(Raw::Key(*vk, true));
                    }
                    if *how == How::Press {
                        // A wait that follows counts from the release.
                        next += Duration::from_millis(30);
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    if *how != How::Down {
                        win::key(*vk, false);
                        held.retain(|h| !matches!(h, Raw::Key(k, _) if k == vk));
                    }
                }
                Act::Text { text, instant } => {
                    for c in text.chars() {
                        win::type_char(c);
                        if stop.load(Relaxed) || (!instant && !nap(stop, 12)) {
                            return false;
                        }
                    }
                    next = Instant::now();
                }
                Act::Find { target, click, timeout_s, stop: must } => {
                    if !self.find_step(cfg, *target, *click, *timeout_s, stop) && (*must || stop.load(Relaxed)) {
                        if *must && !stop.load(Relaxed) {
                            self.say(format!("{} stopped: object not found", m.name));
                        }
                        return false;
                    }
                    next = Instant::now();
                }
                Act::Window { title, focus, timeout_s } => {
                    let end = Instant::now() + Duration::from_secs(*timeout_s as u64);
                    let found = loop {
                        if let Some(h) = win::window_containing(title) {
                            break Some(h);
                        }
                        if Instant::now() >= end || !nap(stop, 100) {
                            break None;
                        }
                    };
                    let Some(h) = found else {
                        if !stop.load(Relaxed) {
                            self.say(format!("{} stopped: no window called \"{title}\"", m.name));
                        }
                        return false;
                    };
                    if *focus {
                        win::bring_to_front(h);
                        nap(stop, 80);
                    }
                    next = Instant::now();
                }
            }
        }
        true
    }

    /// Looks for one of the Screen hunter's targets in the front window.
    fn find_step(&self, cfg: &Config, id: u64, click: bool, timeout_s: u32, stop: &AtomicBool) -> bool {
        let all = cfg.games.iter().map(|g| &g.setup).chain(Some(&cfg.general));
        let Some(t) = all.flat_map(|s| &s.hunter.targets).find(|t| t.id == id) else { return false };
        let s = Seeker { t, image: compile(t) };
        let end = Instant::now() + Duration::from_secs(timeout_s as u64);
        loop {
            let area = self.search_rect(&cfg.setup().hunter, false);
            let hit = area.and_then(|a| {
                let f = win::capture(a)?;
                s.find(&f, None, 0.0).into_iter().map(|h| on_screen(h, a)).find(|h| !win::point_is_ours(h.point.0, h.point.1))
            });
            if let Some(h) = hit {
                self.found.fetch_add(1, Relaxed);
                win::move_for_game(h.point.0, h.point.1);
                if click && nap(stop, 25) {
                    self.click(t.button, 20);
                }
                return true;
            }
            if Instant::now() >= end || !nap(stop, 60) {
                return false;
            }
        }
    }

    // ---- recording ----

    pub fn start_recording(&self, into: Option<u64>) {
        if self.any_running() || self.picking.load(Relaxed) || self.recording.swap(true, Relaxed) {
            return;
        }
        self.arm(false);
        *self.record_into.lock() = into;
        self.record.lock().clear();
        self.hide_menu();
        let key = self.cfg.lock().settings.key_record;
        overlay::live(Live {
            screen: win::monitor_rect(self.game.load(Relaxed)),
            pill: Some(format!("Recording, {} finishes", key_name(key))),
            tags: Vec::new(),
        });
        hooks::RECORDING.store(true, Relaxed);
        self.repaint();
    }

    pub fn stop_recording(&self) {
        if !self.recording.load(Relaxed) {
            return;
        }
        hooks::RECORDING.store(false, Relaxed);
        self.recording.store(false, Relaxed);
        overlay::live(Live::default());
        let raw = std::mem::take(&mut *self.record.lock());
        let origin = win::client_rect(self.game.load(Relaxed)).map(|r| (r.x, r.y));
        let mut c = self.cfg.lock();
        let steps = to_steps(&raw, &c.settings);
        let into = self.record_into.lock().take();
        if steps.is_empty() {
            drop(c);
            self.say("Nothing was recorded");
        } else {
            let n = steps.len();
            let old = into.and_then(|id| c.macros.iter().position(|m| m.id == id));
            let i = old.unwrap_or_else(|| {
                let name = c.free_macro_name();
                c.macros.push(Macro::new(name));
                c.macros.len() - 1
            });
            let m = &mut c.macros[i];
            if m.steps.is_empty() {
                m.origin = origin;
            }
            // Added to an older part: move the new positions to match it.
            let (dx, dy) = match (m.origin, origin) {
                (Some(a), Some(b)) => (a.0 - b.0, a.1 - b.1),
                _ => (0, 0),
            };
            m.steps.extend(steps.into_iter().map(|mut s| {
                if let Act::Move { x, y, add: false } | Act::Click { at: At::Pos, x, y, .. } = &mut s {
                    (*x, *y) = (*x + dx, *y + dy);
                }
                s
            }));
            let (id, text) = (m.id, format!("Recorded {n} actions into {}", m.name));
            c.chosen_macro = Some(id);
            drop(c);
            self.last_tool.store(Tool::Macro as u8, Relaxed);
            self.dirty.store(true, Relaxed);
            self.say(text);
        }
        self.show_menu();
    }

    // ---- picking on the screen ----

    pub fn pick(self: &Arc<App>, p: Pick) {
        if self.any_running() || self.recording.load(Relaxed) || self.picking.swap(true, Relaxed) {
            return;
        }
        let app = self.clone();
        std::thread::spawn(move || {
            app.hide_menu();
            // Give the game time to come back and draw itself.
            std::thread::sleep(Duration::from_millis(260));
            app.do_pick(p);
            app.picking.store(false, Relaxed);
            app.show_menu();
        });
    }

    fn do_pick(&self, p: Pick) {
        let game = self.game.load(Relaxed);
        let screen = win::monitor_rect(game);
        let Some(frame) = win::capture(screen) else {
            self.say("Windows did not allow a screenshot");
            return;
        };
        let show = |mode, hint: &str| overlay::freeze(screen, frame.clone(), mode, hint);
        match p {
            Pick::AddImage => {
                let Outcome::Box(r) = show(Mode::Box, "Drag a box around the object. Esc cancels.") else { return };
                let part = frame.crop(r.offset(-screen.x, -screen.y));
                let id = self.cfg.lock().setup_mut().hunter.add(Look::from_frame(&part));
                self.dirty.store(true, Relaxed);
                self.results(screen, &frame, Some(id));
            }
            Pick::AddColor => {
                let Outcome::Color(c, _) = show(Mode::Color, "Click the color to look for. Esc cancels.") else { return };
                let id = self.cfg.lock().setup_mut().hunter.add(Look::Color(c));
                self.dirty.store(true, Relaxed);
                self.results(screen, &frame, Some(id));
            }
            Pick::Area => {
                let Outcome::Box(r) = show(Mode::Box, "Drag a box around the part to search. Esc cancels.") else { return };
                let area = win::client_rect(game).and_then(|w| Area::from_rect(r, w));
                if area.is_none() {
                    self.say("Draw the area inside the game window");
                    return;
                }
                self.cfg.lock().setup_mut().hunter.area = area;
                self.dirty.store(true, Relaxed);
            }
            Pick::ClickPoint => {
                let Outcome::Point(x, y) = show(Mode::Point, "Click the spot to use. Esc cancels.") else { return };
                self.cfg.lock().setup_mut().clicker.point = Some((x, y));
                self.dirty.store(true, Relaxed);
            }
            Pick::Test => self.results(screen, &frame, None),
            Pick::StepPos(id, i) => {
                let Outcome::Point(px, py) = show(Mode::Point, "Click the position to use. Esc cancels.") else { return };
                let mut c = self.cfg.lock();
                let follow = c.settings.follow_window;
                let Some(m) = c.macros.iter_mut().find(|m| m.id == id) else { return };
                // The first position decides which window corner the macro counts from.
                if m.origin.is_none() && !m.steps.iter().enumerate().any(|(j, s)| j != i && has_position(s)) {
                    m.origin = win::client_rect(game).map(|r| (r.x, r.y));
                }
                let (dx, dy) = self.shift_of(m, follow);
                if let Some(Act::Move { x, y, .. } | Act::Click { x, y, .. }) = m.steps.get_mut(i) {
                    (*x, *y) = (px - dx, py - dy);
                }
                self.dirty.store(true, Relaxed);
            }
            Pick::Pixel(id) => {
                let Outcome::Color(c, (px, py)) = show(Mode::Color, "Click the pixel to watch. Esc cancels.") else { return };
                if let Some(m) = self.cfg.lock().macros.iter_mut().find(|m| m.id == id)
                    && let Trigger::Pixel { x, y, color, .. } = &mut m.trigger
                {
                    // Read again from the picture: the picker shows an average of nine pixels.
                    let exact = frame.rgb((px - screen.x) as usize, (py - screen.y) as usize);
                    (*x, *y, *color) = (px, py, exact);
                    let _ = c;
                }
                self.dirty.store(true, Relaxed);
            }
        }
    }

    /// Shows what the hunter sees in a picture that was already taken.
    fn results(&self, screen: Rect, frame: &finder::Frame, only: Option<u64>) {
        let hunter = self.cfg.lock().setup().hunter.clone();
        let within = win::client_rect(self.game.load(Relaxed)).unwrap_or(screen);
        let area = hunter.area.map(|a| a.to_rect(within)).unwrap_or(within).intersect(&screen);
        let part = frame.crop(area.offset(-screen.x, -screen.y));
        let mut tags = Vec::new();
        for t in hunter.targets.iter().filter(|t| if only.is_some() { only == Some(t.id) } else { t.enabled }) {
            for h in (Seeker { t, image: compile(t) }).find(&part, None, 0.0) {
                tags.push(tag(t, &h, area));
            }
        }
        let n = tags.len();
        let hint = match n {
            0 => "Nothing found. Try a lower similarity or a tighter box. Click to go back.".to_string(),
            1 => "Found 1 match. Click to go back.".to_string(),
            n => format!("Found {n} matches. Click to go back."),
        };
        overlay::freeze(screen, frame.clone(), Mode::Results(tags), &hint);
        self.say(match n {
            0 => "Nothing found on screen".to_string(),
            1 => "Found 1 match on screen".to_string(),
            n => format!("Found {n} matches on screen"),
        });
    }

    // ---- the hunter ----

    fn search_rect(&self, h: &Hunter, whole: bool) -> Option<Rect> {
        let f = win::foreground();
        if win::is_ours(f) || win::is_shell(f) {
            return None;
        }
        let w = win::client_rect(f)?;
        Some(match h.area {
            Some(a) if !whole => a.to_rect(w),
            _ => w,
        })
    }

    fn hunt_note(&self, s: &str) {
        let mut h = self.hunting.lock();
        if *h != s {
            *h = s.to_string();
            drop(h);
            self.repaint();
        }
    }

    fn run_hunter(&self, cfg: &Config, stop: &AtomicBool) {
        let h = &cfg.setup().hunter;
        let seekers: Vec<Seeker> =
            h.targets.iter().filter(|t| t.enabled).map(|t| Seeker { t, image: compile(t) }).collect();
        // Places to leave alone for a while, in screen pixels.
        let mut skip: Vec<(Rect, Instant)> = Vec::new();
        let mut last_seen = Instant::now();
        let mut walked = false;
        while !stop.load(Relaxed) {
            let Some(area) = self.search_rect(h, walked) else {
                self.hunt_note("Waiting for the game window");
                last_seen = Instant::now();
                nap(stop, 100);
                continue;
            };
            let Some(frame) = win::capture(area) else {
                nap(stop, 100);
                continue;
            };
            skip.retain(|(_, until)| *until > Instant::now());
            let mut tags = Vec::new();
            let mut chosen = None;
            for s in &seekers {
                let hits = s.find(&frame, None, 0.0);
                tags.extend(hits.iter().map(|x| tag(s.t, x, area)));
                chosen = hits
                    .into_iter()
                    .map(|x| on_screen(x, area))
                    .find(|x| {
                        !skip.iter().any(|(r, _)| r.contains(x.point.0, x.point.1))
                            && !win::point_is_ours(x.point.0, x.point.1)
                    })
                    .map(|x| (s, x));
                if chosen.is_some() {
                    break;
                }
            }
            if cfg.settings.show_boxes {
                self.show_status(cfg, tags);
            }
            if let Some((s, hit)) = chosen {
                self.found.fetch_add(1, Relaxed);
                self.hunt_note(&format!("Found {}", s.t.name));
                let (skip_for, did_walk) = self.handle(cfg, h, s, hit, stop);
                walked = did_walk;
                if let Some(secs) = skip_for {
                    skip.push((hit.rect, Instant::now() + Duration::from_secs(secs)));
                }
                last_seen = Instant::now();
                continue;
            }
            self.hunt_note("Looking");
            if last_seen.elapsed() >= Duration::from_secs(h.fallback_after_s.max(1) as u64) {
                match h.fallback {
                    Fallback::Wait => {}
                    Fallback::Turn => self.turn_camera(area, stop),
                    Fallback::Key => self.tap(h.fallback_key),
                    Fallback::Stop => {
                        self.say("Stopped: nothing left to find");
                        return;
                    }
                }
                last_seen = Instant::now();
            }
            nap(stop, 60);
        }
    }

    /// Acts on one object. Returns how long to leave that place alone, and
    /// whether the character moved.
    fn handle(&self, cfg: &Config, h: &Hunter, s: &Seeker, hit: Hit, stop: &AtomicBool) -> (Option<u64>, bool) {
        let t = s.t;
        if t.when_found == WhenFound::Macro {
            return (self.found_macro(cfg, t, hit.point, stop), false);
        }
        win::move_for_game(hit.point.0, hit.point.1);
        if !nap(stop, 25) {
            return (None, false);
        }
        match t.when_found {
            WhenFound::Once => self.click(t.button, 20),
            WhenFound::Double => {
                self.click(t.button, 20);
                nap(stop, 60);
                self.click(t.button, 20);
            }
            WhenFound::PressKey => self.tap(t.key),
            WhenFound::Point | WhenFound::Macro => {}
            WhenFound::UntilGone => return self.until_gone(cfg, h, s, hit, stop),
        }
        nap(stop, t.interval_ms as u64);
        // Once means once: move on to the others before coming back.
        (Some(5), false)
    }

    /// Plays the macro of a target. It plays again if the object is still there after the wait.
    fn found_macro(&self, cfg: &Config, t: &Target, at: (i32, i32), stop: &AtomicBool) -> Option<u64> {
        let Some(m) = cfg.macros.iter().find(|m| Some(m.id) == t.macro_id && !m.steps.is_empty()) else {
            self.say(format!("Choose a macro with actions for {}", t.name));
            return Some(5);
        };
        if t.aim {
            win::move_for_game(at.0, at.1);
            nap(stop, 25);
        }
        // One that plays until stopped would end the hunt.
        let m = Macro { repeat: m.repeat.max(1), ..m.clone() };
        self.hunt_note(&format!("Playing {}", m.name));
        self.play(cfg, &m, stop);
        nap(stop, t.interval_ms as u64);
        None
    }

    fn until_gone(&self, cfg: &Config, h: &Hunter, s: &Seeker, hit: Hit, stop: &AtomicBool) -> (Option<u64>, bool) {
        let t = s.t;
        let begin = Instant::now();
        let give_up = Duration::from_secs(t.give_up_s.max(1) as u64);
        let mut hit = hit;
        let mut missing = 0;
        let mut looked = Instant::now();
        let mut walked_at = Instant::now();
        let mut walked = false;
        loop {
            if stop.load(Relaxed) || self.search_rect(h, true).is_none() {
                return (None, walked);
            }
            if win::point_is_ours(hit.point.0, hit.point.1) {
                return (Some(2), walked);
            }
            if missing == 0 {
                if win::cursor() != hit.point {
                    win::move_for_game(hit.point.0, hit.point.1);
                }
                self.click(t.button, (t.interval_ms as u64 / 3).clamp(1, 20));
            }
            if !nap(stop, t.interval_ms.max(10) as u64) {
                return (None, walked);
            }
            if looked.elapsed() < Duration::from_millis(120) && missing == 0 {
                continue;
            }
            looked = Instant::now();
            let Some(whole) = self.search_rect(h, true) else { return (None, walked) };
            let near = hit.rect.grow(0.45).intersect(&whole);
            // Hit effects change how it looks, so it counts as gone only when clearly different.
            let again = win::capture(near).and_then(|f| s.find(&f, Some(finder::NEAR_SIZES), 0.08).into_iter().next());
            match again {
                Some(x) => {
                    hit = on_screen(x, near);
                    missing = 0;
                    if cfg.settings.show_boxes {
                        self.show_status(cfg, vec![tag(t, &x, near)]);
                    }
                }
                None => {
                    missing += 1;
                    if missing >= 2 {
                        return (None, walked);
                    }
                    continue;
                }
            }
            if begin.elapsed() >= give_up {
                return (Some(15), walked);
            }
            if t.move_closer && begin.elapsed() > give_up / 4 && walked_at.elapsed() > Duration::from_millis(1200) {
                self.walk_towards(hit.point, whole, stop);
                walked = true;
                walked_at = Instant::now();
                // Everything shifted: find it again anywhere in the window.
                let found = win::capture(whole).and_then(|f| s.find(&f, None, 0.0).into_iter().next());
                match found {
                    Some(x) => hit = on_screen(x, whole),
                    None => return (None, true),
                }
            }
        }
    }

    /// Holds W, plus A or D when the object is off to one side.
    fn walk_towards(&self, p: (i32, i32), window: Rect, stop: &AtomicBool) {
        let off = (p.0 - window.center().0) as f32 / window.w as f32;
        let side = if off < -0.12 {
            Some(0x41)
        } else if off > 0.12 {
            Some(0x44)
        } else {
            None
        };
        win::key(0x57, true);
        if let Some(k) = side {
            win::key(k, true);
        }
        nap(stop, 350);
        win::key(0x57, false);
        if let Some(k) = side {
            win::key(k, false);
        }
        nap(stop, 120);
    }

    /// Drags with the right mouse button, the usual way to look around.
    fn turn_camera(&self, area: Rect, stop: &AtomicBool) {
        let (x, y) = area.center();
        if win::point_is_ours(x, y) {
            return;
        }
        win::move_for_game(x, y);
        win::button(Button::Right, true);
        for _ in 0..20 {
            win::move_by(12, 0);
            if !nap(stop, 8) {
                break;
            }
        }
        win::button(Button::Right, false);
        nap(stop, 150);
    }
}

fn tag(t: &Target, h: &Hit, area: Rect) -> Tag {
    let h = on_screen(*h, area);
    Tag { rect: h.rect, point: Some(h.point), label: format!("{} {:.0}%", t.name, h.score * 100.0) }
}

fn on_screen(mut h: Hit, area: Rect) -> Hit {
    h.rect = h.rect.offset(area.x, area.y);
    h.point = (h.point.0 + area.x, h.point.1 + area.y);
    h
}

fn compile(t: &Target) -> Option<Template> {
    t.look.frame().and_then(|f| Template::new(&f))
}

/// A target that is ready to be looked for.
struct Seeker<'a> {
    t: &'a Target,
    image: Option<Template>,
}

impl Seeker<'_> {
    /// `slack` lowers the similarity a little, for keeping hold of a known object.
    fn find(&self, f: &finder::Frame, sizes: Option<&[f32]>, slack: f32) -> Vec<Hit> {
        let min = self.t.similarity as f32 / 100.0 - slack;
        match (&self.t.look, &self.image) {
            (Look::Color(c), _) => finder::find_color(f, *c, min + slack * 0.6, self.t.min_size as i32, 20),
            (_, Some(t)) => {
                let all = if self.t.other_sizes { finder::ALL_SIZES } else { finder::SAME_SIZE };
                finder::find_image(f, t, sizes.unwrap_or(all), min, 20)
            }
            _ => Vec::new(),
        }
    }
}

fn has_position(a: &Act) -> bool {
    matches!(a, Act::Move { add: false, .. } | Act::Click { at: At::Pos, .. })
}

/// Any number below `n`; good enough for varying a wait.
fn random(n: u32) -> u32 {
    use std::hash::{BuildHasher, Hasher};
    (std::collections::hash_map::RandomState::new().build_hasher().finish() % n.max(1) as u64) as u32
}

/// Turns what was recorded into actions, and drops releases whose press came
/// before the recording (such as letting go of the button that started it).
fn to_steps(raw: &[(Instant, Raw)], s: &Settings) -> Vec<Act> {
    let how = |down| if down { How::Down } else { How::Up };
    let mut held: Vec<Raw> = Vec::new();
    let mut out = Vec::new();
    let mut last = raw.first().map(|r| r.0);
    let mut at: Option<(i32, i32)> = None;
    for &(t, r) in raw {
        // How far the mouse went since the last recorded position.
        let mut travelled = |x: i32, y: i32| {
            let (ox, oy) = at.replace((x, y)).unwrap_or((x, y));
            (x - ox, y - oy)
        };
        let keep = match r {
            Raw::Move(..) => s.record_moves,
            Raw::Button(..) | Raw::Wheel(_) => s.record_buttons,
            Raw::Key(..) => s.record_keys,
        };
        if !keep {
            continue;
        }
        match r {
            Raw::Button(_, true, ..) | Raw::Key(_, true) => held.push(r),
            Raw::Button(..) | Raw::Key(..) => {
                let same = |h: &Raw| match (*h, r) {
                    (Raw::Key(a, _), Raw::Key(b, _)) => a == b,
                    (Raw::Button(a, ..), Raw::Button(b, ..)) => a == b,
                    _ => false,
                };
                let Some(i) = held.iter().position(same) else { continue };
                held.remove(i);
            }
            _ => {}
        }
        let act = match r {
            Raw::Move(x, y) if s.record_relative => match travelled(x, y) {
                (0, 0) => continue,
                (x, y) => Act::Move { x, y, add: true },
            },
            Raw::Move(x, y) => Act::Move { x, y, add: false },
            Raw::Button(button, down, x, y) if s.record_relative => {
                let (x, y) = travelled(x, y);
                Act::Click { button, how: how(down), at: if (x, y) == (0, 0) { At::Here } else { At::Add }, x, y }
            }
            Raw::Button(button, down, x, y) => Act::Click { button, how: how(down), at: At::Pos, x, y },
            Raw::Wheel(delta) => Act::Wheel { delta },
            Raw::Key(vk, down) => Act::Key { vk, how: how(down) },
        };
        let wait = last.map(|l| t.duration_since(l).as_millis() as u32).unwrap_or(0);
        last = Some(t);
        if s.record_delays && wait > 0 {
            out.push(Act::Wait { ms: wait, max: 0 });
        }
        out.push(act);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(app: &Arc<App>, vk: u16) {
        app.on_trigger_key(vk, true);
        app.on_trigger_key(vk, false);
    }

    fn wait(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    /// One test, because what is sent goes into one shared list.
    #[test]
    fn triggers_and_actions() {
        use crate::win::sent;
        let key = |vk| Act::Key { vk, how: How::Press };
        let pause = |ms| Act::Wait { ms, max: 0 };
        let on = |vk, when, shift| Trigger::Key { vk, ctrl: false, shift, alt: false, when };
        let mk = |id, steps: Vec<Act>, trigger| Macro { id, steps, trigger, ..Macro::new(format!("m{id}")) };
        let click = |at, x, y| Act::Click { button: Button::Right, how: How::Press, at, x, y };
        let hidden = Act::Window { title: "no window has this title 7731".into(), focus: true, timeout_s: 0 };
        let missing = |stop| Act::Find { target: 1, click: true, timeout_s: 0, stop };
        let mut cfg = Config::default();
        cfg.settings.show_status = false;
        cfg.macros = vec![
            Macro { repeat: 3, ..mk(1, vec![key(65)], on(0x7C, When::Pressed, false)) },
            mk(2, vec![key(66), pause(20)], on(0x7D, When::Hold, false)),
            mk(3, vec![key(67), pause(20)], on(0x7E, When::Toggle, false)),
            mk(4, vec![Act::Text { text: "a é".into(), instant: true }], on(0x7F, When::Pressed, true)),
            mk(
                5,
                vec![
                    click(At::Here, 9, 9),
                    click(At::Pos, 30, 40),
                    click(At::Add, 5, -5),
                    Act::Move { x: -7, y: 8, add: true },
                    Act::Wheel { delta: -240 },
                    missing(false),
                    key(68),
                    missing(true),
                    key(69),
                ],
                on(5, When::Pressed, false),
            ),
            mk(6, vec![Act::Key { vk: 70, how: How::Down }, pause(60_000)], on(0x80, When::Pressed, false)),
            mk(7, vec![hidden, key(71)], on(0x81, When::Pressed, false)),
            // Tolerance 255 matches whatever is on the screen.
            Macro { enabled: false, ..mk(8, vec![key(72), pause(20)], Trigger::Pixel { x: 5, y: 5, color: [0; 3], matches: true, tolerance: 255 }) },
        ];
        let app = App::new(cfg);

        press(&app, 0x7C);
        wait(80);
        assert!(sent::take().is_empty(), "macros are off");
        app.arm(true);

        press(&app, 0x7C);
        wait(300);
        assert_eq!(sent::take(), ["65 down", "65 up"].repeat(3));

        app.on_trigger_key(0x7D, true);
        wait(400);
        app.on_trigger_key(0x7D, false);
        wait(100);
        let n = sent::take().len();
        assert!((10..=16).contains(&n) && n % 2 == 0, "held: {n}");
        wait(150);
        assert!(sent::take().is_empty(), "ends when let go");

        press(&app, 0x7E);
        wait(300);
        assert!(sent::take().len() >= 6);
        press(&app, 0x7E);
        wait(100);
        sent::take();
        wait(150);
        assert!(sent::take().is_empty(), "second press ends it");

        press(&app, 0x7F);
        wait(100);
        assert!(sent::take().is_empty(), "needs Shift");
        sent::DOWN.lock().push(0x10);
        press(&app, 0x7F);
        wait(150);
        sent::DOWN.lock().clear();
        assert_eq!(sent::take(), ["type a", "type  ", "type é"]);

        press(&app, 5);
        wait(400);
        let want = "Right down,Right up,to 30,40,by 1,0,by -1,0,Right down,Right up,by 5,-5,Right down,Right up,by -7,8,wheel -240,68 down,68 up";
        assert_eq!(sent::take().join(","), want);
        assert!(app.note.lock().as_ref().is_some_and(|n| n.0.contains("object not found")));

        press(&app, 0x81);
        wait(100);
        assert!(sent::take().is_empty(), "no such window");

        // Turning a macro off ends it too.
        app.cfg.lock().macros[7].enabled = true;
        app.watch_pixels();
        wait(200);
        assert!(sent::take().len() >= 4, "color trigger");
        app.cfg.lock().macros[7].enabled = false;
        app.watch_pixels();
        wait(100);
        sent::take();
        wait(150);
        assert!(sent::take().is_empty());

        // The Screen hunter plays the macro of what it found, even one without an end.
        let mut t = Target::new("rock".into(), Look::Color([1, 2, 3]));
        (t.when_found, t.macro_id, t.interval_ms) = (WhenFound::Macro, Some(9), 10);
        let mut c = app.cfg.lock().clone();
        c.macros.push(Macro { repeat: 0, ..mk(9, vec![key(75), click(At::Here, 0, 0)], Trigger::None) });
        let no = AtomicBool::new(false);
        assert_eq!(app.found_macro(&c, &t, (50, 60), &no), None);
        assert_eq!(sent::take().join(","), "to 50,60,by 1,0,by -1,0,75 down,75 up,Right down,Right up");
        t.aim = false;
        app.found_macro(&c, &t, (50, 60), &no);
        assert_eq!(sent::take()[0], "75 down");
        t.macro_id = Some(12345);
        assert_eq!(app.found_macro(&c, &t, (50, 60), &no), Some(5));
        assert!(sent::take().is_empty(), "deleted macro");

        press(&app, 0x80);
        wait(100);
        assert_eq!(sent::take(), ["70 down"]);
        app.stop_all();
        wait(150);
        assert!(sent::take().contains(&"70 up".to_string()), "nothing stays held");
        assert!(!app.any_running() && !app.armed.load(Relaxed));
        press(&app, 0x7C);
        wait(80);
        assert!(sent::take().is_empty(), "stopped");
    }

    #[test]
    fn recording_becomes_steps() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let raw = [
            (at(0), Raw::Button(Button::Left, false, 1, 1)),
            (at(50), Raw::Key(65, true)),
            (at(80), Raw::Move(5, 5)),
            (at(110), Raw::Move(9, 3)),
            (at(150), Raw::Key(65, false)),
        ];
        let all = Settings::default();
        let waits = |s: &Settings| to_steps(&raw, s).iter().map(wait_of).filter(|w| *w > 0).collect::<Vec<_>>();
        assert_eq!(waits(&all), [50, 30, 30, 40]);
        assert_eq!(waits(&Settings { record_moves: false, ..all.clone() }), [50, 100]);
        assert_eq!(to_steps(&raw, &Settings { record_delays: false, record_keys: false, ..all.clone() }).len(), 2);
        let rel = to_steps(&raw, &Settings { record_relative: true, record_delays: false, record_keys: false, ..all });
        assert_eq!(rel, [Act::Move { x: 4, y: -2, add: true }]);
    }

    #[test]
    fn a_key_cannot_do_two_jobs() {
        let app = App::new(Config::default());
        app.choose_key(KeySlot::Fallback);
        app.key_chosen(0x79);
        assert_eq!(app.cfg.lock().setup().hunter.fallback_key, 0x57);
        app.choose_key(KeySlot::Stop);
        app.key_chosen(0x77);
        assert_eq!(app.cfg.lock().settings.key_stop, 0x77);
        assert_eq!(hooks::KEY_STOP.load(Relaxed), 0x77);
    }
}
