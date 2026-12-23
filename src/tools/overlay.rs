//! Overlay Studio: one picture over another, dragged, snapped, scaled and faded - and still moving when saved.

use crate::common::*;
use crate::files;
use crate::jobs::Job;
use crate::media_ctx;
use crate::player::{view_copy, Player, VIEW_SIDE};
use crate::previews::Tool;
use egui::{pos2, vec2, Color32, Key, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use kit::ui::{self as kui, Btn};
use kit::{icon, semi, Theme};
use media::tools::{compose, write_anim};
use media::Anim;
use std::path::PathBuf;
use std::sync::Arc;

struct Layer {
    name: String,
    folder: PathBuf,
    anim: Arc<Anim>,
    view: Player,
}

type Loaded = (String, PathBuf, Arc<Anim>, Anim);

pub struct Overlay {
    /// Background, forefront.
    layers: [Option<Layer>; 2],
    loading: [Option<Job<Loaded>>; 2],
    /// Forefront's top-left, in background pixels.
    pos: (f32, f32),
    anchor: Option<usize>,
    margin: i32,
    inside: bool,
    scale: f32,
    opacity: u32,
    fmt: usize,
    job: Option<(Job<Vec<u8>>, PathBuf)>,
    grab: Option<(f32, f32)>,
}

impl Default for Overlay {
    fn default() -> Self {
        Overlay { layers: [None, None], loading: [None, None], pos: (0.0, 0.0), anchor: Some(4), margin: 0, inside: true, scale: 100.0, opacity: 100, fmt: 0, job: None, grab: None }
    }
}

const FMT: [(&str, &str); 4] = [("gif", "GIF"), ("webp", "WebP"), ("png", "PNG"), ("avif", "AVIF")];
const PLACES: [&str; 9] = ["Top left", "Top centre", "Top right", "Middle left", "Centre", "Middle right", "Bottom left", "Bottom centre", "Bottom right"];

impl Overlay {
    pub fn is_empty(&self) -> bool {
        self.layers.iter().all(Option::is_none) && self.loading.iter().all(Option::is_none)
    }

    pub fn load_path(&mut self, ctx: &egui::Context, slot: usize, p: PathBuf) {
        let folder = p.parent().map(PathBuf::from).unwrap_or_default();
        self.loading[slot] = Some(Job::start(ctx, move |_| {
            let a = media::load::file(&p, media::tools::MAX_FRAMES)?;
            let v = view_copy(&a, VIEW_SIDE);
            Ok((files::name(&p), folder, Arc::new(a), v))
        }));
    }
    pub fn load_bytes(&mut self, ctx: &egui::Context, slot: usize, name: String, folder: PathBuf, b: Arc<Vec<u8>>) {
        self.loading[slot] = Some(Job::start(ctx, move |_| {
            let a = media::load::bytes(&b, media::tools::MAX_FRAMES)?;
            let v = view_copy(&a, VIEW_SIDE);
            Ok((name, folder, Arc::new(a), v))
        }));
    }

    fn sizes(&self) -> Option<((f32, f32), (f32, f32))> {
        let b = self.layers[0].as_ref()?;
        let f = self.layers[1].as_ref()?;
        let k = self.scale / 100.0;
        Some(((b.anim.width() as f32, b.anim.height() as f32), ((f.anim.width() as f32 * k).round().max(1.0), (f.anim.height() as f32 * k).round().max(1.0))))
    }

    fn place(&mut self) {
        let Some(((bw, bh), (fw, fh))) = self.sizes() else { return };
        if let Some(a) = self.anchor {
            let m = self.margin as f32;
            self.pos.0 = [m, (bw - fw) / 2.0, bw - fw - m][a % 3];
            self.pos.1 = [m, (bh - fh) / 2.0, bh - fh - m][a / 3];
        }
        if self.inside {
            // a forefront bigger than the background can still slide around under it
            let (lx, hx) = ((bw - fw).min(0.0), (bw - fw).max(0.0));
            let (ly, hy) = ((bh - fh).min(0.0), (bh - fh).max(0.0));
            self.pos = (self.pos.0.clamp(lx, hx), self.pos.1.clamp(ly, hy));
        }
        self.pos = (self.pos.0.round(), self.pos.1.round());
    }

    fn pick(&mut self, ctx: &egui::Context, cx: &mut Cx, slot: usize) {
        let t = ["Choose the background", "Choose the picture on top"][slot];
        if let Some(p) = files::pick(t, "Pictures", &files::all_images(), false, &mut cx.s.last_dir).pop() {
            self.load_path(ctx, slot, p);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        for p in accept(cx, drops, &files::all_images(), "a picture Praxel can read").into_iter().take(2) {
            let slot = if self.layers[0].is_none() && self.loading[0].is_none() { 0 } else { 1 };
            self.load_path(ui.ctx(), slot, p);
        }
        for i in 0..2 {
            if let Some(r) = self.loading[i].as_ref().and_then(|j| j.poll()) {
                self.loading[i] = None;
                match r {
                    Ok((name, folder, anim, v)) => {
                        let s = (anim.width(), anim.height());
                        self.layers[i] = Some(Layer { name, folder, anim, view: Player::new(v, s) });
                        if let Some(((bw, bh), _)) = self.sizes() {
                            if i == 1 {
                                // a comfortable starting size
                                let f = self.layers[1].as_ref().map_or((1.0, 1.0), |f| (f.anim.width() as f32, f.anim.height() as f32));
                                self.scale = ((bw * 0.5 / f.0).min(bh * 0.6 / f.1) * 100.0).clamp(1.0, 100.0).round();
                                self.anchor = Some(4);
                            }
                        }
                        self.place();
                    }
                    Err(e) => cx.error("Couldn't open that picture", e),
                }
            }
        }
        if let Some(r) = self.job.as_ref().and_then(|j| j.0.poll()) {
            let to = self.job.take().map(|j| j.1).unwrap_or_default();
            match r.and_then(|b| files::write(&to, &b)) {
                Ok(()) => cx.saved(&to),
                Err(e) => cx.error("Couldn't save", e),
            }
        }
        if self.is_empty() {
            if hero(ui, cx, Tool::Overlay, "Open the background…", "Or drop two pictures in this window: the background first, then the one on top.") {
                self.pick(ui.ctx(), cx, 0);
            }
            return;
        }
        let me = std::cell::RefCell::new((&mut *self, cx));
        split(ui, 384.0, |ui| {
            let mut g = me.borrow_mut();
            let (s, cx) = &mut *g;
            s.controls(ui, cx);
        }, |ui| {
            let mut g = me.borrow_mut();
            g.0.canvas(ui);
        });
    }

    fn controls(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let t = cx.t;
        kui::card(ui, |ui| {
            kui::title(ui, "Layers");
            for i in 0..2 {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                    match &mut self.layers[i] {
                        Some(l) => { l.view.paint(ui, r); }
                        None => {
                            ui.painter().rect_filled(r, 8.0, t.field);
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, icon::PLUS, semi(20.0), t.dim);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        let n = match &self.layers[i] {
                            Some(l) => format!("{}  ·  {} × {}{}", l.name, l.anim.width(), l.anim.height(), if l.anim.animated() { format!("  ·  {} frames", l.anim.frames.len()) } else { String::new() }),
                            None if self.loading[i].is_some() => "Opening…".into(),
                            None => "Nothing yet".into(),
                        };
                        ui.label(RichText::new(["Background", "On top"][i]).font(semi(13.0)));
                        ui.add(egui::Label::new(RichText::new(n).size(12.5).color(t.dim)).truncate());
                        ui.horizontal(|ui| {
                            if ui.add(Btn::new("Import…").small()).clicked() {
                                self.pick(ui.ctx(), cx, i);
                            }
                            if self.layers[i].is_some() && ui.add(Btn::ghost("Clear").small()).clicked() {
                                self.layers[i] = None;
                            }
                        });
                    });
                });
            }
            if ui.add(Btn::new("Swap layers").icon(icon::ARROWS_DOWN_UP).small().enabled(self.layers.iter().all(Option::is_some))).clicked() {
                self.layers.swap(0, 1);
                self.place();
            }
        });
        let both = self.sizes().is_some();
        ui.add_enabled_ui(both, |ui| {
            kui::card(ui, |ui| {
                kui::title(ui, "Position");
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(132.0, 90.0), Sense::hover());
                    for i in 0..9 {
                        let c = Rect::from_min_size(r.min + vec2((i % 3) as f32 * 45.0, (i / 3) as f32 * 31.0), vec2(42.0, 28.0));
                        let resp = ui.interact(c, ui.id().with(("place", i)), Sense::click()).on_hover_text(PLACES[i]).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let on = self.anchor == Some(i);
                        ui.painter().rect_filled(c, 6.0, if on { t.soft_accent() } else { kit::theme::mix(t.card, t.text, if resp.hovered() { 0.16 } else { 0.08 }) });
                        let dot = pos2(c.left() + 9.0 + 12.0 * (i % 3) as f32, c.top() + 7.0 + 7.0 * (i / 3) as f32);
                        ui.painter().rect_filled(Rect::from_center_size(dot, vec2(9.0, 7.0)), 2.0, if on { t.accent_text() } else { t.dim });
                        if resp.clicked() {
                            self.anchor = Some(i);
                            self.place();
                        }
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let mut p = self.pos;
                            let a = ui.add(egui::DragValue::new(&mut p.0).prefix("X ").max_decimals(0)).changed();
                            let b = ui.add(egui::DragValue::new(&mut p.1).prefix("Y ").max_decimals(0)).changed();
                            if a || b {
                                self.pos = p;
                                self.anchor = None;
                                self.place();
                            }
                        });
                        if ui.add(egui::DragValue::new(&mut self.margin).range(0..=2000).prefix("Edge margin ").suffix(" px")).changed() {
                            self.place();
                        }
                    });
                });
                if kui::toggle(ui, &mut self.inside, "Keep it inside the background").changed() {
                    self.place();
                }
            });
            kui::card(ui, |ui| {
                kui::title(ui, "Size and look");
                if kui::slider(ui, "Scale", &mut self.scale, 1.0..=400.0, " %").changed() {
                    self.place();
                }
                ui.horizontal(|ui| {
                    for (n, f) in [("¼ width", 0.25), ("⅓ width", 1.0 / 3.0), ("½ width", 0.5), ("100%", 0.0)] {
                        if ui.add(Btn::new(n).small()).clicked() {
                            if let (Some(b), Some(l)) = (&self.layers[0], &self.layers[1]) {
                                self.scale = if f == 0.0 { 100.0 } else { b.anim.width() as f32 * f / l.anim.width() as f32 * 100.0 };
                                self.place();
                            }
                        }
                    }
                });
                kui::slider(ui, "Opacity", &mut self.opacity, 0..=100, " %");
            });
        });
        kui::card(ui, |ui| {
            kui::title(ui, "Save");
            kui::segmented(ui, &mut self.fmt, &[(0, FMT[0].1), (1, FMT[1].1), (2, FMT[2].1), (3, FMT[3].1)]);
            let moving = self.layers.iter().flatten().any(|l| l.anim.animated());
            let fmt = FMT[self.fmt].0;
            let still = matches!(fmt, "png" | "avif");
            let size = self.layers[0].as_ref().map_or(String::new(), |b| format!("{} × {}  ·  ", b.anim.width(), b.anim.height()));
            kui::dim(ui, &format!("{size}{}", match (moving, still) { (true, true) => "saves the first frame only. Pick GIF or WebP to keep it moving.", (true, false) => "keeps moving.", _ => "a still picture." }));
            if let Some((j, _)) = &self.job {
                kui::progress(ui, Some(j.prog.get()), "Rendering…");
            } else if ui.add(Btn::primary("Save picture…").icon(icon::FLOPPY_DISK).enabled(self.layers[0].is_some())).clicked() {
                self.save(ui.ctx());
            }
        });
    }

    fn save(&mut self, ctx: &egui::Context) {
        let Some(b) = &self.layers[0] else { return };
        let fmt = FMT[self.fmt].0;
        let want = files::unique(&b.folder.join(format!("{} overlay.{fmt}", files::stem(std::path::Path::new(&b.name)))));
        let Some(to) = files::save_as(&want, fmt) else { return };
        let (bg, fg) = (b.anim.clone(), self.layers[1].as_ref().map(|l| l.anim.clone()));
        let (pos, k, o, move_) = (self.pos, self.scale as f64 / 100.0, self.opacity as f64 / 100.0, matches!(fmt, "gif" | "webp"));
        self.job = Some((Job::start(ctx, move |p| {
            let a = compose(&bg, fg.as_deref(), pos.0 as i64, pos.1 as i64, k, o, move_, &media_ctx!(p))?;
            write_anim(&a, fmt)
        }), to));
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let t = Theme::of(ui.ctx());
        let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (ui.available_height() - 34.0).max(120.0)), Sense::click_and_drag());
        ui.painter().rect_filled(area, 12.0, t.field);
        ui.painter().rect_stroke(area, 12.0, Stroke::new(1.0_f32, kui::a(t.border, 0.7)), StrokeKind::Inside);
        let sizes = self.sizes();
        let [bg, fg] = &mut self.layers;
        let Some(b) = bg else {
            ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, "Import a background to start", kit::body(14.0), t.dim);
            return;
        };
        let br = b.view.paint(ui, area.shrink(12.0));
        if let (Some(f), Some(((bw, _), (fw, fh)))) = (fg, sizes) {
            let k = br.width() / bw;
            let r = Rect::from_min_size(br.min + vec2(self.pos.0, self.pos.1) * k, vec2(fw, fh) * k);
            if let Some(id) = f.view.texture(ui.ctx()) {
                let p = ui.painter().with_clip_rect(br);
                kui::image(&p, id, r, kui::FULL_UV, 0.0, Color32::from_white_alpha((self.opacity * 255 / 100) as u8));
            }
            let over = resp.hover_pos().is_some_and(|p| r.contains(p));
            if over || self.grab.is_some() {
                ui.ctx().set_cursor_icon(if self.grab.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                ui.painter().with_clip_rect(area).rect_stroke(r, 0.0, Stroke::new(1.5_f32, t.accent_text()), StrokeKind::Middle);
            }
            if resp.drag_started() {
                if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                    if r.contains(p) {
                        self.grab = Some(((p.x - r.left()) / k, (p.y - r.top()) / k));
                    }
                }
            }
            if let (Some(g), Some(p)) = (self.grab, resp.interact_pointer_pos()) {
                self.pos = ((p.x - br.left()) / k - g.0, (p.y - br.top()) / k - g.1);
                self.anchor = None;
                self.place();
            }
            if resp.drag_stopped() {
                self.grab = None;
            }
            if resp.clicked() {
                resp.request_focus();
            }
            if resp.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
                let d = ui.input(|i| {
                    let s = if i.modifiers.shift { 10.0 } else { 1.0 };
                    let n = |k: Key| i.num_presses(k) as f32 * s;
                    (n(Key::ArrowRight) - n(Key::ArrowLeft), n(Key::ArrowDown) - n(Key::ArrowUp))
                });
                if d != (0.0, 0.0) {
                    self.pos = (self.pos.0 + d.0, self.pos.1 + d.1);
                    self.anchor = None;
                    self.place();
                }
            }
        }
        kui::dim(ui, "Drag the top picture to move it, or click it and use the arrow keys (Shift moves 10 px).");
    }
}
