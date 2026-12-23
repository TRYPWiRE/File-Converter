//! GIF Optimiser and Image Optimiser: a compression slider, or a target size that's met with the best quality.

use crate::common::*;
use crate::files;
use crate::jobs::Job;
use crate::media_ctx;
use crate::player::{view_copy, Player, VIEW_SIDE};
use crate::previews::Tool;
use egui::Ui;
use kit::ui::{self as kui, Btn};
use kit::icon;
use media::tools::{fit_target, optimise_gif, optimise_image, OptSettings, Optimised};
use media::Anim;
use std::path::PathBuf;
use std::sync::Arc;

struct Src {
    path: PathBuf,
    bytes: u64,
    anim: Arc<Anim>,
    view: Player,
}

struct Out {
    o: Optimised,
    view: Player,
    how: String,
}

pub struct Optimiser {
    gif: bool,
    src: Option<Src>,
    loading: Option<Job<(PathBuf, u64, Arc<Anim>, Anim)>>,
    level: u32,
    size: SizeOpts,
    custom: Custom,
    job: Option<(Job<(Optimised, Anim)>, Option<Target>)>,
    out: Option<Out>,
    before: bool,
}

impl Optimiser {
    pub fn new(gif: bool) -> Self {
        Optimiser { gif, src: None, loading: None, level: 40, size: SizeOpts::default(), custom: Custom::default(), job: None, out: None, before: false }
    }

