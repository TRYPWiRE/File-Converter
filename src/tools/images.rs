//! Images: convert and resize pictures, many at a time.

use super::temp_file;
use crate::common::*;
use crate::files::{self, FORMATS};
use crate::jobs::Job;
use crate::media_ctx;
use crate::previews::Tool;
use egui::{vec2, Color32, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui};
use kit::ui::{self as kui, Btn};
use kit::{icon, semi};
use media::tools::OUTPUT_FORMATS;
use std::path::{Path, PathBuf};

/// Plenty for one go, and it keeps the list quick to draw.
const MAX: usize = 1000;

struct Done {
    tmp: PathBuf,
    ext: &'static str,
    bytes: u64,
    size: (u32, u32),
    frames: usize,
    thumb: image::RgbaImage,
}

enum State {
    Queued,
    Working(Job<Done>),
    Ready(Done, TextureHandle),
    Failed(String),
}

struct Item {
    path: PathBuf,
    bytes: u64,
    state: State,
    saved: Option<PathBuf>,
}

pub struct Images {
    items: Vec<Item>,
    from: Option<usize>,
    to: usize,
    quality: u8,
    moving: bool,
    size: SizeOpts,
    names: bool,
    confirm_delete: bool,
}

impl Default for Images {
    fn default() -> Self {
        Images { items: vec![], from: None, to: 0, quality: 92, moving: true, size: SizeOpts::default(), names: false, confirm_delete: false }
    }
}

fn convert(path: &Path, fmt: &'static str, quality: u8, spec: Option<media::Spec>, moving: bool, p: &crate::jobs::Prog) -> Result<Done, String> {
    p.set(0.05);
    let a = media::load::file(path, if moving { media::tools::MAX_FRAMES } else { 1 })?;
    p.set(0.35);
    let b = media::tools::convert(&a, fmt, quality, spec, moving, &media_ctx!(p))?;
    p.set(0.9);
    let tmp = temp_file(fmt);
    crate::settings::write_atomic(&tmp, &b).map_err(|e| format!("Couldn't write a temporary file: {e}"))?;
    let size = spec.map_or((a.width(), a.height()), |s| (s.w, s.h));
    let first = a.frames.first().ok_or("The picture is empty.")?;
    let frames = if moving && matches!(fmt, "gif" | "webp") { a.frames.len() } else { 1 };
    Ok(Done { tmp, ext: fmt, bytes: b.len() as u64, size, frames, thumb: media::resize_to_spec(first, &media::Spec { w: 88, h: 88, fit: media::Fit::Fill, upscale: true }) })
}

impl Images {
    pub fn add(&mut self, cx: &mut Cx, paths: Vec<PathBuf>) {
        let paths = accept(cx, paths, &files::all_images(), "a picture Praxel can read");
        let mut skipped = 0;
        for p in paths {
            if self.items.iter().any(|i| i.path == p) {
                continue;
            }
            if self.items.len() >= MAX {
                skipped += 1;
                continue;
            }
            let bytes = std::fs::metadata(&p).map_or(0, |m| m.len());
            self.items.push(Item { path: p, bytes, state: State::Queued, saved: None });
        }
        if skipped > 0 {
            cx.toasts.bad(format!("The list holds {MAX} files, so {skipped} weren't added. Clear the finished ones first."));
        }
    }

    fn open(&mut self, cx: &mut Cx) {
        let all = files::all_images();
        let (label, exts) = match self.from {
            Some(i) => (FORMATS[i].0, FORMATS[i].1),
            None => ("All supported pictures", all.as_slice()),
        };
        let got = files::pick("Choose pictures", label, exts, true, &mut cx.s.last_dir);
        self.add(cx, got);
    }

