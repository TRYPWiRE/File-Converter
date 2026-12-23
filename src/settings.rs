//! What Praxel remembers between launches (settings.json in %APPDATA%\Praxel).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Motion {
    Always,
    Hover,
    Off,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    /// Your own accent colour, over the theme's.
    pub accent: Option<[u8; 3]>,
    pub zoom: f32,
    pub previews: Motion,
    pub start_on_home: bool,
    pub full_names: bool,
    pub check_updates: bool,
    pub delete_originals: bool,
    pub gentle: bool,
    pub auto_save: bool,
    pub skip_version: String,
    pub last_dir: PathBuf,
    pub browser_home: String,
    pub name_style: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "prism".into(), accent: None, zoom: 1.0, previews: Motion::Always, start_on_home: true, full_names: false, check_updates: true,
            delete_originals: false, gentle: false, auto_save: false, skip_version: String::new(), last_dir: PathBuf::new(),
            browser_home: "https://duckduckgo.com".into(), name_style: "spaced".into(),
        }
    }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("PRAXEL_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("Praxel"))
}

/// Write to a temporary file and swap it in, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.part", std::process::id()));
    let tmp = path.with_file_name(name);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read(data_dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = write_atomic(&data_dir().join("settings.json"), &b);
        }
    }
    pub fn theme(&self) -> kit::Theme {
        let t = kit::Theme::by_id(&self.theme);
        match self.accent {
            Some([r, g, b]) => t.with_accent(egui::Color32::from_rgb(r, g, b)),
            None => t,
        }
    }
}
