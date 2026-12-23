//! The little looping scenes that show what each tool does. They're two small pictures moved around by the graphics
//! card, not videos: a whole page of them costs less than a blinking cursor in most apps, and they stop when the
//! window isn't in front.

use egui::{pos2, vec2, Color32, ColorImage, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2};
use kit::theme::mix;
use kit::ui::{self as kui, a};
use kit::{icon, semi, Theme};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tool {
    Images,
    VideoGif,
    GifOpt,
    ImageOpt,
    WebpGif,
    VideoImage,
    Web,
    Flipbook,
    Cutout,
    Overlay,
}

pub struct Info {
    pub tool: Tool,
    pub name: &'static str,
    pub icon: &'static str,
    /// One line; **bits in stars** are highlighted.
    pub line: &'static str,
    pub tags: &'static [&'static str],
    /// The main features, for the tool's own page.
    pub points: &'static [&'static str],
}

pub const TOOLS: [Info; 10] = [
    Info { tool: Tool::Images, name: "Images", icon: icon::IMAGES, line: "Convert and resize pictures **in batches**, from **27 formats** including **HEIC** and **camera RAW**.", tags: &["PNG", "JPG", "WEBP", "AVIF", "PSD", "RAW"],
           points: &["Reads **PNG, JPG, WEBP, AVIF, HEIC, PSD** and 17 kinds of camera **RAW**", "Resize to **social-media sizes** or your own while converting", "Mix formats freely and convert **several at once**"] },
    Info { tool: Tool::VideoGif, name: "Video to GIF", icon: icon::FILM_STRIP, line: "Turn a clip into a **smooth GIF**, with the **real file size** before you save.", tags: &["MP4", "MOV", "WEBM", "MKV"],
           points: &["Pick the **start, length, frame rate and width**", "The preview is the **actual GIF**, so the size shown is exact", "Save as **WebP** instead for a much smaller file"] },
    Info { tool: Tool::GifOpt, name: "GIF Optimiser", icon: icon::GIF, line: "Shrink a GIF to fit **Discord emoji**, stickers or **any size limit**.", tags: &["256 KB emoji", "Stickers", "1–500 MB"],
           points: &["One click for **Discord Emoji** and **Discord Sticker**", "**Target sizes** find the best quality that still fits", "Keeps the **timing** of the original"] },
    Info { tool: Tool::ImageOpt, name: "Image Optimiser", icon: icon::ARROWS_IN, line: "Make a picture's file **much smaller** while it still **looks the same**.", tags: &["PNG", "JPG", "Target size"],
           points: &["**Compression slider** with a before and after", "**Target sizes** find the best quality that still fits", "**Transparent** pictures stay transparent"] },
    Info { tool: Tool::WebpGif, name: "WebP to GIF", icon: icon::SWAP, line: "Convert **animated or still WebP** files to GIF, **lots at a time**.", tags: &["Batch", "Quality", "Target size"],
           points: &["Drop in **as many files as you like**", "Set **quality, frames and width** for all of them", "Or pick a **target size** and let Praxel work it out"] },
    Info { tool: Tool::VideoImage, name: "Video to Image", icon: icon::CAMERA, line: "Step through a video and save **the exact frame** you want.", tags: &["Frame-exact", "Full size"],
           points: &["**Frame-exact**: what you see is what's saved, at full size", "**Zoom the timeline** in to find the perfect moment", "Step with the **arrow keys**"] },
    Info { tool: Tool::Web, name: "Web Images", icon: icon::GLOBE, line: "Browse the web and **collect every picture** on a page in **one click**.", tags: &["Built-in browser", "Smart names"],
           points: &["A **real browser** with tabs, inside Praxel", "Finds pictures that only appear **as you scroll**", "Suggests **readable file names**"] },
    Info { tool: Tool::Flipbook, name: "WebP Flipbook", icon: icon::GRID_FOUR, line: "Turn **sprite sheets** and moving WebP into GIFs, with the **grid found for you**.", tags: &["Auto grid", "Transparent", "PNG frames"],
           points: &["**Finds the grid** of a sprite sheet by itself", "Keeps a **see-through background**", "Export every frame as **PNG** too"] },
    Info { tool: Tool::Cutout, name: "Background Remover", icon: icon::SCISSORS, line: "Cut out people and characters with **AI**, a **magic wand** and brushes.", tags: &["AI", "Magic wand", "Offline"],
           points: &["**AI cutout** copes with busy backgrounds, and runs **offline**", "**Magic wand** clears a colour with one click", "**Erase and Restore** brushes for the finishing touches"] },
    Info { tool: Tool::Overlay, name: "Overlay Studio", icon: icon::STACK, line: "Place one picture over another, and keep **both of them moving**.", tags: &["Drag & snap", "GIF", "WEBP"],
           points: &["**Drag**, nudge or snap to **nine positions**", "Set the **size and opacity**", "**Animated** pictures stay animated"] },
];

