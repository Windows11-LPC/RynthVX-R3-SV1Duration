use super::{
    super::widgets::{row, toggle},
    layout::{OverrideAction, key_field, override_control, section},
};
use crate::{app::App, i18n::t, synthesis::settings::PhonemeVersion};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    if !section(ui, "advanced", t("Advanced Overrides"), false, |_| {}) {
        return;
    }
    conversion(app, ui);
    keys(app, ui);
    if section(ui, "phoneme-versions", t("Phoneme Data per Version"), false, |_| {}) {
        phoneme_versions(app, ui);
    }
    if let Some(error) = app.synthesis.library.settings_error() {
        crate::ui::resource_manager::error_label(ui, error.to_owned());
    }
}

fn conversion(app: &mut App, ui: &mut Ui) {
    let mut experiments = app.synthesis.library.settings.experiments;
    let before = experiments;
    toggle(ui, t("Force Unified Phoneme Data for Legacy Voices"), &mut experiments.phone_conversion);
    if experiments != before {
        app.synthesis.set_experiments(experiments);
    }
    let current = app.synthesis.library.settings.phone_conversion.clone();
    row(ui, t("Conversion BIN"), |ui| match override_control(ui, current.as_deref()) {
        Some(OverrideAction::Pick) => {
            let mut dialog = rfd::FileDialog::new().add_filter("BIN", &["bin"]);
            if let Some(parent) = current.as_deref().and_then(std::path::Path::parent) {
                dialog = dialog.set_directory(parent);
            }
            if let Some(file) = dialog.pick_file() {
                app.synthesis.set_phone_conversion(Some(file));
            }
        }
        Some(OverrideAction::Clear) => app.synthesis.set_phone_conversion(None),
        None => {}
    });
}

fn keys(app: &mut App, ui: &mut Ui) {
    let settings = &app.synthesis.library.settings;
    let duration = settings.duration_key_override();
    let duration_fallback = settings.duration_key_override_value;
    let instruments = settings.instruments.clone();
    let auxiliary = instruments.key_override_enabled.then_some(instruments.key_override_value);
    let (mut duration_change, mut auxiliary_change) = (None, None);
    row(ui, t("DUR Key (R3)"), |ui| duration_change = key_field(ui, "duration", duration));
    row(ui, t("Auxiliary Key"), |ui| auxiliary_change = key_field(ui, "auxiliary", auxiliary));
    if let Some(value) = duration_change {
        app.synthesis.set_duration_key_override(value.is_some(), value.unwrap_or(duration_fallback));
    }
    if let Some(value) = auxiliary_change {
        let mut instruments = instruments;
        instruments.key_override_enabled = value.is_some();
        if let Some(value) = value {
            instruments.key_override_value = value;
        }
        app.synthesis.set_instrument_settings(instruments);
    }
}

fn phoneme_versions(app: &mut App, ui: &mut Ui) {
    let ordered = PhonemeVersion::ALL
        .into_iter()
        .rev()
        .filter(|version| !PhonemeVersion::BETA.contains(version))
        .chain(PhonemeVersion::BETA);
    for version in ordered {
        let current = app.synthesis.library.settings.phoneme_data.get(version).map(ToOwned::to_owned);
        ui.push_id(version.label(), |ui| {
            row(ui, version.label(), |ui| match override_control(ui, current.as_deref()) {
                Some(OverrideAction::Pick) => crate::ui::voice_library::choose_phoneme_data(app, version),
                Some(OverrideAction::Clear) => app.synthesis.set_phoneme_data(version, None),
                None => {}
            });
        });
    }
}
