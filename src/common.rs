//! Pieces every tool page shares: the opening screen, output size, target sizes, preview box and save buttons.

use crate::files;
use crate::player::Player;
use crate::previews::{self, Art, Tool};
use crate::settings::{Motion, Settings};
use egui::{vec2, Align2, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use kit::ui::{self as kui, Btn, Toasts};
use kit::{bold, icon, semi, Theme};
use media::{Fit, Spec};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Things a page asks the app to do.
pub enum Act {
    Open(Tool),
    Error(String, String),
    /// Send a picture to Overlay Studio (true = as the background).
    ToOverlay(bool, String, Arc<Vec<u8>>),
    ToCutout(String, Arc<Vec<u8>>),
}

pub struct Cx<'a> {
    pub s: &'a mut Settings,
    pub toasts: &'a mut Toasts,
    pub art: &'a Art,
    pub t: Theme,
    pub acts: &'a mut Vec<Act>,
}

impl Cx<'_> {
    pub fn error(&mut self, title: &str, msg: impl Into<String>) {
        let msg = msg.into();
        if msg != crate::jobs::CANCELLED {
            self.acts.push(Act::Error(title.into(), msg));
        }
    }
    pub fn saved(&mut self, p: &Path) {
        self.toasts.good(format!("Saved {}", p.display()));
    }
}

/// The clock for a preview: moving, or a still pose when it shouldn't.
pub fn preview_time(ctx: &egui::Context, m: Motion, hovered: bool, i: usize) -> f32 {
    let front = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    let run = front && match m { Motion::Always => true, Motion::Hover => hovered, Motion::Off => false };
    if run {
        ctx.request_repaint_after(Duration::from_millis(33));
        ctx.input(|x| x.time) as f32 + i as f32 * 0.9
    } else {
        previews::LOOP * 0.45
    }
}

pub fn dropped(ctx: &egui::Context) -> Vec<PathBuf> {
    ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect())
}

/// Only the files with one of `exts`; a message for the rest.
pub fn accept(cx: &mut Cx, paths: Vec<PathBuf>, exts: &[&str], what: &str) -> Vec<PathBuf> {
    let (ok, no): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| p.is_file() && exts.contains(&files::ext(p).as_str()));
    if let Some(p) = no.first() {
        cx.toasts.bad(if no.len() == 1 { format!("{} isn't {what}.", files::name(p)) } else { format!("{} files were skipped: they aren't {what}.", no.len()) });
    }
    ok
}

/// What a tool shows before you've opened anything: its preview, what it's good at, and one big button.
/// Returns true when the button is pressed.
pub fn hero(ui: &mut Ui, cx: &Cx, tool: Tool, button: &str, drop_text: &str) -> bool {
    let i = previews::info(tool);
    let t = cx.t;
    let mut go = false;
    let avail = ui.available_size();
    let wide = avail.x > 760.0;
    let h = if wide { (avail.y - 24.0).clamp(300.0, 440.0) } else { avail.y };
    ui.add_space(((avail.y - h) * 0.32).clamp(0.0, 90.0));
    let hover = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
    let f = kui::card_frame(&t).corner_radius(18).inner_margin(26).stroke(Stroke::new(if hover { 2.0_f32 } else { 1.0_f32 }, if hover { t.accent_text() } else { kui::a(t.border, 0.7) }));
    f.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let left_w = if wide { (ui.available_width() * 0.52).min(560.0) } else { ui.available_width().min(520.0) };
        let art = |ui: &mut Ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(left_w, left_w * 0.6), Sense::hover());
            previews::paint(tool, ui.painter(), r, preview_time(ui.ctx(), cx.s.previews, resp.hovered(), 0), cx.art, &t);
        };
        let mut words = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 9.0;
            ui.label(RichText::new(i.name).font(bold(27.0)));
            ui.add_space(2.0);
            for p in i.points {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(kit::icon_fill::CHECK_CIRCLE).font(kit::fill_font(17.0)).color(t.accent_text()));
                    kui::marked_label(ui, p, 14.5);
                });
            }
            ui.add_space(8.0);
            go = ui.add(Btn::primary(button).icon(if tool == Tool::Web { icon::GLOBE } else { icon::FOLDER_OPEN }).wide(180.0)).clicked();
            ui.label(RichText::new(drop_text).size(13.0).color(t.dim));
        };
        if wide {
            ui.horizontal(|ui| {
                art(ui);
                ui.add_space(22.0);
                ui.vertical(|ui| {
                    ui.add_space(((left_w * 0.6 - 270.0) / 2.0).max(0.0));
                    words(ui);
                });
            });
        } else {
            egui::ScrollArea::vertical().id_salt("hero").show(ui, |ui| {
                art(ui);
                ui.add_space(8.0);
                words(ui);
            });
        }
    });
    go
}