pub fn info(t: Tool) -> &'static Info {
    TOOLS.iter().find(|i| i.tool == t).unwrap_or(&TOOLS[0])
}

pub struct Art {
    pub scene: TextureHandle,
    pub balloon: TextureHandle,
    pub logo: TextureHandle,
}

const SCENE: Vec2 = vec2(640.0, 400.0);
const BALLOON: Vec2 = vec2(223.0, 300.0);

impl Art {
    pub fn load(ctx: &egui::Context) -> Art {
        let get = |name: &str, b: &[u8], small: Option<u32>| {
            let i = image::load_from_memory(b).map(|i| i.into_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
            let i = small.map_or(i.clone(), |s| media::resize(&i, s, s));
            let c = ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
            ctx.load_texture(name, c, TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR })
        };
        Art {
            scene: get("scene", include_bytes!("../assets/scene.jpg"), None),
            balloon: get("balloon", include_bytes!("../assets/balloon.png"), None),
            logo: get("logo", include_bytes!("../assets/praxel.png"), Some(256)),
        }
    }
}

/// Seconds one loop lasts.
pub const LOOP: f32 = 6.0;

/// 0 before `from`, 1 after `to`, eased in between.
fn ease(t: f32, from: f32, to: f32) -> f32 {
    let k = ((t - from) / (to - from)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

struct Pen<'a> {
    p: &'a Painter,
    r: Rect,
    /// One hundredth of the height.
    u: f32,
    art: &'a Art,
    t: &'a Theme,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.r.left() + self.r.width() * x, self.r.top() + self.r.height() * y)
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.at(x0, y0), self.at(x1, y1))
    }
    fn scene(&self, r: Rect, radius: f32, tint: Color32) {
        kui::cover(self.p, self.art.scene.id(), SCENE, r, radius, tint);
    }
    /// The balloon, `h` high, centred at `c`.
    fn balloon(&self, c: Pos2, h: f32, tint: Color32) -> Rect {
        let r = Rect::from_center_size(c, BALLOON * (h / BALLOON.y));
        kui::image(self.p, self.art.balloon.id(), r, kui::FULL_UV, 0.0, tint);
        r
    }
    /// The scene with the balloon drifting across it; `k` 0..1 is where it is along its path.
    fn moving(&self, r: Rect, radius: f32, k: f32) {
        self.scene(r, radius, Color32::WHITE);
        let q = Pen { p: &self.p.with_clip_rect(r.intersect(self.p.clip_rect())), r, u: r.height() / 100.0, art: self.art, t: self.t };
        let y = 0.42 + 0.10 * (k * std::f32::consts::TAU).sin();
        q.balloon(q.at(0.2 + 0.6 * k, y), r.height() * 0.5, Color32::WHITE);
    }
    fn tag(&self, c: Pos2, text: &str, fill: Color32, fg: Color32, k: f32) {
        if k <= 0.02 {
            return;
        }
        let size = (8.4 * self.u * (0.6 + 0.4 * k)).max(7.0);
        let g = self.p.layout_no_wrap(text.to_string(), semi(size), a(fg, k));
        let b = Rect::from_center_size(c, g.size() + vec2(size * 1.1, size * 0.55));
        self.p.rect_filled(b, b.height() / 2.0, a(fill, k));
        self.p.galley(b.center() - g.size() / 2.0, g, fg);
    }
    fn dark_tag(&self, c: Pos2, text: &str, k: f32) {
        self.tag(c, text, Color32::from_rgba_unmultiplied(12, 10, 24, 205), Color32::WHITE, k);
    }
    fn accent_tag(&self, c: Pos2, text: &str, k: f32) {
        self.tag(c, text, self.t.accent, self.t.on_accent, k);
    }
    fn bar(&self, r: Rect, k: f32) {
        self.p.rect_filled(r, r.height() / 2.0, a(self.t.text, 0.16));
        if k > 0.01 {
            kui::grad(self.p, Rect::from_min_size(r.min, vec2((r.width() * k).max(r.height()), r.height())), r.height() / 2.0, self.t.accent, self.t.accent2);
        }
    }
    fn tick(&self, c: Pos2, k: f32) {
        if k > 0.02 {
            let s = 5.5 * self.u * k;
            self.p.circle_filled(c, s, self.t.ok);
            let w = Stroke::new(1.5 * self.u * k, Color32::from_rgb(8, 26, 14));
            self.p.line_segment([c + vec2(-0.42, 0.05) * s, c + vec2(-0.1, 0.38) * s], w);
            self.p.line_segment([c + vec2(-0.1, 0.38) * s, c + vec2(0.46, -0.34) * s], w);
        }
    }
    fn outline(&self, r: Rect, radius: f32, k: f32) {
        self.p.rect_stroke(r, radius, Stroke::new(1.2 * self.u, a(self.t.accent_text(), k)), StrokeKind::Middle);
    }
}

