use super::widgets::{section, toggle};
use crate::{app::App, i18n::t};
use eframe::egui::Ui;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    crate::ui::pipeline_diagnostics::show(app, ui);
    if let Some(Err(error)) = rynthvx::platform::file_association::status() {
        ui.colored_label(eframe::egui::Color32::LIGHT_RED,
            crate::lformat!("RVP file association: {error}"));
    }
    ui.separator();
    let mut experiments = app.synthesis.library.settings.experiments;
    let before = experiments;
    section(ui, t("GRU_OVERRIDE"));
    toggle(
        ui,
        t("GRU_OVERRIDE_ENABLE"),
        &mut experiments.zero_gru_weights,
    );
    if experiments != before {
        app.synthesis.set_experiments(experiments);
    }

    let mut instruments = app.synthesis.library.settings.instruments.clone();
    let before = instruments.clone();
    section(ui, t("DNNI_V4_SIGNATURES"));
    toggle(
        ui,
        t("DNNI_V4_SIGNATURES_ACCEPT_ANY"),
        &mut instruments.accept_any_v4_signature,
    );
    if instruments != before {
        app.synthesis.set_instrument_settings(instruments);
    }
    if let Some(error) = app.synthesis.library.settings_error() {
        ui.colored_label(
            eframe::egui::Color32::LIGHT_RED,
            crate::i18n::message(error),
        );
    }
}