    fn save(&mut self, cx: &mut Cx, i: usize, how: SaveTo, folder: Option<&Path>, quiet: bool) -> bool {
        let it = &mut self.items[i];
        let State::Ready(d, _) = &it.state else { return false };
        let bytes = match std::fs::read(&d.tmp) {
            Ok(b) => b,
            Err(_) => {
                it.state = State::Queued;
                cx.toasts.bad(format!("{} needs converting again (its temporary file was cleaned up).", files::name(&it.path)));
                return false;
            }
        };
        let new = format!("{}.{}", files::stem(&it.path), if d.ext == "tiff" { "tif" } else { d.ext });
        let to = match folder {
            Some(f) => {
                let p = files::unique(&f.join(&new));
                files::write(&p, &bytes).map(|_| Some(p))
            }
            None if quiet => files::save_beside(&it.path, &new, &bytes).map(Some),
            None => Ok(save_bytes(cx, how, &it.path, &new, &bytes)),
        };
        match to {
            Ok(Some(p)) => {
                if cx.s.delete_originals && p != it.path {
                    if let Err(e) = files::recycle(&it.path) {
                        cx.toasts.bad(e);
                    }
                }
                self.items[i].saved = Some(p);
                true
            }
            Ok(None) => false,
            Err(e) => {
                cx.error("Couldn't save", e);
                false
            }
        }
    }

    fn save_all(&mut self, cx: &mut Cx, folder: Option<PathBuf>) {
        let list: Vec<usize> = (0..self.items.len()).filter(|&i| matches!(self.items[i].state, State::Ready(..)) && self.items[i].saved.is_none()).collect();
        let mut n = 0;
        for i in &list {
            if !self.save(cx, *i, SaveTo::Beside, folder.as_deref(), true) {
                break;
            }
            n += 1;
        }
        if n > 0 {
            cx.toasts.good(match folder {
                Some(f) => format!("Saved {n} file{} to {}", if n == 1 { "" } else { "s" }, f.display()),
                None => format!("Saved {n} file{} next to the original{}", if n == 1 { "" } else { "s" }, if n == 1 { "" } else { "s" }),
            });
        }
    }

    fn poll(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let mut ready = vec![];
        for (i, it) in self.items.iter_mut().enumerate() {
            let State::Working(j) = &it.state else { continue };
            match j.poll() {
                Some(Ok(d)) => {
                    let tex = ctx.load_texture("thumb", crate::player::to_color(&d.thumb), egui::TextureOptions::LINEAR);
                    it.state = State::Ready(d, tex);
                    ready.push(i);
                }
                Some(Err(e)) if e == crate::jobs::CANCELLED => it.state = State::Queued,
                Some(Err(e)) => it.state = State::Failed(e),
                None => {}
            }
        }
        if cx.s.auto_save {
            for i in ready {
                self.save(cx, i, SaveTo::Beside, None, true);
            }
        }
    }