/// Draw `tool`'s scene in `r`, `time` seconds in. The backdrop is drawn too.
pub fn paint(tool: Tool, painter: &Painter, r: Rect, time: f32, art: &Art, theme: &Theme) {
    let radius = 10.0;
    let base = mix(theme.field, theme.accent, if theme.dark { 0.10 } else { 0.07 });
    kui::grad(painter, r, radius, base, mix(theme.field, theme.accent2, if theme.dark { 0.24 } else { 0.18 }));
    let p = painter.with_clip_rect(r.shrink(0.5).intersect(painter.clip_rect()));
    let n = Pen { p: &p, r, u: r.height() / 100.0, art, t: theme };
    let t = time.rem_euclid(LOOP) / LOOP;
    match tool {
        Tool::Images => images(&n, t),
        Tool::VideoGif => video_gif(&n, t),
        Tool::GifOpt => gif_opt(&n, t),
        Tool::ImageOpt => image_opt(&n, t),
        Tool::WebpGif => webp_gif(&n, t),
        Tool::VideoImage => video_image(&n, t),
        Tool::Web => web(&n, t),
        Tool::Flipbook => flipbook(&n, t),
        Tool::Cutout => cutout(&n, t),
        Tool::Overlay => overlay(&n, t),
    }
}

/// Pictures ride through a beam and come out in another format.
fn images(n: &Pen, t: f32) {
    let from = ["HEIC", "CR2", "PSD", "AVIF"];
    let to = ["PNG", "JPG", "WEBP", "PNG"];
    let beam = 0.5;
    for i in 0..4 {
        let x = ((t + i as f32 / 4.0).fract()) * 1.5 - 0.25;
        let c = n.at(x, 0.48);
        let near = 1.0 - ((x - beam).abs() / 0.22).min(1.0);
        let h = n.u * (46.0 + 12.0 * near);
        let card = Rect::from_center_size(c, vec2(h * 1.25, h));
        n.p.rect_filled(card.expand(1.6 * n.u).translate(vec2(0.0, 1.6 * n.u)), 3.0 * n.u + 3.0, Color32::from_black_alpha(60));
        n.p.rect_filled(card.expand(1.5 * n.u), 3.0 * n.u + 3.0, Color32::WHITE);
        n.scene(card, 3.0 * n.u, Color32::WHITE);
        n.balloon(card.center() + vec2((i as f32 - 1.5) * card.width() * 0.16, -card.height() * 0.08), card.height() * 0.5, Color32::WHITE);
        let done = x > beam;
        let lab = card.center_bottom() + vec2(0.0, 11.0 * n.u);
        if done { n.accent_tag(lab, to[i], 1.0) } else { n.dark_tag(lab, from[i], 1.0) }
    }
    let x = n.at(beam, 0.0).x;
    for (w, k) in [(9.0, 0.10), (4.0, 0.22), (0.9, 0.95)] {
        n.p.rect_filled(Rect::from_center_size(pos2(x, n.r.center().y), vec2(w * n.u, n.r.height() * 0.86)), w * n.u / 2.0, a(n.t.accent_text(), k));
    }
}

