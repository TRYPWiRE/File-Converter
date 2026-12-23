//! Video to Image: find the exact frame and save it at full size.

use super::video_gif::{time_text, EXTS};
use crate::common::*;
use crate::files;
use crate::player::{Player, VIEW_SIDE};
use crate::previews::Tool;
use crate::video::{Info, Reply, Request, VideoReader};
use egui::{Key, Ui};
use kit::icon;
use kit::ui::{self as kui, Btn};
use media::Anim;
use std::path::PathBuf;

const MIN_WINDOW: usize = 10;
pub const FORMATS: [(&str, &str); 4] = [("png", "PNG"), ("jpg", "JPG"), ("webp", "WebP"), ("avif", "AVIF")];

enum Want {
    Save(SaveTo),
    Copy,
}

#[derive(Default)]
pub struct VideoImage {
    src: Option<(PathBuf, VideoReader, Option<Info>)>,
    index: usize,
    shown: Option<usize>,
    tag: u64,
    /// The stretch of frames the slider covers (first, how many).
    window: (usize, usize),
    view: Option<Player>,
    want: Option<(u64, Want)>,
    fmt: usize,
    clip: Option<arboard::Clipboard>,
}

impl VideoImage {
    pub fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.src = Some((path.clone(), VideoReader::open(path, ctx.clone()), None));
        self.index = 0;
        self.shown = None;
        self.view = None;
        self.want = None;
    }

    fn pick(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some(p) = files::pick("Choose a video", "Videos", EXTS, false, &mut cx.s.last_dir).pop() {
            self.load(ctx, p);
        }
    }

    fn zoom(&mut self, size: usize, total: usize) {
        let size = size.clamp(MIN_WINDOW.min(total), total);
        let start = self.index.saturating_sub(size / 2).min(total - size);
        self.window = (start, size);
    }

    fn poll(&mut self, cx: &mut Cx) {
        let replies: Vec<Reply> = self.src.as_ref().map(|s| s.1.rx.try_iter().collect()).unwrap_or_default();
        for r in replies {
            match r {
                Reply::Opened(Ok(i)) => {
                    self.window = (0, i.frames);
                    if let Some(s) = &mut self.src {
                        s.2 = Some(i);
                    }
                }
                Reply::Opened(Err(e)) => {
                    self.src = None;
                    cx.error("Couldn't open that video", e);
                }
                Reply::Frame { tag, index, image: Ok(img) } => {
                    if self.want.as_ref().is_some_and(|w| w.0 == tag) {
                        if let Some((_, w)) = self.want.take() {
                            self.finish(cx, w, img, index);
                        }
                    } else {
                        let size = self.src.as_ref().and_then(|s| s.2.as_ref()).map_or((img.width(), img.height()), |i| (i.width, i.height));
                        self.view = Some(Player::new(Anim::still(img), size));
                    }
                }
                Reply::Frame { image: Err(e), .. } => {
                    self.want = None;
                    cx.toasts.bad(e);
                }
                _ => {}
            }
        }
    }

    fn finish(&mut self, cx: &mut Cx, w: Want, img: image::RgbaImage, index: usize) {
        match w {
            Want::Copy => {
                if self.clip.is_none() {
                    self.clip = arboard::Clipboard::new().ok();
                }
                let d = arboard::ImageData { width: img.width() as usize, height: img.height() as usize, bytes: img.into_raw().into() };
                match self.clip.as_mut().map(|c| c.set_image(d)) {
                    Some(Ok(())) => cx.toasts.good("Copied the frame. Paste it anywhere."),
                    _ => cx.toasts.bad("Couldn't copy to the clipboard."),
                }
            }
            Want::Save(how) => {
                let Some(p) = self.src.as_ref().map(|s| s.0.clone()) else { return };
                let ext = FORMATS[self.fmt].0;
                match media::encode_still(&img, ext, 95) {
                    Ok(b) => {
                        save_bytes(cx, how, &p, &format!("{} frame {}.{ext}", files::stem(&p), index + 1), &b);
                    }
                    Err(e) => cx.error("Couldn't save the frame", e),
                }
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        if let Some(p) = accept(cx, drops, EXTS, "a video Praxel can read (MP4, MOV, M4V, WebM or MKV)").pop() {
            self.load(ui.ctx(), p);
        }
        self.poll(cx);
        let Some((path, _, info)) = &self.src else {
            if hero(ui, cx, Tool::VideoImage, "Open a video…", "MP4, MOV, M4V, WebM or MKV. Or drop one anywhere in this window.") {
                self.pick(ui.ctx(), cx);
            }
            return;
        };
        let Some(info) = info.clone() else {
            kui::progress(ui, None, "Opening the video…");
            return;
        };
        let detail = format!("{} × {}  ·  {}  ·  {} frames  ·  {}", info.width, info.height, time_text(info.duration), info.frames, info.codec);
        let again = file_bar(ui, icon::FILM_STRIP, &files::name(path), &detail, "Open another…");
        let last = info.frames - 1;
        // arrow keys step a frame (ten with Shift) unless something is being typed
        if !ui.ctx().wants_keyboard_input() || ui.memory(|m| m.focused().is_none()) {
            let d = ui.input(|i| {
                let n = if i.modifiers.shift { 10 } else { 1 };
                i.num_presses(Key::ArrowRight) as i64 * n - i.num_presses(Key::ArrowLeft) as i64 * n
            });
            if d != 0 {
                self.index = (self.index as i64 + d).clamp(0, last as i64) as usize;
            }
        }
        preview_box(ui, ui.available_height() - 176.0, self.view.as_mut(), "Loading the frame…");
        let mut act = None;
        kui::card(ui, |ui| {
            let (a, n) = self.window;
            if self.index < a || self.index >= a + n {
                self.zoom(n, info.frames);
            }
            let (a, n) = self.window;
            ui.horizontal(|ui| {
                for (ic, d, tip) in [(icon::CARET_DOUBLE_LEFT, -10i64, "Back 10 frames"), (icon::CARET_LEFT, -1, "Back one frame (Left arrow)"), (icon::CARET_RIGHT, 1, "Forward one frame (Right arrow)"), (icon::CARET_DOUBLE_RIGHT, 10, "Forward 10 frames")] {
                    if kui::icon_btn(ui, ic, tip).clicked() {
                        self.index = (self.index as i64 + d).clamp(0, last as i64) as usize;
                    }
                }
                ui.spacing_mut().interact_size.y = 26.0;
                ui.spacing_mut().slider_width = (ui.available_width() - 100.0).max(100.0);
                ui.add(egui::Slider::new(&mut self.index, a..=a + n - 1).custom_formatter(|v, _| format!("{}", v as usize + 1)).custom_parser(|s| s.trim().parse::<f64>().ok().map(|v| v - 1.0)));
            });
            ui.horizontal(|ui| {
                if ui.add(Btn::new("Zoom Out").icon(icon::MAGNIFYING_GLASS_MINUS).small().enabled(n < info.frames)).clicked() {
                    self.zoom(n * 2, info.frames);
                }
                if ui.add(Btn::new("Zoom In").icon(icon::MAGNIFYING_GLASS_PLUS).small().enabled(n > MIN_WINDOW)).on_hover_text("Makes the slider cover fewer frames, so it's easier to land on the right one").clicked() {
                    self.zoom(n / 2, info.frames);
                }
                let t = info.times.get(self.index).copied().unwrap_or(0.0);
                kui::dim(ui, &format!("Frame {} at {}  ·  slider covers {}–{} of {}", self.index + 1, time_text(t), a + 1, a + n, info.frames));
            });
            ui.horizontal(|ui| {
                let on = self.want.is_none();
                if let Some(s) = save_buttons(ui, on) {
                    act = Some(Want::Save(s));
                }
                if ui.add(Btn::new("Copy").icon(icon::COPY).enabled(on)).clicked() {
                    act = Some(Want::Copy);
                }
                ui.label("as");
                kui::segmented(ui, &mut self.fmt, &[(0, FORMATS[0].1), (1, FORMATS[1].1), (2, FORMATS[2].1), (3, FORMATS[3].1)]);
            });
        });
        let Some((_, reader, _)) = &self.src else { return };
        if self.shown != Some(self.index) && self.want.is_none() {
            self.shown = Some(self.index);
            self.tag += 1;
            reader.send(Request::Frame { index: self.index, max_side: VIEW_SIDE * 2, tag: self.tag });
        }
        if let Some(w) = act {
            self.tag += 1;
            self.want = Some((self.tag, w));
            reader.send(Request::Frame { index: self.index, max_side: 0, tag: self.tag });
        }
        if again {
            self.pick(ui.ctx(), cx);
        }
    }
}
