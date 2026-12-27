#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use encore::{APP_NAME, engine::App, model::Config, ui, win};

fn main() -> eframe::Result {
    win::init_process();
    // A copy with its own data folder counts as a separate app.
    let own = std::env::var("ENCORE_DATA").map(|d| d.replace('\\', "/")).unwrap_or_default();
    if !win::claim_single_instance(&format!("EncoreMacroApp{own}")) {
        // Already open, perhaps hidden: bring that one back instead.
        let h = win::find_window(APP_NAME);
        if h != 0 {
            win::show_window(h, true);
        }
        return Ok(());
    }
    let app = App::new(Config::load());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size(ui::SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(icon()),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(ui::Ui_::new(cc, app)))))
}

/// The repeat sign on a dark tile, drawn at start-up.
fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let inside = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
                let dx = (x0 + r - fx).max(fx - (x1 - r)).max(0.0);
                let dy = (y0 + r - fy).max(fy - (y1 - r)).max(0.0);
                (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
            };
            let tile = inside(1.0, 1.0, 63.0, 63.0, 15.0);
            let mark = inside(40.0, 13.0, 49.0, 51.0, 4.5)
                .max(inside(30.0, 13.0, 34.5, 51.0, 2.2))
                .max(inside(15.0, 20.0, 24.0, 29.0, 4.5))
                .max(inside(15.0, 35.0, 24.0, 44.0, 4.5));
            let i = (y * n + x) * 4;
            for (k, (bg, fg)) in [(0x22, 0xF2), (0x28, 0xA9), (0x21, 0x4B)].into_iter().enumerate() {
                rgba[i + k] = (bg as f32 + (fg as f32 - bg as f32) * mark) as u8;
            }
            rgba[i + 3] = (tile * 255.0) as u8;
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}
