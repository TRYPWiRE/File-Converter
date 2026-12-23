//! Controls drawn in the app style: buttons, cards, switches, progress bars, pop-up messages.

use crate::theme::{mix, Theme};
use crate::{body, bold, semi};
use egui::epaint::{Mesh, Vertex};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Id, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, Widget};
use std::time::{Duration, Instant};

pub fn a(c: Color32, k: f32) -> Color32 {
    c.gamma_multiply(k)
}

/// A rounded rectangle filled with a diagonal gradient, with soft (anti-aliased) edges.
pub fn grad(p: &egui::Painter, r: Rect, radius: f32, c1: Color32, c2: Color32) {
    p.add(grad_shape(r, radius, c1, c2));
}

pub fn grad_shape(r: Rect, radius: f32, c1: Color32, c2: Color32) -> egui::Shape {
    if c1 == c2 {
        return egui::Shape::rect_filled(r, CornerRadius::same(radius.min(255.0) as u8), c1);
    }
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let outline = |grow: f32| -> Vec<egui::Pos2> {
        let r2 = r.expand(grow);
        let rad = (radius + grow).max(0.0);
        let n = 8;
        let mut v = Vec::with_capacity(4 * (n + 1));
        for (cx, cy, start) in [(r2.right() - rad, r2.top() + rad, -90f32), (r2.right() - rad, r2.bottom() - rad, 0.0), (r2.left() + rad, r2.bottom() - rad, 90.0), (r2.left() + rad, r2.top() + rad, 180.0)] {
            for i in 0..=n {
                let t = (start + 90.0 * i as f32 / n as f32).to_radians();
                v.push(pos2(cx + rad * t.cos(), cy + rad * t.sin()));
            }
        }
        v
    };
    let at = |q: egui::Pos2| {
        let (w, h) = (r.width().max(1.0), r.height().max(1.0));
        // mostly left to right, tilted a little
        let k = (((q.x - r.left()) / w) * 0.75 + ((q.y - r.top()) / h) * 0.25).clamp(0.0, 1.0);
        mix(c1, c2, k)
    };
    let mut m = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    let (inner, outer) = (outline(-0.5), outline(0.5));
    m.vertices.push(Vertex { pos: r.center(), uv, color: at(r.center()) });
    for q in &inner {
        m.vertices.push(Vertex { pos: *q, uv, color: at(*q) });
    }
    for q in &outer {
        m.vertices.push(Vertex { pos: *q, uv, color: Color32::TRANSPARENT });
    }
    let n = inner.len() as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        m.indices.extend([0, 1 + i, 1 + j]);
        m.indices.extend([1 + i, 1 + n + i, 1 + n + j, 1 + i, 1 + n + j, 1 + j]);
    }
    egui::Shape::mesh(m)
}

/// A picture with rounded corners, filling `r` (cropped, never squashed).
pub fn cover(p: &egui::Painter, tex: egui::TextureId, size: Vec2, r: Rect, radius: f32, tint: Color32) {
    let k = (r.width() / size.x).max(r.height() / size.y);
    let (u, v) = (r.width() / (size.x * k), r.height() / (size.y * k));
    let uv = Rect::from_min_max(pos2((1.0 - u) / 2.0, (1.0 - v) / 2.0), pos2((1.0 + u) / 2.0, (1.0 + v) / 2.0));
    image(p, tex, r, uv, radius, tint);
}

pub fn image(p: &egui::Painter, tex: egui::TextureId, r: Rect, uv: Rect, radius: f32, tint: Color32) {
    p.add(egui::epaint::RectShape::filled(r, CornerRadius::same(radius.min(255.0) as u8), tint).with_texture(tex, uv));
}

pub const FULL_UV: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

// ------------------------------------------------------------------------------------------------------- buttons
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Plain,
    Ghost,
    Danger,
}

pub struct Btn<'a> {
    text: &'a str,
    icon: &'a str,
    kind: Kind,
    enabled: bool,
    small: bool,
    wide: Option<f32>,
}

