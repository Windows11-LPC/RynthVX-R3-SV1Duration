//! Small pieces shared by the setup pages.

use crate::ui::theme::{BORDER, BUTTON, CANVAS, DIVIDER, MUTED, TEXT};
use eframe::egui::*;

pub const WARNING: Color32 = Color32::from_rgb(240, 192, 132);
pub const ROW_INDENT: f32 = 24.0;
const STATUS_MARK: f32 = 14.0;
const FIELD_HEIGHT: f32 = 32.0;

/// One size that fits every label in `labels`, so buttons side by side match.
pub fn button_size(ui: &Ui, labels: &[&str]) -> Vec2 {
    let width = labels
        .iter()
        .map(|text| ui.fonts_mut(|fonts| fonts.layout_no_wrap((*text).to_owned(), FontId::proportional(13.0), Color32::WHITE).size().x))
        .fold(72.0, f32::max);
    vec2(width + 28.0, 30.0)
}

pub fn primary_button(ui: &mut Ui, text: &str, size: Vec2, enabled: bool) -> Response {
    let accent = crate::ui::theme::accent(ui);
    let button = Button::new(RichText::new(text).color(CANVAS())).corner_radius(4);
    crate::ui::prompt::action_button(ui, button, size, enabled, accent)
}

pub fn secondary_button(ui: &mut Ui, text: &str, size: Vec2, enabled: bool) -> Response {
    ui.add_enabled(enabled, Button::new(text).corner_radius(4).min_size(size))
}

pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, DIVIDER()));
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text.into()).color(MUTED())).wrap());
}

pub fn warning_text(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text.into()).color(WARNING)).wrap());
}

/// A tick inside `rect`.
pub fn check(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    let point = |x: f32, y: f32| rect.min + vec2(x * rect.width(), y * rect.height());
    painter.line_segment([point(0.2, 0.52), point(0.42, 0.72)], stroke);
    painter.line_segment([point(0.42, 0.72), point(0.8, 0.3)], stroke);
}

/// A found mark, or a warning sign when `found` is false.
pub fn status_mark(ui: &mut Ui, found: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(STATUS_MARK), Sense::hover());
    if !found {
        crate::ui::icons::Icon::Warning.paint(ui, rect, WARNING);
        return;
    }
    let green = crate::ui::theme::GREEN;
    ui.painter().circle_stroke(rect.center(), STATUS_MARK / 2.0 - 0.75, Stroke::new(1.5, green));
    check(ui.painter(), rect.shrink(2.0), green);
}

/// A boxed warning with its icon.
pub fn warning_box(ui: &mut Ui, text: &str) {
    Frame::new()
        .fill(WARNING.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, WARNING.gamma_multiply(0.45)))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                crate::ui::icons::Icon::Warning.paint(ui, rect, WARNING);
                warning_text(ui, text);
            });
        });
}

/// A folder field with a Browse button; the whole field opens the folder picker.
pub fn folder_field(ui: &mut Ui, folder: Option<&std::path::Path>, invalid: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    let border = if invalid { WARNING } else if response.hovered() { crate::ui::theme::accent(ui) } else { BORDER() };
    painter.rect(rect, 5, CANVAS(), Stroke::new(1.0, border), StrokeKind::Inside);
    let browse = crate::i18n::t("Browse…").to_owned();
    let browse_width = painter.layout_no_wrap(browse.clone(), FontId::proportional(12.0), TEXT()).size().x + 28.0;
    let button = Rect::from_min_max(pos2(rect.max.x - browse_width, rect.min.y), rect.max).shrink(1.0);
    painter.rect_filled(button, CornerRadius { ne: 4, se: 4, nw: 0, sw: 0 }, BUTTON());
    painter.vline(button.min.x, button.y_range(), Stroke::new(1.0, BORDER()));
    painter.text(button.center(), Align2::CENTER_CENTER, browse, FontId::proportional(12.0), TEXT());
    let (text, color) = match folder {
        Some(folder) => (folder.display().to_string(), TEXT()),
        None => (crate::i18n::t("Choose the app's install folder").to_owned(), MUTED()),
    };
    let text_rect = Rect::from_min_max(rect.min + vec2(10.0, 0.0), pos2(button.min.x - 8.0, rect.max.y));
    let galley = painter.layout(text, FontId::monospace(12.0), color, f32::INFINITY);
    painter.with_clip_rect(text_rect).galley(pos2(text_rect.min.x, rect.center().y - galley.size().y / 2.0), galley, color);
    response
}

/// A dashed full-width row with a centered plus and `text`.
pub fn add_row(ui: &mut Ui, text: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    let accent = crate::ui::theme::accent(ui);
    let border = if response.hovered() { accent } else { BORDER() };
    let outline = rect.shrink(0.5);
    let corners = vec![outline.left_top(), outline.right_top(), outline.right_bottom(), outline.left_bottom(), outline.left_top()];
    painter.extend(Shape::dashed_line(&corners, Stroke::new(1.0, border), 4.0, 3.0));
    let plus = painter.layout_no_wrap("+".to_owned(), FontId::proportional(16.0), accent);
    let label = painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), TEXT());
    let gap = 6.0;
    let width = plus.size().x + gap + label.size().x;
    let left = rect.center().x - width / 2.0;
    painter.galley(pos2(left, rect.center().y - plus.size().y / 2.0), plus.clone(), accent);
    painter.galley(pos2(left + plus.size().x + gap, rect.center().y - label.size().y / 2.0), label, TEXT());
    response
}