    fn counts(&self) -> (usize, usize, usize, usize) {
        let mut c = (0, 0, 0, 0);
        for i in &self.items {
            match i.state {
                State::Queued => c.0 += 1,
                State::Working(_) => c.1 += 1,
                State::Ready(..) => c.2 += 1,
                State::Failed(_) => c.3 += 1,
            }
        }
        c
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        self.add(cx, drops);
        self.poll(ui.ctx(), cx);
        if self.items.is_empty() {
            if hero(ui, cx, Tool::Images, "Open pictures…", "Or drop pictures anywhere in this window.") {
                self.open(cx);
            }
            return;
        }
        let (queued, working, ready, failed) = self.counts();
        kui::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if ui.add(Btn::new("Open").icon(icon::FOLDER_OPEN)).clicked() {
                    self.open(cx);
                }
                ui.label("Convert from");
                let kinds: std::collections::BTreeSet<_> = self.items.iter().filter_map(|i| files::format_of(&i.path)).collect();
                let auto = match kinds.len() {
                    1 => format!("Auto ({})", FORMATS[*kinds.iter().next().unwrap_or(&0)].0),
                    0 => "Auto".into(),
                    _ => "Auto (mixed)".to_string(),
                };
                egui::ComboBox::from_id_salt("from").width(170.0).height(420.0).selected_text(self.from.map_or(auto.as_str(), |i| FORMATS[i].0)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.from, None, "All supported formats");
                    for (i, f) in FORMATS.iter().enumerate() {
                        ui.selectable_value(&mut self.from, Some(i), f.0);
                    }
                }).response.on_hover_text("Which files the Open window shows.\nPraxel works out what each file really is by itself.");
                ui.label("Convert to");
                egui::ComboBox::from_id_salt("to").width(120.0).height(360.0).selected_text(OUTPUT_FORMATS[self.to].1).show_ui(ui, |ui| {
                    for (i, f) in OUTPUT_FORMATS.iter().enumerate() {
                        ui.selectable_value(&mut self.to, i, f.1);
                    }
                });
                let fmt = OUTPUT_FORMATS[self.to].0;
                if matches!(fmt, "jpg" | "webp" | "avif") {
                    ui.label("Quality");
                    ui.spacing_mut().slider_width = 110.0;
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.add(egui::Slider::new(&mut self.quality, 10..=100).suffix("%")).on_hover_text(if fmt == "webp" { "100% saves without any loss at all." } else { "Higher looks better and makes a bigger file." });
                }
                if matches!(fmt, "gif" | "webp") {
                    kui::toggle(ui, &mut self.moving, "Keep animation");
                }
                let again = queued == 0 && ready + failed > 0;
                if working > 0 {
                    if ui.add(Btn::danger("Stop").icon(icon::STOP)).clicked() {
                        for i in &self.items {
                            if let State::Working(j) = &i.state {
                                j.prog.cancel();
                            }
                        }
                    }
                } else if ui.add(Btn::primary(if again { "Convert again" } else { "Convert" }).icon(icon::LIGHTNING).wide(130.0)).clicked() {
                    let (q, spec, mv) = (self.quality, self.size.spec(), self.moving);
                    for it in &mut self.items {
                        if matches!(it.state, State::Queued) || again {
                            let p = it.path.clone();
                            it.saved = None;
                            it.state = State::Working(Job::queue(ui.ctx(), move |pr| convert(&p, fmt, q, spec, mv, pr)));
                        }
                    }
                }
            });
            self.size.show(ui, "images");
        });

        let foot = 58.0;
        let h = (ui.available_height() - foot).max(160.0);
        let full = ui.available_width();
        let mut remove = None;
        let mut drop_row = None;
        let mut save = None;
        {
            let left = (full * 0.34).clamp(230.0, 360.0);
            panels(ui, left, h, |ui| {
                kui::card(ui, |ui| {
                    ui.set_height(h - 38.0);
                    kui::title(ui, &format!("Selected Files  ·  {queued}"));
                    if queued == 0 {
                        kui::dim(ui, "Everything's been converted. Drop more pictures here any time.");
                    }
                    let rows: Vec<usize> = (0..self.items.len()).filter(|&i| matches!(self.items[i].state, State::Queued)).collect();
                    egui::ScrollArea::vertical().id_salt("sel").auto_shrink([false, false]).show_rows(ui, 34.0, rows.len(), |ui, range| {
                        for &i in &rows[range] {
                            let it = &self.items[i];
                            ui.horizontal(|ui| {
                                ui.set_height(28.0);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if kui::icon_btn(ui, icon::X, "Remove from the list").clicked() {
                                        remove = Some(i);
                                    }
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(icon::IMAGE).size(17.0).color(cx.t.dim));
                                        ui.add(egui::Label::new(files::name(&it.path)).truncate()).on_hover_text(it.path.display().to_string());
                                    });
                                });
                            });
                        }
                    });
                });
            }, |ui| {
                kui::card(ui, |ui| {
                    ui.set_height(h - 38.0);
                    kui::title(ui, &format!("Completed  ·  {ready}"));
                    let rows: Vec<usize> = (0..self.items.len()).filter(|&i| !matches!(self.items[i].state, State::Queued)).collect();
                    if rows.is_empty() {
                        kui::empty(ui, icon::LIGHTNING, "Ready when you are", "Pick what to convert to, then press Convert. Finished files show up here with their new size.");
                    }
                    egui::ScrollArea::vertical().id_salt("done").auto_shrink([false, false]).show_rows(ui, 62.0, rows.len(), |ui, range| {
                        for &i in &rows[range] {
                            if let Some(a) = row(ui, cx, &self.items[i]) {
                                match a {
                                    RowAct::Save(h) => save = Some((i, h)),
                                    RowAct::Remove => drop_row = Some(i),
                                }
                            }
                        }
                    });
                });
            });
        }
        ui.horizontal(|ui| {
            ui.set_height(foot - 14.0);
            let left = self.items.iter().filter(|i| matches!(i.state, State::Ready(..)) && i.saved.is_none()).count();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Btn::primary("Save All").icon(icon::DOWNLOAD_SIMPLE).enabled(left > 0)).on_hover_text("Saves every finished file next to its original").clicked() {
                    self.save_all(cx, None);
                }
                if ui.add(Btn::new("Save All To…").enabled(left > 0)).clicked() {
                    if let Some(f) = files::pick_folder("Save everything to", &mut cx.s.last_dir) {
                        self.save_all(cx, Some(f));
                    }
                }
                if ui.add(Btn::new("Clear Completed").enabled(ready + failed > 0 && working == 0)).clicked() {
                    self.items.retain(|i| matches!(i.state, State::Queued));
                }
                if ui.add(Btn::ghost("File names").enabled(ready > 0)).on_hover_text("A list of the finished files' names, ready to copy").clicked() {
                    self.names = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let mut del = cx.s.delete_originals;
                    if kui::toggle(ui, &mut del, "Bin originals after saving").on_hover_text("Moves each original to the Recycle Bin once its new version is saved.").changed() {
                        if del { self.confirm_delete = true } else { cx.s.delete_originals = false }
                    }
                    kui::toggle(ui, &mut cx.s.auto_save, "Save as they finish");
                    if failed > 0 {
                        ui.label(RichText::new(format!("{failed} couldn't be converted")).color(cx.t.bad));
                    }
                });
            });
        });
        if let Some(i) = remove.or(drop_row) {
            self.items.remove(i);
        }
        if let Some((i, how)) = save {
            self.save(cx, i, how, None, false);
        }
        self.dialogs(ui.ctx(), cx);
    }

    fn dialogs(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if self.names {
            let list: Vec<String> = self.items.iter().filter(|i| matches!(i.state, State::Ready(..))).map(|i| match (&i.saved, &i.state) {
                (Some(p), _) => files::name(p),
                (None, State::Ready(d, _)) => format!("{}.{}", files::stem(&i.path), d.ext),
                _ => files::name(&i.path),
            }).collect();
            let mut text = list.join("\n");
            if kui::modal(ctx, "names", 480.0, |ui| {
                kui::title(ui, "File names");
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| ui.add(kui::text_area(&mut text, "", 10).interactive(true)));
                ui.horizontal(|ui| {
                    if ui.add(Btn::primary("Copy all").icon(icon::COPY)).clicked() {
                        ui.ctx().copy_text(list.join("\n"));
                        cx.toasts.good("Copied the file names.");
                    }
                    ui.add(Btn::ghost("Close")).clicked()
                }).inner
            }) {
                self.names = false;
            }
        }
        if self.confirm_delete && kui::modal(ctx, "bin", 420.0, |ui| {
            kui::title(ui, "Bin the originals after saving?");
            kui::dim(ui, "Each time a converted file is saved, its original goes to the Recycle Bin. You can restore it from there.");
            ui.horizontal(|ui| {
                if ui.add(Btn::primary("Yes, bin them")).clicked() {
                    cx.s.delete_originals = true;
                    return true;
                }
                ui.add(Btn::ghost("Keep originals")).clicked()
            }).inner
        }) {
            self.confirm_delete = false;
        }
    }
}