/// A clip is trimmed on its timeline, then loops as a GIF.
fn video_gif(n: &Pen, t: f32) {
    let scr = n.rect(0.20, 0.10, 0.80, 0.70);
    let trim = ease(t, 0.08, 0.34);
    let made = ease(t, 0.46, 0.54);
    let (l, r) = (0.30 * trim, 1.0 - 0.32 * trim);
    let k = if made < 0.5 { t / 0.5 } else { l + (r - l) * ((t - 0.5) * 6.0).fract() };
    n.moving(scr, 2.5 * n.u, k);
    if made < 0.5 {
        n.dark_tag(scr.left_top() + vec2(13.0, 8.5) * n.u, "MP4", 1.0);
    } else {
        n.outline(scr, 2.5 * n.u, made);
        n.accent_tag(scr.left_top() + vec2(13.0, 8.5) * n.u, "GIF", made);
        n.dark_tag(scr.right_top() + vec2(-17.0, 8.5) * n.u, "1.8 MB", made);
    }
    let bar = n.rect(0.10, 0.80, 0.90, 0.92);
    for i in 0..9 {
        let w = bar.width() / 9.0;
        let c = Rect::from_min_size(pos2(bar.left() + w * i as f32, bar.top()), vec2(w - n.u * 0.6, bar.height()));
        let mid = (i as f32 + 0.5) / 9.0;
        n.scene(c, 1.0 * n.u, if mid > l && mid < r { Color32::WHITE } else { Color32::from_gray(70) });
    }
    let sel = Rect::from_min_max(pos2(bar.left() + bar.width() * l, bar.top()), pos2(bar.left() + bar.width() * r, bar.bottom()));
    n.outline(sel.expand(0.6 * n.u), 1.6 * n.u, 1.0);
    for x in [sel.left(), sel.right()] {
        n.p.rect_filled(Rect::from_center_size(pos2(x, sel.center().y), vec2(3.0, 15.0) * n.u), 1.5 * n.u, n.t.accent_text());
    }
    let px = bar.left() + bar.width() * k;
    n.p.rect_filled(Rect::from_center_size(pos2(px, bar.center().y), vec2(1.0 * n.u, bar.height() + 4.0 * n.u)), 0.5 * n.u, Color32::WHITE);
}

/// The size bar shrinks until it's under the limit.
fn gif_opt(n: &Pen, t: f32) {
    let k = ease(t, 0.12, 0.62);
    let done = ease(t, 0.62, 0.70) * (1.0 - ease(t, 0.95, 1.0));
    let k = k * (1.0 - ease(t, 0.95, 1.0));
    let s = n.r.height() * (0.60 - 0.12 * k);
    let card = Rect::from_center_size(n.at(0.5, 0.38), vec2(s * 1.5, s));
    n.moving(card, 3.0 * n.u, (t * 2.0).fract());
    let mb = 8.4 * (1.0 - k).powf(2.2) + 0.24;
    let label = if mb >= 1.0 { format!("{mb:.1} MB") } else { format!("{:.0} KB", mb * 1024.0) };
    let bar = n.rect(0.12, 0.80, 0.88, 0.88);
    n.bar(bar, 0.05 + 0.90 * (1.0 - k));
    let lim = bar.left() + bar.width() * 0.13;
    n.p.rect_filled(Rect::from_center_size(pos2(lim, bar.center().y), vec2(0.9 * n.u, 15.0 * n.u)), 0.4 * n.u, n.t.ok);
    n.dark_tag(card.right_top() + vec2(-15.0, 8.5) * n.u, &label, 1.0);
    n.accent_tag(card.left_top() + vec2(20.0, 8.5) * n.u, "Fits Discord", done);
    n.tick(card.right_bottom() - vec2(8.0, 8.0) * n.u, done);
}

