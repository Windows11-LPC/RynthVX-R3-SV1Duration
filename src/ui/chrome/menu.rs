use crate::ui::theme::MUTED;
use eframe::egui::Ui;

pub(super) fn button(ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui)) {
    let popup_text_color = ui.visuals().override_text_color;
    let popup_inactive_color = ui.visuals().widgets.inactive.fg_stroke.color;
    ui.scope(|ui| {
        ui.visuals_mut().override_text_color = None;
        ui.visuals_mut().widgets.inactive.fg_stroke.color = MUTED();
        ui.menu_button(label, |ui| {
            ui.visuals_mut().override_text_color = popup_text_color;
            ui.visuals_mut().widgets.inactive.fg_stroke.color = popup_inactive_color;
            contents(ui);
        });
    });
}
