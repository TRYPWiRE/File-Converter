//! WebP to GIF: many files at once, with quality, frame and width settings or a target size.

use super::temp_file;
use crate::common::*;
use crate::files;
use crate::jobs::Job;
use crate::media_ctx;
use crate::player::{view_copy, Player, VIEW_SIDE};
use crate::previews::Tool;
use egui::{RichText, Ui};
use kit::ui::{self as kui, Btn};
use kit::{icon, semi};
use media::tools::{fit_target, webp_to_gif, Optimised};
use std::path::PathBuf;

struct Done {
    tmp: PathBuf,
    bytes: u64,
    note: String,
}

enum State {
    Waiting,
    Working(Job<Done>),
    Ready(Done),
    Failed(String),
}

struct Item {
    path: PathBuf,
    bytes: u64,
    state: State,
    saved: bool,
}

pub struct WebpGif {
    items: Vec<Item>,
    quality: u32,
    frames: u32,
    width: u32,
    keep: bool,
    custom: Custom,
    view: Option<(PathBuf, Player)>,
    view_job: Option<Job<(PathBuf, Player)>>,
}

impl Default for WebpGif {
    fn default() -> Self {
        WebpGif { items: vec![], quality: 80, frames: 100, width: 400, keep: true, custom: Custom::default(), view: None, view_job: None }
    }
}

impl WebpGif {
    pub fn add(&mut self, cx: &mut Cx, paths: Vec<PathBuf>) {
        for p in accept(cx, paths, &["webp"], "a WebP") {
            if self.items.len() < 1000 && !self.items.iter().any(|i| i.path == p) {
                self.items.push(Item { bytes: std::fs::metadata(&p).map_or(0, |m| m.len()), path: p, state: State::Waiting, saved: false });
            }
        }
    }

    fn pick(&mut self, cx: &mut Cx) {
        let v = files::pick("Choose WebP files", "WebP", &["webp"], true, &mut cx.s.last_dir);
        self.add(cx, v);
    }

    fn run(&mut self, ctx: &egui::Context, target: Option<Target>) {
        let (q, fr, w) = (self.quality, self.frames, (!self.keep).then_some(self.width));
        for it in &mut self.items {
            if matches!(it.state, State::Working(_)) {
                continue;
            }
            let path = it.path.clone();
            it.saved = false;
            it.state = State::Working(Job::queue(ctx, move |p| {
                let a = media::load::file(&path, media::tools::MAX_FRAMES)?;
                p.set(0.15);
                let (b, note) = match target {
                    None => (webp_to_gif(&a, q, fr, w, &media_ctx!(p))?, format!("Quality {q}%")),
                    Some(t) => {
                        let quiet = media::tools::Ctx { progress: &|_| {}, cancelled: &|| p.stopped() };
                        // level 1..100 = quality 100..1; the frames and width you picked are kept
                        let r = fit_target(t.bytes(), &media_ctx!(p), |l| {
                            let bytes = webp_to_gif(&a, 101 - l, fr, w, &quiet)?;
                            Ok(Optimised { bytes, ext: "gif", level: l, width: 0, height: 0, frames: 0, met: true })
                        })?;
                        let n = if r.met { format!("Fits {} at quality {}%", t.name(), 101 - r.level) } else { format!("Still over {} at the lowest quality: try fewer frames or a smaller width", t.name()) };
                        (r.bytes, n)
                    }
                };
                let tmp = temp_file("gif");
                crate::settings::write_atomic(&tmp, &b).map_err(|e| e.to_string())?;
                Ok(Done { tmp, bytes: b.len() as u64, note })
            }));
        }
        self.view = None;
    }

    fn save(&mut self, cx: &mut Cx, i: usize, how: SaveTo) -> bool {
        let State::Ready(d) = &self.items[i].state else { return false };
        let Ok(b) = std::fs::read(&d.tmp) else {
            self.items[i].state = State::Waiting;
            return false;
        };
        let p = self.items[i].path.clone();
        let ok = save_bytes(cx, how, &p, &format!("{}.gif", files::stem(&p)), &b).is_some();
        self.items[i].saved |= ok;
        ok
    }