/// Before and after with a divider sweeping across.
fn image_opt(n: &Pen, t: f32) {
    let pic = n.rect(0.10, 0.09, 0.90, 0.91);
    n.moving(pic, 3.0 * n.u, 0.38);
    let k = 0.5 + 0.34 * (t * std::f32::consts::TAU).sin();
    let x = pic.left() + pic.width() * k;
    let right = n.p.with_clip_rect(Rect::from_min_max(pos2(x, pic.top()), pic.max).intersect(n.p.clip_rect()));
    // the "after" side is tinted so you can see which is which - the picture itself looks the same
    right.rect_filled(pic, 3.0 * n.u, a(n.t.accent, 0.16));
    n.p.rect_filled(Rect::from_center_size(pos2(x, pic.center().y), vec2(1.1 * n.u, pic.height())), 0.0, Color32::WHITE);
    n.p.circle_filled(pos2(x, pic.center().y), 6.5 * n.u, Color32::WHITE);
    let w = Stroke::new(1.3 * n.u, Color32::from_rgb(40, 34, 70));
    for s in [-1.0, 1.0] {
        let c = pos2(x + s * 2.4 * n.u, pic.center().y);
        n.p.line_segment([c + vec2(-s * 0.9, -2.2) * n.u, c + vec2(s * 1.2, 0.0) * n.u], w);
        n.p.line_segment([c + vec2(-s * 0.9, 2.2) * n.u, c + vec2(s * 1.2, 0.0) * n.u], w);
    }
    n.dark_tag(pic.left_bottom() + vec2(17.0, -9.0) * n.u, "4.2 MB", 1.0);
    n.accent_tag(pic.right_bottom() + vec2(-17.0, -9.0) * n.u, "610 KB", 1.0);
}

/// A queue of WebPs, ticked off one by one.
fn webp_gif(n: &Pen, t: f32) {
    let left = n.rect(0.07, 0.16, 0.46, 0.84);
    n.moving(left, 3.0 * n.u, (t * 2.0).fract());
    let done = ease(t, 0.80, 0.86) * (1.0 - ease(t, 0.96, 1.0));
    if done < 0.5 { n.dark_tag(left.left_top() + vec2(15.0, 8.5) * n.u, "WEBP", 1.0) } else { n.accent_tag(left.left_top() + vec2(13.0, 8.5) * n.u, "GIF", done) }
    for i in 0..3 {
        let y = 0.16 + 0.245 * i as f32;
        let row = n.rect(0.52, y, 0.93, y + 0.19);
        n.p.rect_filled(row, 3.0 * n.u, mix(n.t.card, n.t.text, 0.08));
        let th = Rect::from_min_size(row.min + vec2(3.0, 3.0) * n.u, vec2(row.height() - 6.0 * n.u, row.height() - 6.0 * n.u));
        n.scene(th, 2.0 * n.u, Color32::WHITE);
        let k = ease(t, 0.06 + 0.25 * i as f32, 0.28 + 0.25 * i as f32) * (1.0 - ease(t, 0.96, 1.0));
        let b = Rect::from_min_max(pos2(th.right() + 4.0 * n.u, row.center().y - 1.8 * n.u), pos2(row.right() - 15.0 * n.u, row.center().y + 1.8 * n.u));
        n.bar(b, k);
        n.tick(pos2(row.right() - 8.0 * n.u, row.center().y), ((k - 0.92) / 0.08).clamp(0.0, 1.0));
    }
}

/// Scrub, stop, and keep that exact frame.
fn video_image(n: &Pen, t: f32) {
    let k = if t < 0.4 { 0.92 * ease(t, 0.0, 0.4) } else { 0.92 - 0.30 * ease(t, 0.42, 0.6) };
    let snap = ease(t, 0.64, 0.70) * (1.0 - ease(t, 0.95, 1.0));
    let scr = n.rect(0.18, 0.08, 0.82, 0.70);
    n.moving(scr, 3.0 * n.u, k);
    let strip = n.rect(0.08, 0.78, 0.92, 0.93);
    for i in 0..7 {
        let w = strip.width() / 7.0;
        let c = Rect::from_min_size(pos2(strip.left() + w * i as f32, strip.top()), vec2(w - n.u, strip.height()));
        n.moving(c, 1.4 * n.u, i as f32 / 6.0);
    }
    let x = strip.left() + strip.width() * (0.07 + 0.86 * k);
    n.outline(Rect::from_center_size(pos2(x, strip.center().y), vec2(strip.width() / 7.2, strip.height() + 3.0 * n.u)), 2.0 * n.u, 1.0);
    let flash = snap * (1.0 - ease(t, 0.66, 0.78));
    if flash > 0.01 {
        n.p.rect_filled(scr, 3.0 * n.u, Color32::from_white_alpha((flash * 210.0) as u8));
    }
    if snap > 0.02 {
        n.p.rect_stroke(scr.expand(1.2 * n.u), 3.6 * n.u, Stroke::new(2.4 * n.u, a(Color32::WHITE, snap)), StrokeKind::Outside);
    }
    n.dark_tag(scr.left_top() + vec2(20.0, 8.5) * n.u, &format!("Frame {}", (k * 240.0) as u32 + 1), 1.0);
    n.accent_tag(scr.right_bottom() - vec2(17.0, 8.5) * n.u, "Saved", snap);
}

