//! Background Remover: AI cutout, magic wand, erase and restore brushes, and edge tidying.

use crate::ai::{self, MODELS};
use crate::common::*;
use crate::files;
use crate::jobs::Job;
use crate::player;
use crate::previews::Tool;
use egui::{pos2, vec2, Color32, ColorImage, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui};
use image::{GrayImage, RgbaImage};
use kit::ui::{self as kui, Btn};
use kit::{icon, Theme};
use media::cut;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Brush {
    Wand,
    Erase,
    Restore,
}

struct Doc {
    path: PathBuf,
    img: Arc<RgbaImage>,
    mask: GrayImage,
    undo: Vec<(Option<Arc<RgbaImage>>, GrayImage)>,
    tex: Option<TextureHandle>,
    /// What part of the texture is out of date: None = nothing.
    dirty: Option<(u32, u32, u32, u32)>,
}

impl Doc {
    fn new(path: PathBuf, img: RgbaImage) -> Doc {
        let mask = cut::mask_of(&img);
        Doc { path, dirty: Some((0, 0, img.width(), img.height())), img: Arc::new(img), mask, undo: vec![], tex: None }
    }
    fn all(&mut self) {
        self.dirty = Some((0, 0, self.img.width(), self.img.height()));
    }
    fn push(&mut self, with_img: bool) {
        // about 400 MB of steps at most
        let max = (400_000_000 / self.mask.len().max(1)).clamp(3, 40);
        if self.undo.len() >= max {
            self.undo.remove(0);
        }
        self.undo.push((with_img.then(|| self.img.clone()), self.mask.clone()));
    }
    fn undo(&mut self) -> bool {
        let Some((i, m)) = self.undo.pop() else { return false };
        if let Some(i) = i {
            self.img = i;
            self.tex = None;
        }
        self.mask = m;
        self.all();
        true
    }
    fn piece(&self, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> ColorImage {
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let (iw, src, mk) = (self.img.width() as usize, self.img.as_raw(), self.mask.as_raw());
        let mut px = Vec::with_capacity(w * h);
        for y in y0 as usize..y1 as usize {
            for x in x0 as usize..x1 as usize {
                let i = y * iw + x;
                px.push(Color32::from_rgba_unmultiplied(src[i * 4], src[i * 4 + 1], src[i * 4 + 2], mk[i]));
            }
        }
        ColorImage { size: [w, h], pixels: px }
    }
    fn texture(&mut self, ctx: &egui::Context) -> egui::TextureId {
        let opt = TextureOptions { magnification: egui::TextureFilter::Nearest, minification: egui::TextureFilter::Linear, ..Default::default() };
        match (&mut self.tex, self.dirty.take()) {
            (None, _) => self.tex = Some(ctx.load_texture("cutout", self.piece((0, 0, self.img.width(), self.img.height())), opt)),
            (Some(_), Some(d)) => {
                let c = self.piece(d);
                if let Some(t) = &mut self.tex {
                    t.set_partial([d.0 as usize, d.1 as usize], c, opt);
                }
            }
            _ => {}
        }
        self.tex.as_ref().map(|t| t.id()).unwrap_or_default()
    }
}

pub struct Cutout {
    doc: Option<Doc>,
    loading: Option<Job<(PathBuf, RgbaImage)>>,
    tool: Brush,
    tol: u8,
    size: f32,
    joined: bool,
    model: usize,
    ai: Option<Job<GrayImage>>,
    zoom: f32,
    /// Picture point at the middle of the view (0..1).
    centre: Pos2,
    last: Option<(f32, f32)>,
    fmt: usize,
    status: String,
}

impl Default for Cutout {
    fn default() -> Self {
        Cutout { doc: None, loading: None, tool: Brush::Wand, tol: 32, size: 30.0, joined: true, model: 0, ai: None, zoom: 1.0, centre: pos2(0.5, 0.5), last: None, fmt: 0, status: String::new() }
    }
}

const FMT: [(&str, &str); 3] = [("png", "PNG"), ("webp", "WebP"), ("avif", "AVIF")];

impl Cutout {
    pub fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.loading = Some(Job::start(ctx, move |_| {
            let mut a = media::load::file(&path, 1)?;
            Ok((path, a.frames.remove(0)))
        }));
    }
    pub fn load_bytes(&mut self, ctx: &egui::Context, name: String, b: Arc<Vec<u8>>, folder: PathBuf) {
        self.loading = Some(Job::start(ctx, move |_| {
            let mut a = media::load::bytes(&b, 1)?;
            Ok((folder.join(name), a.frames.remove(0)))
        }));
    }
    fn pick(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some(p) = files::pick("Choose a picture", "Pictures", &files::all_images(), false, &mut cx.s.last_dir).pop() {
            self.load(ctx, p);
        }
    }