impl<'a> Btn<'a> {
    pub fn new(text: &'a str) -> Self {
        Btn { text, icon: "", kind: Kind::Plain, enabled: true, small: false, wide: None }
    }
    pub fn primary(text: &'a str) -> Self {
        Btn { kind: Kind::Primary, ..Btn::new(text) }
    }
    pub fn ghost(text: &'a str) -> Self {
        Btn { kind: Kind::Ghost, ..Btn::new(text) }
    }
    pub fn danger(text: &'a str) -> Self {
        Btn { kind: Kind::Danger, ..Btn::new(text) }
    }
    pub fn icon(mut self, i: &'a str) -> Self {
        self.icon = i;
        self
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    /// At least this wide.
    pub fn wide(mut self, w: f32) -> Self {
        self.wide = Some(w);
        self
    }
}

impl Widget for Btn<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let t = Theme::of(ui.ctx());
        let (h, px, fs) = if self.small { (28.0, 11.0, 12.5) } else { (36.0, 17.0, 13.5) };
        let label = if self.icon.is_empty() { self.text.to_string() } else if self.text.is_empty() { self.icon.to_string() } else { format!("{}  {}", self.icon, self.text) };
        let galley = ui.painter().layout_no_wrap(label.clone(), semi(if self.text.is_empty() { fs + 3.0 } else { fs }), Color32::PLACEHOLDER);
        let mut w = galley.size().x + px * 2.0;
        if self.text.is_empty() {
            w = h;
        }
        let w = w.max(self.wide.unwrap_or(0.0)).min(ui.available_width().max(h));
        let sense = if self.enabled && ui.is_enabled() { Sense::click() } else { Sense::hover() };
        let (r, resp) = ui.allocate_exact_size(vec2(w, h), sense);
        let on = self.enabled && ui.is_enabled();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, if self.text.is_empty() { self.icon } else { self.text }));
        if ui.is_rect_visible(r) {
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("h"), on && (resp.hovered() || resp.has_focus()), 0.10);
            let down = resp.is_pointer_button_down_on();
            let r = if down { r.shrink(0.8) } else { r };
            let rad = if self.small { 7.0 } else { 9.0 };
            let p = ui.painter();
            let fg = match self.kind {
                Kind::Primary if on => {
                    if hov > 0.01 {
                        p.add(egui::Shadow { offset: [0, 2], blur: 14, spread: 0, color: a(t.accent2, 0.45 * hov) }.as_shape(r, CornerRadius::same(rad as u8)));
                    }
                    let up = |c: Color32| mix(c, if t.on_accent == Color32::WHITE { Color32::BLACK } else { Color32::WHITE }, 0.08 * hov);
                    grad(p, r, rad, up(t.accent), up(t.accent2));
                    t.on_accent
                }
                Kind::Danger if on => {
                    p.rect_filled(r, rad, mix(mix(t.card, t.bad, 0.16), t.bad, 0.12 * hov));
                    p.rect_stroke(r, rad, Stroke::new(1.0_f32, a(t.bad, 0.6)), StrokeKind::Inside);
                    mix(t.bad, t.text, 0.25)
                }
                Kind::Ghost => {
                    p.rect_filled(r, rad, a(t.text, 0.10 * hov));
                    if on { mix(t.dim, t.text, hov) } else { a(t.dim, 0.5) }
                }
                _ => {
                    let base = mix(t.card, t.text, if t.dark { 0.09 } else { 0.035 });
                    p.rect_filled(r, rad, if on { mix(base, t.text, 0.08 * hov) } else { a(base, 0.7) });
                    p.rect_stroke(r, rad, Stroke::new(1.0_f32, if on { mix(t.border, t.accent2, 0.7 * hov) } else { a(t.border, 0.6) }), StrokeKind::Inside);
                    if on { t.text } else { a(t.dim, 0.65) }
                }
            };
            if resp.has_focus() {
                p.rect_stroke(r.expand(2.5), rad + 2.5, Stroke::new(2.0_f32, t.accent_text()), StrokeKind::Middle);
            }
            let clip = p.with_clip_rect(r.intersect(p.clip_rect()));
            clip.galley_with_override_text_color(Align2::CENTER_CENTER.align_size_within_rect(galley.size(), r).min, galley, fg);
        }
        if on { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
    }
}

