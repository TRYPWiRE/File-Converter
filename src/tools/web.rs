//! Web Images: a browser with tabs, a tray of every picture on the page, and Overlay Studio next door.

use super::overlay::Overlay;
use crate::browser::{address, Browser, Req};
use crate::common::*;
use crate::files;
use crate::jobs::Job;
use crate::player::{view_copy, Player};
use crate::previews::Tool;
use egui::{pos2, vec2, Color32, Event, Key, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use kit::ui::{self as kui, Btn};
use kit::{icon, semi, Theme};
use media::Anim;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use webnames::names::{self, Style};
use webnames::Item;

const FMT: [(&str, &str); 6] = [("", "Original"), ("png", "PNG"), ("jpg", "JPG"), ("webp", "WebP"), ("gif", "GIF"), ("avif", "AVIF")];

struct Pic {
    bytes: Arc<Vec<u8>>,
    kind: String,
    size: (u32, u32),
    frames: usize,
    view: Player,
}

struct Card {
    item: Item,
    name: String,
    choices: Vec<String>,
    pic: Option<Result<Pic, String>>,
    job: Option<Job<Pic>>,
    saved: bool,
    picked: bool,
}

type Scan = (Vec<Item>, String, String, Vec<String>);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Browser,
    Overlay,
}

#[derive(Clone, Copy, PartialEq)]
enum Show {
    All,
    Still,
    Moving,
}

pub struct Web {
    page: Page,
    pub overlay: Overlay,
    br: Option<Browser>,
    starting: Option<Job<Browser>>,
    /// Try again in its own window (or back inside) with these pages.
    url: String,
    typing: bool,
    tex: Option<TextureHandle>,
    pane: Rect,
    scan: Option<Job<Scan>>,
    cards: Vec<Card>,
    referer: String,
    status: String,
    fmt: usize,
    show: Show,
    tray: f32,
    errors: bool,
    save_job: Option<Job<(usize, PathBuf)>>,
    casting: bool,
}

impl Default for Web {
    fn default() -> Self {
        Web {
            page: Page::Browser, overlay: Overlay::default(), br: None, starting: None, url: String::new(), typing: false, tex: None, pane: Rect::NOTHING, scan: None, cards: vec![],
            referer: String::new(), status: "Open a page, then collect its pictures.".into(), fmt: 0, show: Show::All, tray: 0.0, errors: false, save_job: None, casting: true,
        }
    }
}