/// Pictures lift off a web page into a tray.
fn web(n: &Pen, t: f32) {
    let win = n.rect(0.08, 0.08, 0.92, 0.66);
    n.p.rect_filled(win, 3.0 * n.u, mix(n.t.card, n.t.text, 0.07));
    let bar = Rect::from_min_size(win.min, vec2(win.width(), 11.0 * n.u));
    for i in 0..3 {
        n.p.circle_filled(bar.left_center() + vec2(6.0 + 6.0 * i as f32, 0.0) * n.u, 1.7 * n.u, [n.t.bad, n.t.warn, n.t.ok][i]);
    }
    n.p.rect_filled(Rect::from_min_max(bar.min + vec2(27.0, 2.8) * n.u, bar.max - vec2(5.0, 2.8) * n.u), 3.0 * n.u, a(n.t.text, 0.12));
    let sweep = ease(t, 0.06, 0.34);
    let cells: Vec<Rect> = (0..4).map(|i| {
        let w = win.width() / 4.0;
        Rect::from_min_size(pos2(win.left() + w * i as f32 + 3.0 * n.u, bar.bottom() + 3.0 * n.u), vec2(w - 6.0 * n.u, win.bottom() - bar.bottom() - 13.0 * n.u))
    }).collect();
    for c in &cells {
        n.p.rect_filled(Rect::from_min_size(c.left_bottom() + vec2(0.0, 3.0 * n.u), vec2(c.width() * 0.7, 2.2 * n.u)), n.u, a(n.t.text, 0.16));
    }
    for (i, c) in cells.iter().enumerate() {
        let s = 0.36 + 0.08 * i as f32;
        let f = ease(t, s, s + 0.16) * (1.0 - ease(t, 0.95, 1.0));
        let tw = n.r.width() * 0.19;
        let dst = Rect::from_min_size(n.at(0.09 + 0.21 * i as f32, 0.735), vec2(tw, tw * 0.5));
        let q = Rect::from_min_max(c.min + (dst.min - c.min) * f, c.max + (dst.max - c.max) * f);
        let q = q.translate(vec2(0.0, -14.0 * n.u * (f * std::f32::consts::PI).sin()));
        if f > 0.02 {
            n.p.rect_filled(*c, 2.0 * n.u, a(n.t.text, 0.08));
        }
        n.moving(q, 2.0 * n.u, [0.15, 0.4, 0.62, 0.9][i]);
        let lit = (sweep * 5.0 - i as f32).clamp(0.0, 1.0) * (1.0 - f);
        if lit > 0.02 {
            n.outline(q, 2.0 * n.u, lit);
        }
        n.tick(q.right_bottom() - vec2(5.0, 5.0) * n.u, ((f - 0.9) * 10.0).clamp(0.0, 1.0));
    }
}

/// The highlighted cell steps through the sheet while the result plays beside it.
fn flipbook(n: &Pen, t: f32) {
    let sheet = n.rect(0.06, 0.14, 0.58, 0.86);
    kit_checker(n, sheet);
    let grid = ease(t, 0.04, 0.2);
    let step = ((t * 24.0) as usize) % 8;
    let (cw, ch) = (sheet.width() / 4.0, sheet.height() / 2.0);
    let pose = |i: usize| ((i as f32 / 8.0) * std::f32::consts::TAU).sin();
    for i in 0..8 {
        let c = Rect::from_min_size(sheet.min + vec2((i % 4) as f32 * cw, (i / 4) as f32 * ch), vec2(cw, ch));
        n.balloon(c.center() + vec2(0.0, pose(i) * ch * 0.12), ch * 0.68, Color32::WHITE);
        if i == step && grid > 0.9 {
            n.p.rect_filled(c, 0.0, a(n.t.accent2, 0.28));
            n.outline(c, 0.0, 1.0);
        }
    }
    let line = Stroke::new(0.7 * n.u, a(n.t.accent_text(), 0.85));
    for i in 1..4 {
        let x = sheet.left() + cw * i as f32;
        n.p.line_segment([pos2(x, sheet.top()), pos2(x, sheet.top() + sheet.height() * grid)], line);
    }
    n.p.line_segment([sheet.left_center(), pos2(sheet.left() + sheet.width() * grid, sheet.center().y)], line);
    let out = n.rect(0.67, 0.20, 0.94, 0.80);
    kit_checker(n, out);
    n.balloon(out.center() + vec2(0.0, pose(step) * out.height() * 0.09), out.height() * 0.72, Color32::WHITE);
    n.outline(out, 2.0 * n.u, 1.0);
    n.accent_tag(out.center_bottom(), "GIF", 1.0);
}

