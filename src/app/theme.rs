//! Colours, fonts and the few controls shared by all pages.

use std::{error::Error, fs, sync::Arc};

use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Margin, Painter, Pos2, Rect, Response, RichText, Stroke, StrokeKind, TextEdit, Ui, Vec2,
    text::{LayoutJob, TextWrapping},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        DwmSetWindowAttribute,
    },
};

pub const TEXT: Color32 = Color32::WHITE;
pub const QUIET: Color32 = Color32::from_gray(200);
pub const HINT: Color32 = Color32::from_gray(180);
pub const GREEN: Color32 = Color32::from_rgb(0x6c, 0xcb, 0x5f);
pub const GRAY: Color32 = Color32::from_gray(166);
pub const YELLOW: Color32 = Color32::from_rgb(0xfc, 0xc8, 0x4a);
pub const RED: Color32 = Color32::from_rgb(0xff, 0x99, 0xa4);
const LIGHT: Color32 = Color32::from_gray(230);
const DARK: Color32 = Color32::from_gray(32);

const HEADER: f32 = 56.0;
const FOOTER: f32 = 56.0;
const LEFT: f32 = 420.0;
const GAP: f32 = 8.0;

/// White with the given opacity, over the translucent window.
pub fn white(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

fn border() -> Stroke {
    Stroke::new(1.0, white(51))
}

fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, semibold())
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// An error with its causes, on one line.
pub fn describe(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(cause.to_string().lines().next().unwrap_or_default());
        source = cause.source();
    }
    text
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::splat(6.0);
        style.spacing.button_padding = Vec2::new(14.0, 0.0);
        style.interaction.selectable_labels = false;
        let visuals = &mut style.visuals;
        visuals.override_text_color = Some(TEXT);
        visuals.window_fill = Color32::from_gray(44);
        visuals.window_stroke = Stroke::new(1.0, white(36));
        visuals.selection.bg_fill = Color32::from_rgb(0x2a, 0x5c, 0x8a);
        for (widget, fill) in [
            (&mut visuals.widgets.inactive, white(0)),
            (&mut visuals.widgets.hovered, white(26)),
            (&mut visuals.widgets.active, white(16)),
            (&mut visuals.widgets.open, white(26)),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.corner_radius = CornerRadius::same(4);
            widget.expansion = 0.0;
        }
    });
}

/// Windows fonts, with the ones built into egui behind them for missing
/// characters or files.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let built_in = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts.families.insert(semibold(), built_in);
    for (family, file) in [
        (FontFamily::Proportional, "segoeui.ttf"),
        (semibold(), "seguisb.ttf"),
        (FontFamily::Monospace, "consola.ttf"),
    ] {
        if let Ok(bytes) = fs::read(format!(r"C:\Windows\Fonts\{file}")) {
            let data = Arc::new(FontData::from_owned(bytes));
            fonts.font_data.insert(file.to_owned(), data);
            let names = fonts.families.entry(family).or_default();
            names.insert(0, file.to_owned());
        }
    }
    fonts
}

/// Asks Windows to blur what is behind the window and to round its corners.
pub fn make_translucent(cc: &eframe::CreationContext<'_>) {
    if let Err(e) = window_vibrancy::apply_acrylic(cc, None) {
        tracing::warn!("no translucent background: {e}");
    }
    let Ok(RawWindowHandle::Win32(handle)) = cc.window_handle().map(|handle| handle.as_raw())
    else {
        return;
    };
    let window = HWND(handle.hwnd.get() as *mut _);
    for (attribute, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, 1),
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0),
    ] {
        // SAFETY: both attributes are read as one 32-bit value.
        let result = unsafe {
            DwmSetWindowAttribute(
                window,
                attribute,
                (&raw const value).cast(),
                size_of::<i32>() as u32,
            )
        };
        if let Err(e) = result {
            tracing::debug!("window attribute: {e}");
        }
    }
}

pub fn paint_background(ui: &Ui) {
    let fill = Color32::from_rgba_unmultiplied(32, 32, 32, 110);
    ui.painter().rect_filled(ui.max_rect(), 0.0, fill);
}

