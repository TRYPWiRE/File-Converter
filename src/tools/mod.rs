//! One file per tool. Each keeps its own state, so you can switch tabs without losing anything.

pub mod cutout;
pub mod flipbook;
pub mod images;
pub mod optimise;
pub mod overlay;
pub mod video_gif;
pub mod video_image;
pub mod web;
pub mod webp_gif;

use std::path::PathBuf;

/// Where finished-but-not-saved files wait (cleared when Praxel closes).
pub fn temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!("praxel-{}", std::process::id()))
}

pub fn temp_file(ext: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    temp_dir().join(format!("{}.{ext}", N.fetch_add(1, Ordering::Relaxed)))
}

pub fn clean_temp() {
    let _ = std::fs::remove_dir_all(temp_dir());
}
