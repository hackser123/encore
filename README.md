# Encore

A macro app for Windows, written in Rust. Show it an object once and it finds and clicks the rest.

Download `Encore.exe` from the [latest release](https://github.com/hackser123/encore/releases/latest) and run it. Nothing needs installing.

| Page | What it does |
| --- | --- |
| Screen hunter | Box an object (or pick a color) and it finds every copy, also at other sizes, and clicks it, presses a key or plays a macro |
| Auto clicker | Clicks at the mouse or at a fixed spot |
| Key repeat | Taps or holds keys |
| Macros | Records or builds a series of actions and plays it by a key, mouse button or color |
| Games | A separate setup per game, loaded when that game comes to the front |
| Settings | Hotkeys, theme colors, background image, behaviour while running |

**Insert** minimizes and shows the menu, **F10** stops everything, **F6** starts and stops, **F9** records, **Home** turns macro triggers on and off. All can be changed.

## Macros

- **New** makes an empty macro. Add to it with **+ Key**, **+ Click**, **+ Wait** and **+ Text**; **More** also has moving the mouse, scrolling, finding an object and waiting for a window.
- Click an action to change it. Right-click it to edit, duplicate, move or delete it, or to add something before or after it.
- Keys and mouse buttons can be pressed, held down or let go. Waits can vary between two times. Text is typed at once, or letter by letter.
- A trigger plays the macro once, while a key is held, on and off, or while a pixel matches a color or differs from it. Triggers only work while macros are turned on.
- To let the Screen hunter play one, set its **When found** to **Play a macro**.

## Good to know

- Your settings are in `%APPDATA%\Encore`.
- If a game runs as administrator, run Encore as administrator too, or Windows blocks its clicks.
- Many online games do not allow macros. Check the rules first: an account can be banned for it.

## Building

`cargo build --release` puts the app at `target/release/encore.exe`. `cargo test` runs the tests.
