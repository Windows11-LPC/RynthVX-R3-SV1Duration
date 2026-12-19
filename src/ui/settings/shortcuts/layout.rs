use crate::ui::{child, theme::*};
use eframe::egui::*;

// Row and key-binding button metrics.
const CONTROL_HEIGHT: f32 = 28.0;
const KEY_WIDTH: f32 = 150.0;

pub(super) fn header(ui: &mut Ui, search: &mut String) -> bool {
    let title = super::super::heading::show(ui, crate::i18n::t("Shortcuts"));
    let rect = title.rect;
    let width = rect.width();
    let reset_width = KEY_WIDTH.min(width * 0.4);
    let search_width = ((title.controls.width() - reset_width - 16.0) * 0.5)
        .clamp(50.0, 200.0)
        .min((width - reset_width - 32.0).max(1.0));
    let reset = Rect::from_center_size(
        pos2(rect.right() - reset_width * 0.5, rect.center().y),
        vec2(reset_width, CONTROL_HEIGHT),
    );
    let search_rect = Rect::from_min_size(
        pos2(reset.left() - 16.0 - search_width, reset.top()),
        vec2(search_width, CONTROL_HEIGHT),
    );
    let mut controls = child(ui, rect, "shortcut-title-controls");
    controls.visuals_mut().text_edit_bg_color = Some(Color32::from_white_alpha(18));
    controls.put(
        search_rect,
        TextEdit::singleline(search)
            .hint_text(crate::i18n::t("Search Shortcuts…"))
            .margin(vec2(12.0, 0.0))
            .vertical_align(Align::Center)
            .min_size(search_rect.size()),
    );
    controls.put(reset, Button::new(crate::i18n::t("Reset All Shortcuts")).truncate()).clicked()
}

pub(super) fn section(ui: &mut Ui, title: &str, first: bool) {
    let text = ui.painter().layout_no_wrap(
        title.to_owned(),
        super::super::settings_font(13.0),
        TEXT(),
    );
    // Adjacent CSS margins collapse: 16px headings, 8px setting rows.
    let top = if first { 16.0 } else { 8.0 };
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), top + text.size().y + 16.0),
        Sense::hover(),
    );
    let text_rect = Rect::from_min_size(rect.min + vec2(0.0, top), text.size());
    ui.painter().galley(text_rect.min, text, TEXT());
    if text_rect.right() + 12.0 < rect.right() {
        ui.painter().hline(
            text_rect.right() + 12.0..=rect.right(),
            text_rect.center().y + 2.0,
            Stroke::new(1.0, DIVIDER()),
        );
    }
}

pub(super) fn row(ui: &mut Ui, label: &str, binding: &str, editable: bool) -> Response {
    let width = ui.available_width();
    let button_width = KEY_WIDTH.min(width * 0.5);
    let text = ui.painter().layout(
        label.to_owned(),
        TextStyle::Body.resolve(ui.style()),
        MUTED(),
        (width - button_width - 12.0).max(1.0),
    );
    let (rect, _) = ui.allocate_exact_size(
        vec2(width, CONTROL_HEIGHT.max(text.size().y) + 8.0),
        Sense::hover(),
    );
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - text.size().y * 0.5),
        text,
        MUTED(),
    );
    let button_rect = Rect::from_center_size(
        pos2(rect.right() - button_width * 0.5, rect.center().y),
        vec2(button_width, CONTROL_HEIGHT),
    );
    let id = ui.next_auto_id();
    let mut control = child(ui, button_rect, id);
    if !editable {
        control.disable();
    }
    let response = control.put(button_rect, Button::new(binding));
    ui.add_space(8.0);
    response
}

pub(super) fn style(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let visuals = ui.visuals_mut();
    visuals.widgets.inactive.weak_bg_fill = Color32::from_white_alpha(18);
    visuals.widgets.inactive.bg_fill = Color32::from_white_alpha(18);
    visuals.widgets.inactive.bg_stroke = Stroke::new(0.5, Color32::from_white_alpha(18));
    visuals.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(31);
    visuals.widgets.hovered.bg_fill = Color32::from_white_alpha(31);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(0.5, Color32::from_white_alpha(18));
}
