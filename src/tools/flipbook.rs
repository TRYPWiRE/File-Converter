//! WebP Flipbook: sprite sheets and moving WebPs into GIFs, with the grid found automatically.

use crate::common::*;
use crate::files;
use crate::jobs::Job;
use crate::player::{view_copy, Player, VIEW_SIDE};
use crate::previews::Tool;
use egui::{pos2, Color32, Rect, Stroke, Ui};
use kit::icon;
use kit::ui::{self as kui, Btn};
use media::tools::{detect_grid, slice_sheet};
use media::{gif_out, Anim};
use std::path::PathBuf;
use std::sync::Arc;

struct Src {
    path: PathBuf,
    anim: Arc<Anim>,
    view: Player,
    grid: (u32, u32),
}

pub struct Flipbook {
    src: Option<Src>,
    loading: Option<Job<(PathBuf, Arc<Anim>, Anim, (u32, u32))>>,
    cols: String,
    rows: String,
    by_cols: bool,
    fps: u32,
    resize: bool,
    w: u32,
    h: u32,
    pngs: bool,
    clear: bool,
    shrink: bool,
    folder: Option<PathBuf>,
    show_grid: bool,
    job: Option<Job<(String, Option<(Anim, (u32, u32))>)>>,
    result: Option<Player>,
    status: String,
}

impl Default for Flipbook {
    fn default() -> Self {
        Flipbook {
            src: None, loading: None, cols: "Auto".into(), rows: "Auto".into(), by_cols: false, fps: 12, resize: false, w: 256, h: 256, pngs: false, clear: true,
            shrink: true, folder: None, show_grid: true, job: None, result: None, status: String::new(),
        }
    }
}

fn cell(s: &str, auto: u32) -> Result<u32, String> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("auto") {
        return Ok(auto);
    }
    s.parse::<u32>().ok().filter(|v| (1..=64).contains(v)).ok_or_else(|| "Rows and columns are numbers from 1 to 64, or Auto.".into())
}

/// Everything the job needs.
#[derive(Clone)]
struct Plan {
    cols: u32,
    rows: u32,
    by_cols: bool,
    fps: u32,
    size: Option<(u32, u32)>,
    clear: bool,
    shrink: bool,
}

/// The frames of a sheet (or of a moving picture, which keeps its own timing).
fn frames(a: &Anim, p: &Plan) -> Result<Anim, String> {
    let mut out = if a.animated() && p.cols * p.rows <= 1 {
        a.clone()
    } else {
        // trim leftover pixels so the grid divides exactly
        let f = &a.frames[0];
        let (w, h) = (f.width() / p.cols * p.cols, f.height() / p.rows * p.rows);
        let f = if (w, h) != f.dimensions() && w > 0 && h > 0 { image::imageops::crop_imm(f, 0, 0, w, h).to_image() } else { f.clone() };
        let v = slice_sheet(&f, p.cols, p.rows, !p.by_cols)?;
        // empty cells at the end aren't frames
        let used = v.iter().rposition(|f| f.pixels().any(|x| x[3] > 8)).map_or(v.len(), |i| i + 1);
        let v: Vec<_> = v.into_iter().take(used).collect();
        Anim { delays: vec![(1000.0 / p.fps.max(1) as f32).round() as u32; v.len()], frames: v }
    };
    if let Some((w, h)) = p.size {
        use rayon::prelude::*;
        out.frames = out.frames.par_iter().map(|f| media::resize(f, w, h)).collect();
    }
    if !p.clear && out.any_transparency() {
        for f in &mut out.frames {
            *f = image::DynamicImage::ImageRgb8(media::flatten(f, [255, 255, 255])).into_rgba8();
        }
    }
    Ok(out)
}