pub struct Areas {
    pub header: Rect,
    pub body: Rect,
    /// The two halves of `body`.
    pub left: Rect,
    pub right: Rect,
    pub footer: Rect,
}

/// The division that all pages share, with its lines and shaded footer.
pub fn divide(ui: &Ui) -> Areas {
    let all = ui.max_rect();
    let (header, rest) = all.split_top_bottom_at_y(all.top() + HEADER);
    let (body, footer) = rest.split_top_bottom_at_y(all.bottom() - FOOTER);
    let painter = ui.painter();
    painter.rect_filled(footer, 0.0, Color32::from_black_alpha(36));
    let line = Stroke::new(1.0, white(26));
    painter.hline(all.x_range(), header.bottom(), line);
    painter.hline(all.x_range(), footer.top(), line);

    let body = body.shrink(GAP);
    let (left, right) = body.split_left_right_at_x(body.left() + LEFT);
    Areas {
        header,
        body,
        left,
        right: right.with_min_x(right.left() + GAP),
        footer: footer.shrink2(Vec2::new(12.0, 0.0)),
    }
}

pub fn card(ui: &Ui, rect: Rect) {
    let stroke = Stroke::new(1.0, white(18));
    ui.painter()
        .rect(rect, 5.0, white(14), stroke, StrokeKind::Inside);
}

/// Text on one line, cut with an ellipsis when it doesn't fit. It starts at
/// `middle_left`, which is halfway up.
pub fn line(
    painter: &Painter,
    middle_left: Pos2,
    width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    let galley = painter.layout_job(job);
    let rect = Align2::LEFT_CENTER.anchor_size(middle_left, galley.size());
    painter.galley(rect.min, galley, color);
}

fn button(text: &str, height: f32) -> Button<'_> {
    Button::new(RichText::new(text).font(regular(13.0))).min_size(Vec2::new(0.0, height))
}

/// A button without a border, as in the footer.
pub fn command(ui: &mut Ui, text: &str) -> Response {
    let response = ui.add(button(text, 34.0));
    focus_ring(ui, &response);
    response
}

pub fn bordered(ui: &mut Ui, text: &str) -> Response {
    let response = ui.add(button(text, 36.0));
    ui.painter()
        .rect_stroke(response.rect, 4.0, border(), StrokeKind::Inside);
    focus_ring(ui, &response);
    response
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let text = RichText::new(text).font(regular(13.0)).color(DARK);
    let response = ui.add(Button::new(text).fill(LIGHT).min_size(Vec2::new(0.0, 36.0)));
    focus_ring(ui, &response);
    response
}

pub fn label(ui: &mut Ui, text: &str) -> Response {
    ui.label(RichText::new(text).font(regular(13.0)).color(QUIET))
}

pub fn input(ui: &mut Ui, value: &mut String, width: f32, hint: &str) -> Response {
    let response = ui.add_sized(
        [width, 36.0],
        TextEdit::singleline(value)
            .font(regular(14.0))
            .hint_text(RichText::new(hint).color(HINT))
            .align(Align2::LEFT_CENTER)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 0))),
    );
    let stroke = if response.has_focus() {
        Stroke::new(1.5, LIGHT)
    } else {
        border()
    };
    ui.painter()
        .rect(response.rect, 4.0, white(12), stroke, StrokeKind::Inside);
    response
}

/// A ring around whatever the keyboard would activate.
pub fn focus_ring(ui: &Ui, response: &Response) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, TEXT);
        ui.painter()
            .rect_stroke(response.rect, 5.0, stroke, StrokeKind::Inside);
    }
}

pub fn switch(painter: &Painter, center: Pos2, on: bool) {
    let rect = Rect::from_center_size(center, Vec2::new(40.0, 20.0));
    let (fill, stroke, knob, x) = if on {
        (LIGHT, LIGHT, DARK, rect.right() - 10.0)
    } else {
        (Color32::TRANSPARENT, GRAY, QUIET, rect.left() + 10.0)
    };
    let stroke = Stroke::new(1.0, stroke);
    painter.rect(rect, 10.0, fill, stroke, StrokeKind::Inside);
    painter.circle_filled(Pos2::new(x, center.y), 6.0, knob);
}
