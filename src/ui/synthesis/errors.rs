use crate::app::App;
use eframe::egui::Ui;

pub(super) fn copy_button(app: &App, ui: &mut Ui) {
    let mut errors = Vec::new();
    if let Some(error) = &app.synthesis.error {
        errors.push(crate::i18n::message(error));
    }
    if let Some(error) = app.synthesis.project_error() {
        errors.push(crate::i18n::message(error));
    }
    if let Some(error) = app.synthesis.playback_error() {
        errors.push(crate::lformat!("Playback device: {error}"));
    }
    for (owner, error) in &app.synthesis.failures {
        errors.push(crate::lformat!("Note group {}: {error}", owner.0));
    }
    for reference in app.editor.current_track().references() {
        if let Some(error) = app.synthesis.instruments.errors.get(&reference.id) {
            errors.push(crate::i18n::message(error));
        }
    }
    if !errors.is_empty() && ui.button(crate::i18n::t("Copy Errors")).clicked() {
        ui.ctx().copy_text(errors.join("\n\n"));
    }
}
