//! Video to GIF: pick a stretch of a video and turn it into a GIF (or a much smaller moving WebP).

use crate::common::*;
use crate::files;
use crate::jobs::Job;
use crate::player::{view_copy, Player, VIEW_SIDE};
use crate::previews::Tool;
use crate::video::{Info, Reply, Request, VideoReader};
use egui::{RichText, Ui};
use kit::icon;
use kit::ui::{self as kui, Btn};
use media::Anim;
use std::path::PathBuf;

pub const EXTS: &[&str] = &["mp4", "mov", "m4v", "webm", "mkv"];
const MAX_LEN: f64 = 20.0;

struct Src {
    path: PathBuf,
    reader: VideoReader,
    info: Option<Info>,
}

pub struct VideoGif {
    src: Option<Src>,
    start: f64,
    length: f64,
    fps: u32,
    width: u32,
    keep_width: bool,
    webp: bool,
    tag: u64,
    clip: Option<(u64, f32)>,
    frame: Option<Player>,
    frame_at: usize,
    encode: Option<Job<(Vec<u8>, Anim, (u32, u32))>>,
    out: Option<(Vec<u8>, Player, &'static str)>,
    log: Vec<String>,
}

impl Default for VideoGif {
    fn default() -> Self {
        VideoGif { src: None, start: 0.0, length: 3.0, fps: 10, width: 320, keep_width: false, webp: false, tag: 0, clip: None, frame: None, frame_at: usize::MAX, encode: None, out: None, log: vec![] }
    }
}

pub fn time_text(t: f64) -> String {
    let m = (t / 60.0).floor();
    format!("{}:{:05.2}", m, t - m * 60.0)
}

impl VideoGif {
    fn say(&mut self, s: impl Into<String>) {
        self.log.push(format!("[{}] {}", clock(), s.into()));
        if self.log.len() > 300 {
            self.log.remove(0);
        }
    }

    pub fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.say(format!("Opening {} ({})", files::name(&path), kui::size_text(std::fs::metadata(&path).map_or(0, |m| m.len()))));
        self.src = Some(Src { reader: VideoReader::open(path.clone(), ctx.clone()), path, info: None });
        self.start = 0.0;
        self.out = None;
        self.frame = None;
        self.frame_at = usize::MAX;
        self.clip = None;
        self.encode = None;
    }

    fn poll(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let replies: Vec<Reply> = self.src.as_ref().map(|s| s.reader.rx.try_iter().collect()).unwrap_or_default();
        for r in replies {
            match r {
                Reply::Opened(Ok(i)) => {
                    self.say(format!("{} × {}, {}, {:.1} fps, {}", i.width, i.height, time_text(i.duration), i.fps, i.codec));
                    self.length = self.length.min(i.duration).max(0.1);
                    if let Some(s) = &mut self.src {
                        s.info = Some(i);
                    }
                }
                Reply::Opened(Err(e)) => {
                    self.say(format!("Couldn't open it: {e}"));
                    self.src = None;
                    cx.error("Couldn't open that video", e);
                }
                Reply::Frame { image: Ok(img), .. } => {
                    let size = (img.width(), img.height());
                    self.frame = Some(Player::new(Anim::still(img), size));
                }
                Reply::Frame { image: Err(e), .. } => self.say(e),
                Reply::Progress { tag, done } => {
                    if let Some(c) = self.clip.as_mut().filter(|c| c.0 == tag) {
                        c.1 = done;
                    }
                }
                Reply::Clip { tag, frames } => {
                    if self.clip.is_none_or(|c| c.0 != tag) {
                        continue;
                    }
                    self.clip = None;
                    match frames {
                        Ok((frames, delay)) => {
                            self.say(format!("Read {} frames, writing the {}…", frames.len(), if self.webp { "WebP" } else { "GIF" }));
                            let webp = self.webp;
                            self.encode = Some(Job::start(ctx, move |p| {
                                p.set(0.2);
                                let a = Anim { delays: vec![delay; frames.len()], frames };
                                let b = if webp { media::webp_out::encode_lossy(&a, 82.0, 0)? } else { media::gif_out::encode(&a, &Default::default())? };
                                p.set(0.9);
                                let back = media::load::bytes(&b, media::tools::MAX_FRAMES)?;
                                Ok((b, view_copy(&back, VIEW_SIDE), (a.width(), a.height())))
                            }));
                        }
                        Err(e) => {
                            self.say(e.clone());
                            cx.error("Couldn't make the GIF", e);
                        }
                    }
                }
            }
        }
        if let Some(r) = self.encode.as_ref().and_then(|j| j.poll()) {
            self.encode = None;
            match r {
                Ok((b, v, size)) => {
                    self.say(format!("Done: {} × {}, {}", size.0, size.1, kui::size_text(b.len() as u64)));
                    self.out = Some((b, Player::new(v, size), if self.webp { "webp" } else { "gif" }));
                }
                Err(e) => cx.error("Couldn't make the GIF", e),
            }
        }
    }

