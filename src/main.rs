// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod colors;
mod config;
mod dpi_move;
mod fonts;
mod handoff;
mod input;
mod keybinds;
mod layout;
mod pane;
mod pipe;
mod render;
mod settings_ui;
mod ssh_status;
mod tabs;
mod titlebar;

/// The app version, from Cargo.toml (single source of truth).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Command line: `rterm [--dir <folder>]` (also `-d`, or a bare folder path).
fn start_dir() -> Option<std::path::PathBuf> {
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        let dir = match a.to_str() {
            Some("-d" | "--dir") => args.next().map(std::path::PathBuf::from),
            Some(s) if s.starts_with('-') => None,
            _ => Some(std::path::PathBuf::from(a)),
        };
        // Explorer passes e.g. `C:\` or `C:\foo"` for drive roots; tidy and check it.
        if let Some(d) = dir {
            let mut text = d.to_string_lossy().trim_end_matches(|c: char| c == '"' || c.is_whitespace()).to_string();
            if text.ends_with(':') {
                text.push('\\'); // "C:" means C:'s current folder; we want the drive root
            }
            let d = std::path::PathBuf::from(text);
            if d.is_dir() {
                return Some(d);
            }
        }
    }
    None
}

fn has_flag(name: &str) -> bool {
    std::env::args().skip(1).any(|a| a.eq_ignore_ascii_case(name))
}

fn main() -> eframe::Result {
    // Installer helpers: switch the Windows default terminal without opening a window.
    if has_flag("--set-default") || has_flag("--unset-default") {
        let _ = handoff::set_default(has_flag("--set-default"));
        return Ok(());
    }
    // COM starts us with -Embedding to receive a console hand-off.
    let embedding = has_flag("-Embedding") || has_flag("/Embedding");
    handoff::repair();
    let handoffs = handoff::serve();
    let cfg = config::Config::load();
    let dir = start_dir();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Terminal App")
            .with_inner_size([1100.0, 680.0])
            .with_min_inner_size([320.0, 200.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native("rterm", options, Box::new(move |cc| {
        dpi_move::install(cc);
        Ok(Box::new(app::App::new(cc, cfg, dir, embedding, handoffs)))
    }))
}