pub fn icon_btn(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    ui.add(Btn::ghost("").icon(icon).small()).on_hover_text(tip)
}

/// A flat pill used for choices in a row ("GIF | WebP").
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let t = Theme::of(ui.ctx());
    let mut changed = false;
    let id = ui.next_auto_id();
    let widths: Vec<f32> = options.iter().map(|(_, s)| ui.painter().layout_no_wrap(s.to_string(), semi(13.0), t.text).size().x + 26.0).collect();
    let (r, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, 34.0), Sense::hover());
    ui.painter().rect_filled(r, 9.0, t.field);
    ui.painter().rect_stroke(r, 9.0, Stroke::new(1.0_f32, t.border), StrokeKind::Inside);
    let mut x = r.left() + 3.0;
    let cells: Vec<Rect> = widths.iter().map(|w| { let c = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(*w, 28.0)); x += w; c }).collect();
    if let Some(i) = options.iter().position(|(v, _)| *v == *value) {
        let fx = ui.ctx().animate_value_with_time(id.with("x"), cells[i].left(), 0.14);
        let fw = ui.ctx().animate_value_with_time(id.with("w"), cells[i].width(), 0.14);
        ui.painter().rect_filled(Rect::from_min_size(pos2(fx, cells[i].top()), vec2(fw, 28.0)), 7.0, t.soft_accent());
    }
    for (i, (v, s)) in options.iter().enumerate() {
        let resp = ui.interact(cells[i], id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = *v == *value;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, *s));
        ui.painter().text(cells[i].center(), Align2::CENTER_CENTER, s, semi(13.0), if on { t.text } else if resp.hovered() { t.text } else { t.dim });
        if resp.has_focus() {
            ui.painter().rect_stroke(cells[i], 7.0, Stroke::new(2.0_f32, t.accent_text()), StrokeKind::Inside);
        }
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// An on/off switch with its label.
pub fn toggle(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let t = Theme::of(ui.ctx());
    let wrap = (ui.available_width() - 52.0).max(60.0);
    let g = ui.painter().layout(text.to_string(), body(14.0), t.text, wrap);
    let h = g.size().y.max(24.0);
    let (r, mut resp) = ui.allocate_exact_size(vec2(50.0 + g.size().x, h), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, text));
    let k = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let track = Rect::from_min_size(pos2(r.left(), r.top() + (h.min(24.0) - 22.0) / 2.0), vec2(40.0, 22.0));
    let p = ui.painter();
    p.rect_filled(track, 11.0, mix(mix(t.card, t.text, 0.22), t.accent, k));
    if resp.hovered() || resp.has_focus() {
        p.rect_stroke(track.expand(if resp.has_focus() { 2.0 } else { 0.0 }), 13.0, Stroke::new(1.5_f32, t.accent_text()), StrokeKind::Outside);
    }
    p.circle_filled(pos2(track.left() + 11.0 + 18.0 * k, track.center().y), 8.0, mix(Color32::WHITE, t.on_accent, k));
    p.galley(pos2(r.left() + 50.0, r.top() + (h.min(24.0) - g.rows.first().map_or(17.0, |x| x.rect.height())).max(0.0) / 2.0), g, t.text);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

// ------------------------------------------------------------------------------------------------------- layout
pub fn card_frame(t: &Theme) -> egui::Frame {
    egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0_f32, a(t.border, 0.7))).corner_radius(14).inner_margin(18)
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Theme::of(ui.ctx());
    card_frame(&t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical(add).inner
    }).inner
}

pub fn title(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(bold(16.0)));
}

