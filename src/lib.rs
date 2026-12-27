//! Encore: show it once, it does the rest.
pub mod engine;
pub mod finder;
pub mod hooks;
pub mod model;
pub mod overlay;
pub mod ui;
pub mod win;

pub const APP_NAME: &str = "Encore";
pub const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