fn load(b: &Browser, it: &Item, referer: &str) -> Result<Pic, String> {
    let mut last = String::new();
    for u in std::iter::once(&it.u).chain(&it.alts) {
        let r = b.fetch(u, referer).and_then(|bytes| match media::load::bytes(&bytes, 400) {
            Ok(a) => Ok((bytes, a)),
            Err(e) => b.fetch_png(u).and_then(|p| media::load::bytes(&p, 1).map(|a| (p, a))).map_err(|_| e),
        });
        match r {
            Ok((bytes, a)) => {
                let size = (a.width(), a.height());
                return Ok(Pic { kind: media::load::kind(&bytes, None), size, frames: a.frames.len(), view: Player::new(view_copy(&a, 260), size), bytes: Arc::new(bytes) });
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The file to write: the original bytes, or re-encoded (animations stay animated as GIF and WebP).
fn encode(p: &Pic, fmt: usize) -> Result<(Vec<u8>, String), String> {
    let ext = FMT[fmt].0;
    let own = match p.kind.as_str() { "JPEG" => "jpg".to_string(), k => k.to_ascii_lowercase() };
    if ext.is_empty() || ext == own {
        return Ok((p.bytes.to_vec(), own));
    }
    let a: Anim = media::load::bytes(&p.bytes, media::tools::MAX_FRAMES)?;
    let c = media::tools::Ctx::quiet();
    media::tools::convert(&a, ext, 92, None, true, &c).map(|b| (b, ext.to_string()))
}

impl Web {
    pub fn open_overlay(&mut self) {
        self.page = Page::Overlay;
    }
    pub fn close(&mut self) {
        if let Some(b) = self.br.take() {
            b.send(Req::Quit);
            // give it a moment to put itself away
            for _ in 0..30 {
                if !b.alive() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    /// The tab isn't on show: stop drawing the page, so it costs nothing.
    pub fn rest(&mut self) {
        if self.casting {
            self.casting = false;
            if let Some(b) = &self.br {
                b.send(Req::Cast(false));
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context, urls: Vec<String>, embedded: bool) {
        let old = self.br.take();
        if let Some(b) = &old {
            b.send(Req::Quit);
        }
        self.tex = None;
        let c = ctx.clone();
        self.casting = true;
        self.starting = Some(Job::start(ctx, move |_| {
            if let Some(b) = old {
                for _ in 0..60 {
                    if !b.alive() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            Browser::launch(&c, urls, embedded)
        }));
    }

    fn collect(&mut self, ctx: &egui::Context, scroll: bool) {
        let Some(b) = self.br.clone() else { return };
        self.status = if scroll { "Scrolling through the page so every picture loads…".into() } else { "Looking for pictures…".into() };
        self.scan = Some(Job::start(ctx, move |_| {
            if scroll {
                b.eval(webnames::SCROLL_JS, true, 90).map_err(|e| format!("Couldn't scroll the page: {e}"))?;
            }
            let v = b.eval(webnames::COLLECT_JS, false, 30)?;
            #[derive(serde::Deserialize)]
            struct Got {
                page: String,
                items: Vec<Item>,
            }
            let g: Got = serde_json::from_str(v.as_str().unwrap_or("")).map_err(|_| "The page couldn't be read.".to_string())?;
            let url = b.eval("location.href", false, 10)?.as_str().unwrap_or("").to_string();
            let (items, shared) = webnames::prepare(g.items);
            Ok((items, g.page, url, shared))
        }));
    }

    fn poll(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some(r) = self.starting.as_ref().and_then(|j| j.poll()) {
            self.starting = None;
            match r {
                Ok(b) => self.br = Some(b),
                Err(e) => cx.error("Couldn't start the browser", e),
            }
        }
        if self.br.as_ref().is_some_and(|b| !b.alive()) {
            self.br = None;
            self.tex = None;
            self.status = "The browser was closed.".into();
        }
        if let Some(r) = self.scan.as_ref().and_then(|j| j.poll()) {
            self.scan = None;
            match r {
                Ok((items, page, url, shared)) => {
                    self.referer = url.clone();
                    let style = Style::from_id(&cx.s.name_style);
                    let shared = shared.into_iter().collect();
                    let n = items.len();
                    self.status = if n == 0 { "No pictures found. Try Scroll + Collect.".into() } else { format!("Found {n} picture{}.", if n == 1 { "" } else { "s" }) };
                    let br = self.br.clone();
                    self.cards = items.into_iter().take(600).enumerate().map(|(i, item)| {
                        let choices: Vec<String> = names::suggest(&item.u, &item.h, &page, &url, style, i, 6, &shared).into_iter().map(|x| x.0).collect();
                        let name = choices.first().cloned().unwrap_or_else(|| format!("Picture {}", i + 1));
                        let job = br.clone().map(|b| {
                            let (it, rf) = (item.clone(), url.clone());
                            Job::queue(ctx, move |_| load(&b, &it, &rf))
                        });
                        Card { item, name, choices, pic: None, job, saved: false, picked: false }
                    }).collect();
                    if self.tray < 200.0 {
                        self.tray = 300.0;
                    }
                }
                Err(e) => {
                    self.status = "Couldn't collect the pictures.".into();
                    cx.error("Couldn't collect the pictures", e);
                }
            }
        }
        for c in &mut self.cards {
            if let Some(r) = c.job.as_ref().and_then(|j| j.poll()) {
                c.job = None;
                c.pic = Some(r);
            }
        }
        if let Some(r) = self.save_job.as_ref().and_then(|j| j.poll()) {
            self.save_job = None;
            match r {
                Ok((n, d)) => {
                    for c in self.cards.iter_mut().filter(|c| c.pic.as_ref().is_some_and(|p| p.is_ok())) {
                        c.saved = true;
                    }
                    cx.toasts.good(format!("Saved {n} picture{} to {}", if n == 1 { "" } else { "s" }, d.display()));
                }
                Err(e) => cx.error("Couldn't save them all", e),
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, drops: Vec<PathBuf>) {
        self.poll(ui.ctx(), cx);
        ui.horizontal(|ui| {
            kui::segmented(ui, &mut self.page, &[(Page::Browser, "Browser"), (Page::Overlay, "Overlay Studio")]);
        });
        if self.page == Page::Overlay {
            self.rest();
            return self.overlay.ui(ui, cx, drops);
        }
        if self.br.is_none() {
            if self.starting.is_some() {
                kui::progress(ui, None, "Starting the browser…");
                return;
            }
            if hero(ui, cx, Tool::Web, "Start browsing", "Uses the Microsoft Edge that comes with Windows, kept separate from your own.") {
                let h = cx.s.browser_home.clone();
                self.start(ui.ctx(), vec![address(&h)], true);
            }
            if self.br.is_none() {
                return;
            }
        }
        let Some(b) = self.br.clone() else { return };
        if !self.casting {
            self.casting = true;
            b.send(Req::Cast(true));
        }
        let (tabs, active, errors, copied, frame) = b.shared.lock().map(|mut s| (s.tabs.clone(), s.active, s.errors.clone(), s.copied.take(), s.frame.take())).unwrap_or_default();
        if let Some(t) = copied {
            ui.ctx().copy_text(t);
        }
        if let Some(f) = frame {
            match &mut self.tex {
                Some(t) => t.set(f, TextureOptions::LINEAR),
                None => self.tex = Some(ui.ctx().load_texture("page", f, TextureOptions::LINEAR)),
            }
        }
        let cur = tabs.get(active).cloned().unwrap_or_default();
        self.tab_row(ui, &b, &tabs, active);
        self.bar(ui, &b, &cur, &tabs, &errors, cx);
        // the page above, the tray below, with a handle between
        let total = ui.available_height();
        let tray = if self.cards.is_empty() { 0.0 } else { self.tray.clamp(120.0, (total - 160.0).max(120.0)) };
        if b.embedded {
            self.page_view(ui, &b, total - tray - if tray > 0.0 { 22.0 } else { 6.0 }, &cur);
        } else {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), if tray > 0.0 { 110.0 } else { total - 10.0 }), Sense::hover());
            ui.painter().rect_filled(r, 12.0, cx.t.card);
            ui.painter().text(r.center() - vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, "The browser is open in its own window.", semi(15.0), cx.t.text);
            ui.painter().text(r.center() + vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, "Browse there, then press Collect here.", kit::body(13.5), cx.t.dim);
        }
        if tray > 0.0 {
            let (h, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::drag());
            let resp = resp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
            let on = resp.hovered() || resp.dragged();
            ui.painter().rect_filled(Rect::from_center_size(h.center(), vec2(64.0, 4.0)), 2.0, if on { cx.t.accent_text() } else { cx.t.border });
            self.tray = (tray - resp.drag_delta().y).clamp(120.0, (total - 160.0).max(120.0));
            self.gallery(ui, cx);
        }
        if self.errors {
            let text = if errors.is_empty() { "No errors on this page.".to_string() } else { errors.join("\n\n") };
            if kui::modal(ui.ctx(), "page-errors", 560.0, |ui| {
                kui::title(ui, "Page errors");
                kui::dim(ui, "Script errors and messages from the current page. A site whose scripts fail can look fine and still not respond to clicks.");
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| ui.add(egui::Label::new(RichText::new(&text).monospace().size(12.0)).wrap().selectable(true)));
                ui.horizontal(|ui| {
                    if ui.add(Btn::new("Copy").icon(icon::COPY)).clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    ui.add(Btn::ghost("Close")).clicked()
                }).inner
            }) {
                self.errors = false;
            }
        }
    }

    fn tab_row(&mut self, ui: &mut Ui, b: &Browser, tabs: &[crate::browser::TabInfo], active: usize) {
        let t = Theme::of(ui.ctx());
        let mut close = None;
        egui::ScrollArea::horizontal().id_salt("tabs").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = ((ui.available_width() - 50.0) / tabs.len().max(1) as f32 - 4.0).clamp(90.0, 210.0);
                for (i, x) in tabs.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                    let on = i == active;
                    ui.painter().rect_filled(r, 8.0, if on { t.card_hi } else if resp.hovered() { t.card } else { kui::a(t.card, 0.5) });
                    if on {
                        ui.painter().rect_filled(Rect::from_min_size(r.left_bottom() - vec2(-10.0, 2.0), vec2(w - 20.0, 2.0)), 1.0, t.accent_text());
                    }
                    let name = if x.title.is_empty() || x.title == "about:blank" { "New tab" } else { &x.title };
                    let g = ui.painter().layout(name.to_string(), kit::body(12.5), if on { t.text } else { t.dim }, f32::INFINITY);
                    ui.painter().with_clip_rect(Rect::from_min_max(r.min + vec2(10.0, 0.0), r.max - vec2(26.0, 0.0)).intersect(ui.clip_rect())).galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, t.text);
                    let xr = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(18.0, 18.0));
                    let xs = ui.interact(xr, resp.id.with("x"), Sense::click()).on_hover_text("Close tab (Ctrl+W)");
                    ui.painter().text(xr.center(), egui::Align2::CENTER_CENTER, icon::X, kit::body(11.0), if xs.hovered() { t.bad } else { t.dim });
                    if xs.clicked() || resp.middle_clicked() {
                        close = Some(i);
                    } else if resp.clicked() && !on {
                        b.send(Req::Activate(i));
                        self.tex = None;
                    }
                    resp.on_hover_text(format!("{name}\n{}", x.url));
                }
                if kui::icon_btn(ui, icon::PLUS, "New tab (Ctrl+T)").clicked() {
                    b.send(Req::NewTab("about:blank".into()));
                    self.typing = true;
                }
            });
        });
        if let Some(i) = close {
            b.send(Req::Close(i));
            self.tex = None;
        }
    }

    fn bar(&mut self, ui: &mut Ui, b: &Browser, cur: &crate::browser::TabInfo, tabs: &[crate::browser::TabInfo], errors: &[String], _cx: &mut Cx) {
        let url_id = ui.id().with("address");
        let sc = |k: Key| egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k);
        if ui.input_mut(|i| i.consume_shortcut(&sc(Key::T))) {
            b.send(Req::NewTab("about:blank".into()));
            self.typing = true;
        }
        if ui.input_mut(|i| i.consume_shortcut(&sc(Key::W))) {
            let a = b.shared.lock().map(|s| s.active).unwrap_or(0);
            b.send(Req::Close(a));
        }
        let focus = ui.input_mut(|i| i.consume_shortcut(&sc(Key::L))) || std::mem::take(&mut self.typing);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (ic, tip, r) in [(icon::ARROW_LEFT, "Back", Req::Back), (icon::ARROW_RIGHT, "Forward", Req::Forward), (icon::ARROW_CLOCKWISE, "Reload", Req::Reload)] {
                if kui::icon_btn(ui, ic, tip).clicked() {
                    b.send(r);
                }
            }
            let right = 460.0f32.min(ui.available_width() * 0.6);
            let w = (ui.available_width() - right).max(140.0);
            if !ui.memory(|m| m.has_focus(url_id)) && !focus {
                self.url = if cur.url == "about:blank" { String::new() } else { cur.url.clone() };
            }
            let r = ui.add(kui::text_edit(&mut self.url, "Type a web address, or words to search for").id(url_id).desired_width(w));
            if focus {
                r.request_focus();
            }
            if r.gained_focus() {
                if let Some(mut s) = egui::TextEdit::load_state(ui.ctx(), url_id) {
                    s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(self.url.chars().count()))));
                    s.store(ui.ctx(), url_id);
                }
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.url.trim().is_empty() {
                b.send(Req::Go(address(&self.url)));
            }
            let busy = self.scan.is_some();
            if ui.add(Btn::primary("Collect pictures").icon(icon::IMAGES_SQUARE).enabled(!busy)).on_hover_text("Finds every picture on this page").clicked() {
                self.collect(ui.ctx(), false);
            }
            if ui.add(Btn::new("Scroll + Collect").enabled(!busy)).on_hover_text("Scrolls through the whole page first, so pictures that load as you scroll are found too").clicked() {
                self.collect(ui.ctx(), true);
            }
            let (ic, tip) = if b.embedded { (icon::ARROW_SQUARE_OUT, "Open the browser in its own window.\nUse this if a site won't work in here.") } else { (icon::ARROW_SQUARE_IN, "Bring the browser back inside Praxel") };
            if kui::icon_btn(ui, ic, tip).clicked() {
                let urls = tabs.iter().map(|t| t.url.clone()).filter(|u| u.starts_with("http")).collect();
                self.start(ui.ctx(), urls, !b.embedded);
            }
            if !errors.is_empty() && kui::icon_btn(ui, icon::WARNING, &format!("{} page error{}. If a site's buttons don't respond, this says why.", errors.len(), if errors.len() == 1 { "" } else { "s" })).clicked() {
                self.errors = true;
            }
        });
        if self.scan.is_some() || cur.loading {
            ui.spacing_mut().item_spacing.y = 4.0;
            kui::progress(ui, None, if self.scan.is_some() { &self.status } else { "" });
        }
    }

    fn page_view(&mut self, ui: &mut Ui, b: &Browser, h: f32, cur: &crate::browser::TabInfo) {
        let t = Theme::of(ui.ctx());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h.max(80.0)), Sense::click_and_drag());
        // whole pixels, so text stays sharp
        let ppp = ui.ctx().pixels_per_point();
        let r = Rect::from_min_size((r.min.to_vec2() * ppp).round().to_pos2() / ppp, (r.size() * ppp).floor() / ppp);
        self.pane = r;
        b.send_size(r.width() as u32, r.height() as u32, ppp);
        match &self.tex {
            Some(x) if cur.url != "about:blank" => {
                ui.painter().rect_filled(r, 6.0, Color32::WHITE);
                ui.painter().image(x.id(), r, kui::FULL_UV, Color32::WHITE);
            }
            _ => {
                ui.painter().rect_filled(r, 12.0, t.card);
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, if cur.loading { "Loading…" } else { "Type an address above to start" }, kit::body(14.5), t.dim);
            }
        }
        ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0_f32, if resp.has_focus() { kui::a(t.accent_text(), 0.7) } else { t.border }), StrokeKind::Outside);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("Web page: {}", cur.title)));
        self.input(ui, b, r, &resp);
    }

    /// Pass the mouse and keyboard on to the page.
    fn input(&mut self, ui: &mut Ui, b: &Browser, r: Rect, resp: &egui::Response) {
        if resp.clicked() || resp.drag_started() || ui.input(|i| i.pointer.any_pressed()) && resp.hovered() {
            resp.request_focus();
        }
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
        }
        let (events, mods, down) = ui.input(|i| (i.events.clone(), i.modifiers, i.pointer.primary_down()));
        let m = mods.alt as u32 | (mods.ctrl as u32) << 1 | (mods.mac_cmd as u32) << 2 | (mods.shift as u32) << 3;
        let hovered = resp.hovered() || resp.dragged();
        let at = |p: egui::Pos2| (p.x - r.left(), p.y - r.top());
        let mut moved = None;
        for e in events {
            match e {
                Event::PointerMoved(p) if hovered => moved = Some(p),
                Event::PointerButton { pos, button, pressed, .. } if hovered || (!pressed && resp.contains_pointer()) => {
                    let (x, y) = at(pos);
                    let name = match button { egui::PointerButton::Primary => "left", egui::PointerButton::Secondary => "right", egui::PointerButton::Middle => "middle", egui::PointerButton::Extra1 => { if pressed { b.send(Req::Back) } continue } _ => { if pressed { b.send(Req::Forward) } continue } };
                    let n = if ui.input(|i| i.pointer.button_double_clicked(button)) { 2 } else { 1 };
                    b.send(Req::Mouse(json!({"type": if pressed { "mousePressed" } else { "mouseReleased" }, "x": x, "y": y, "button": name, "clickCount": n, "modifiers": m, "buttons": if pressed { 1 } else { 0 }})));
                }
                Event::MouseWheel { unit, delta, .. } if hovered => {
                    let k = match unit { egui::MouseWheelUnit::Point => 1.0, egui::MouseWheelUnit::Line => 60.0, egui::MouseWheelUnit::Page => r.height() };
                    if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                        let (x, y) = at(p);
                        b.send(Req::Mouse(json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": -delta.x * k, "deltaY": -delta.y * k, "modifiers": m})));
                    }
                }
                Event::Text(t) if resp.has_focus() => b.send(Req::Text(t)),
                Event::Paste(t) if resp.has_focus() => b.send(Req::Text(t)),
                Event::Copy | Event::Cut if resp.has_focus() => b.send(Req::Copy),
                Event::Key { key, pressed, modifiers, .. } if resp.has_focus() => {
                    // typed letters arrive as text; this is for the rest, and for shortcuts
                    let named = named_key(key);
                    let combo = modifiers.command && !modifiers.alt;
                    let (name, code) = match named {
                        Some(n) => n,
                        None if combo => {
                            let n = key.name();
                            if n.len() != 1 {
                                continue;
                            }
                            (n, n.as_bytes()[0] as u32)
                        }
                        None => continue,
                    };
                    let text = if pressed && key == Key::Enter { "\r" } else { "" };
                    let mut v = json!({"type": if pressed { if text.is_empty() { "rawKeyDown" } else { "keyDown" } } else { "keyUp" }, "key": if named.is_some() { name.to_string() } else { name.to_lowercase() }, "code": if named.is_some() { name.to_string() } else { format!("Key{name}") },
                                      "windowsVirtualKeyCode": code, "modifiers": m});
                    if !text.is_empty() {
                        v["text"] = json!(text);
                    }
                    if combo && key == Key::A && pressed {
                        v["commands"] = json!(["selectAll"]);
                    }
                    b.send(Req::Key(v));
                }
                _ => {}
            }
        }
        if let Some(p) = moved {
            let (x, y) = at(p);
            b.send(Req::Mouse(json!({"type": "mouseMoved", "x": x, "y": y, "modifiers": m, "button": if down { "left" } else { "none" }, "buttons": down as u8})));
        }
    }

    fn gallery(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let ready = self.cards.iter().filter(|c| matches!(c.pic, Some(Ok(_)))).count();
        let left = self.cards.iter().filter(|c| c.job.is_some()).count();
        let failed = self.cards.iter().filter(|c| matches!(c.pic, Some(Err(_)))).count();
        let picked = self.cards.iter().filter(|c| c.picked).count();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} picture{}", self.cards.len(), if self.cards.len() == 1 { "" } else { "s" })).font(semi(14.0)));
            if left > 0 {
                kui::dim(ui, &format!("loading {left}…"));
            } else if failed > 0 {
                kui::dim(ui, &format!("{failed} couldn't be loaded"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if picked > 0 { format!("Save {picked} selected…") } else { "Save all…".to_string() };
                if ui.add(Btn::primary(&label).icon(icon::DOWNLOAD_SIMPLE).small().enabled(ready > 0 && self.save_job.is_none())).clicked() {
                    self.save_many(ui.ctx(), cx, picked > 0);
                }
                egui::ComboBox::from_id_salt("webfmt").width(92.0).selected_text(FMT[self.fmt].1).show_ui(ui, |ui| {
                    for (i, f) in FMT.iter().enumerate() {
                        ui.selectable_value(&mut self.fmt, i, f.1);
                    }
                });
                kui::dim(ui, "Save as");
                kui::segmented(ui, &mut self.show, &[(Show::All, "All"), (Show::Still, "Still"), (Show::Moving, "Moving")]);
                if ui.add(Btn::ghost("Clear").small()).clicked() {
                    self.cards.clear();
                }
            });
        });
        let want = self.show;
        let list: Vec<usize> = (0..self.cards.len()).filter(|&i| match (&self.cards[i].pic, want) {
            (_, Show::All) => true,
            (Some(Ok(p)), Show::Moving) => p.frames > 1,
            (Some(Ok(p)), Show::Still) => p.frames == 1,
            _ => false,
        }).collect();
        let gap = 12.0;
        let (cols, w) = kit::window::columns(ui.available_width() - 6.0, 176.0, gap);
        let h = 218.0;
        let mut save = None;
        ui.spacing_mut().item_spacing.y = gap;
        egui::ScrollArea::vertical().id_salt("gallery").auto_shrink([false, false]).show_rows(ui, h, list.len().div_ceil(cols), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &i in list.iter().skip(row * cols).take(cols) {
                        if card(ui, cx, &mut self.cards[i], i, vec2(w, h)) {
                            save = Some(i);
                        }
                    }
                });
            }
        });
        if let Some(i) = save {
            let c = &mut self.cards[i];
            if let Some(Ok(p)) = &c.pic {
                match encode(p, self.fmt) {
                    Ok((b, e)) => {
                        let dir = if cx.s.last_dir.is_dir() { cx.s.last_dir.clone() } else { dirs::picture_dir().unwrap_or_default() };
                        if let Some(to) = files::save_as(&files::unique(&dir.join(format!("{}.{e}", names::safe_filename(&c.name)))), &e) {
                            match files::write(&to, &b) {
                                Ok(()) => {
                                    c.saved = true;
                                    if let Some(d) = to.parent() {
                                        cx.s.last_dir = d.to_path_buf();
                                    }
                                    cx.saved(&to);
                                }
                                Err(e) => cx.error("Couldn't save", e),
                            }
                        }
                    }
                    Err(e) => cx.error("Couldn't convert it", e),
                }
            }
        }
    }

    fn save_many(&mut self, ctx: &egui::Context, cx: &mut Cx, only_picked: bool) {
        let Some(dir) = files::pick_folder("Save the pictures to", &mut cx.s.last_dir) else { return };
        let list: Vec<(String, Arc<Vec<u8>>, String)> = self.cards.iter().filter(|c| c.picked || !only_picked).filter_map(|c| match &c.pic {
            Some(Ok(p)) => Some((names::safe_filename(&c.name), p.bytes.clone(), p.kind.clone())),
            _ => None,
        }).collect();
        let fmt = self.fmt;
        self.save_job = Some(Job::start(ctx, move |p| {
            for (i, (name, bytes, kind)) in list.iter().enumerate() {
                if p.stopped() {
                    break;
                }
                let own = if kind == "JPEG" { "jpg".into() } else { kind.to_ascii_lowercase() };
                let ext = FMT[fmt].0;
                let (b, e) = if ext.is_empty() || ext == own { (bytes.to_vec(), own) } else {
                    let a = media::load::bytes(bytes, media::tools::MAX_FRAMES)?;
                    (media::tools::convert(&a, ext, 92, None, true, &media::tools::Ctx::quiet())?, ext.to_string())
                };
                files::write(&files::unique(&dir.join(format!("{name}.{e}"))), &b)?;
                p.set((i + 1) as f32 / list.len() as f32);
            }
            Ok((list.len(), dir))
        }));
    }
}