/// A bar with the open file and a button to change it. Returns true to pick another.
pub fn file_bar(ui: &mut Ui, ic: &str, title: &str, detail: &str, button: &str) -> bool {
    let t = Theme::of(ui.ctx());
    let mut go = false;
    egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0_f32, kui::a(t.border, 0.7))).corner_radius(12).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic).size(20.0).color(t.accent_text()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                go = ui.add(Btn::new(button).icon(icon::FOLDER_OPEN).small()).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(title).font(semi(14.0))).truncate());
                    ui.add(egui::Label::new(RichText::new(detail).size(13.0).color(t.dim)).truncate());
                });
            });
        });
    });
    go
}

// --------------------------------------------------------------------------------------------------- output size
pub const SIZES: [(&str, Option<(u32, u32)>); 10] = [
    ("Original size", None), ("Square 1:1 — 1080 × 1080", Some((1080, 1080))), ("Portrait 4:5 — 1080 × 1350", Some((1080, 1350))),
    ("Story / Reel 9:16 — 1080 × 1920", Some((1080, 1920))), ("Landscape 16:9 — 1920 × 1080", Some((1920, 1080))),
    ("Landscape 16:9 — 1280 × 720", Some((1280, 720))), ("Link preview 1.91:1 — 1200 × 630", Some((1200, 630))),
    ("Banner 3:1 — 1500 × 500", Some((1500, 500))), ("Icon 1:1 — 512 × 512", Some((512, 512))), ("Custom…", None),
];

#[derive(Clone, PartialEq)]
pub struct SizeOpts {
    preset: usize,
    w: u32,
    h: u32,
    fit: usize,
    upscale: bool,
}

impl Default for SizeOpts {
    fn default() -> Self {
        SizeOpts { preset: 0, w: 1080, h: 1080, fit: 0, upscale: true }
    }
}

impl SizeOpts {
    pub fn spec(&self) -> Option<Spec> {
        let (w, h) = if self.preset == SIZES.len() - 1 { (self.w, self.h) } else { SIZES[self.preset].1? };
        Some(Spec { w, h, fit: [Fit::Fit, Fit::Fill, Fit::Stretch][self.fit], upscale: self.upscale })
    }

    pub fn show(&mut self, ui: &mut Ui, id: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label("Output size");
            egui::ComboBox::from_id_salt((id, "size")).width(252.0).height(360.0).selected_text(SIZES[self.preset].0).show_ui(ui, |ui| {
                for (i, s) in SIZES.iter().enumerate() {
                    ui.selectable_value(&mut self.preset, i, s.0);
                }
            }).response.on_hover_text("Resize the output to a set shape - handy for social posts.\nChoose Custom… to type your own size.");
            if self.preset == SIZES.len() - 1 {
                ui.add(egui::DragValue::new(&mut self.w).range(1..=16384).suffix(" px"));
                ui.label("×");
                ui.add(egui::DragValue::new(&mut self.h).range(1..=16384).suffix(" px"));
            }
            if self.preset != 0 {
                let names = ["Fit — whole image, padded", "Fill — crop to fill", "Stretch — ignore ratio"];
                egui::ComboBox::from_id_salt((id, "fit")).width(200.0).selected_text(names[self.fit]).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut self.fit, i, *n);
                    }
                }).response.on_hover_text("Fit keeps the whole image and pads the gaps (see-through, or white where the format can't do that).\nFill crops the overflow so the frame is covered.\nStretch squashes the image to shape.");
                kui::toggle(ui, &mut self.upscale, "Allow upscaling").on_hover_text("Off: a picture smaller than the target is centred at its own size rather than blown up.");
            }
        });
    }
}

