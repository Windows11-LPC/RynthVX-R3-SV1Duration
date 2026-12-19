use crate::ui::theme::*;
use eframe::egui::*;

// Panel metrics: 20 px insets, 18 px labels + 6 px gaps,
// 28 px fields, and 18 px bypass rows followed by 12 px spacing.
pub(super) fn padded(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::new().inner_margin(20).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        content(ui);
    });
}

pub(super) fn label(ui: &mut Ui, text: &str) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 18.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(RichText::new(text).color(MUTED()));
        },
    );
    ui.add_space(6.0);
}

pub(super) fn section(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.next_widget_position().y,
        Stroke::new(1.0, EDGE()),
    );
    padded(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        CollapsingHeader::new(RichText::new(title).font(section_title_font()))
            .id_salt(("property-section", title))
            .default_open(true)
            .show_unindented(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                content(ui);
            });
    });
}

pub(super) fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        crate::ui::panels::controls::checkbox(ui, checked, text);
    });
    ui.add_space(12.0);
}
