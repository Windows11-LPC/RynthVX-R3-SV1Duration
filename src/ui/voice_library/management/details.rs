use super::{
    super::{family_name, language_name, text, weak},
    feedback,
};
use crate::{
    app::App,
    synthesis::voice::{VoiceAvailability, VoiceCatalogEntry},
};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui, entry: &VoiceCatalogEntry) {
    ui.spacing_mut().item_spacing.y = 10.0;
    let selection = entry.selection();
    text(ui, crate::lformat!("Voice type: {}", family_name(entry)));
    if let Some(range) = &entry.pitch_range {
        weak(ui, crate::lformat!("Recommended range  {range}"));
    }
    if let Some(config) = app
        .synthesis
        .inventory(&selection)
        .and_then(|voice| voice.configuration.as_ref())
    {
        text(
            ui,
            crate::lformat!(
                "Supported languages: {}",
                config
                    .supported_languages
                    .iter()
                    .map(|s| language_name(s))
                    .collect::<Vec<_>>()
                    .join("、")
            ),
        );
        if !config.styles.is_empty() {
            text(ui, crate::lformat!("Vocal Mode: {}", config.styles.join(" · ")));
        }
        if !config.speakers.is_empty() {
            text(
                ui,
                crate::lformat!("Choir: {} members", config.speakers.len()),
            );
        }
    } else if !entry.languages.is_empty() {
        text(
            ui,
            crate::lformat!(
                "Language: {}",
                entry
                    .languages
                    .iter()
                    .map(|s| language_name(s))
                    .collect::<Vec<_>>()
                    .join("、")
            ),
        );
    }
    if matches!(entry.availability, VoiceAvailability::IndependentTiming)
        && let Some(prepared) = app.synthesis.inventory(&selection)
            .and_then(|inventory| inventory.preparation())
    {
        let status = if prepared.uses_independent_timing() {
            "Using fallback duration model"
        } else {
            "Using shared duration DNNI"
        };
        weak(ui, crate::i18n::t(status));
    }
    if let VoiceAvailability::Unsupported(reason) = &entry.availability {
        super::super::error_label(ui, reason);
    }
    if app.synthesis.inventory(&selection).is_some()
        || app.synthesis.voice_error(&selection).is_some()
    {
        feedback::status(app, ui, &selection);
    }
    feedback::diagnostics(app, ui, entry);
    if !matches!(entry.availability, VoiceAvailability::IndependentTiming) && entry
        .family
        .is_some_and(|family| family.requires_identity())
    {
        super::super::duration_key::voice_settings(app, ui, entry);
    }
}
