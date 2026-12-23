//! The app's own title bar and window edges (the system frame is switched off), and one-window-only handling.

use crate::theme::{mix, Theme};
use crate::{icon, semi};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, ViewportCommand};

pub const BAR: f32 = 44.0;

pub fn viewport(title: &str, icon_png: &[u8], size: [f32; 2], min: [f32; 2]) -> egui::ViewportBuilder {
    let mut v = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size)
        .with_min_inner_size(min)
        .with_decorations(false)
        .with_resizable(true)
        .with_drag_and_drop(true);
    if let Ok(i) = eframe::icon_data::from_png_bytes(icon_png) {
        v = v.with_icon(std::sync::Arc::new(i));
    }
    v
}

/// Title bar: `left` draws the logo and name, `right` anything next to the window buttons (right to left).
pub fn title_bar(ctx: &egui::Context, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    let t = Theme::of(ctx);
    egui::TopBottomPanel::top("title-bar").exact_height(BAR).frame(egui::Frame::new().fill(t.rail)).show_separator_line(false).show(ctx, |ui| {
        let r = ui.max_rect();
        let drag = ui.interact(r, Id::new("title-drag"), Sense::click_and_drag());
        if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maxed));
        }
        let mut x = r.right();
        for (k, sym, tip) in [(0, icon::X, "Close"), (1, if maxed { icon::COPY_SIMPLE } else { icon::SQUARE }, if maxed { "Restore" } else { "Maximise" }), (2, icon::MINUS, "Minimise")] {
            let b = Rect::from_min_max(pos2(x - 46.0, r.top()), pos2(x, r.bottom()));
            x -= 46.0;
            let resp = ui.interact(b, Id::new(("win-btn", k)), Sense::click()).on_hover_text(tip);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
            let mut fg = t.dim;
            if resp.hovered() {
                ui.painter().rect_filled(b, 0.0, if k == 0 { Color32::from_rgb(0xc4, 0x2b, 0x1c) } else { mix(t.rail, t.text, 0.1) });
                fg = if k == 0 { Color32::WHITE } else { t.text };
            }
            ui.painter().text(b.center(), Align2::CENTER_CENTER, sym, semi(if k == 1 { 13.0 } else { 14.0 }), fg);
            if resp.clicked() {
                ctx.send_viewport_cmd(match k {
                    0 => ViewportCommand::Close,
                    1 => ViewportCommand::Maximized(!maxed),
                    _ => ViewportCommand::Minimized(true),
                });
            }
        }
        let inner = Rect::from_min_max(pos2(r.left() + 14.0, r.top()), pos2(x - 8.0, r.bottom()));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            left(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
        });
    });
}

/// Resize from any edge or corner, and a thin outline so the window stands out from what's behind it.
pub fn edges(ctx: &egui::Context) {
    let t = Theme::of(ctx);
    let full = ctx.screen_rect();
    let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false));
    if maxed {
        return;
    }
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("win-outline")))
        .rect_stroke(full, 0.0, egui::Stroke::new(1.0_f32, t.border), egui::StrokeKind::Inside);
    let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let (e, c) = (5.0, 14.0);
    let (l, r, tp, b) = (p.x < e, p.x > full.right() - e, p.y < e, p.y > full.bottom() - e);
    if !(l || r || tp || b) || ctx.is_using_pointer() || !full.contains(p) {
        return;
    }
    let (nl, nr, nt, nb) = (p.x < c, p.x > full.right() - c, p.y < c, p.y > full.bottom() - c);
    use egui::viewport::ResizeDirection as D;
    let dir = match (nl, nr, nt, nb) {
        (true, _, true, _) => D::NorthWest,
        (_, true, true, _) => D::NorthEast,
        (true, _, _, true) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        _ if l => D::West,
        _ if r => D::East,
        _ if tp => D::North,
        _ => D::South,
    };
    ctx.set_cursor_icon(match dir {
        D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
        D::West | D::East => egui::CursorIcon::ResizeHorizontal,
        _ => egui::CursorIcon::ResizeVertical,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// Windows 11: round the corners and match the title-bar shade even though we draw our own frame.
pub fn polish(cc: &eframe::CreationContext<'_>) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                let round: u32 = 2;
                // SAFETY: the handle belongs to our live window, and the attribute is a 4-byte value.
                unsafe {
                    DwmSetWindowAttribute(w.hwnd.get() as _, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&round as *const u32).cast(), 4);
                }
            }
        }
    }
    let _ = cc;
}

/// Open a web page, file or folder with whatever Windows normally uses for it.
pub fn open(target: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (op, t) = (w("open"), w(target));
        // SAFETY: NUL-terminated strings that outlive the call.
        unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), t.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(target).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    }
}

/// Holds a named lock while the app runs, so a second copy (or the installer) can tell it's open.
pub struct Single {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
}

impl Single {
    /// The lock, and whether this is the first copy.
    pub fn take(name: &str) -> (Single, bool) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
            let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            // SAFETY: NUL-terminated name, no security attributes.
            let (h, e) = unsafe { (windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, w.as_ptr()), GetLastError()) };
            (Single { handle: h }, e != ERROR_ALREADY_EXISTS)
        }
        #[cfg(not(windows))]
        {
            let _ = name;
            (Single {}, true)
        }
    }
}

impl Drop for Single {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: our own handle, closed once.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Width-aware helper: how many tiles of about `ideal` fit.
pub fn columns(width: f32, ideal: f32, gap: f32) -> (usize, f32) {
    let n = ((width + gap) / (ideal + gap)).floor().max(1.0) as usize;
    (n, (width - gap * (n as f32 - 1.0)) / n as f32)
}

pub fn center_in(outer: Rect, size: egui::Vec2) -> Rect {
    Rect::from_center_size(outer.center(), vec2(size.x, size.y))
}
