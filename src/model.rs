//! Everything the user can set up, and how it is saved.

use crate::finder::{Frame, Rect};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClickKind {
    #[default]
    Single,
    Double,
    Hold,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Clicker {
    pub interval_ms: u32,
    pub button: Button,
    pub kind: ClickKind,
    /// `None` clicks wherever the mouse is.
    pub point: Option<(i32, i32)>,
    /// 0 means until stopped.
    pub count: u32,
}

impl Default for Clicker {
    fn default() -> Self {
        Self { interval_ms: 100, button: Button::Left, kind: ClickKind::Single, point: None, count: 0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyItem {
    pub id: u64,
    pub vk: u16,
    pub enabled: bool,
    pub hold: bool,
    pub interval_ms: u32,
}

impl Default for KeyItem {
    fn default() -> Self {
        Self { id: new_id(), vk: 0x45, enabled: true, hold: false, interval_ms: 500 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WhenFound {
    #[default]
    UntilGone,
    Once,
    Double,
    PressKey,
    Point,
    Macro,
}

impl WhenFound {
    pub const ALL: [WhenFound; 6] = [
        WhenFound::UntilGone,
        WhenFound::Once,
        WhenFound::Double,
        WhenFound::PressKey,
        WhenFound::Macro,
        WhenFound::Point,
    ];
    pub fn label(self) -> &'static str {
        match self {
            WhenFound::UntilGone => "Click until it's gone",
            WhenFound::Once => "Click once",
            WhenFound::Double => "Double-click",
            WhenFound::PressKey => "Press a key",
            WhenFound::Point => "Only point at it",
            WhenFound::Macro => "Play a macro",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Look {
    /// A PNG, base64 encoded.
    Image(String),
    Color([u8; 3]),
}

impl Look {
    pub fn from_frame(f: &Frame) -> Look {
        Look::Image(base64::engine::general_purpose::STANDARD.encode(f.to_png()))
    }
    pub fn frame(&self) -> Option<Frame> {
        let Look::Image(s) = self else { return None };
        let bytes = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
        Some(Frame::from_image(&image::load_from_memory(&bytes).ok()?))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Target {
    #[serde(default = "new_id")]
    pub id: u64,
    pub name: String,
    pub look: Look,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub when_found: WhenFound,
    pub similarity: u32,
    #[serde(default)]
    pub button: Button,
    pub interval_ms: u32,
    pub give_up_s: u32,
    #[serde(default)]
    pub move_closer: bool,
    #[serde(default = "yes")]
    pub other_sizes: bool,
    /// Used by "Press a key".
    #[serde(default = "key_e")]
    pub key: u16,
    /// Used by "Play a macro".
    #[serde(default)]
    pub macro_id: Option<u64>,
    /// Put the mouse on the object before the macro plays.
    #[serde(default = "yes")]
    pub aim: bool,
    /// Colour patches smaller than this are ignored, in pixels.
    #[serde(default = "min_size")]
    pub min_size: u32,
}

fn yes() -> bool {
    true
}
fn key_e() -> u16 {
    0x45
}
fn min_size() -> u32 {
    12
}

impl Target {
    pub fn new(name: String, look: Look) -> Target {
        let similarity = if matches!(look, Look::Color(_)) { 92 } else { 80 };
        Target {
            id: new_id(),
            name,
            look,
            enabled: true,
            when_found: WhenFound::UntilGone,
            similarity,
            button: Button::Left,
            interval_ms: 100,
            give_up_s: 10,
            move_closer: false,
            other_sizes: true,
            key: key_e(),
            macro_id: None,
            aim: true,
            min_size: min_size(),
        }
    }
}

/// Part of a window, as fractions of its size, so it survives resizing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub fn from_rect(r: Rect, window: Rect) -> Option<Area> {
        let r = r.intersect(&window);
        if r.w < 8 || r.h < 8 {
            return None;
        }
        let (w, h) = (window.w as f32, window.h as f32);
        Some(Area {
            x: (r.x - window.x) as f32 / w,
            y: (r.y - window.y) as f32 / h,
            w: r.w as f32 / w,
            h: r.h as f32 / h,
        })
    }
    pub fn to_rect(self, window: Rect) -> Rect {
        let (w, h) = (window.w as f32, window.h as f32);
        Rect::new(
            window.x + (self.x * w).round() as i32,
            window.y + (self.y * h).round() as i32,
            (self.w * w).round() as i32,
            (self.h * h).round() as i32,
        )
        .intersect(&window)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Fallback {
    #[default]
    Wait,
    Turn,
    Key,
    Stop,
}

impl Fallback {
    pub const ALL: [Fallback; 4] = [Fallback::Wait, Fallback::Turn, Fallback::Key, Fallback::Stop];
    pub fn label(self) -> &'static str {
        match self {
            Fallback::Wait => "Keep looking",
            Fallback::Turn => "Turn the camera",
            Fallback::Key => "Press a key",
            Fallback::Stop => "Stop",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Hunter {
    pub targets: Vec<Target>,
    pub area: Option<Area>,
    pub fallback: Fallback,
    pub fallback_after_s: u32,
    pub fallback_key: u16,
    pub next_name: u32,
}

impl Default for Hunter {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            area: None,
            fallback: Fallback::Wait,
            fallback_after_s: 3,
            fallback_key: 0x57,
            next_name: 1,
        }
    }
}

impl Hunter {
    pub fn add(&mut self, look: Look) -> u64 {
        let t = Target::new(format!("Target {}", self.next_name), look);
        self.next_name += 1;
        let id = t.id;
        self.targets.push(t);
        id
    }
}

/// What a mouse button or key does in one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum How {
    /// Down and up again.
    #[default]
    Press,
    Down,
    Up,
}

/// Where a click goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum At {
    #[default]
    Here,
    /// Move to a position first.
    Pos,
    /// Move by an amount first.
    Add,
}

/// One action of a macro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Act {
    Move { x: i32, y: i32, #[serde(default)] add: bool },
    Click { button: Button, how: How, at: At, x: i32, y: i32 },
    Wheel { delta: i32 },
    Key { vk: u16, how: How },
    /// Waits `ms`, or a random time up to `max` when that is larger.
    Wait { ms: u32, #[serde(default)] max: u32 },
    /// Types text: all at once, or letter by letter for games that miss fast typing.
    Text { text: String, #[serde(default)] instant: bool },
    /// Looks for a Screen hunter target and moves to it.
    Find { target: u64, click: bool, timeout_s: u32, stop: bool },
    /// Waits for a window whose title contains `title`, optionally bringing it to the front.
    Window { title: String, focus: bool, timeout_s: u32 },
}

/// Macros from version 0.1.0 kept the wait inside every step.
#[derive(Deserialize)]
enum OldAct {
    Move { x: i32, y: i32 },
    Button { button: Button, down: bool, x: i32, y: i32 },
    Wheel { delta: i32 },
    Key { vk: u16, down: bool },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AnyStep {
    Old { wait: u32, act: OldAct },
    New(Act),
}

fn read_steps<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Act>, D::Error> {
    let how = |down| if down { How::Down } else { How::Up };
    let mut out = Vec::new();
    for s in Vec::<AnyStep>::deserialize(d)? {
        match s {
            AnyStep::New(a) => out.push(a),
            AnyStep::Old { wait, act } => {
                if wait > 0 {
                    out.push(Act::Wait { ms: wait, max: 0 });
                }
                out.push(match act {
                    OldAct::Move { x, y } => Act::Move { x, y, add: false },
                    OldAct::Button { button, down, x, y } => Act::Click { button, how: how(down), at: At::Pos, x, y },
                    OldAct::Wheel { delta } => Act::Wheel { delta },
                    OldAct::Key { vk, down } => Act::Key { vk, how: how(down) },
                });
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum When {
    #[default]
    Pressed,
    Hold,
    Toggle,
}

/// What sets a macro off while macros are turned on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Trigger {
    #[default]
    None,
    Key { vk: u16, ctrl: bool, shift: bool, alt: bool, when: When },
    /// Runs for as long as the pixel matches, or does not.
    Pixel { x: i32, y: i32, color: [u8; 3], matches: bool, tolerance: u32 },
}

impl Trigger {
    pub fn label(&self) -> String {
        match *self {
            Trigger::None => "No trigger".into(),
            Trigger::Key { vk: 0, .. } => "No key chosen".into(),
            Trigger::Key { when, .. } => {
                let k = self.keys();
                match when {
                    When::Pressed => format!("Press {k}"),
                    When::Hold => format!("Hold {k}"),
                    When::Toggle => format!("{k} on and off"),
                }
            }
            Trigger::Pixel { x, y, matches, .. } => {
                format!("Color at {x}, {y} {}", if matches { "matches" } else { "changes" })
            }
        }
    }
    pub fn keys(&self) -> String {
        let Trigger::Key { vk, ctrl, shift, alt, .. } = *self else { return String::new() };
        let mut s = String::new();
        for (on, n) in [(ctrl, "Ctrl + "), (shift, "Shift + "), (alt, "Alt + ")] {
            if on {
                s += n;
            }
        }
        s + &key_name(vk)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Macro {
    #[serde(default = "new_id")]
    pub id: u64,
    pub name: String,
    #[serde(deserialize_with = "read_steps")]
    pub steps: Vec<Act>,
    /// Top left of the game when it was recorded.
    #[serde(default)]
    pub origin: Option<(i32, i32)>,
    /// 0 means until stopped.
    #[serde(default = "one")]
    pub repeat: u32,
    #[serde(default = "hundred")]
    pub speed: u32,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub trigger: Trigger,
}

fn one() -> u32 {
    1
}
fn hundred() -> u32 {
    100
}

impl Macro {
    pub fn length_ms(&self) -> u64 {
        self.steps.iter().map(wait_of).sum()
    }

    pub fn new(name: String) -> Macro {
        Macro { id: new_id(), name, steps: Vec::new(), origin: None, repeat: 1, speed: 100, enabled: true, trigger: Trigger::None }
    }
}

pub fn wait_of(a: &Act) -> u64 {
    if let Act::Wait { ms, .. } = a { *ms as u64 } else { 0 }
}

/// Adds to (or takes from) the waits in `which`, never going below zero.
pub fn adjust_waits(steps: &mut [Act], which: impl Fn(usize) -> bool, by: i32) {
    for (i, s) in steps.iter_mut().enumerate() {
        if let (true, Act::Wait { ms, max }) = (which(i), s) {
            *ms = ms.saturating_add_signed(by);
            if *max > 0 {
                *max = max.saturating_add_signed(by);
            }
        }
    }
}

/// Moves the chosen steps one place, keeping them together. False at the edge.
pub fn shift_steps(steps: &mut [Act], chosen: &mut std::collections::BTreeSet<usize>, up: bool) -> bool {
    let edge = if up { chosen.first() == Some(&0) } else { chosen.last() == steps.len().checked_sub(1).as_ref() };
    if chosen.is_empty() || edge {
        return false;
    }
    let order: Vec<usize> = if up { chosen.iter().copied().collect() } else { chosen.iter().rev().copied().collect() };
    *chosen = order
        .into_iter()
        .map(|i| {
            let j = if up { i - 1 } else { i + 1 };
            steps.swap(i, j);
            j
        })
        .collect();
    true
}

/// The tools' settings. There is one for general use and one per game.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub clicker: Clicker,
    pub keys: Vec<KeyItem>,
    pub hunter: Hunter,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    #[serde(default = "new_id")]
    pub id: u64,
    pub name: String,
    pub exe: String,
    #[serde(default = "yes")]
    pub auto: bool,
    pub setup: Setup,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub background: [u8; 3],
    pub accent: [u8; 3],
    /// File name of the background picture, next to the settings file.
    pub image: Option<String>,
    /// How clearly the picture shows through the background colour, in percent.
    pub image_strength: u32,
}

impl Default for Theme {
    fn default() -> Self {
        Self { background: [0x1F, 0x24, 0x1E], accent: [0xF2, 0xA9, 0x4B], image: None, image_strength: 55 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub key_menu: u16,
    pub key_stop: u16,
    pub key_toggle: u16,
    pub key_record: u16,
    /// Turns macro triggers on and off.
    pub key_arm: u16,
    pub hide_on_start: bool,
    pub on_top: bool,
    pub show_boxes: bool,
    pub show_status: bool,
    pub record_moves: bool,
    pub record_buttons: bool,
    pub record_keys: bool,
    pub record_delays: bool,
    /// Record how far the mouse moves instead of where it is.
    pub record_relative: bool,
    pub follow_window: bool,
    pub start_delay_ms: u32,
    pub opacity: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            key_menu: 0x2D,
            key_stop: 0x79,
            key_toggle: 0x75,
            key_record: 0x78,
            key_arm: 0x24,
            hide_on_start: true,
            on_top: true,
            show_boxes: false,
            show_status: true,
            record_moves: true,
            record_buttons: true,
            record_keys: true,
            record_delays: true,
            record_relative: false,
            follow_window: true,
            start_delay_ms: 300,
            opacity: 88,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: Setup,
    pub games: Vec<Game>,
    /// The game whose setup is in use; `None` is the general one.
    pub active: Option<u64>,
    pub macros: Vec<Macro>,
    pub chosen_macro: Option<u64>,
    pub settings: Settings,
}

impl Config {
    pub fn setup(&self) -> &Setup {
        self.games.iter().find(|g| Some(g.id) == self.active).map(|g| &g.setup).unwrap_or(&self.general)
    }
    pub fn setup_mut(&mut self) -> &mut Setup {
        match self.games.iter().position(|g| Some(g.id) == self.active) {
            Some(i) => &mut self.games[i].setup,
            None => &mut self.general,
        }
    }
    pub fn active_game(&self) -> Option<&Game> {
        self.games.iter().find(|g| Some(g.id) == self.active)
    }

    pub fn free_macro_name(&self) -> String {
        (1..).map(|n| format!("Macro {n}")).find(|n| !self.macros.iter().any(|m| m.name == *n)).unwrap_or_default()
    }

    pub fn load() -> Config {
        let path = config_path();
        let Ok(text) = std::fs::read_to_string(&path) else { return Config::default() };
        match serde_json::from_str(&text) {
            Ok(c) => c,
            Err(_) => {
                // Never overwrite something we could not read.
                let _ = std::fs::rename(&path, path.with_extension("broken.json"));
                Config::default()
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string(self)?)?;
        std::fs::rename(tmp, path)
    }
}

pub fn config_path() -> PathBuf {
    let dir = std::env::var_os("ENCORE_DATA").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("APPDATA").unwrap_or_else(|| ".".into())).join(crate::APP_NAME)
    });
    dir.join("settings.json")
}

pub fn new_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros() as u64);
    // Kept under 2^53 so ids survive any JSON tool.
    (t.unwrap_or(1) & 0xF_FFFF_FFFF_FFFF) + N.fetch_add(1, Ordering::Relaxed)
}

/// What a virtual key is called on the button.
pub fn key_name(vk: u16) -> String {
    let s = match vk {
        0 => "None",
        1 => "Left mouse",
        2 => "Right mouse",
        4 => "Middle mouse",
        5 => "Mouse 4",
        6 => "Mouse 5",
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x10 | 0xA0 => "Shift",
        0xA1 => "Right Shift",
        0x11 | 0xA2 => "Ctrl",
        0xA3 => "Right Ctrl",
        0x12 | 0xA4 => "Alt",
        0xA5 => "Right Alt",
        0x13 => "Pause",
        0x14 => "Caps Lock",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B | 0x5C => "Windows",
        0x90 => "Num Lock",
        0x91 => "Scroll Lock",
        0x6A => "Num *",
        0x6B => "Num +",
        0x6D => "Num -",
        0x6E => "Num .",
        0x6F => "Num /",
        0x30..=0x39 | 0x41..=0x5A => return (vk as u8 as char).to_string(),
        0x60..=0x69 => return format!("Num {}", vk - 0x60),
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        _ => return crate::win::layout_key_name(vk),
    };
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_game_setups() {
        let mut c = Config::default();
        let mut f = Frame::new(20, 10);
        f.px.iter_mut().enumerate().for_each(|(i, p)| *p = (i % 251) as u8);
        c.setup_mut().hunter.add(Look::from_frame(&f));
        c.games.push(Game { id: 5, name: "G".into(), exe: "g.exe".into(), auto: true, setup: Setup::default() });
        c.active = Some(5);
        assert!(c.setup().hunter.targets.is_empty());
        c.setup_mut().clicker.interval_ms = 7;
        let mut d: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(d.setup().clicker.interval_ms, 7);
        d.active = None;
        assert_eq!(d.setup().clicker.interval_ms, 100);
        let g = d.setup().hunter.targets[0].look.frame().unwrap();
        assert_eq!((g.w, g.h, g.rgb(3, 2)), (20, 10, f.rgb(3, 2)));
    }

    #[test]
    fn old_macros_still_open() {
        let m: Macro = serde_json::from_str(
            r#"{"name":"a","steps":[{"wait":5,"act":{"Key":{"vk":65,"down":true}}},{"wait":0,"act":{"Button":{"button":"Left","down":false,"x":1,"y":2}}}]}"#,
        )
        .unwrap();
        let want = [
            Act::Wait { ms: 5, max: 0 },
            Act::Key { vk: 65, how: How::Down },
            Act::Click { button: Button::Left, how: How::Up, at: At::Pos, x: 1, y: 2 },
        ];
        assert_eq!(m.steps, want);
        assert!(m.enabled && m.repeat == 1);
        let again: Macro = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(again.steps, want);
    }

    #[test]
    fn editing_steps() {
        let mut s: Vec<Act> = [10, 20, 30, 40].map(|ms| Act::Wait { ms, max: 0 }).to_vec();
        let mut c = std::collections::BTreeSet::from([1, 3]);
        assert!(shift_steps(&mut s, &mut c, true));
        assert_eq!(s.iter().map(wait_of).collect::<Vec<_>>(), [20, 10, 40, 30]);
        assert_eq!(c.iter().copied().collect::<Vec<_>>(), [0, 2]);
        assert!(!shift_steps(&mut s, &mut c, true));
        assert!(shift_steps(&mut s, &mut c, false));
        assert_eq!(s.iter().map(wait_of).collect::<Vec<_>>(), [10, 20, 30, 40]);
        adjust_waits(&mut s, |i| i < 2, -15);
        assert_eq!(s.iter().map(wait_of).collect::<Vec<_>>(), [0, 5, 30, 40]);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let c: Config = serde_json::from_str(r#"{"settings":{"opacity":50}}"#).unwrap();
        assert_eq!((c.settings.opacity, c.settings.key_menu), (50, 0x2D));
    }

    #[test]
    fn area_follows_window() {
        let a = Area::from_rect(Rect::new(150, 150, 50, 100), Rect::new(100, 100, 200, 200)).unwrap();
        assert_eq!(a.to_rect(Rect::new(0, 0, 400, 400)), Rect::new(100, 100, 100, 200));
        assert!(Area::from_rect(Rect::new(0, 0, 50, 50), Rect::new(100, 100, 200, 200)).is_none());
    }
}
