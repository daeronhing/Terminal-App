// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod colors;
mod config;
mod fonts;
mod input;
mod keybinds;
mod layout;
mod pane;
mod render;
mod settings_ui;
mod tabs;
mod titlebar;

/// The app version, from Cargo.toml (single source of truth).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> eframe::Result {
    let cfg = config::Config::load();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("rterm")
            .with_inner_size([1100.0, 680.0])
            .with_min_inner_size([320.0, 200.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native("rterm", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, cfg)))))
}