    pub fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.loading = Some(Job::start(ctx, move |_| {
            let a = media::load::file(&path, media::tools::MAX_FRAMES)?;
            let v = view_copy(&a, VIEW_SIDE);
            Ok((path.clone(), std::fs::metadata(&path).map_or(0, |m| m.len()), Arc::new(a), v))
        }));
    }

    fn pick(&mut self, ui: &Ui, cx: &mut Cx) {
        let all = files::all_images();
        let (t, k, e): (_, _, &[&str]) = if self.gif { ("Choose a GIF", "GIF, WebP or animated PNG", &["gif", "webp", "png"]) } else { ("Choose a picture", "Pictures", &all) };
        if let Some(p) = files::pick(t, k, e, false, &mut cx.s.last_dir).pop() {
            self.load(ui.ctx(), p);
        }
    }

    fn run(&mut self, ctx: &egui::Context, target: Option<Target>) {
        let Some(s) = &self.src else { return };
        let (a, gif, level, spec) = (s.anim.clone(), self.gif, self.level, self.size.spec());
        let j = Job::start(ctx, move |p| {
            let c = media_ctx!(p);
            let make = |level: u32, square: Option<u32>, c: &media::tools::Ctx| {
                let o = OptSettings { level, square, spec };
                if gif { optimise_gif(&a, o, c) } else { optimise_image(&a.frames[0], a.any_transparency(), o) }
            };
            let o = match target {
                None => make(level, None, &c)?,
                Some(t) => {
                    let quiet = media::tools::Ctx { progress: &|_| {}, cancelled: &|| p.stopped() };
                    fit_target(t.bytes(), &c, |l| make(l, t.square(), &quiet))?
                }
            };
            let back = media::load::bytes(&o.bytes, media::tools::MAX_FRAMES)?;
            Ok((o, view_copy(&back, VIEW_SIDE)))
        });
        self.job = Some((j, target));
    }

    fn poll(&mut self, cx: &mut Cx) {
        if let Some(r) = self.loading.as_ref().and_then(|j| j.poll()) {
            self.loading = None;
            match r {
                Ok((path, bytes, anim, v)) => {
                    let size = (anim.width(), anim.height());
                    self.src = Some(Src { path, bytes, anim, view: Player::new(v, size) });
                    self.out = None;
                    self.job = None;
                }
                Err(e) => cx.error("Couldn't open that file", e),
            }
        }
        if let Some(r) = self.job.as_ref().and_then(|(j, _)| j.poll()) {
            let target = self.job.take().and_then(|x| x.1);
            match r {
                Ok((o, v)) => {
                    let how = match target {
                        None => format!("Compression {}%", o.level),
                        Some(t) if o.met => format!("Fits {} ({}% compression)", t.name(), o.level),
                        Some(t) => format!("As small as it goes, but still over {}", t.name()),
                    };
                    if let (Some(t), false) = (target, o.met) {
                        cx.toasts.bad(format!("Even the strongest setting is over {}. This is the smallest it gets.", t.name()));
                    }
                    self.before = false;
                    self.out = Some(Out { view: Player::new(v, (o.width, o.height)), o, how });
                }
                Err(e) => cx.error("Couldn't shrink that file", e),
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        let ok: Vec<&str> = if self.gif { vec!["gif", "webp", "png"] } else { files::all_images() };
        if let Some(p) = accept(cx, drops, &ok, if self.gif { "a GIF, WebP or animated PNG" } else { "a picture Praxel can read" }).pop() {
            self.load(ui.ctx(), p);
        }
        self.poll(cx);
        let Some(src) = &mut self.src else {
            if self.loading.is_some() {
                kui::progress(ui, None, "Opening…");
            }
            let (tool, b, d) = if self.gif { (Tool::GifOpt, "Open a GIF…", "Or drop a GIF anywhere in this window.") } else { (Tool::ImageOpt, "Open a picture…", "Or drop a picture anywhere in this window.") };
            if hero(ui, cx, tool, b, d) {
                self.pick(ui, cx);
            }
            return;
        };
        let f = if src.anim.animated() { format!("{} frames  ·  ", src.anim.frames.len()) } else { String::new() };
        let detail = format!("{} × {}  ·  {f}{}", src.anim.width(), src.anim.height(), kui::size_text(src.bytes));
        let again = file_bar(ui, if self.gif { icon::GIF } else { icon::IMAGE }, &files::name(&src.path), &detail, "Open another…");
        let busy = self.job.is_some();
        let mut run = None;
        let mut save = None;
        let (level, size, custom, out, job, before, gif) = (&mut self.level, &mut self.size, &mut self.custom, &mut self.out, &self.job, &mut self.before, self.gif);
        split(ui, 400.0, |ui| {
            kui::card(ui, |ui| {
                kui::title(ui, "Compression");
                kui::slider(ui, "Strength", level, 1..=100, "%").on_hover_text("Higher makes a smaller file. Low settings are hard to tell from the original.");
                size.show(ui, if gif { "gif-opt" } else { "img-opt" });
                if ui.add(Btn::primary("Optimise").icon(icon::ARROWS_IN).enabled(!busy).wide(150.0)).clicked() {
                    run = Some(None);
                }
            });
            kui::card(ui, |ui| {
                kui::title(ui, "Target size");
                kui::marked_label(ui, "Finds the **best quality that still fits**.", 13.5);
                if let Some(t) = target_grid(ui, if gif { "g" } else { "i" }, custom, true, !busy) {
                    run = Some(Some(t));
                }
            });
        }, |ui| {
            let foot = 104.0;
            let h = ui.available_height() - foot;
            match (&mut *out, *before) {
                (Some(o), false) => preview_box(ui, h, Some(&mut o.view), ""),
                _ => preview_box(ui, h, Some(&mut src.view), ""),
            };
            ui.horizontal(|ui| {
                if out.is_some() {
                    kui::segmented(ui, before, &[(true, "Before"), (false, "After")]);
                }
                match (job, &*out) {
                    (Some((j, _)), _) => {
                        ui.vertical(|ui| kui::progress(ui, Some(j.prog.get()), "Working…"));
                    }
                    (None, Some(o)) => {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(egui::RichText::new(size_change(src.bytes, o.o.bytes.len() as u64)).font(kit::semi(14.0)));
                            let fr = if o.o.frames > 1 { format!("  ·  {} frames", o.o.frames) } else { String::new() };
                            kui::dim(ui, &format!("{} × {}{fr}  ·  {}", o.o.width, o.o.height, o.how));
                        });
                    }
                    _ => {
                        kui::dim(ui, "Press Optimise, or pick a target size.");
                    }
                }
            });
            ui.horizontal(|ui| {
                save = save_buttons(ui, out.is_some() && !busy);
                if busy && ui.add(Btn::ghost("Stop")).clicked() {
                    if let Some((j, _)) = job {
                        j.prog.cancel();
                    }
                }
            });
        });
        if let (Some(how), Some(o), Some(s)) = (save, &self.out, &self.src) {
            let n = format!("{} optimised.{}", files::stem(&s.path), o.o.ext);
            let p = s.path.clone();
            save_bytes(cx, how, &p, &n, &o.o.bytes);
        }
        if let Some(t) = run {
            self.run(ui.ctx(), t);
        }
        if again {
            self.pick(ui, cx);
        }
    }
}
