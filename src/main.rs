//! Praxel - convert, shrink, cut out and collect images. A Rust rewrite of ImageGen / File Converter by Tryppy.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod app;
mod browser;
mod common;
mod dialogs;
mod files;
mod home;
mod jobs;
mod player;
mod previews;
mod settings;
mod tools;
mod updater;
mod video;

use std::path::PathBuf;

pub const NAME: &str = "Praxel";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The GitHub repo the releases live in (it was ImageGen's, so its users are offered Praxel as an update).
pub const REPO: &str = "TRYPWiRE/File-Converter";
/// Paste a Discord invite here and the "Visit our Discord" button appears in Settings.
pub const DISCORD_URL: &str = "";
pub const MADE_WITH: &str = "Made with ♥ by Tryppy1";

fn main() {
    let log = settings::data_dir().join("crash.log");
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(settings::data_dir());
        let msg = format!("{NAME} {VERSION}: {info}\n{}\n", std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(&log, &msg);
        eprintln!("{msg}");
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("{NAME} {VERSION}");
        return;
    }
    // the installer checks this name to see whether Praxel is open
    let (_lock, _) = kit::window::Single::take("PraxelImageStudioMutex");
    updater::tidy();
    let files: Vec<PathBuf> = args.iter().map(PathBuf::from).filter(|p| p.is_file()).collect();
    let options = eframe::NativeOptions {
        viewport: kit::window::viewport(NAME, include_bytes!("../assets/praxel.png"), [1240.0, 820.0], [760.0, 540.0]).with_app_id("praxel"),
        vsync: true,
        multisampling: 0,
        centered: true,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(NAME, options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, files))))) {
        kit::startup_failed(NAME, &e.to_string());
    }
}
