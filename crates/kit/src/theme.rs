//! Colour themes. Every control reads its colours from here, so a theme changes the whole app at once.

use egui::{Color32, CornerRadius, Stroke, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: bool,
    /// Window background.
    pub bg: Color32,
    /// Side bar and title bar.
    pub rail: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub field: Color32,
    pub border: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    /// The other end of the accent gradient.
    pub accent2: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub bad: Color32,
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const fn dark(id: &'static str, name: &'static str, s: [u32; 8], accent: u32, accent2: u32, on: u32) -> Theme {
    Theme {
        id, name, dark: true, bg: c(s[0]), rail: c(s[1]), card: c(s[2]), card_hi: c(s[3]), field: c(s[4]), border: c(s[5]),
        text: c(s[6]), dim: c(s[7]), accent: c(accent), accent2: c(accent2), on_accent: c(on), ok: c(0x3ddc84), warn: c(0xffb547), bad: c(0xff5c6c),
    }
}
const fn light(id: &'static str, name: &'static str, s: [u32; 8], accent: u32, accent2: u32, on: u32) -> Theme {
    Theme {
        id, name, dark: false, bg: c(s[0]), rail: c(s[1]), card: c(s[2]), card_hi: c(s[3]), field: c(s[4]), border: c(s[5]),
        text: c(s[6]), dim: c(s[7]), accent: c(accent), accent2: c(accent2), on_accent: c(on), ok: c(0x138a47), warn: c(0xa86400), bad: c(0xd22f45),
    }
}

//                                                    bg        rail      card      card_hi   field     border    text      dim
pub const THEMES: [Theme; 14] = [
    dark("xbox-dark", "Xbox Dark",                  [0x101112, 0x18191b, 0x1f2023, 0x2a2c30, 0x17181a, 0x34363b, 0xf5f6f7, 0xa3a7ae], 0x107c10, 0x2fb344, 0xffffff),
    light("xbox-light", "Xbox Light",               [0xf1f2f4, 0xffffff, 0xffffff, 0xf0f3f1, 0xf6f7f8, 0xd9dce0, 0x16181b, 0x5c6169], 0x107c10, 0x178f2c, 0xffffff),
    dark("prism", "Prism",                          [0x0e0d17, 0x15131f, 0x1c1a2a, 0x28253b, 0x13111d, 0x343049, 0xf4f2ff, 0xa9a4c4], 0x7a4dff, 0x3f8cff, 0xffffff),
    light("prism-light", "Prism Light",             [0xf4f3fa, 0xffffff, 0xffffff, 0xf1eefc, 0xf8f7fd, 0xdcd8ea, 0x1b1830, 0x625d7c], 0x6a3df0, 0x2f7bf0, 0xffffff),
    dark("midnight", "Midnight",                    [0x090d16, 0x0e1420, 0x141c2c, 0x1e293e, 0x0d131f, 0x283550, 0xeef4ff, 0x93a4c3], 0x2563eb, 0x0a84c6, 0xffffff),
    dark("ember", "Ember",                          [0x140d0b, 0x1c1311, 0x271a17, 0x352420, 0x190f0d, 0x46302a, 0xfff3ee, 0xc4a79d], 0xc9420c, 0xc2255c, 0xffffff),
    dark("ocean", "Ocean",                          [0x07141a, 0x0b1c24, 0x102732, 0x183745, 0x0a1920, 0x224856, 0xe9fbff, 0x8fb6c2], 0x0b7f93, 0x0c8a6b, 0xffffff),
    dark("synthwave", "Synthwave",                  [0x150a26, 0x1c0f33, 0x271545, 0x361f5c, 0x190c2d, 0x4b2b7a, 0xfdf0ff, 0xbda0d9], 0xd6267f, 0x7a35e8, 0xffffff),
    dark("forest", "Forest",                        [0x0c130e, 0x111b14, 0x18261c, 0x22352a, 0x0f1912, 0x2d4535, 0xeefaf0, 0x9db8a4], 0x2b7a3f, 0x5b8a1f, 0xffffff),
    dark("graphite", "Graphite",                    [0x141414, 0x1b1b1b, 0x242424, 0x303030, 0x191919, 0x3c3c3c, 0xf2f2f2, 0xa6a6a6], 0xe4e4e4, 0xbdbdbd, 0x141414),
    light("daylight", "Daylight",                   [0xf5f5f7, 0xececef, 0xffffff, 0xf0f3fa, 0xf9f9fb, 0xd9d9de, 0x1d1d1f, 0x62626a], 0x0066d6, 0x5b4bea, 0xffffff),
    light("sakura", "Sakura",                       [0xfdf3f6, 0xffffff, 0xffffff, 0xfdeaf1, 0xfef8fa, 0xf0d5de, 0x35202a, 0x85606f], 0xc92a63, 0xb0399a, 0xffffff),
    light("sand", "Sand",                           [0xf6f1e8, 0xfdfaf4, 0xfffdf9, 0xf5ecdc, 0xfaf6ee, 0xe2d6c0, 0x2e2618, 0x746852], 0x9a5b13, 0xb4472a, 0xffffff),
    dark("contrast", "High Contrast",               [0x000000, 0x000000, 0x0a0a0a, 0x1f1f1f, 0x000000, 0x9a9a9a, 0xffffff, 0xe0e0e0], 0xffd400, 0xffd400, 0x000000),
];

impl Default for Theme {
    fn default() -> Self {
        THEMES[0]
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// WCAG contrast ratio of two solid colours.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let l = |c: Color32| {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (l(a), l(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Theme {
    pub fn by_id(id: &str) -> Theme {
        THEMES.iter().copied().find(|t| t.id == id).unwrap_or_default()
    }

    /// This theme with your own accent colour.
    pub fn with_accent(mut self, a: Color32) -> Theme {
        self.accent = a;
        self.accent2 = mix(a, if self.dark { Color32::WHITE } else { Color32::BLACK }, 0.14);
        self.on_accent = if contrast(a, Color32::WHITE) >= 3.0 { Color32::WHITE } else { c(0x101010) };
        self
    }

    /// The accent as text: nudged until it reads clearly on cards.
    pub fn accent_text(&self) -> Color32 {
        let to = if self.dark { Color32::WHITE } else { Color32::BLACK };
        let mut t = 0.0;
        loop {
            let v = mix(self.accent2, to, t);
            if t >= 0.9 || (contrast(v, self.card) >= 4.6 && contrast(v, self.card_hi) >= 4.5) {
                return v;
            }
            t += 0.05;
        }
    }

    pub fn soft_accent(&self) -> Color32 {
        mix(self.card, self.accent2, if self.dark { 0.26 } else { 0.13 })
    }

    /// The theme in use (set by `apply`).
    pub fn of(ctx: &egui::Context) -> Theme {
        ctx.data(|d| d.get_temp::<Theme>(egui::Id::new("kit-theme"))).unwrap_or_default()
    }

    pub fn apply(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("kit-theme"), *self));
        ctx.set_theme(if self.dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = Some(self.text);
        v.panel_fill = self.bg;
        v.window_fill = self.card;
        v.window_stroke = Stroke::new(1.0_f32, self.border);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = egui::Shadow { offset: [0, 12], blur: 36, spread: 0, color: Color32::from_black_alpha(if self.dark { 150 } else { 50 }) };
        v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if self.dark { 120 } else { 40 }) };
        v.extreme_bg_color = self.field;
        v.faint_bg_color = mix(self.card, self.text, 0.03);
        v.code_bg_color = mix(self.card, self.text, 0.1);
        v.hyperlink_color = self.accent_text();
        v.selection.bg_fill = if self.dark { mix(self.accent, self.bg, 0.25) } else { mix(self.accent, Color32::WHITE, 0.72) };
        v.selection.stroke = Stroke::new(1.0_f32, if self.dark { Color32::WHITE } else { self.text });
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.striped = false;
        v.warn_fg_color = self.warn;
        v.error_fg_color = self.bad;
        let r = CornerRadius::same(8);
        let set = |w: &mut egui::style::WidgetVisuals, fill: Color32, stroke: Color32, fg: Color32| {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0_f32, stroke);
            w.fg_stroke = Stroke::new(1.4_f32, fg);
            w.corner_radius = r;
            w.expansion = 0.0;
        };
        set(&mut v.widgets.noninteractive, self.card, self.border, self.text);
        set(&mut v.widgets.inactive, mix(self.card, self.text, if self.dark { 0.09 } else { 0.05 }), self.border, self.text);
        set(&mut v.widgets.hovered, mix(self.card, self.text, if self.dark { 0.15 } else { 0.09 }), mix(self.border, self.accent2, 0.7), self.text);
        set(&mut v.widgets.active, mix(self.card, self.text, 0.2), self.accent2, self.text);
        set(&mut v.widgets.open, mix(self.card, self.text, 0.12), self.accent2, self.text);
        let me = *self;
        ctx.all_styles_mut(move |s| {
            s.visuals = v.clone();
            s.spacing.item_spacing = Vec2::new(10.0, 10.0);
            s.spacing.button_padding = Vec2::new(14.0, 7.0);
            s.spacing.interact_size = Vec2::new(36.0, 34.0);
            s.spacing.slider_width = 200.0;
            s.spacing.slider_rail_height = 6.0;
            s.spacing.combo_width = 160.0;
            s.spacing.icon_width = 18.0;
            s.spacing.icon_spacing = 8.0;
            s.spacing.menu_margin = egui::Margin::same(8);
            s.spacing.window_margin = egui::Margin::same(20);
            s.spacing.scroll = egui::style::ScrollStyle { bar_width: 8.0, floating: true, ..egui::style::ScrollStyle::solid() };
            s.spacing.scroll.floating_width = 5.0;
            s.spacing.scroll.floating_allocated_width = 0.0;
            s.interaction.selectable_labels = false;
            s.interaction.tooltip_delay = 0.35;
            s.animation_time = 0.12;
            use egui::TextStyle::*;
            s.text_styles = [
                (Heading, crate::bold(20.0)),
                (Body, crate::body(14.0)),
                (Button, crate::semi(13.5)),
                (Small, crate::body(12.0)),
                (Monospace, egui::FontId::monospace(13.0)),
            ].into();
            let _ = me;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_is_readable() {
        for t in THEMES {
            for (what, fg, bg, min) in [
                ("text on card", t.text, t.card, 7.0), ("text on bg", t.text, t.bg, 7.0), ("dim on card", t.dim, t.card, 4.5),
                ("dim on bg", t.dim, t.bg, 4.5), ("dim on hover", t.dim, t.card_hi, 4.5), ("button text", t.on_accent, t.accent, 4.5),
                ("button text (end)", t.on_accent, t.accent2, 2.6), ("accent text", t.accent_text(), t.card, 4.5),
                ("accent text on bg", t.accent_text(), t.bg, 4.0), ("ok", t.ok, t.card, 4.0), ("bad", t.bad, t.card, 4.0), ("warn", t.warn, t.card, 4.0),
            ] {
                assert!(contrast(fg, bg) >= min, "{}: {what} is {:.2}, wants {min}", t.name, contrast(fg, bg));
            }
        }
    }

    #[test]
    fn custom_accents_stay_readable() {
        for a in [0xffff00, 0x0000ff, 0xffffff, 0x111111, 0xff5fa2] {
            for base in ["xbox-dark", "xbox-light"] {
                let t = Theme::by_id(base).with_accent(c(a));
                assert!(contrast(t.on_accent, t.accent) >= 3.0, "{a:x}");
                assert!(contrast(t.accent_text(), t.card) >= 4.4, "{a:x} on {base}: {}", contrast(t.accent_text(), t.card));
            }
        }
    }
}
