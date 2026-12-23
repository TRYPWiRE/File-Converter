//! Settings, updates and error messages.

use crate::ai;
use crate::common::Cx;
use crate::jobs::Job;
use crate::settings::Motion;
use crate::updater::{self, Update};
use egui::{vec2, RichText, Sense, Stroke, StrokeKind, Ui};
use kit::theme::THEMES;
use kit::ui::{self as kui, Btn};
use kit::{bold, icon, semi, Theme};
use std::path::PathBuf;

#[derive(Default)]
pub struct Dialogs {
    pub settings: bool,
    pub errors: Vec<(String, String)>,
    check: Option<(Job<Option<Update>>, bool)>,
    update: Option<Update>,
    download: Option<Job<PathBuf>>,
    ai_job: Option<Job<()>>,
    ai_size: Option<u64>,
}

/// A swatch per theme; returns true if one was picked.
pub fn theme_grid(ui: &mut Ui, current: &mut String, accent: &mut Option<[u8; 3]>) -> bool {
    let t = Theme::of(ui.ctx());
    let mut changed = false;
    let (cols, w) = kit::window::columns(ui.available_width(), 128.0, 10.0);
    ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
    for row in THEMES.chunks(cols) {
        ui.horizontal(|ui| {
            for x in row {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 74.0), Sense::click());
                let on = *current == x.id;
                let p = ui.painter();
                p.rect_filled(r, 10.0, x.bg);
                p.rect_filled(egui::Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(w * 0.42, 30.0)), 5.0, x.card);
                p.rect_filled(egui::Rect::from_min_size(r.min + vec2(13.0, 14.0), vec2(w * 0.26, 4.0)), 2.0, x.text);
                p.rect_filled(egui::Rect::from_min_size(r.min + vec2(13.0, 23.0), vec2(w * 0.18, 4.0)), 2.0, x.dim);
                kui::grad(p, egui::Rect::from_min_size(r.min + vec2(w * 0.42 + 16.0, 8.0), vec2(w * 0.58 - 24.0, 13.0)), 5.0, x.accent, x.accent2);
                p.text(r.left_bottom() + vec2(9.0, -9.0), egui::Align2::LEFT_BOTTOM, x.name, semi(12.0), x.text);
                let line = if on { Stroke::new(2.5_f32, t.accent_text()) } else if resp.hovered() || resp.has_focus() { Stroke::new(1.5_f32, t.dim) } else { Stroke::new(1.0_f32, t.border) };
                p.rect_stroke(r, 10.0, line, StrokeKind::Inside);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, x.name));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    *current = x.id.into();
                    changed = true;
                }
            }
        });
    }
    ui.horizontal(|ui| {
        let mut own = accent.is_some();
        if kui::toggle(ui, &mut own, "My own accent colour").changed() {
            *accent = own.then(|| { let c = t.accent; [c.r(), c.g(), c.b()] });
            changed = true;
        }
        if let Some(c) = accent {
            changed |= ui.color_edit_button_srgb(c).changed();
        }
    });
    changed
}

