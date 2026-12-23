//! Themes, fonts, window frame and controls shared by TRYPWiRE's Rust apps, so they all look like one family.

pub mod theme;
pub mod ui;
pub mod window;

pub use egui_phosphor::fill as icon_fill;
pub use egui_phosphor::regular as icon;
pub use theme::Theme;

use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

/// Inter (regular, semi-bold and bold) plus the icon fonts.
pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    f.font_data.insert("inter".into(), Arc::new(FontData::from_static(include_bytes!("../fonts/Inter-400Regular.ttf"))));
    f.font_data.insert("inter-semi".into(), Arc::new(FontData::from_static(include_bytes!("../fonts/Inter-600SemiBold.ttf"))));
    f.font_data.insert("inter-bold".into(), Arc::new(FontData::from_static(include_bytes!("../fonts/Inter-700Bold.ttf"))));
    f.font_data.insert("ph".into(), Arc::new(egui_phosphor::Variant::Regular.font_data()));
    f.font_data.insert("ph-fill".into(), Arc::new(egui_phosphor::Variant::Fill.font_data()));
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let stack = |first: &str, icons: &str| {
        let mut v = vec![first.to_string(), icons.to_string()];
        v.extend(fallback.iter().cloned());
        v
    };
    f.families.insert(FontFamily::Proportional, stack("inter", "ph"));
    f.families.insert(FontFamily::Name("semi".into()), stack("inter-semi", "ph"));
    f.families.insert(FontFamily::Name("bold".into()), stack("inter-bold", "ph"));
    f.families.insert(FontFamily::Name("fill".into()), vec!["ph-fill".into(), "inter".into()]);
    if let Some(m) = f.families.get_mut(&FontFamily::Monospace) {
        m.push("inter".into());
        m.push("ph".into());
    }
    ctx.set_fonts(f);
}

pub fn semi(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("semi".into()))
}
pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn body(size: f32) -> egui::FontId {
    egui::FontId::proportional(size)
}
/// The filled version of the icons.
pub fn fill_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("fill".into()))
}

/// The window couldn't open (usually no working OpenGL): say so instead of vanishing.
pub fn startup_failed(app: &str, why: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(app)
        .set_description(format!("{app} couldn't open its window.\n\n{why}\n\nUpdating your graphics driver usually fixes this."))
        .show();
}
