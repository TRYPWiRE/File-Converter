//! Shows a picture or plays an animation, over a chequered backdrop where it's see-through.

use egui::{pos2, vec2, Color32, ColorImage, Rect, TextureHandle, TextureOptions, Ui, Vec2};
use kit::ui as kui;
use kit::Theme;
use media::Anim;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Longest side kept for showing on screen; the real file is never touched.
pub const VIEW_SIDE: u32 = 900;

pub fn to_color(img: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

/// A copy small enough to show quickly. Call it on a worker thread.
pub fn view_copy(a: &Anim, side: u32) -> Anim {
    use rayon::prelude::*;
    // long animations are shown a little smaller, to keep memory down
    let side = if a.frames.len() > 150 { side.min(480) } else if a.frames.len() > 60 { side.min(640) } else { side };
    let big = a.width().max(a.height()).max(1);
    if big <= side {
        return a.clone();
    }
    let k = side as f64 / big as f64;
    Anim { frames: a.frames.par_iter().map(|f| media::scale(f, k)).collect(), delays: a.delays.clone() }
}

pub fn checker(ctx: &egui::Context) -> TextureHandle {
    let t = Theme::of(ctx);
    let id = egui::Id::new(("checker", t.id));
    if let Some(h) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return h;
    }
    let (a, b) = if t.dark { (Color32::from_gray(44), Color32::from_gray(58)) } else { (Color32::from_gray(255), Color32::from_gray(226)) };
    let img = ColorImage { size: [2, 2], pixels: vec![a, b, b, a] };
    let h = ctx.load_texture("checker", img, TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..TextureOptions::NEAREST });
    ctx.data_mut(|d| d.insert_temp(id, h.clone()));
    h
}

pub fn paint_checker(p: &egui::Painter, r: Rect, radius: f32) {
    let h = checker(p.ctx());
    let s = 20.0;
    kui::image(p, h.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(r.width() / s, r.height() / s)), radius, Color32::WHITE);
}

pub struct Player {
    anim: Arc<Anim>,
    tex: Option<TextureHandle>,
    shown: usize,
    from: Instant,
    pub playing: bool,
    /// The real size, when `anim` is a smaller viewing copy.
    pub size: (u32, u32),
}

impl Player {
    pub fn new(view: Anim, size: (u32, u32)) -> Player {
        Player { anim: Arc::new(view), tex: None, shown: usize::MAX, from: Instant::now(), playing: true, size }
    }
    pub fn frames(&self) -> usize {
        self.anim.frames.len()
    }
    pub fn index(&self) -> usize {
        if self.shown == usize::MAX { 0 } else { self.shown }
    }
    pub fn go(&mut self, i: usize) {
        self.playing = false;
        self.want(i.min(self.frames().saturating_sub(1)));
    }
    fn want(&mut self, i: usize) {
        if i != self.shown {
            self.shown = i;
            if let (Some(t), Some(f)) = (&mut self.tex, self.anim.frames.get(i)) {
                t.set(to_color(f), TextureOptions::LINEAR);
            }
        }
    }
    pub fn play(&mut self) {
        // carry on from the frame on show
        let done: u32 = self.anim.delays[..self.index().min(self.anim.delays.len())].iter().sum();
        self.from = Instant::now().checked_sub(Duration::from_millis(done as u64)).unwrap_or_else(Instant::now);
        self.playing = true;
    }

    /// Advance to the frame due now; returns the texture.
    pub fn texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if self.anim.frames.is_empty() {
            return None;
        }
        let mut i = self.index();
        if self.playing && self.anim.animated() {
            let total = self.anim.total_ms().max(1) as u64;
            let mut t = (self.from.elapsed().as_millis() as u64) % total;
            for (k, d) in self.anim.delays.iter().enumerate() {
                if t < *d as u64 {
                    i = k;
                    ctx.request_repaint_after(Duration::from_millis((*d as u64 - t).max(10)));
                    break;
                }
                t -= *d as u64;
            }
        }
        if self.tex.is_none() {
            self.tex = Some(ctx.load_texture("player", to_color(&self.anim.frames[i]), TextureOptions::LINEAR));
            self.shown = i;
        }
        self.want(i);
        self.tex.as_ref().map(|t| t.id())
    }

    /// Paint it centred in `area`, never bigger than its real size × 2. Returns where the picture landed.
    pub fn paint(&mut self, ui: &Ui, area: Rect) -> Rect {
        let Some(id) = self.texture(ui.ctx()) else { return area };
        let r = fit(vec2(self.size.0 as f32, self.size.1 as f32), area);
        paint_checker(ui.painter(), r, 6.0);
        kui::image(ui.painter(), id, r, kui::FULL_UV, 6.0, Color32::WHITE);
        r
    }
}

pub fn fit(size: Vec2, area: Rect) -> Rect {
    let k = (area.width() / size.x.max(1.0)).min(area.height() / size.y.max(1.0)).min(2.0);
    Rect::from_center_size(area.center(), (size * k).max(vec2(1.0, 1.0)))
}
