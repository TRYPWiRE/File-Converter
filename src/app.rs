//! The window: title bar, tabs, and whichever tool is open.

use crate::common::{dropped, preview_time, Act, Cx};
use crate::dialogs::Dialogs;
use crate::files;
use crate::home;
use crate::previews::{self, Art, Tool};
use crate::settings::Settings;
use crate::tools::{self, cutout::Cutout, flipbook::Flipbook, images::Images, optimise::Optimiser, video_gif::VideoGif, video_image::VideoImage, web::Web, webp_gif::WebpGif};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Key, Rect, RichText, Sense, Ui};
use kit::ui::{self as kui, Btn, Toasts};
use kit::{icon, semi, window, Theme};
use std::path::PathBuf;

/// The tabs, in ImageGen's order. Overlay Studio lives inside Web Images.
const TABS: [Option<Tool>; 10] = [
    None, Some(Tool::Images), Some(Tool::VideoGif), Some(Tool::GifOpt), Some(Tool::ImageOpt), Some(Tool::WebpGif), Some(Tool::VideoImage), Some(Tool::Web), Some(Tool::Flipbook), Some(Tool::Cutout),
];

pub struct App {
    s: Settings,
    saved: Settings,
    applied: Option<(Theme, f32)>,
    art: Art,
    toasts: Toasts,
    dialogs: Dialogs,
    tab: Option<Tool>,
    images: Images,
    video_gif: VideoGif,
    gif_opt: Optimiser,
    img_opt: Optimiser,
    webp_gif: WebpGif,
    video_image: VideoImage,
    web: Web,
    flipbook: Flipbook,
    cutout: Cutout,
    acts: Vec<Act>,
    choose: Vec<PathBuf>,
    handoff: Vec<PathBuf>,
    started: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> App {
        kit::install_fonts(&cc.egui_ctx);
        window::polish(cc);
        let s = Settings::load();
        s.theme().apply(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(s.zoom);
        App {
            tab: if s.start_on_home { None } else { Some(Tool::Images) },
            saved: s.clone(), s, applied: None, art: Art::load(&cc.egui_ctx), toasts: Toasts::default(), dialogs: Dialogs::default(), images: Images::default(), video_gif: VideoGif::default(),
            gif_opt: Optimiser::new(true), img_opt: Optimiser::new(false), webp_gif: WebpGif::default(), video_image: VideoImage::default(), web: Web::default(), flipbook: Flipbook::default(),
            cutout: Cutout::default(), acts: vec![], choose: files, handoff: vec![], started: false,
        }
    }

    fn open(&mut self, t: Tool) {
        if t == Tool::Overlay {
            self.web.open_overlay();
            self.tab = Some(Tool::Web);
        } else {
            self.tab = Some(t);
        }
    }

    fn tab_bar(&mut self, ctx: &egui::Context, t: &Theme) {
        egui::TopBottomPanel::top("tabs").exact_height(50.0).frame(egui::Frame::new().fill(t.rail).inner_margin(egui::Margin::symmetric(10, 0))).show_separator_line(false).show(ctx, |ui| {
            egui::ScrollArea::horizontal().id_salt("pills").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let mut under = None;
                    let mut go = None;
                    for (n, tab) in TABS.iter().enumerate() {
                        let name = tab.map_or("Home", |x| previews::info(x).name);
                        let ic = tab.map_or(icon::HOUSE, |x| previews::info(x).icon);
                        let on = self.tab == *tab;
                        let g = ui.painter().layout_no_wrap(format!("{ic}  {name}"), semi(12.5), Color32::PLACEHOLDER);
                        let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 34.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name));
                        if on {
                            under = Some(r);
                            ui.painter().rect_filled(r, 17.0, t.soft_accent());
                        } else if resp.hovered() || resp.has_focus() {
                            ui.painter().rect_filled(r, 17.0, kui::a(t.text, 0.08));
                        }
                        ui.painter().galley(pos2(r.left() + 9.0, r.center().y - g.size().y / 2.0), g, if on || resp.hovered() { t.text } else { t.dim });
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        if resp.clicked() {
                            go = Some(*tab);
                        }
                        if on && self.applied.is_none() {
                            resp.scroll_to_me(None);
                        }
                        // point at a tab to see what the tool does
                        if let (Some(x), false) = (tab, on) {
                            let (m, art) = (self.s.previews, &self.art);
                            resp.on_hover_ui(|ui| {
                                ui.set_max_width(280.0);
                                let (r, _) = ui.allocate_exact_size(vec2(280.0, 158.0), Sense::hover());
                                previews::paint(*x, ui.painter(), r, preview_time(ui.ctx(), m, true, n), art, t);
                                kui::marked_label(ui, previews::info(*x).line, 13.0);
                            });
                        }
                    }
                    if let Some(r) = under {
                        // the line slides along to the open tab
                        let id = egui::Id::new("tab-line");
                        let x = ui.ctx().animate_value_with_time(id.with(0), r.left(), 0.18);
                        let w = ui.ctx().animate_value_with_time(id.with(1), r.width(), 0.18);
                        kui::grad(ui.painter(), Rect::from_min_size(pos2(x + 12.0, r.bottom() + 3.0), vec2((w - 24.0).max(4.0), 3.0)), 1.5, t.accent, t.accent2);
                    }
                    if let Some(g) = go {
                        self.tab = g;
                    }
                });
            });
        });
    }

    /// Files dropped on Home (or opened with Praxel): go to the right tool, or ask when several fit.
    fn chooser(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(first) = self.choose.first() else { return };
        let e = files::ext(first);
        let sheet = e == "png";
        let list = home::tools_for(&e, sheet);
        if list.is_empty() {
            self.toasts.bad(format!("Praxel can't open {}.", files::name(first)));
            self.choose.clear();
            return;
        }
        let what = if self.choose.len() == 1 { files::name(first) } else { format!("{} files", self.choose.len()) };
        let mut pick = None;
        let (art, m) = (&self.art, self.s.previews);
        let close = kui::modal(ctx, "chooser", 640.0, |ui| {
            ui.label(RichText::new(format!("What would you like to do with {what}?")).font(kit::bold(18.0)));
            let (cols, w) = window::columns(ui.available_width(), 180.0, 12.0);
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for row in list.chunks(cols) {
                ui.horizontal(|ui| {
                    for x in row {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.56 + 36.0), Sense::click());
                        let hot = resp.hovered() || resp.has_focus();
                        ui.painter().rect_filled(r, 12.0, if hot { t.card_hi } else { kit::theme::mix(t.card, t.text, 0.05) });
                        let a = Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2(w - 12.0, w * 0.56 - 4.0));
                        previews::paint(*x, ui.painter(), a, preview_time(ui.ctx(), m, hot, 0), art, t);
                        ui.painter().text(pos2(r.center().x, r.bottom() - 15.0), Align2::CENTER_CENTER, previews::info(*x).name, semi(13.5), t.text);
                        if hot {
                            ui.painter().rect_stroke(r, 12.0, egui::Stroke::new(2.0_f32, t.accent_text()), egui::StrokeKind::Inside);
                        }
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, previews::info(*x).name));
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            pick = Some(*x);
                        }
                    }
                });
            }
            ui.add(Btn::ghost("Cancel")).clicked()
        });
        if let Some(x) = pick {
            self.handoff = std::mem::take(&mut self.choose);
            self.open(x);
        } else if close {
            self.choose.clear();
        }
    }

    fn body(&mut self, ui: &mut Ui, t: Theme, drops: Vec<PathBuf>) {
        let mut cx = Cx { s: &mut self.s, toasts: &mut self.toasts, art: &self.art, t, acts: &mut self.acts };
        if self.tab != Some(Tool::Web) {
            self.web.rest();
        }
        match self.tab {
            None | Some(Tool::Overlay) => home::ui(ui, &mut cx),
            Some(Tool::Images) => self.images.ui(ui, &mut cx, drops),
            Some(Tool::VideoGif) => self.video_gif.ui(ui, &mut cx, drops),
            Some(Tool::GifOpt) => self.gif_opt.ui(ui, &mut cx, drops),
            Some(Tool::ImageOpt) => self.img_opt.ui(ui, &mut cx, drops),
            Some(Tool::WebpGif) => self.webp_gif.ui(ui, &mut cx, drops),
            Some(Tool::VideoImage) => self.video_image.ui(ui, &mut cx, drops),
            Some(Tool::Web) => self.web.ui(ui, &mut cx, drops),
            Some(Tool::Flipbook) => self.flipbook.ui(ui, &mut cx, drops),
            Some(Tool::Cutout) => self.cutout.ui(ui, &mut cx, drops),
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let want = (self.s.theme(), self.s.zoom);
        if self.applied != Some(want) {
            want.0.apply(ctx);
            ctx.set_zoom_factor(want.1);
        }
        let t = want.0;
        crate::jobs::set_gentle(self.s.gentle);
        if !self.started {
            self.started = true;
            if self.s.check_updates {
                self.dialogs.check_updates(ctx, true);
            }
        }
        // Ctrl+1…9 and Ctrl+0 jump between tabs
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0].into_iter().enumerate() {
            if ctx.input_mut(|x| x.consume_key(egui::Modifiers::COMMAND, k)) {
                self.tab = TABS[i];
            }
        }
        let logo = self.art.logo.id();
        let mut settings = false;
        window::title_bar(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            kui::image(ui.painter(), logo, r, kui::FULL_UV, 0.0, Color32::WHITE);
            ui.add(egui::Label::new(RichText::new(crate::NAME).font(semi(14.5))).selectable(false));
        }, |ui| {
            if kui::icon_btn(ui, icon::GEAR_SIX, "Settings").clicked() {
                settings = true;
            }
            let (ic, tip, other) = if t.dark { (icon::SUN, "Light mode", partner(&self.s.theme, false)) } else { (icon::MOON, "Dark mode", partner(&self.s.theme, true)) };
            if kui::icon_btn(ui, ic, tip).clicked() {
                self.s.theme = other.into();
            }
        });
        if settings {
            self.dialogs.settings = true;
        }
        self.tab_bar(ctx, &t);
        self.applied = Some(want);

        let mut drops = dropped(ctx);
        if self.tab.is_none() && !drops.is_empty() {
            self.choose = std::mem::take(&mut drops);
        }
        if !self.handoff.is_empty() && drops.is_empty() {
            drops = std::mem::take(&mut self.handoff);
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.bg).inner_margin(egui::Margin { left: 18, right: 18, top: 14, bottom: 10 })).show(ctx, |ui| self.body(ui, t, drops));

        for a in std::mem::take(&mut self.acts) {
            match a {
                Act::Open(x) => self.open(x),
                Act::Error(x, m) => self.dialogs.errors.push((x, m)),
                Act::ToOverlay(bg, name, b) => {
                    self.web.overlay.load_bytes(ctx, if bg { 0 } else { 1 }, name, self.s.last_dir.clone(), b);
                    self.toasts.good(format!("Sent to Overlay Studio as the {}.", if bg { "background" } else { "top picture" }));
                }
                Act::ToCutout(name, b) => {
                    let dir = if self.s.last_dir.is_dir() { self.s.last_dir.clone() } else { dirs::picture_dir().unwrap_or_default() };
                    self.cutout.load_bytes(ctx, name, b, dir);
                    self.tab = Some(Tool::Cutout);
                }
            }
        }
        self.chooser(ctx, &t);
        {
            let mut cx = Cx { s: &mut self.s, toasts: &mut self.toasts, art: &self.art, t, acts: &mut self.acts };
            self.dialogs.show(ctx, &mut cx);
        }
        self.toasts.show(ctx);
        window::edges(ctx);
        if self.s != self.saved && !ctx.input(|i| i.pointer.any_down()) {
            self.saved = self.s.clone();
            self.s.save();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.s.save();
        self.web.close();
        tools::clean_temp();
    }
}

/// The light or dark theme that goes with this one.
fn partner(id: &str, dark: bool) -> &'static str {
    match (id, dark) {
        ("xbox-dark", false) => "xbox-light",
        ("xbox-light", true) => "xbox-dark",
        ("daylight", true) => "midnight",
        ("midnight", false) => "daylight",
        ("sakura", true) => "synthwave",
        ("synthwave", false) => "sakura",
        ("sand", true) => "ember",
        ("ember", false) => "sand",
        (_, true) => "prism",
        (_, false) => "prism-light",
    }
}