// -------------------------------------------------------------------------------------------------- target sizes
pub const MIBS: [u64; 8] = [1, 8, 10, 20, 25, 50, 100, 500];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Emoji,
    Sticker,
    Bytes(u64),
}

impl Target {
    pub fn bytes(self) -> u64 {
        match self {
            Target::Emoji => media::tools::DISCORD_EMOJI.0,
            Target::Sticker => media::tools::DISCORD_STICKER.0,
            Target::Bytes(b) => b,
        }
    }
    pub fn square(self) -> Option<u32> {
        match self {
            Target::Emoji => Some(media::tools::DISCORD_EMOJI.1),
            Target::Sticker => Some(media::tools::DISCORD_STICKER.1),
            Target::Bytes(_) => None,
        }
    }
    pub fn name(self) -> String {
        match self {
            Target::Emoji => "Discord Emoji".into(),
            Target::Sticker => "Discord Sticker".into(),
            Target::Bytes(b) => kui::size_text(b),
        }
    }
}

/// Custom target size, typed as a number of KB or MB.
#[derive(Default)]
pub struct Custom {
    open: bool,
    text: String,
    kb: bool,
}

/// The grid of target-size buttons.
pub fn target_grid(ui: &mut Ui, id: &str, custom: &mut Custom, discord: bool, enabled: bool) -> Option<Target> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if discord {
            for (t, tip) in [(Target::Emoji, "Fits within 128 × 128 px and under 256 KB"), (Target::Sticker, "Exactly 320 × 320 px and under 512 KB")] {
                if ui.add(Btn::new(&t.name()).icon(icon::DISCORD_LOGO).small().enabled(enabled)).on_hover_text(tip).clicked() {
                    out = Some(t);
                }
            }
        }
        for m in MIBS {
            if ui.add(Btn::new(&format!("{m} MB")).small().enabled(enabled)).on_hover_text(format!("Best quality that fits under {m} MB")).clicked() {
                out = Some(Target::Bytes(m * media::MIB));
            }
        }
        if ui.add(Btn::new("Custom…").small().enabled(enabled)).on_hover_text("Choose your own target size").clicked() {
            custom.open = true;
        }
    });
    if custom.open {
        let close = kui::modal(ui.ctx(), &format!("{id}-custom"), 340.0, |ui| {
            kui::title(ui, "Custom target size");
            ui.horizontal(|ui| {
                let r = ui.add(kui::text_edit(&mut custom.text, "e.g. 3.5").desired_width(130.0));
                if custom.text.is_empty() && !r.has_focus() {
                    r.request_focus();
                }
                kui::segmented(ui, &mut custom.kb, &[(false, "MB"), (true, "KB")]);
            });
            let v = custom.text.trim().replace(',', ".").parse::<f64>().ok().map(|v| (v * if custom.kb { 1024.0 } else { 1_048_576.0 }) as u64).filter(|v| *v >= 1024 && *v < 4 << 30);
            if v.is_none() && !custom.text.is_empty() {
                kui::dim(ui, "Type a number of at least 1 KB.");
            }
            let mut done = false;
            ui.horizontal(|ui| {
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.add(Btn::primary("Shrink to this").enabled(v.is_some())).clicked() || (enter && v.is_some()) {
                    out = v.map(Target::Bytes);
                    done = true;
                }
                done |= ui.add(Btn::ghost("Cancel")).clicked();
            });
            done
        });
        if close {
            custom.open = false;
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ preview + saving
/// A framed area showing the player, or a message.
pub fn preview_box(ui: &mut Ui, h: f32, player: Option<&mut Player>, empty: &str) -> Rect {
    let t = Theme::of(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h.max(80.0)), Sense::hover());
    ui.painter().rect_filled(r, 12.0, t.field);
    ui.painter().rect_stroke(r, 12.0, Stroke::new(1.0_f32, kui::a(t.border, 0.7)), StrokeKind::Inside);
    match player {
        Some(p) => {
            p.paint(ui, r.shrink(10.0));
        }
        None => {
            let g = ui.painter().layout(empty.to_string(), kit::body(14.0), t.dim, r.width() - 40.0);
            ui.painter().galley(Align2::CENTER_CENTER.align_size_within_rect(g.size(), r).min, g, t.dim);
        }
    }
    r
}

#[derive(PartialEq, Clone, Copy)]
pub enum SaveTo {
    Beside,
    Choose,
}

pub fn save_buttons(ui: &mut Ui, on: bool) -> Option<SaveTo> {
    let mut out = None;
    if ui.add(Btn::primary("Save").icon(icon::FLOPPY_DISK).enabled(on)).on_hover_text("Saves next to the original file").clicked() {
        out = Some(SaveTo::Beside);
    }
    if ui.add(Btn::new("Save To…").enabled(on)).on_hover_text("Choose a folder and file name").clicked() {
        out = Some(SaveTo::Choose);
    }
    out
}

/// Save `bytes` as "<stem><suffix>.<ext>" beside `source`, or wherever the person picks. Returns the path if saved.
pub fn save_bytes(cx: &mut Cx, how: SaveTo, source: &Path, new_name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let r = match how {
        SaveTo::Beside => files::save_beside(source, new_name, bytes),
        SaveTo::Choose => {
            let p = files::save_as(&files::unique(&source.with_file_name(new_name)), &files::ext(Path::new(new_name)))?;
            files::write(&p, bytes).map(|_| p)
        }
    };
    match r {
        Ok(p) => {
            cx.saved(&p);
            Some(p)
        }
        Err(e) => {
            cx.error("Couldn't save", e);
            None
        }
    }
}

/// "4.20 MB → 610 KB, 86% smaller".
pub fn size_change(before: u64, after: u64) -> String {
    let d = if after <= before { format!("{:.0}% smaller", (1.0 - after as f64 / before.max(1) as f64) * 100.0) } else { format!("{:.0}% bigger", (after as f64 / before.max(1) as f64 - 1.0) * 100.0) };
    format!("{} → {}  ·  {d}", kui::size_text(before), kui::size_text(after))
}

/// The page's working area: scrolls when the window is small.
pub fn page<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, add).inner
}