impl Browser {
    fn send_size(&self, w: u32, h: u32, k: f32) {
        self.send(Req::Resize(w.max(200), h.max(120), k));
    }
}

fn card(ui: &mut Ui, cx: &mut Cx, c: &mut Card, i: usize, size: egui::Vec2) -> bool {
    let t = cx.t;
    let mut save = false;
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    let hot = resp.contains_pointer();
    ui.painter().rect_filled(r, 12.0, if hot { t.card_hi } else { t.card });
    ui.painter().rect_stroke(r, 12.0, Stroke::new(if c.picked { 2.0_f32 } else { 1.0_f32 }, if c.picked { t.accent_text() } else { kui::a(t.border, 0.7) }), StrokeKind::Inside);
    let art = Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(size.x - 16.0, 118.0));
    let click = ui.interact(art, ui.id().with(("pic", i)), Sense::click()).on_hover_text(format!("{}\nClick to select", c.item.u.chars().take(180).collect::<String>()));
    if click.clicked() {
        c.picked = !c.picked;
    }
    let mut info = String::new();
    match &mut c.pic {
        Some(Ok(p)) => {
            p.view.paint(ui, art);
            info = format!("{} × {}  ·  {}", p.size.0, p.size.1, p.kind);
            if p.frames > 1 {
                let g = ui.painter().layout_no_wrap(format!("{} {}", icon::PLAY, p.frames), semi(11.5), Color32::WHITE);
                let b = Rect::from_min_size(art.min + vec2(6.0, 6.0), g.size() + vec2(12.0, 6.0));
                ui.painter().rect_filled(b, 8.0, Color32::from_black_alpha(190));
                ui.painter().galley(b.min + vec2(6.0, 3.0), g, Color32::WHITE);
            }
        }
        Some(Err(e)) => {
            ui.painter().rect_filled(art, 8.0, t.field);
            ui.painter().text(art.center() - vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, icon::IMAGE_BROKEN, semi(24.0), t.dim);
            info = e.clone();
        }
        None => {
            ui.painter().rect_filled(art, 8.0, t.field);
            ui.painter().text(art.center(), egui::Align2::CENTER_CENTER, icon::HOURGLASS_MEDIUM, semi(20.0), t.dim);
        }
    }
    let mut k = ui.new_child(egui::UiBuilder::new().id_salt(("card", i)).max_rect(Rect::from_min_max(pos2(r.left() + 8.0, art.bottom() + 6.0), r.max - vec2(8.0, 6.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    k.spacing_mut().item_spacing = vec2(5.0, 4.0);
    k.add(egui::Label::new(RichText::new(&info).size(11.5).color(t.dim)).truncate()).on_hover_text(&info);
    k.add(egui::TextEdit::singleline(&mut c.name).font(kit::body(12.5)).margin(egui::Margin::symmetric(7, 4)).desired_width(size.x - 30.0));
    let ok = matches!(c.pic, Some(Ok(_)));
    k.horizontal(|ui| {
        let b = if c.saved { Btn::ghost("Saved").icon(icon::CHECK).small() } else { Btn::primary("Save").small() };
        save = ui.add(b.enabled(ok)).clicked();
        ui.menu_button(icon::DOTS_THREE, |ui| {
            if let Some(Ok(p)) = &c.pic {
                for (label, bg) in [("Use as Overlay background", true), ("Use as Overlay forefront", false)] {
                    if ui.button(label).clicked() {
                        cx.acts.push(Act::ToOverlay(bg, format!("{}.{}", c.name, p.kind.to_lowercase()), p.bytes.clone()));
                        ui.close_menu();
                    }
                }
                if ui.button("Remove its background").clicked() {
                    cx.acts.push(Act::ToCutout(format!("{}.png", names::safe_filename(&c.name)), p.bytes.clone()));
                    ui.close_menu();
                }
                ui.separator();
            }
            if ui.button("Copy address").clicked() {
                ui.ctx().copy_text(c.item.u.clone());
                ui.close_menu();
            }
            if c.choices.len() > 1 {
                ui.separator();
                ui.label(RichText::new("Name ideas").size(12.0).color(t.dim));
                for n in &c.choices {
                    if ui.button(n).clicked() {
                        c.name = n.clone();
                        ui.close_menu();
                    }
                }
            }
        }).response.on_hover_text("More");
    });
    save
}

fn named_key(k: Key) -> Option<(&'static str, u32)> {
    Some(match k {
        Key::Enter => ("Enter", 13),
        Key::Backspace => ("Backspace", 8),
        Key::Tab => ("Tab", 9),
        Key::Escape => ("Escape", 27),
        Key::Delete => ("Delete", 46),
        Key::Home => ("Home", 36),
        Key::End => ("End", 35),
        Key::PageUp => ("PageUp", 33),
        Key::PageDown => ("PageDown", 34),
        Key::ArrowLeft => ("ArrowLeft", 37),
        Key::ArrowUp => ("ArrowUp", 38),
        Key::ArrowRight => ("ArrowRight", 39),
        Key::ArrowDown => ("ArrowDown", 40),
        Key::F5 => ("F5", 116),
        _ => return None,
    })
}