fn write_pngs(a: &Anim, folder: &std::path::Path, stem: &str, p: &crate::jobs::Prog) -> Result<(PathBuf, usize), String> {
    let d = files::unique(&folder.join(format!("{stem} frames")));
    std::fs::create_dir_all(&d).map_err(|e| format!("Couldn't make the folder {}: {e}", d.display()))?;
    use rayon::prelude::*;
    let digits = a.frames.len().to_string().len().max(2);
    let n = std::sync::atomic::AtomicUsize::new(0);
    a.frames.par_iter().enumerate().try_for_each(|(i, f)| {
        if p.stopped() {
            return Err(crate::jobs::CANCELLED.to_string());
        }
        files::write(&d.join(format!("{stem} {:0digits$}.png", i + 1)), &media::encode_still(f, "png", 0)?)?;
        p.set(n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f32 / a.frames.len() as f32);
        Ok(())
    })?;
    Ok((d, a.frames.len()))
}

impl Flipbook {
    pub fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.loading = Some(Job::start(ctx, move |_| {
            let a = media::load::file(&path, media::tools::MAX_FRAMES)?;
            let g = if a.animated() { (1, 1) } else { detect_grid(&a.frames[0]) };
            let v = view_copy(&a, VIEW_SIDE);
            Ok((path, Arc::new(a), v, g))
        }));
    }

    fn pick(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some(p) = files::pick("Choose a WebP or sprite sheet", "WebP and pictures", &["webp", "png", "gif", "avif", "jpg", "jpeg"], false, &mut cx.s.last_dir).pop() {
            self.load(ctx, p);
        }
    }

    fn plan(&self) -> Result<Plan, String> {
        let g = self.src.as_ref().map_or((1, 1), |s| s.grid);
        Ok(Plan { cols: cell(&self.cols, g.0)?, rows: cell(&self.rows, g.1)?, by_cols: self.by_cols, fps: self.fps, size: self.resize.then_some((self.w, self.h)), clear: self.clear, shrink: self.shrink })
    }

    fn run(&mut self, ctx: &egui::Context, cx: &mut Cx, gif: bool) {
        let plan = match self.plan() {
            Ok(p) => p,
            Err(e) => return cx.error("Check the grid", e),
        };
        let Some(s) = &self.src else { return };
        let (a, stem, also) = (s.anim.clone(), files::stem(&s.path), self.pngs);
        let folder = self.folder.clone().unwrap_or_else(|| s.path.parent().unwrap_or(std::path::Path::new(".")).to_path_buf());
        self.job = Some(Job::start(ctx, move |p| {
            let f = frames(&a, &plan)?;
            p.set(0.3);
            if !gif {
                let (d, n) = write_pngs(&f, &folder, &stem, p)?;
                return Ok((format!("Saved {n} PNG frame{} to {}", if n == 1 { "" } else { "s" }, d.display()), None));
            }
            let clear = plan.clear && f.has_alpha();
            let b = gif_out::encode(&f, &gif_out::Options { transparent: Some(clear), lossy: if plan.shrink { 6 } else { 0 }, ..Default::default() })?;
            let path = files::unique(&folder.join(format!("{stem}.gif")));
            files::write(&path, &b)?;
            let mut msg = format!("Saved {} ({} frames, {})", path.display(), f.frames.len(), kui::size_text(b.len() as u64));
            if also {
                let (d, n) = write_pngs(&f, &folder, &stem, p)?;
                msg += &format!(" and {n} PNG frames in {}", files::name(&d));
            }
            let size = (f.width(), f.height());
            Ok((msg, Some((view_copy(&f, VIEW_SIDE), size))))
        }));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        if let Some(p) = accept(cx, drops, &["webp", "png", "gif", "avif", "jpg", "jpeg"], "a WebP or sprite sheet").pop() {
            self.load(ui.ctx(), p);
        }
        if let Some(r) = self.loading.as_ref().and_then(|j| j.poll()) {
            self.loading = None;
            match r {
                Ok((path, anim, v, grid)) => {
                    let size = (anim.width(), anim.height());
                    self.status = if anim.animated() {
                        format!("A moving picture with {} frames: it keeps its own timing.", anim.frames.len())
                    } else if grid == (1, 1) {
                        "No grid found. If it's a sprite sheet, type the columns and rows yourself.".into()
                    } else {
                        format!("Found a grid of {} columns and {} rows.", grid.0, grid.1)
                    };
                    self.src = Some(Src { path, anim, view: Player::new(v, size), grid });
                    self.result = None;
                    self.cols = "Auto".into();
                    self.rows = "Auto".into();
                }
                Err(e) => cx.error("Couldn't open that file", e),
            }
        }
        if let Some(r) = self.job.as_ref().and_then(|j| j.poll()) {
            self.job = None;
            match r {
                Ok((msg, v)) => {
                    cx.toasts.good(&msg);
                    self.status = msg;
                    if let Some((a, s)) = v {
                        self.result = Some(Player::new(a, s));
                    }
                }
                Err(e) => cx.error("Couldn't convert it", e),
            }
        }
        if self.src.is_none() {
            if self.loading.is_some() {
                kui::progress(ui, None, "Opening…");
            }
            if hero(ui, cx, Tool::Flipbook, "Open a WebP or sheet…", "Or drop a WebP or sprite sheet anywhere in this window.") {
                self.pick(ui.ctx(), cx);
            }
            return;
        }
        let plan = self.plan();
        let Some(src) = &mut self.src else { return };
        let f = if src.anim.animated() { format!("  ·  {} frames", src.anim.frames.len()) } else { String::new() };
        let again = file_bar(ui, icon::GRID_FOUR, &files::name(&src.path), &format!("{} × {}{f}", src.anim.width(), src.anim.height()), "Open another…");
        let busy = self.job.is_some();
        let (mut run, mut detect) = (None, false);
        let anim = src.anim.animated();
        let (cols, rows, by_cols, fps, resize, w, h, pngs, clear, shrink, folder, job, status) = (&mut self.cols, &mut self.rows, &mut self.by_cols, &mut self.fps, &mut self.resize, &mut self.w,
            &mut self.h, &mut self.pngs, &mut self.clear, &mut self.shrink, &mut self.folder, &self.job, &self.status);
        let (view, result, show_grid) = (&mut src.view, &mut self.result, &mut self.show_grid);
        let last = &mut cx.s.last_dir;
        split(ui, 400.0, |ui| {
            kui::card(ui, |ui| {
                kui::title(ui, "Sprite sheet grid");
                ui.horizontal(|ui| {
                    ui.label("Columns");
                    ui.add(kui::text_edit(cols, "Auto").desired_width(60.0)).on_hover_text("Frames across. Auto lets the detector decide.");
                    ui.label("Rows");
                    ui.add(kui::text_edit(rows, "Auto").desired_width(60.0)).on_hover_text("Frames down. Auto lets the detector decide.");
                });
                detect = ui.add(Btn::new("Auto Detect Grid").icon(icon::MAGIC_WAND).small()).clicked();
                ui.horizontal(|ui| {
                    ui.label("Frame order");
                    kui::segmented(ui, by_cols, &[(false, "Row by row"), (true, "Column by column")]);
                });
                ui.add_enabled_ui(!anim, |ui| kui::slider(ui, "GIF speed", fps, 1..=50, " fps")).response.on_disabled_hover_text("A moving WebP keeps its own frame timings.");
            });
            kui::card(ui, |ui| {
                kui::title(ui, "Output");
                kui::toggle(ui, resize, "Resize each frame");
                if *resize {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(w).range(1..=8192).prefix("W ").suffix(" px"));
                        ui.add(egui::DragValue::new(h).range(1..=8192).prefix("H ").suffix(" px"));
                    });
                }
                kui::toggle(ui, clear, "Keep transparent background").on_hover_text("GIF transparency is all or nothing, so soft edges become either solid or fully clear. Off fills it with white.");
                kui::toggle(ui, shrink, "Optimise the GIF where possible");
                kui::toggle(ui, pngs, "Also export every frame as PNG");
                ui.horizontal(|ui| {
                    ui.label("Folder");
                    if ui.add(Btn::new("Browse…").small()).clicked() {
                        *folder = files::pick_folder("Where to save", last).or(folder.take());
                    }
                    ui.add(egui::Label::new(folder.as_ref().map_or("Same as the source".into(), |f| f.display().to_string())).truncate());
                });
                ui.horizontal(|ui| {
                    if ui.add(Btn::primary("Convert to GIF").icon(icon::GIF).enabled(!busy)).clicked() {
                        run = Some(true);
                    }
                    if ui.add(Btn::new("Export PNGs").enabled(!busy)).clicked() {
                        run = Some(false);
                    }
                });
                if let Some(j) = job {
                    kui::progress(ui, Some(j.prog.get()), "");
                }
            });
        }, |ui| {
            let showing_result = result.is_some();
            let hh = ui.available_height() - 78.0;
            let area = preview_box(ui, hh, Some(if let Some(r) = result { r } else { view }), "");
            if !showing_result && *show_grid && !anim {
                if let Ok(p) = &plan {
                    let r = crate::player::fit(egui::vec2(view.size.0 as f32, view.size.1 as f32), area.shrink(10.0));
                    draw_grid(ui, r, p.cols, p.rows, kit::Theme::of(ui.ctx()).accent_text());
                }
            }
            ui.horizontal(|ui| {
                let p = if let Some(r) = result { r } else { view };
                if p.frames() > 1 {
                    let (i, n) = (p.index(), p.frames());
                    if kui::icon_btn(ui, icon::CARET_LEFT, "Previous frame").clicked() {
                        p.go((i + n - 1) % n);
                    }
                    if ui.add(Btn::new(if p.playing { "Pause" } else { "Play" }).icon(if p.playing { icon::PAUSE } else { icon::PLAY }).small()).clicked() {
                        if p.playing { p.go(i) } else { p.play() }
                    }
                    if kui::icon_btn(ui, icon::CARET_RIGHT, "Next frame").clicked() {
                        p.go((i + 1) % n);
                    }
                    kui::dim(ui, &format!("Frame {} / {n}", i + 1));
                }
                if showing_result {
                    if ui.add(Btn::ghost("Back to the source").small()).clicked() {
                        *result = None;
                    }
                } else if !anim {
                    kui::toggle(ui, show_grid, "Show the grid");
                }
            });
            match &plan {
                Err(e) => { ui.colored_label(kit::Theme::of(ui.ctx()).bad, e); }
                Ok(_) => { kui::dim(ui, status); }
            }
        });
        if detect {
            if let Some(s) = &mut self.src {
                s.grid = detect_grid(&s.anim.frames[0]);
                (self.cols, self.rows) = (s.grid.0.to_string(), s.grid.1.to_string());
                self.status = format!("Detected {} columns and {} rows. Check the lines sit between the frames.", s.grid.0, s.grid.1);
                self.result = None;
            }
        }
        if let Some(g) = run {
            self.run(ui.ctx(), cx, g);
        }
        if again {
            self.pick(ui.ctx(), cx);
        }
    }
}