pub fn dim(ui: &mut Ui, s: &str) -> Response {
    let t = Theme::of(ui.ctx());
    ui.add(egui::Label::new(RichText::new(s).size(13.0).color(t.dim)).wrap())
}

pub fn field_label(ui: &mut Ui, s: &str) {
    let t = Theme::of(ui.ctx());
    ui.label(RichText::new(s).font(semi(12.5)).color(t.dim));
}

/// Text with **the key bits** picked out in the accent colour.
pub fn marked(text: &str, size: f32, normal: Color32, hi: Color32, wrap: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    for (i, part) in text.split("**").enumerate() {
        let (font, color) = if i % 2 == 1 { (semi(size), hi) } else { (body(size), normal) };
        job.append(part, 0.0, egui::TextFormat { font_id: font, color, line_height: Some(size * 1.42), ..Default::default() });
    }
    job
}

pub fn marked_label(ui: &mut Ui, text: &str, size: f32) -> Response {
    let t = Theme::of(ui.ctx());
    let j = marked(text, size, t.dim, t.accent_text(), ui.available_width());
    ui.add(egui::Label::new(j).wrap())
}

/// A small rounded tag.
pub fn chip(ui: &mut Ui, s: &str, color: Color32) -> Response {
    let t = Theme::of(ui.ctx());
    let g = ui.painter().layout_no_wrap(s.to_string(), semi(11.5), color);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(18.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 20.0, mix(t.card, color, if t.dark { 0.17 } else { 0.10 }));
    ui.painter().galley(r.min + vec2(9.0, 4.0), g, color);
    resp
}

/// Lined-up slider: name, slider, value.
pub fn slider<N: egui::emath::Numeric>(ui: &mut Ui, name: &str, v: &mut N, range: std::ops::RangeInclusive<N>, suffix: &str) -> Response {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(96.0, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_width(96.0);
            ui.label(name);
        });
        ui.spacing_mut().interact_size.y = 26.0;
        ui.spacing_mut().slider_width = (ui.available_width() - 96.0).clamp(80.0, 520.0);
        let s = suffix.to_string();
        ui.add(egui::Slider::new(v, range).suffix(s))
    }).inner
}

pub fn progress(ui: &mut Ui, frac: Option<f32>, label: &str) {
    let t = Theme::of(ui.ctx());
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 10.0), Sense::hover());
    ui.painter().rect_filled(r, 5.0, mix(t.card, t.text, 0.14));
    match frac {
        Some(f) => {
            let f = ui.ctx().animate_value_with_time(resp.id, f.clamp(0.0, 1.0), 0.2);
            if f > 0.01 {
                grad(ui.painter(), Rect::from_min_size(r.min, vec2((r.width() * f).max(10.0), 10.0)), 5.0, t.accent, t.accent2);
            }
        }
        None => {
            let k = (ui.input(|i| i.time) * 0.8).fract() as f32;
            let seg = r.width() * 0.3;
            let x = r.left() + (r.width() + seg) * k - seg;
            let s = Rect::from_min_size(pos2(x, r.top()), vec2(seg, 10.0)).intersect(r);
            if s.width() > 2.0 {
                grad(ui.painter(), s, 5.0, t.accent, t.accent2);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
    if !label.is_empty() {
        dim(ui, label);
    }
}

/// "Nothing here yet" with a big icon.
pub fn empty(ui: &mut Ui, icon: &str, head: &str, text: &str) {
    let t = Theme::of(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.add_space(26.0);
        ui.label(RichText::new(icon).size(44.0).color(a(t.dim, 0.8)));
        ui.label(RichText::new(head).font(bold(16.0)));
        ui.set_max_width(420.0);
        ui.label(RichText::new(text).size(13.0).color(t.dim));
        ui.add_space(20.0);
    });
}

/// A text box styled like the rest.
pub fn text_edit<'t>(s: &'t mut String, hint: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(s).hint_text(RichText::new(hint).weak()).margin(egui::Margin::symmetric(11, 8)).desired_width(f32::INFINITY)
}

