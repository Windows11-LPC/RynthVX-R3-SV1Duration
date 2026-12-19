use crate::app::App;
use eframe::egui::*;
mod errors;

pub fn status(app: &App) -> &'static str {
    if let Some(failure) = app.synthesis.failure_status() {
        return failure;
    }
    if !app.editor.current_track().is_instrument() {
        return app.synthesis.status();
    }
    let library = &app.synthesis.instruments;
    let track = app.editor.current_track();
    if library.is_scanning() {
        "Loading..."
    } else if app.synthesis.project_error().is_some()
        || app.synthesis.playback_error().is_some()
        || track.references().any(|r| library.errors.contains_key(&r.id))
    {
        "Instrument rendering failed"
    } else if track.references().any(|r| library.reference_busy(r.id)) {
        "Synthesizing voice"
    } else if library.for_track(track).is_none() {
        "Select Instrument"
    } else if library.outputs.values().any(|o| o.track == track.id) {
        "Audio ready"
    } else {
        "Waiting for notes"
    }
}

pub fn render_status(app: &mut App, ui: &mut Ui) {
    ui.scope(|ui| {
        ui.style_mut().interaction.selectable_labels = true;
        errors::copy_button(app, ui);
        render_status_contents(app, ui);
    });
}

fn render_status_contents(app: &mut App, ui: &mut Ui) {
    if app.editor.current_track().is_instrument() {
        ui.label(RichText::new(crate::i18n::t("Voice Synthesis")).strong());
        ui.separator();
        ui.label(crate::i18n::message(status(app)));
        if let Some(error) = app.synthesis.project_error() {
            ui.colored_label(Color32::LIGHT_RED, crate::i18n::message(error));
        }
        output_error(app, ui);
        let mut failed = false;
        for reference in app.editor.current_track().references() {
            if let Some(error) = app.synthesis.instruments.errors.get(&reference.id) {
                ui.colored_label(Color32::LIGHT_RED, crate::i18n::message(error));
                failed = true;
            }
        }
        if app.editor.current_track().references().any(|r|app.synthesis.instruments.reference_busy(r.id)){ui.spinner();}
        if failed && ui.button(crate::i18n::t("Retry Synthesis")).clicked() {
            app.synthesis.retry_instruments();
        }
        return;
    }
    ui.label(RichText::new(crate::i18n::t("Voice Synthesis")).strong());
    ui.separator();
    ui.label(crate::i18n::message(status(app)));
    if let Some(progress) = &app.synthesis.progress {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::i18n::message(progress));
        });
    }
    let stats = app.synthesis.stats;
    ui.label(crate::lformat!(
        "{} groups completed · {} pending · {} failed",
        stats.ready,
        stats.queued,
        stats.failed
    ));
    if let Some(error) = &app.synthesis.error {
        ui.colored_label(
            Color32::from_rgb(218, 142, 126),
            crate::i18n::message(error),
        );
    }
    if !app.synthesis.failures.is_empty() {
        ui.collapsing(crate::i18n::t("Error Details"), |ui| {
            for (owner, error) in &app.synthesis.failures {
                ui.label(crate::lformat!("Note group {}: {error}", owner.0));
            }
        });
    }
    if (stats.failed > 0 || app.synthesis.error.is_some())
        && ui.button(crate::i18n::t("Retry Synthesis")).clicked()
    {
        app.synthesis.retry();
    }
    output_error(app, ui);
    ui.add_space(10.0);
    if let Some(duration) = app.synthesis.audio_duration() {
        ui.label(crate::lformat!(
            "Current mix {:.2} seconds · 48 kHz · stereo",
            duration
        ));
    }
    ui.collapsing(crate::i18n::t("Synthesis Plan"), |ui| {
        let summary = app.synthesis.planner.summary();
        ui.label(crate::lformat!(
            "{} note groups in the current plan",
            summary.pending_owners
        ));
        ui.label(crate::lformat!(
            "{} groups changed · {} requests retained",
            summary.changed_owners,
            summary.unchanged_owners
        ));
    });
}

fn output_error(app: &App, ui: &mut Ui) {
    if let Some(error) = app.synthesis.playback_error() {
        ui.colored_label(
            Color32::from_rgb(218, 142, 126),
            crate::lformat!("Playback device: {error}"),
        );
    }
}