enum RowAct {
    Save(SaveTo),
    Remove,
}

fn row(ui: &mut Ui, cx: &Cx, it: &Item) -> Option<RowAct> {
    let t = cx.t;
    let mut act = None;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
    ui.painter().rect_filled(r, 10.0, kit::theme::mix(t.card, t.text, 0.04));
    let th = egui::Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2(42.0, 42.0));
    ui.painter().rect_filled(th, 7.0, t.field);
    let mut kid = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(egui::pos2(th.right() + 12.0, r.top()), r.max - vec2(10.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
    let ui2 = &mut kid;
    let label = |ui: &mut Ui, sub: &str, col: Color32| {
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.y = 3.0;
            let n = if cx.s.full_names { it.path.display().to_string() } else { files::name(&it.path) };
            ui.add(egui::Label::new(RichText::new(n).font(semi(13.5))).truncate()).on_hover_text(it.path.display().to_string());
            ui.add(egui::Label::new(RichText::new(sub).size(12.5).color(col)).truncate()).on_hover_text(sub);
        });
    };
    match &it.state {
        State::Ready(d, tex) => {
            crate::player::paint_checker(ui.painter(), th, 7.0);
            kui::image(ui.painter(), tex.id(), th, kui::FULL_UV, 7.0, Color32::WHITE);
            if ui2.add(Btn::new("Save To").small()).clicked() {
                act = Some(RowAct::Save(SaveTo::Choose));
            }
            if let Some(p) = &it.saved {
                if ui2.add(Btn::ghost("Saved").icon(icon::CHECK).small()).on_hover_text(format!("{}\nClick to show it in its folder", p.display())).clicked() {
                    if let Some(f) = p.parent() {
                        kit::window::open(&f.display().to_string());
                    }
                }
            } else if ui2.add(Btn::primary("Save").small()).clicked() {
                act = Some(RowAct::Save(SaveTo::Beside));
            }
            let f = if d.frames > 1 { format!("  ·  {} frames", d.frames) } else { String::new() };
            label(ui2, &format!("{}  ·  {} × {}{f}  ·  {}", d.ext.to_uppercase(), d.size.0, d.size.1, size_change(it.bytes, d.bytes)), if d.bytes <= it.bytes { t.ok } else { t.dim });
        }
        State::Working(j) => {
            ui2.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add_space(9.0);
                ui.add(egui::Label::new(RichText::new(files::name(&it.path)).font(semi(13.5))).truncate());
                let p = j.prog.get();
                kui::progress(ui, if p > 0.0 { Some(p) } else { None }, "");
            });
            ui.painter().text(th.center(), egui::Align2::CENTER_CENTER, icon::HOURGLASS_MEDIUM, semi(18.0), t.dim);
        }
        State::Failed(e) => {
            if kui::icon_btn(ui2, icon::X, "Remove from the list").clicked() {
                act = Some(RowAct::Remove);
            }
            label(ui2, e, t.bad);
            ui.painter().text(th.center(), egui::Align2::CENTER_CENTER, icon::WARNING, semi(20.0), t.bad);
        }
        State::Queued => {}
    }
    ui.painter().rect_stroke(th, 7.0, Stroke::new(1.0_f32, kui::a(t.border, 0.6)), StrokeKind::Inside);
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_to_every_format() {
        let dir = std::env::temp_dir().join(format!("praxel-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("in.png");
        image::RgbaImage::from_fn(120, 80, |x, y| image::Rgba([x as u8 * 2, y as u8 * 3, 80, if x < 20 { 0 } else { 255 }])).save(&src).unwrap();
        for (f, _) in OUTPUT_FORMATS {
            let p = crate::jobs::Prog::default();
            let d = convert(&src, f, 85, Some(media::Spec { w: 64, h: 64, fit: media::Fit::Fit, upscale: true }), true, &p).unwrap();
            let back = media::load::file(&d.tmp, 5).unwrap();
            assert!(back.width() >= 16, "{f}");
            if f != "ico" {
                assert_eq!((back.width(), back.height()), (64, 64), "{f}");
            }
            if matches!(f, "png" | "webp" | "avif" | "gif" | "tiff") {
                assert!(back.frames[0].get_pixel(2, 2)[3] < 40, "{f} keeps see-through padding");
            }
        }
        assert!(convert(&dir.join("missing.png"), "png", 90, None, true, &crate::jobs::Prog::default()).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
