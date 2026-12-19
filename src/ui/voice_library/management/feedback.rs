use super::super::{error_label, text, weak};
use crate::{
    app::App,
    synthesis::{runtime::VoiceState, voice::VoiceCatalogEntry},
};
use eframe::egui::*;
pub(super) fn status(
    app: &mut App,
    ui: &mut Ui,
    selection: &crate::synthesis::settings::VoiceSelection,
) {
    match app.synthesis.voice_state(selection) {
        VoiceState::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                weak(ui, crate::i18n::t("Preparing voice; please wait..."));
            });
        }
        VoiceState::Loaded(_) if app.synthesis.voice_error(selection).is_none() => {
            text(ui, RichText::new(crate::i18n::t("Loaded")).color(crate::ui::theme::accent(ui)));
        }
        _ => {}
    }
    let error = app.synthesis.voice_error(selection).map(str::to_owned);
    if let Some(error) = error {
        error_label(
            ui,
            if matches!(app.synthesis.voice_state(selection), VoiceState::Failed(_)) {
                crate::i18n::t("Failed to load voice")
            } else {
                crate::i18n::t("Failed to prepare synthesis")
            },
        );
        ui.collapsing(crate::i18n::t("Show Error Details"), |ui| {
            error_label(ui, &error)
        });
    }
}

pub(super) fn diagnostics(app: &App, ui: &mut Ui, entry: &VoiceCatalogEntry) {
    ui.label(crate::i18n::t("Voice Directory"))
        .on_hover_text(entry.directory.display().to_string());
    if let Some(voice) = app.synthesis.inventory(&entry.selection()) {
        weak(
            ui,
            crate::lformat!(
                "{} files · {} resources · {} module trees · {} tensors",
                voice.files.len(),
                voice.resource_count,
                voice.graph_count,
                voice.tensor_count
            ),
        );
        if let Some(prepared) = voice.preparation() {
            let mut affine = 0;
            let mut unary = 0;
            let mut other = 0;
            for tree in prepared.summary().files.iter().flat_map(|file| &file.trees) {
                affine += tree.modules.affine_nodes;
                unary += tree.modules.unary_nodes;
                other += tree.modules.unsupported_nodes;
            }
            weak(
                ui,
                crate::lformat!(
                    "Prepared {affine} linear layers and {unary} elementwise modules; {other} modules use stage executors or are not prepared"
                ),
            );
        }
        if let Some(elapsed) = app.synthesis.load_elapsed(&entry.selection()) {
            weak(
                ui,
                crate::lformat!("Loaded in {:.2} seconds", elapsed.as_secs_f64()),
            );
        }
    }
    let required = app.synthesis.library.settings.experiments.r2_vocoder
        && entry.family.is_some_and(|family| family.requires_identity());
    if required {
        let active = app.synthesis.inventory(&entry.selection()).and_then(|v| v.preparation()).is_some_and(|v| v.has_vocoder_override());
        text(ui, crate::i18n::t(if active { "VOCODER_OVERRIDE_ACTIVE" } else { "VOCODER_OVERRIDE_PENDING" }));
    }
}

pub(super) fn scan_notices(app: &App, ui: &mut Ui) {
    if let Some(catalog) = app.synthesis.library.catalog()
        && !catalog.warnings.is_empty()
    {
        ui.collapsing(
            crate::lformat!("Scan Notices ({})", catalog.warnings.len()),
            |ui| {
                for warning in &catalog.warnings {
                    weak(ui, warning);
                }
            },
        );
    }
}
