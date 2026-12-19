use super::widgets::{row, toggle_hint};
use crate::{app::App, midi::recording::Quantization};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    row(ui, crate::i18n::t("Quantize Recorded Notes"), |ui| {
        let selected = app.preferences.recording_quantization.label();
        crate::ui::theme::dropdown("recording-quantization")
            .width(ui.available_width()).truncate()
            .selected_text(crate::i18n::t(selected))
            .show_ui(ui, |ui| {
                for mode in Quantization::ALL {
                    ui.selectable_value(
                        &mut app.preferences.recording_quantization,
                        mode,
                        crate::i18n::t(mode.label()),
                    );
                }
            });
    });
    toggle_hint(
        ui,
        crate::i18n::t("Overwrite Existing Notes"),
        Some(crate::i18n::t(
            "Replace existing notes within the recorded interval. Notes outside it are kept.",
        )),
        &mut app.preferences.recording_overwrite,
    );
}
