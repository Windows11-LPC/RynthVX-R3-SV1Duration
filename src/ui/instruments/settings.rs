use crate::{
    app::App,
    synthesis::{
        instruments::{InstrumentKeyOverride, InstrumentSettings},
        voice::session_identity::parse_identity,
    },
};
use eframe::egui::*;

fn key(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    enabled: &mut bool,
    value: &mut u64,
) {
    ui.push_id(id, |ui| {
        ui.checkbox(enabled, crate::i18n::t(label));
        let id = ui.id().with("draft");
        let mut draft = ui
            .ctx()
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| value.to_string());
        ui.add_enabled_ui(*enabled, |ui| {
            ui.text_edit_singleline(&mut draft);
            match parse_identity(&draft) {
                Ok(parsed) => {
                    if ui.button(crate::i18n::t("Apply")).clicked() {
                        *value = parsed;
                    }
                }
                Err(error) => {
                    ui.colored_label(Color32::LIGHT_RED, error.to_string());
                }
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(id, draft));
    });
}
pub(super) fn version(app: &mut App, ui: &mut Ui, entry: &crate::synthesis::instruments::Entry) {
    let mut settings: InstrumentSettings = app.synthesis.library.settings.instruments.clone();
    if settings.local_performance {
        ui.weak("Using the local performance controller.");
        return;
    }
    let index = settings
        .overrides
        .iter()
        .position(|o| o.instrument == entry.selection);
    let mut data = index
        .map(|i| settings.overrides[i].clone())
        .unwrap_or(InstrumentKeyOverride {
            instrument: entry.selection.clone(),
            enabled: false,
            value: 0,
        });
    let before = data.clone();
    key(
        ui,
        (&entry.selection.database_id, &entry.selection.revision),
        "Override this version's auxiliary key",
        &mut data.enabled,
        &mut data.value,
    );
    if data != before {
        if let Some(i) = index {
            settings.overrides[i] = data;
        } else {
            settings.overrides.push(data);
        }
        app.synthesis.set_instrument_settings(settings);
    }
}