    fn pick(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some(p) = files::pick("Choose a video", "Videos", EXTS, false, &mut cx.s.last_dir).pop() {
            self.load(ctx, p);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        if let Some(p) = accept(cx, drops, EXTS, "a video Praxel can read (MP4, MOV, M4V, WebM or MKV)").pop() {
            self.load(ui.ctx(), p);
        }
        self.poll(ui.ctx(), cx);
        let Some(src) = &self.src else {
            if hero(ui, cx, Tool::VideoGif, "Open a video…", "MP4, MOV, M4V, WebM or MKV. Or drop one anywhere in this window.") {
                self.pick(ui.ctx(), cx);
            }
            return;
        };
        let Some(info) = src.info.clone() else {
            kui::progress(ui, None, "Opening the video…");
            return;
        };
        let detail = format!("{} × {}  ·  {}  ·  {:.0} fps  ·  {}", info.width, info.height, time_text(info.duration), info.fps, info.codec);
        let again = file_bar(ui, icon::FILM_STRIP, &files::name(&src.path), &detail, "Open another…");
        let busy = self.clip.is_some() || self.encode.is_some();
        // the picture at the chosen start, until there's a GIF to show
        let at = info.frame_at(self.start);
        if self.out.is_none() && !busy && at != self.frame_at {
            self.frame_at = at;
            self.tag += 1;
            src.reader.send(Request::Frame { index: at, max_side: VIEW_SIDE, tag: self.tag });
        }
        let mut go = false;
        let mut stop = false;
        let mut save = None;
        let mut changed = false;
        {
            let me = &mut *self;
            let (log, out, frame, clip, encode) = (&me.log, &mut me.out, &mut me.frame, me.clip, &me.encode);
            let (start, length, fps, width, keep, webp) = (&mut me.start, &mut me.length, &mut me.fps, &mut me.width, &mut me.keep_width, &mut me.webp);
            split(ui, 420.0, |ui| {
                kui::card(ui, |ui| {
                    kui::title(ui, "GIF settings");
                    let max = (info.duration - 0.05).max(0.0);
                    changed |= kui::slider(ui, "Start time", start, 0.0..=max, " s").changed();
                    let longest = (info.duration - *start).clamp(0.1, MAX_LEN);
                    *length = length.min(longest);
                    changed |= kui::slider(ui, "Length", length, 0.1..=longest, " s").changed();
                    changed |= kui::slider(ui, "Frame rate", fps, 5..=30, " fps").changed();
                    ui.add_enabled_ui(!*keep, |ui| changed |= kui::slider(ui, "Width", width, 100..=1280, " px").changed());
                    changed |= kui::toggle(ui, keep, &format!("Keep original ({} px)", info.width)).changed();
                    ui.horizontal(|ui| {
                        ui.label("Save as");
                        changed |= kui::segmented(ui, webp, &[(false, "GIF"), (true, "WebP")]);
                        kui::dim(ui, if *webp { "Much smaller; Discord and browsers play it." } else { "Plays everywhere." });
                    });
                    if !busy {
                        go = ui.add(Btn::primary("Generate Preview").icon(icon::PLAY).wide(190.0)).clicked();
                    } else {
                        stop = ui.add(Btn::danger("Stop").icon(icon::STOP)).clicked();
                    }
                });
                kui::card(ui, |ui| {
                    kui::title(ui, "Log");
                    egui::ScrollArea::vertical().id_salt("log").max_height(130.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                        for l in log {
                            ui.label(RichText::new(l).font(egui::FontId::monospace(11.5)).color(kit::Theme::of(ui.ctx()).dim));
                        }
                    });
                });
            }, |ui| {
                let h = ui.available_height() - 92.0;
                match out {
                    Some((_, p, _)) => preview_box(ui, h, Some(p), ""),
                    None => preview_box(ui, h, frame.as_mut(), "Loading the frame…"),
                };
                ui.horizontal(|ui| {
                    if let Some((_, f)) = clip {
                        ui.vertical(|ui| kui::progress(ui, Some(f * 0.8), "Reading the video…"));
                    } else if let Some(j) = encode {
                        ui.vertical(|ui| kui::progress(ui, Some(0.8 + 0.2 * j.prog.get()), "Writing the file…"));
                    } else if let Some((b, p, e)) = out {
                        ui.label(RichText::new(format!("{}  ·  {} × {}  ·  {} frames", kui::size_text(b.len() as u64), p.size.0, p.size.1, p.frames())).font(kit::semi(14.0)));
                        kui::dim(ui, &format!("The real {} file size.", e.to_uppercase()));
                    } else {
                        kui::dim(ui, "This is the first frame. Press Generate Preview to see it move, with its real file size.");
                    }
                });
                ui.horizontal(|ui| save = save_buttons(ui, out.is_some() && clip.is_none() && encode.is_none()));
            });
        }
        if changed && self.out.take().is_some() {
            self.frame_at = usize::MAX;
        }
        if stop {
            if let Some(s) = &self.src {
                s.reader.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.encode = None;
            self.clip = None;
            self.say("Stopped.");
        }
        if go {
            self.tag += 1;
            self.clip = Some((self.tag, 0.0));
            self.out = None;
            let w = if self.keep_width { 0 } else { self.width };
            self.say(format!("Start {}, length {:.2} s, {} fps, width {}", time_text(self.start), self.length, self.fps, if w == 0 { "original".into() } else { format!("{w} px") }));
            if let Some(s) = &self.src {
                s.reader.send(Request::Clip { start: self.start, length: self.length, fps: self.fps as f64, width: w, tag: self.tag });
            }
        }
        if let (Some(how), Some((b, _, e)), Some(s)) = (save, &self.out, &self.src) {
            let p = s.path.clone();
            save_bytes(cx, how, &p, &format!("{}.{e}", files::stem(&p)), b);
        }
        if again {
            self.pick(ui.ctx(), cx);
        }
    }
}

/// The local time as HH:MM:SS.
pub fn clock() -> String {
    #[cfg(windows)]
    {
        // SAFETY: fills a plain struct.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
            t
        };
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
    }
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86400;
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    }
}