    fn show(&mut self, ctx: &egui::Context, i: usize) {
        let it = &self.items[i];
        let (path, from) = (it.path.clone(), if let State::Ready(d) = &it.state { d.tmp.clone() } else { it.path.clone() });
        self.view_job = Some(Job::start(ctx, move |_| {
            let a = media::load::file(&from, media::tools::MAX_FRAMES)?;
            let s = (a.width(), a.height());
            Ok((path, Player::new(view_copy(&a, VIEW_SIDE), s)))
        }));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        self.add(cx, drops);
        for it in &mut self.items {
            if let State::Working(j) = &it.state {
                match j.poll() {
                    Some(Ok(d)) => it.state = State::Ready(d),
                    Some(Err(e)) if e == crate::jobs::CANCELLED => it.state = State::Waiting,
                    Some(Err(e)) => it.state = State::Failed(e),
                    None => {}
                }
            }
        }
        if let Some(r) = self.view_job.as_ref().and_then(|j| j.poll()) {
            self.view_job = None;
            match r {
                Ok(v) => self.view = Some(v),
                Err(e) => cx.toasts.bad(e),
            }
        }
        if self.items.is_empty() {
            if hero(ui, cx, Tool::WebpGif, "Open WebP files…", "Or drop WebP files anywhere in this window.") {
                self.pick(cx);
            }
            return;
        }
        let busy = self.items.iter().any(|i| matches!(i.state, State::Working(_)));
        let ready = self.items.iter().filter(|i| matches!(i.state, State::Ready(_))).count();
        let (mut run, mut show, mut save, mut remove, mut open, mut all, mut clear) = (None, None, None, None, false, false, false);
        let me = &mut *self;
        let (items, view, custom) = (&me.items, &mut me.view, &mut me.custom);
        let (quality, frames, width, keep) = (&mut me.quality, &mut me.frames, &mut me.width, &mut me.keep);
        split(ui, 400.0, |ui| {
            kui::card(ui, |ui| {
                kui::title(ui, "GIF settings");
                kui::slider(ui, "Quality", quality, 1..=100, "%");
                kui::slider(ui, "Frames", frames, 10..=100, "%").on_hover_text("Fewer frames make a smaller file. The speed stays the same.");
                ui.add_enabled_ui(!*keep, |ui| kui::slider(ui, "Width", width, 50..=1000, " px"));
                kui::toggle(ui, keep, "Keep original width");
                kui::dim(ui, "These apply to every file in the list.");
                if busy {
                    if ui.add(Btn::danger("Stop").icon(icon::STOP)).clicked() {
                        items.iter().for_each(|i| if let State::Working(j) = &i.state { j.prog.cancel() });
                    }
                } else if ui.add(Btn::primary(if ready > 0 { "Convert again" } else { "Convert" }).icon(icon::SWAP).wide(150.0)).clicked() {
                    run = Some(None);
                }
            });
            kui::card(ui, |ui| {
                kui::title(ui, "Target size");
                kui::marked_label(ui, "Finds the **best quality that still fits**, file by file.", 13.5);
                if let Some(t) = target_grid(ui, "webp", custom, false, !busy) {
                    run = Some(Some(t));
                }
            });
        }, |ui| {
            let total = ui.available_height();
            let ph = if view.is_some() { (total * 0.42).max(150.0) } else { 0.0 };
            if let Some((p, v)) = view {
                preview_box(ui, ph, Some(v), "");
                kui::dim(ui, &format!("Preview of {}", files::name(p)));
            }
            ui.horizontal(|ui| {
                kui::title(ui, &format!("Files  ·  {}", items.len()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    open = ui.add(Btn::new("Add more…").icon(icon::PLUS).small()).clicked();
                });
            });
            egui::ScrollArea::vertical().id_salt("webps").max_height((ui.available_height() - 52.0).max(80.0)).auto_shrink([false, false]).show_rows(ui, 58.0, items.len(), |ui, range| {
                for i in range {
                    let it = &items[i];
                    egui::Frame::new().fill(cx.t.card).corner_radius(10).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.set_height(40.0);
                            if kui::icon_btn(ui, icon::X, "Remove").clicked() {
                                remove = Some(i);
                            }
                            if let State::Ready(_) = it.state {
                                if ui.add(Btn::new("Save To").small()).clicked() {
                                    save = Some((i, SaveTo::Choose));
                                }
                                let b = if it.saved { Btn::ghost("Saved").icon(icon::CHECK).small() } else { Btn::primary("Save").small() };
                                if ui.add(b).clicked() {
                                    save = Some((i, SaveTo::Beside));
                                }
                            }
                            if kui::icon_btn(ui, icon::EYE, "Show preview").clicked() {
                                show = Some(i);
                            }
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.add(egui::Label::new(RichText::new(files::name(&it.path)).font(semi(13.5))).truncate());
                                match &it.state {
                                    State::Waiting => { kui::dim(ui, &format!("{}  ·  waiting", kui::size_text(it.bytes))); }
                                    State::Working(j) => kui::progress(ui, Some(j.prog.get()), ""),
                                    State::Ready(d) => { ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}", size_change(it.bytes, d.bytes), d.note)).size(12.5).color(if d.bytes <= it.bytes { cx.t.ok } else { cx.t.dim })).truncate()); }
                                    State::Failed(e) => { ui.add(egui::Label::new(RichText::new(e).size(12.5).color(cx.t.bad)).truncate()).on_hover_text(e); }
                                }
                            });
                        });
                    });
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                all = ui.add(Btn::primary("Save All").icon(icon::DOWNLOAD_SIMPLE).enabled(items.iter().any(|i| matches!(i.state, State::Ready(_)) && !i.saved))).on_hover_text("Saves every finished GIF next to its WebP").clicked();
                clear = ui.add(Btn::new("Clear Completed").enabled(ready > 0 && !busy)).clicked();
            });
        });
        if open {
            self.pick(cx);
        }
        if let Some(t) = run {
            self.run(ui.ctx(), t);
        }
        if let Some(i) = show {
            self.show(ui.ctx(), i);
        }
        if let Some((i, h)) = save {
            self.save(cx, i, h);
        }
        if all {
            for i in 0..self.items.len() {
                if matches!(self.items[i].state, State::Ready(_)) && !self.items[i].saved && !self.save(cx, i, SaveTo::Beside) {
                    break;
                }
            }
        }
        if clear {
            self.items.retain(|i| !matches!(i.state, State::Ready(_) | State::Failed(_)));
            self.view = None;
        }
        if let Some(i) = remove {
            self.items.remove(i);
        }
    }
}