fn kit_checker(n: &Pen, r: Rect) {
    crate::player::paint_checker(n.p, r, 2.0 * n.u);
}

/// The background peels away and the subject stays.
fn cutout(n: &Pen, t: f32) {
    let pic = n.rect(0.12, 0.08, 0.88, 0.92);
    let k = ease(t, 0.16, 0.56) * (1.0 - ease(t, 0.93, 1.0));
    kit_checker(n, pic);
    let x = pic.left() + pic.width() * k;
    let keep = Pen { p: &n.p.with_clip_rect(Rect::from_min_max(pos2(x, pic.top()), pic.max).intersect(n.p.clip_rect())), ..Pen { p: n.p, r: n.r, u: n.u, art: n.art, t: n.t } };
    keep.scene(pic, 3.0 * n.u, Color32::WHITE);
    let c = pic.center() + vec2(0.0, 1.5 * n.u * (t * std::f32::consts::TAU).sin());
    n.balloon(c, pic.height() * 0.74, Color32::WHITE);
    if k > 0.01 && k < 0.99 {
        for (w, o) in [(8.0, 0.16), (3.4, 0.35), (1.0, 1.0)] {
            n.p.rect_filled(Rect::from_center_size(pos2(x, pic.center().y), vec2(w * n.u, pic.height())), 0.0, a(n.t.accent_text(), o));
        }
        // a few sparkles along the edge
        for i in 0..5 {
            let y = pic.top() + pic.height() * (0.12 + 0.19 * i as f32);
            let s = (2.4 + 1.6 * ((t * 40.0 + i as f32 * 1.7).sin())) * n.u;
            n.p.circle_filled(pos2(x + (3.0 + 3.0 * (i as f32 * 2.1).sin()) * n.u, y), s * 0.5, Color32::from_white_alpha(220));
        }
    }
    n.accent_tag(pic.left_top() + vec2(9.0, 8.5) * n.u, "AI", 1.0);
}

/// The top picture snaps from place to place, handles and all.
fn overlay(n: &Pen, t: f32) {
    let pic = n.rect(0.10, 0.08, 0.90, 0.92);
    n.scene(pic, 3.0 * n.u, Color32::WHITE);
    let stops = [(0.18, 0.34, 0.46), (0.50, 0.44, 0.62), (0.80, 0.40, 0.46), (0.18, 0.34, 0.46)];
    let f = t * 3.0;
    let i = (f as usize).min(2);
    let k = ease(f - i as f32, 0.35, 0.85);
    let (p0, p1) = (stops[i], stops[i + 1]);
    let l = |x: f32, y: f32| x + (y - x) * k;
    let c = pic.min + vec2(pic.width() * l(p0.0, p1.0), pic.height() * l(p0.1, p1.1));
    // guide lines while it's moving
    if k > 0.02 && k < 0.98 {
        let g = Stroke::new(0.6 * n.u, a(Color32::WHITE, 0.6));
        n.p.line_segment([pos2(c.x, pic.top()), pos2(c.x, pic.bottom())], g);
        n.p.line_segment([pos2(pic.left(), c.y), pos2(pic.right(), c.y)], g);
    }
    let b = n.balloon(c, pic.height() * l(p0.2, p1.2), Color32::WHITE).expand(1.5 * n.u);
    n.outline(b, 0.0, 1.0);
    for q in [b.left_top(), b.right_top(), b.left_bottom(), b.right_bottom()] {
        n.p.rect_filled(Rect::from_center_size(q, vec2(4.2, 4.2) * n.u), 0.8 * n.u, Color32::WHITE);
        n.p.rect_stroke(Rect::from_center_size(q, vec2(4.2, 4.2) * n.u), 0.8 * n.u, Stroke::new(0.9 * n.u, n.t.accent), StrokeKind::Inside);
    }
}