impl Dialogs {
    pub fn check_updates(&mut self, ctx: &egui::Context, quiet: bool) {
        if self.check.is_none() {
            self.check = Some((Job::start(ctx, updater::check), quiet));
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        self.poll(cx);
        self.errors_ui(ctx, cx);
        self.update_ui(ctx, cx);
        if self.settings && self.settings_ui(ctx, cx) {
            self.settings = false;
            cx.s.save();
        }
    }

    fn poll(&mut self, cx: &mut Cx) {
        if let Some(r) = self.check.as_ref().and_then(|c| c.0.poll()) {
            let quiet = self.check.take().is_some_and(|c| c.1);
            match r {
                Ok(Some(u)) if quiet && cx.s.skip_version == u.version => {}
                Ok(Some(u)) => {
                    self.settings = false;
                    self.update = Some(u);
                }
                Ok(None) if !quiet => cx.toasts.good(format!("{} {} is the newest version.", crate::NAME, crate::VERSION)),
                Err(e) if !quiet => cx.toasts.bad(e),
                _ => {}
            }
        }
        if let Some(r) = self.ai_job.as_ref().and_then(|j| j.poll()) {
            self.ai_job = None;
            self.ai_size = None;
            match r {
                Ok(()) => cx.toasts.good("Removed the AI downloads. They come back the next time you use the AI cutout."),
                Err(e) => cx.toasts.bad(e),
            }
        }
    }

    fn errors_ui(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some((title, msg)) = self.errors.first().cloned() else { return };
        let t = cx.t;
        if kui::modal(ctx, "error", 460.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(kit::icon_fill::WARNING_CIRCLE).font(kit::fill_font(26.0)).color(t.bad));
                ui.label(RichText::new(&title).font(bold(18.0)));
            });
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| ui.add(egui::Label::new(&msg).wrap().selectable(true)));
            ui.horizontal(|ui| {
                let ok = ui.add(Btn::primary("OK").wide(90.0)).clicked();
                if ui.add(Btn::new("Copy error").icon(icon::COPY)).clicked() {
                    ui.ctx().copy_text(format!("{} {} - {title}\n{msg}", crate::NAME, crate::VERSION));
                    cx.toasts.info("Copied. Paste it to whoever's helping you.");
                }
                ok
            }).inner
        }) {
            self.errors.remove(0);
        }
    }

    fn update_ui(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(u) = self.update.clone() else { return };
        if let Some(r) = self.download.as_ref().and_then(|j| j.poll()) {
            self.download = None;
            match r.and_then(|p| updater::install(&p)) {
                Ok(()) => {
                    self.update = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(e) if e == crate::jobs::CANCELLED => {}
                Err(e) => cx.error("Update", e),
            }
        }
        if kui::modal(ctx, "update", 520.0, |ui| {
            ui.label(RichText::new(format!("{} {} is ready", crate::NAME, u.version)).font(bold(20.0)));
            kui::dim(ui, &format!("You have {}. Praxel closes, updates and opens again by itself.", crate::VERSION));
            if !u.notes.trim().is_empty() {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| notes(ui, &u.notes));
            }
            let mut close = false;
            if let Some(j) = &self.download {
                kui::progress(ui, Some(j.prog.get()), "Downloading…");
                if ui.add(Btn::ghost("Cancel")).clicked() {
                    j.prog.cancel();
                }
            } else {
                ui.horizontal(|ui| {
                    if u.setup.is_some() && cfg!(windows) {
                        if ui.add(Btn::primary("Update now").icon(icon::DOWNLOAD_SIMPLE)).clicked() {
                            let u = u.clone();
                            self.download = Some(Job::start(ui.ctx(), move |p| updater::download(&u, p)));
                        }
                    } else if ui.add(Btn::primary("Open the download page")).clicked() {
                        kit::window::open(&u.page);
                    }
                    close |= ui.add(Btn::new("Later")).clicked();
                    if ui.add(Btn::ghost("Skip this version")).clicked() {
                        cx.s.skip_version = u.version.clone();
                        close = true;
                    }
                });
            }
            close
        }) && self.download.is_none() {
            self.update = None;
        }
    }

    fn settings_ui(&mut self, ctx: &egui::Context, cx: &mut Cx) -> bool {
        kui::modal(ctx, "settings", 720.0, |ui| {
            let mut close = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Settings").font(bold(22.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.add(Btn::primary("Done").wide(90.0)).clicked();
                });
            });
            let h = ctx.screen_rect().height() - 210.0;
            egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                section(ui, "Look");
                theme_grid(ui, &mut cx.s.theme, &mut cx.s.accent);
                ui.horizontal(|ui| {
                    ui.label("Size of everything");
                    kui::segmented(ui, &mut cx.s.zoom, &[(0.9, "Small"), (1.0, "Normal"), (1.15, "Large"), (1.3, "Larger")]);
                });
                ui.horizontal(|ui| {
                    ui.label("Moving previews");
                    kui::segmented(ui, &mut cx.s.previews, &[(Motion::Always, "Always"), (Motion::Hover, "When I point at them"), (Motion::Off, "Off")]);
                });
                section(ui, "How it behaves");
                kui::toggle(ui, &mut cx.s.start_on_home, "Open on the Home screen");
                kui::toggle(ui, &mut cx.s.full_names, "Show full file paths in lists");
                kui::toggle(ui, &mut cx.s.auto_save, "Images: save each file as soon as it's converted");
                kui::toggle(ui, &mut cx.s.gentle, "Keep my PC as responsive as possible (one file at a time)");
                kui::toggle(ui, &mut cx.s.check_updates, "Check for updates when Praxel starts");
                section(ui, "Web Images");
                ui.horizontal(|ui| {
                    ui.label("Start page");
                    ui.add(kui::text_edit(&mut cx.s.browser_home, "https://").desired_width(300.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Name pictures like");
                    let all = webnames::names::Style::ALL;
                    let now = webnames::names::Style::from_id(&cx.s.name_style);
                    egui::ComboBox::from_id_salt("style").selected_text(now.example()).show_ui(ui, |ui| {
                        for s in all {
                            if ui.selectable_label(s == now, s.example()).clicked() {
                                cx.s.name_style = s.id().into();
                            }
                        }
                    });
                });
                if ui.add(Btn::new("Forget sign-ins and cookies").small()).on_hover_text("Clears Praxel's own browser. Your everyday browser isn't touched.").clicked() {
                    match crate::browser::clear_profile() {
                        Ok(()) => cx.toasts.good("Cleared Praxel's browser."),
                        Err(_) => cx.toasts.bad("Close the browser in Web Images first (restart Praxel), then try again."),
                    }
                }
                section(ui, "Downloads and updates");
                let size = *self.ai_size.get_or_insert_with(ai::disk_use);
                ui.horizontal(|ui| {
                    ui.label(if size == 0 { "AI for the Background Remover: not downloaded yet".into() } else { format!("AI for the Background Remover: {}", kui::size_text(size)) });
                    if size > 0 && self.ai_job.is_none() && ui.add(Btn::new("Remove").small()).clicked() {
                        self.ai_job = Some(Job::start(ui.ctx(), |_| ai::remove_all().map_err(|_| "The AI is in use. Restart Praxel, then remove it.".into())));
                    }
                });
                ui.horizontal(|ui| {
                    let busy = self.check.is_some();
                    if ui.add(Btn::new(if busy { "Checking…" } else { "Check for updates now" }).icon(icon::ARROWS_CLOCKWISE).small().enabled(!busy)).clicked() {
                        self.check_updates(ui.ctx(), false);
                    }
                    if ui.add(Btn::new("Open data folder").icon(icon::FOLDER).small()).on_hover_text("Settings, and crash.log if anything ever goes wrong").clicked() {
                        let d = crate::settings::data_dir();
                        let _ = std::fs::create_dir_all(&d);
                        kit::window::open(&d.display().to_string());
                    }
                    if !crate::DISCORD_URL.is_empty() && ui.add(Btn::new("Visit our Discord").icon(icon::DISCORD_LOGO).small()).clicked() {
                        kit::window::open(crate::DISCORD_URL);
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    kui::dim(ui, &format!("{} {}  ·  {}", crate::NAME, crate::VERSION, crate::MADE_WITH));
                    if ui.link("GitHub").clicked() {
                        kit::window::open(&format!("https://github.com/{}", crate::REPO));
                    }
                });
            });
            close
        })
    }
}

fn section(ui: &mut Ui, s: &str) {
    ui.add_space(10.0);
    kui::title(ui, s);
}

/// Release notes: headings and bullets from Markdown.
fn notes(ui: &mut Ui, s: &str) {
    let t = Theme::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 5.0;
    for l in s.lines() {
        let l = l.trim_end();
        if l.is_empty() {
            ui.add_space(3.0);
        } else if l.starts_with('#') {
            ui.label(RichText::new(l.trim_start_matches('#').trim()).font(semi(14.5)));
        } else {
            let (b, x) = match l.trim_start().strip_prefix("- ").or(l.trim_start().strip_prefix("* ")) { Some(x) => ("•  ", x), None => ("", l) };
            let j = kui::marked(&format!("{b}{x}"), 13.5, t.text, t.text, ui.available_width());
            ui.add(egui::Label::new(j).wrap());
        }
    }
}