    fn percent(&self, n: usize) -> String {
        let t = self.doc.as_ref().map_or(1, |d| d.mask.len().max(1));
        format!("{:.0}%", n as f64 / t as f64 * 100.0)
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        if let Some(p) = accept(cx, drops, &files::all_images(), "a picture Praxel can read").pop() {
            self.load(ui.ctx(), p);
        }
        if let Some(r) = self.loading.as_ref().and_then(|j| j.poll()) {
            self.loading = None;
            match r {
                Ok((p, img)) => {
                    let max = ui.input(|i| i.max_texture_side) as u32;
                    let big = img.width().max(img.height());
                    let img = if big > max { media::scale(&img, max as f64 / big as f64) } else { img };
                    self.doc = Some(Doc::new(p, img));
                    self.zoom = 1.0;
                    self.centre = pos2(0.5, 0.5);
                    self.ai = None;
                    self.status = "Press Cut it out, or click the background with the magic wand.".into();
                }
                Err(e) => cx.error("Couldn't open that picture", e),
            }
        }
        if let Some(r) = self.ai.as_ref().and_then(|j| j.poll()) {
            self.ai = None;
            match (r, &mut self.doc) {
                (Ok(m), Some(d)) if m.dimensions() == d.mask.dimensions() => {
                    d.push(false);
                    d.mask = m;
                    d.all();
                    self.status = "Done. Use Erase and Restore to fix anything it got wrong, or try another model.".into();
                }
                (Err(e), _) => {
                    self.status = "The AI cutout didn't finish.".into();
                    cx.error("AI cutout", e);
                }
                _ => {}
            }
        }
        if self.doc.is_none() {
            if self.loading.is_some() {
                kui::progress(ui, None, "Opening…");
            }
            if hero(ui, cx, Tool::Cutout, "Open a picture…", "Or drop a picture anywhere in this window.") {
                self.pick(ui.ctx(), cx);
            }
            return;
        }
        if ui.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z))) {
            if let Some(d) = &mut self.doc {
                d.undo();
            }
        }
        let (name, dims) = self.doc.as_ref().map(|d| (files::name(&d.path), d.img.dimensions())).unwrap_or_default();
        let again = file_bar(ui, icon::SCISSORS, &name, &format!("{} × {}", dims.0, dims.1), "Open another…");
        let mut save = None;
        let me = std::cell::RefCell::new(&mut *self);
        split(ui, 372.0, |ui| me.borrow_mut().controls(ui, &mut save), |ui| me.borrow_mut().canvas(ui));
        if let Some(how) = save {
            let ext = FMT[self.fmt].0;
            if let Some(d) = &self.doc {
                let out = cut::apply(&d.img, &d.mask);
                match media::encode_still(&out, ext, if ext == "webp" { 100 } else { 92 }) {
                    Ok(b) => {
                        let p = d.path.clone();
                        save_bytes(cx, how, &p, &format!("{} cutout.{ext}", files::stem(&p)), &b);
                    }
                    Err(e) => cx.error("Couldn't save", e),
                }
            }
        }
        if again {
            self.pick(ui.ctx(), cx);
        }
    }

    fn controls(&mut self, ui: &mut Ui, save: &mut Option<SaveTo>) {
        let t = Theme::of(ui.ctx());
        kui::card(ui, |ui| {
            kui::title(ui, "Remove the background for me");
            egui::ComboBox::from_id_salt("model").width(ui.available_width() - 8.0).selected_text(MODELS[self.model].name).show_ui(ui, |ui| {
                for (i, m) in MODELS.iter().enumerate() {
                    ui.selectable_value(&mut self.model, i, m.name);
                }
            });
            if let Some(j) = &self.ai {
                kui::progress(ui, Some(j.prog.get()).filter(|p| *p > 0.0), &j.prog.note());
                if ui.add(Btn::ghost("Stop").small()).clicked() {
                    j.prog.cancel();
                }
            } else {
                if ui.add(Btn::primary("Cut it out with AI").icon(icon::SPARKLE).wide(ui.available_width())).clicked() {
                    if let Some(d) = &self.doc {
                        let (img, m) = (d.img.clone(), &MODELS[self.model]);
                        self.ai = Some(Job::start(ui.ctx(), move |p| ai::cutout(&img, m, p)));
                    }
                }
                if !ai::engine_ready() || !ai::model_path(&MODELS[self.model]).exists() {
                    let mb = MODELS[self.model].mb + if ai::engine_ready() { 0 } else { 70 };
                    kui::dim(ui, &format!("Downloads about {mb} MB the first time, then works offline."));
                }
            }
            if ui.add(Btn::new("Clear from the edges").icon(icon::FRAME_CORNERS).wide(ui.available_width())).on_hover_text("Clears everything joined to the four corners that matches them.\nBest on a plain background.").clicked() {
                if let Some(d) = &mut self.doc {
                    let mut m = d.mask.clone();
                    let n = cut::from_edges(&d.img, &mut m, self.tol);
                    if n > 0 {
                        d.push(false);
                        d.mask = m;
                        d.all();
                    }
                    self.status = if n == 0 { "Nothing matched at the corners - try a higher Tolerance.".into() } else { format!("Cleared {} of the picture from the corners.", self.percent(n)) };
                }
            }
        });
        kui::card(ui, |ui| {
            kui::title(ui, "Touch up by hand");
            kui::segmented(ui, &mut self.tool, &[(Brush::Wand, "Magic wand"), (Brush::Erase, "Erase"), (Brush::Restore, "Restore")]);
            if self.tool == Brush::Wand {
                kui::slider(ui, "Tolerance", &mut self.tol, 0..=150, "").on_hover_text("How different a colour can be and still count as background.");
                kui::toggle(ui, &mut self.joined, "Only the area I click on").on_hover_text("On: clears the joined-up patch under the cursor.\nOff: clears that colour everywhere.");
            } else {
                kui::slider(ui, "Brush size", &mut self.size, 1.0..=300.0, " px");
            }
            ui.horizontal(|ui| {
                let n = self.doc.as_ref().map_or(0, |d| d.undo.len());
                if ui.add(Btn::new("Undo").icon(icon::ARROW_COUNTER_CLOCKWISE).small().enabled(n > 0)).on_hover_text("Ctrl+Z").clicked() {
                    if let Some(d) = &mut self.doc {
                        d.undo();
                    }
                }
                if ui.add(Btn::ghost("Start over").small()).clicked() {
                    if let Some(d) = &mut self.doc {
                        d.push(false);
                        d.mask = cut::mask_of(&d.img);
                        d.all();
                        self.status = "Back to the original picture.".into();
                    }
                }
            });
        });
        kui::card(ui, |ui| {
            kui::title(ui, "Tidy up the edges");
            ui.horizontal(|ui| {
                let mut edit = None;
                if ui.add(Btn::new("Soften").small()).on_hover_text("Blurs the cut edge slightly so it looks less jagged").clicked() {
                    edit = Some(true);
                }
                if ui.add(Btn::new("Tighten").small()).on_hover_text("Shaves a pixel off the edge to remove a colour halo").clicked() {
                    edit = Some(false);
                }
                if let (Some(e), Some(d)) = (edit, &mut self.doc) {
                    d.push(false);
                    d.mask = if e { cut::soften(&d.mask) } else { cut::tighten(&d.mask) };
                    d.all();
                    self.status = if e { "Softened the cut edge.".into() } else { "Pulled the edge in by a pixel.".into() };
                }
                if ui.add(Btn::new("Trim").small()).on_hover_text("Crops away the empty space around what's left").clicked() {
                    if let Some(d) = &mut self.doc {
                        match cut::bounds(&d.mask) {
                            None => self.status = "Everything is see-through - there's nothing left to trim to.".into(),
                            Some(b) if b == (0, 0, d.img.width(), d.img.height()) => self.status = "Nothing to trim - the subject already fills the picture.".into(),
                            Some((x0, y0, x1, y1)) => {
                                d.push(true);
                                d.img = Arc::new(image::imageops::crop_imm(&*d.img, x0, y0, x1 - x0, y1 - y0).to_image());
                                d.mask = image::imageops::crop_imm(&d.mask, x0, y0, x1 - x0, y1 - y0).to_image();
                                d.tex = None;
                                d.all();
                                self.zoom = 1.0;
                                self.status = format!("Trimmed to {} × {}.", x1 - x0, y1 - y0);
                            }
                        }
                    }
                }
            });
        });
        kui::card(ui, |ui| {
            ui.horizontal(|ui| {
                *save = save_buttons(ui, self.ai.is_none());
            });
            ui.horizontal(|ui| {
                ui.label("as");
                kui::segmented(ui, &mut self.fmt, &[(0, FMT[0].1), (1, FMT[1].1), (2, FMT[2].1)]);
            });
            ui.label(egui::RichText::new("The whole picture is saved, however far you've zoomed in.").size(12.0).color(t.dim));
        });
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let t = Theme::of(ui.ctx());
        let size = vec2(ui.available_width(), (ui.available_height() - 78.0).max(120.0));
        let (area, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        ui.painter().rect_filled(area, 12.0, t.field);
        let Some(d) = &mut self.doc else { return };
        let dims = vec2(d.img.width() as f32, d.img.height() as f32);
        let view = area.shrink(8.0);
        let base = (view.width() / dims.x).min(view.height() / dims.y).min(8.0);
        // zoom about the cursor
        if resp.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta.y + i.raw_scroll_delta.y * 0.0) / 220.0 + ui.input(|i| i.zoom_delta() - 1.0);
            if s.abs() > 0.0005 {
                let old = base * self.zoom;
                self.zoom = (self.zoom * (1.0 + s).clamp(0.5, 2.0)).clamp(1.0, 32.0);
                if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                    let off = p - view.center();
                    let k = base * self.zoom;
                    self.centre += vec2(off.x / dims.x, off.y / dims.y) * (1.0 / old - 1.0 / k);
                }
            }
        }
        let k = base * self.zoom;
        for b in [egui::PointerButton::Secondary, egui::PointerButton::Middle] {
            if resp.dragged_by(b) {
                let m = resp.drag_delta();
                self.centre -= vec2(m.x / dims.x, m.y / dims.y) / k;
            }
        }
        // keep the picture in view
        let half = vec2((view.width() / (dims.x * k)).min(1.0), (view.height() / (dims.y * k)).min(1.0)) / 2.0;
        self.centre = pos2(self.centre.x.clamp(half.x, 1.0 - half.x), self.centre.y.clamp(half.y, 1.0 - half.y));
        let r = Rect::from_min_size(view.center() - vec2(self.centre.x * dims.x, self.centre.y * dims.y) * k, dims * k);
        let clip = ui.painter().with_clip_rect(area.shrink(1.0).intersect(ui.clip_rect()));
        player::paint_checker(&clip, r.intersect(area), 0.0);
        let to_img = |p: Pos2| ((p.x - r.left()) / k, (p.y - r.top()) / k);
        let mut say = None;
        let busy = self.ai.is_some();
        if let Some(p) = resp.interact_pointer_pos().filter(|_| !busy) {
            let q = to_img(p);
            match self.tool {
                Brush::Wand => {
                    if resp.clicked_by(egui::PointerButton::Primary) && q.0 >= 0.0 && q.1 >= 0.0 && q.0 < dims.x && q.1 < dims.y {
                        let mut m = d.mask.clone();
                        let n = cut::wand(&d.img, &mut m, q.0 as u32, q.1 as u32, self.tol, self.joined);
                        d.push(false);
                        d.mask = m;
                        d.all();
                        say = Some(n);
                    }
                }
                b => {
                    if ui.input(|i| i.pointer.primary_pressed()) {
                        d.push(false);
                        self.last = None;
                    }
                    if ui.input(|i| i.pointer.primary_down()) {
                        let from = self.last.unwrap_or(q);
                        if let Some(z) = cut::stroke(&mut d.mask, from, q, self.size, if b == Brush::Erase { 0 } else { 255 }) {
                            d.dirty = Some(match d.dirty {
                                Some(o) => (o.0.min(z.0), o.1.min(z.1), o.2.max(z.2), o.3.max(z.3)),
                                None => z,
                            });
                        }
                        self.last = Some(q);
                    }
                }
            }
        }
        if ui.input(|i| i.pointer.primary_released()) {
            self.last = None;
        }
        let id = d.texture(ui.ctx());
        clip.image(id, r, kui::FULL_UV, Color32::WHITE);
        if let Some(p) = resp.hover_pos() {
            if self.tool != Brush::Wand {
                let rr = (self.size / 2.0 * k).max(1.5);
                clip.circle_stroke(p, rr, Stroke::new(3.0_f32, Color32::from_black_alpha(120)));
                clip.circle_stroke(p, rr, Stroke::new(1.4_f32, Color32::WHITE));
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                clip.circle_filled(p, 1.5, Color32::WHITE);
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
        if let Some(n) = say {
            self.status = format!("Cleared {} of the picture. If it took too much, Undo and lower the Tolerance.", self.percent(n));
        }
        ui.horizontal(|ui| {
            if kui::icon_btn(ui, icon::MINUS, "Zoom out").clicked() {
                self.zoom = (self.zoom / 1.4).max(1.0);
            }
            ui.label(format!("{:.0}%", k * 100.0));
            if kui::icon_btn(ui, icon::PLUS, "Zoom in").clicked() {
                self.zoom = (self.zoom * 1.4).min(32.0);
            }
            if ui.add(Btn::new("Fit").small()).clicked() {
                self.zoom = 1.0;
            }
            kui::dim(ui, "Scroll to zoom at the cursor. Drag with the right or middle button to move around.");
        });
        kui::dim(ui, &self.status);
    }
}