pub fn text_area<'t>(s: &'t mut String, hint: &str, rows: usize) -> egui::TextEdit<'t> {
    egui::TextEdit::multiline(s).hint_text(RichText::new(hint).weak()).margin(egui::Margin::symmetric(11, 9)).desired_width(f32::INFINITY).desired_rows(rows)
}

// ------------------------------------------------------------------------------------------------ pop-up messages
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Good,
    Info,
    Bad,
}

struct Toast {
    text: String,
    tone: Tone,
    born: Instant,
    life: Duration,
}

#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
}

impl Toasts {
    pub fn push(&mut self, tone: Tone, text: impl Into<String>) {
        let text = text.into();
        let life = Duration::from_millis((3200 + text.len() as u64 * 35).min(12_000));
        self.list.retain(|t| t.text != text);
        self.list.push(Toast { text, tone, born: Instant::now(), life });
        if self.list.len() > 4 {
            self.list.remove(0);
        }
    }
    pub fn good(&mut self, t: impl Into<String>) {
        self.push(Tone::Good, t);
    }
    pub fn info(&mut self, t: impl Into<String>) {
        self.push(Tone::Info, t);
    }
    pub fn bad(&mut self, t: impl Into<String>) {
        self.push(Tone::Bad, t);
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        self.list.retain(|t| t.born.elapsed() < t.life);
        if self.list.is_empty() {
            return;
        }
        let t = Theme::of(ctx);
        let mut close = None;
        egui::Area::new(Id::new("toasts")).order(egui::Order::Tooltip).anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0)).show(ctx, |ui| {
            for (i, x) in self.list.iter().enumerate() {
                let left = x.life.saturating_sub(x.born.elapsed()).as_secs_f32();
                ui.set_opacity((left / 0.3).min(x.born.elapsed().as_secs_f32() / 0.12).clamp(0.05, 1.0));
                let (icon, col) = match x.tone {
                    Tone::Good => (crate::icon_fill::CHECK_CIRCLE, t.ok),
                    Tone::Info => (crate::icon_fill::INFO, t.accent_text()),
                    Tone::Bad => (crate::icon_fill::WARNING_CIRCLE, t.bad),
                };
                egui::Frame::new().fill(t.card_hi).stroke(Stroke::new(1.0_f32, mix(t.border, col, 0.5))).corner_radius(12).inner_margin(egui::Margin::symmetric(14, 11))
                    .shadow(egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(90) })
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.set_max_width(400.0);
                            ui.label(RichText::new(icon).font(crate::fill_font(19.0)).color(col));
                            ui.add(egui::Label::new(RichText::new(&x.text).size(13.5)).wrap());
                            if icon_btn(ui, crate::icon::X, "Dismiss").clicked() {
                                close = Some(i);
                            }
                        });
                    });
                ui.add_space(4.0);
            }
        });
        if let Some(i) = close {
            self.list.remove(i);
        }
        ctx.request_repaint_after(Duration::from_millis(60));
    }
}

/// A dialog over a dimmed background. `add` returns true to close; clicking outside or Esc closes it too.
pub fn modal(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> bool) -> bool {
    let t = Theme::of(ctx);
    let max_h = ctx.screen_rect().height() - 90.0;
    let m = egui::Modal::new(Id::new(id)).backdrop_color(Color32::from_black_alpha(150))
        .frame(egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0_f32, t.border)).corner_radius(18).inner_margin(24)
            .shadow(egui::Shadow { offset: [0, 18], blur: 50, spread: 0, color: Color32::from_black_alpha(140) }))
        .show(ctx, |ui| {
            ui.set_width(width.min(ctx.screen_rect().width() - 80.0));
            ui.set_max_height(max_h);
            add(ui)
        });
    m.inner || m.should_close()
}

/// 1234567 bytes → "1.18 MB".
pub fn size_text(n: u64) -> String {
    let f = n as f64;
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.0} KB", f / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.2} MB", f / 1_048_576.0),
        _ => format!("{:.2} GB", f / 1_073_741_824.0),
    }
}
