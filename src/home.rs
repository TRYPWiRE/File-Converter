//! The opening screen: a moving tile for each tool.

use crate::common::*;
use crate::previews::{self, Tool, TOOLS};
use egui::{pos2, vec2, CornerRadius, CursorIcon, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use kit::theme::mix;
use kit::ui as kui;
use kit::{bold, semi};

pub fn ui(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.t;
    page(ui, "home", |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(62.0, 62.0), Sense::hover());
            kui::image(ui.painter(), cx.art.logo.id(), r, kui::FULL_UV, 0.0, egui::Color32::WHITE);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(6.0);
                ui.label(RichText::new(crate::NAME).font(bold(30.0)));
                ui.label(RichText::new("Pick a tool, or drop a file anywhere and it opens in the right one.").size(14.5).color(t.dim));
            });
        });
        ui.add_space(10.0);
        let gap = 16.0;
        let w = ui.available_width() - 8.0;
        let (cols, tw) = kit::window::columns(w, 268.0, gap);
        let cols = cols.min(5);
        let tw = if cols == 5 { (w - gap * 4.0) / 5.0 } else { tw };
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for (row, chunk) in TOOLS.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                for (k, info) in chunk.iter().enumerate() {
                    if tile(ui, cx, info, row * cols + k, tw) {
                        cx.acts.push(Act::Open(info.tool));
                    }
                }
            });
        }
        ui.add_space(12.0);
    });
}

fn tile(ui: &mut Ui, cx: &Cx, i: &previews::Info, n: usize, w: f32) -> bool {
    let t = cx.t;
    let art = w * 0.56;
    let (r, resp) = ui.allocate_exact_size(vec2(w, art + 122.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, i.name));
    if !ui.is_rect_visible(r) {
        return false;
    }
    let hot = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.has_focus(), 0.12);
    let r2 = r.translate(vec2(0.0, -3.0 * hot));
    let p = ui.painter();
    if hot > 0.01 {
        p.add(egui::Shadow { offset: [0, 10], blur: 26, spread: 0, color: kui::a(t.accent2, 0.30 * hot) }.as_shape(r2, CornerRadius::same(16)));
    }
    p.rect_filled(r2, 16.0, mix(t.card, t.card_hi, hot));
    p.rect_stroke(r2, 16.0, Stroke::new(1.0 + hot, mix(kui::a(t.border, 0.8), t.accent_text(), hot)), StrokeKind::Inside);
    let ar = Rect::from_min_size(r2.min + vec2(8.0, 8.0), vec2(w - 16.0, art - 8.0));
    previews::paint(i.tool, p, ar, preview_time(ui.ctx(), cx.s.previews, resp.hovered(), n), cx.art, &t);
    let x = r2.left() + 16.0;
    let y = ar.bottom() + 12.0;
    let g = p.layout_no_wrap(i.icon.to_string(), semi(18.0), t.accent_text());
    p.galley(pos2(x, y - 1.0), g, t.accent_text());
    p.text(pos2(x + 26.0, y - 1.0), egui::Align2::LEFT_TOP, i.name, semi(15.5), t.text);
    let job = kui::marked(i.line, 12.8, t.dim, t.accent_text(), w - 32.0);
    let g = p.layout_job(job);
    p.galley(pos2(x, y + 24.0), g, t.dim);
    // tags along the bottom, as many as fit
    let mut tx = x;
    for tag in i.tags {
        let g = p.layout_no_wrap(tag.to_string(), semi(10.8), t.text);
        let b = Rect::from_min_size(pos2(tx, r2.bottom() - 31.0), g.size() + vec2(14.0, 7.0));
        if b.right() > r2.right() - 12.0 {
            break;
        }
        p.rect_filled(b, 20.0, mix(t.card, t.text, if t.dark { 0.12 } else { 0.07 }));
        p.galley(b.min + vec2(7.0, 3.5), g, t.text);
        tx = b.right() + 6.0;
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Which tools suit a dropped file, best first.
pub fn tools_for(ext: &str, sheet_likely: bool) -> Vec<Tool> {
    match ext {
        "mp4" | "mov" | "m4v" | "webm" | "mkv" => vec![Tool::VideoGif, Tool::VideoImage],
        "gif" => vec![Tool::GifOpt, Tool::Images, Tool::Overlay],
        "webp" => vec![Tool::WebpGif, Tool::Images, Tool::ImageOpt, Tool::Cutout, Tool::Flipbook],
        e if crate::files::all_images().contains(&e) => {
            let mut v = vec![Tool::Images, Tool::ImageOpt, Tool::Cutout, Tool::Overlay];
            if sheet_likely {
                v.push(Tool::Flipbook);
            }
            v
        }
        _ => vec![],
    }
}
