use super::error_label;
use crate::{
    app::App,
    synthesis::{
        sv1_defaults::{IMPROVISE_KEY, PITCH_TRANSITION, Sv1Default, VIBRATO, VIBRATO_MODULATION},
        voice::{Sv1VoiceFeatures, VoiceFamily},
    },
    ui::{slider::Slider, theme::*},
};
use eframe::egui::*;

/// R2 voices keep their note defaults in the Voice panel.
pub(super) fn features(app: &App) -> Option<Sv1VoiceFeatures> {
    if app.editor.current_track().is_instrumental() {
        return None;
    }
    app.voice_inventory()
        .and_then(|voice| voice.configuration.as_ref())
        .filter(|configuration| configuration.family == VoiceFamily::Sv1)
        .map(|configuration| configuration.sv1_features.clone())
}

/// R2 enables Vibrato Modulation and improvisation only for voices built with them.
pub(super) fn sing_mode(app: &mut App, ui: &mut Ui, features: &Sv1VoiceFeatures) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_enabled_ui(features.f0_vibmod, |ui| control(app, ui, VIBRATO_MODULATION))
            .response
            .on_disabled_hover_text(crate::i18n::t("This voice does not support vibrato modulation"));
    });
    ui.add_enabled_ui(features.f0_orn, |ui| improvise(app, ui))
        .response
        .on_disabled_hover_text(crate::i18n::t("This voice does not support improvisation"));
}

/// R2 sends this to the pitch model; "default" means on.
fn improvise(app: &mut App, ui: &mut Ui) {
    match app.editor.voice_toggle(IMPROVISE_KEY, true, true) {
        Ok((reference, mut enabled)) => {
            if ui.checkbox(&mut enabled, crate::i18n::t("Improvise note attack and release")).changed() {
                app.commit_lyric();
                if let Err(error) = app.editor.set_voice_toggle(reference, IMPROVISE_KEY, enabled) {
                    app.error = Some(error);
                }
            }
        }
        Err(error) => error_label(ui, error),
    }
}

pub(super) fn manual_mode(app: &mut App, ui: &mut Ui) {
    for (title, controls) in [("Pitch Transition", &PITCH_TRANSITION[..]), ("Vibrato", &VIBRATO[..])] {
        ui.label(RichText::new(crate::i18n::t(title)).color(TEXT()));
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for &spec in controls {
                control(app, ui, spec);
            }
        });
    }
}

fn control(app: &mut App, ui: &mut Ui, spec: Sv1Default) {
    let (reference, value) = match app.editor.sv1_voice_default(spec) {
        Ok(value) => value,
        Err(error) => {
            error_label(ui, error);
            return;
        }
    };
    let format = |value: f64| format!("{value:.*}", spec.decimals);
    let output = Slider::new(
        ui.make_persistent_id((spec.key, reference, app.editor.revision)),
        crate::i18n::t(spec.label),
        value,
        spec.min,
        spec.max,
        spec.initial,
    )
    .step(spec.step)
    .suffix(crate::i18n::t(spec.unit))
    .format(&format)
    .show(ui);
    if let Some(change) = output.change {
        app.commit_lyric();
        if let Err(error) = app.editor.set_sv1_voice_default(reference, spec, change.value) {
            app.error = Some(error);
        }
    }
}