fn draw_grid(ui: &Ui, r: Rect, cols: u32, rows: u32, c: Color32) {
    for (w, col) in [(3.0_f32, Color32::from_black_alpha(130)), (1.4_f32, c)] {
        let s = Stroke::new(w, col);
        for i in 0..=cols {
            let x = r.left() + r.width() * i as f32 / cols as f32;
            ui.painter().line_segment([pos2(x, r.top()), pos2(x, r.bottom())], s);
        }
        for i in 0..=rows {
            let y = r.top() + r.height() * i as f32 / rows as f32;
            ui.painter().line_segment([pos2(r.left(), y), pos2(r.right(), y)], s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_to_frames() {
        // 3 x 2 cells of 20 px, the last one empty, plus 5 stray pixels
        let img = image::RgbaImage::from_fn(65, 40, |x, y| {
            let i = (y / 20) * 3 + x / 20;
            if x >= 60 || i == 5 { image::Rgba([0, 0, 0, 0]) } else { image::Rgba([i as u8 * 40, 10, 10, 255]) }
        });
        let p = Plan { cols: 3, rows: 2, by_cols: false, fps: 10, size: Some((10, 10)), clear: true, shrink: true };
        let f = frames(&Anim::still(img), &p).unwrap();
        assert_eq!((f.frames.len(), f.delays[0], f.width()), (5, 100, 10));
        assert_eq!(f.frames[4].get_pixel(5, 5)[0], 160);
        assert_eq!(cell(" auto ", 7).unwrap(), 7);
        assert!(cell("0", 1).is_err() && cell("x", 1).is_err());
    }
}