/// Two columns when there's room: a fixed one for settings and the rest.
pub fn split(ui: &mut Ui, left: f32, a: impl FnOnce(&mut Ui), b: impl FnOnce(&mut Ui)) {
    if ui.available_width() > left + 340.0 {
        let full = ui.available_rect_before_wrap();
        let (l, r) = (full.with_max_x(full.left() + left), full.with_min_x(full.left() + left + 16.0));
        let mut lu = ui.new_child(egui::UiBuilder::new().max_rect(l).layout(egui::Layout::top_down(egui::Align::Min)));
        page(&mut lu, "split-left", |ui| {
            ui.set_width(left - 12.0);
            a(ui)
        });
        let mut ru = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
        b(&mut ru);
        ui.advance_cursor_after_rect(full);
    } else {
        page(ui, "split-one", |ui| {
            a(ui);
            ui.allocate_ui(vec2(ui.available_width(), 460.0), b);
        });
    }
}

/// Two panels side by side, `h` high.
pub fn panels(ui: &mut Ui, left: f32, h: f32, a: impl FnOnce(&mut Ui), b: impl FnOnce(&mut Ui)) {
    let full = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), h));
    let down = egui::Layout::top_down(egui::Align::Min);
    a(&mut ui.new_child(egui::UiBuilder::new().id_salt("panel-a").max_rect(full.with_max_x(full.left() + left)).layout(down)));
    b(&mut ui.new_child(egui::UiBuilder::new().id_salt("panel-b").max_rect(full.with_min_x(full.left() + left + 12.0)).layout(down)));
    ui.advance_cursor_after_rect(full);
}
