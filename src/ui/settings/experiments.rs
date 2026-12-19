use crate::app::App;
use eframe::egui::Ui;
use super::widgets::{toggle, section};

pub(super) fn show(app:&mut App,ui:&mut Ui) {
    section(ui, crate::i18n::t("Automation"));
    toggle(ui, crate::i18n::t("Enable Local Agent Bridge"), &mut app.preferences.agent_bridge);
    section(ui, crate::i18n::t("Synthesis"));
    let mut settings=app.synthesis.library.settings.experiments;
    let before=settings;
    toggle(ui,crate::i18n::t("Enable Experimental Controls"),&mut settings.enabled);
    if settings.enabled {
        section(ui, crate::i18n::t("Edit"));
        toggle(
            ui,
            crate::i18n::t("Paste Note Automation into the Focused Lane"),
            &mut app.preferences.lane_note_automation_paste,
        );
        section(ui,crate::i18n::t("Vocal Mode"));
        toggle(ui,crate::i18n::t("Double Vocal Mode Display Range"),&mut settings.extended_styles);
        toggle(ui,crate::i18n::t("Show Negative Vocal Mode Range"),&mut settings.negative_styles);
        toggle(ui,crate::i18n::t("Random Vocal Mode Blending"),&mut settings.random_styles);
        toggle(ui,crate::i18n::t("Separate Pitch, Timbre and Pronunciation Curves"),&mut settings.component_curves);
        section(ui,crate::i18n::t("Voice"));
        toggle(ui,crate::i18n::t("Double Expression Display Range"),&mut settings.extended_expression);
        toggle(ui,crate::i18n::t("Voice Blending"),&mut settings.voice_blending);
        toggle(ui,crate::i18n::t("Random Voice Blending"),&mut settings.random_voices);
        toggle(ui,crate::i18n::t("Growl"),&mut settings.growl);
        toggle(ui,crate::i18n::t("R2_FLAT_CONTROLS"),&mut settings.dds_controls);
        toggle(ui,crate::i18n::t("Harmonic, Aspiration and Ring Modulation Controls"),&mut settings.component_effects);
    }
    if settings.enabled || settings.r2_vocoder {
        ui.push_id("vocoder-override", |ui| super::vocoder::show(app, ui, &mut settings));
    }
    let mut instruments = app.synthesis.library.settings.instruments.clone();
    let before_instruments = instruments.clone();
    if settings.enabled || instruments.trill_vibrato {
        section(ui, crate::i18n::t("Instrument"));
        toggle(ui, crate::i18n::t("Vibrato on Trilled Notes"), &mut instruments.trill_vibrato);
    }
    if instruments != before_instruments {
        app.synthesis.set_instrument_settings(instruments);
    }
    if settings.enabled || app.synthesis.library.settings.instruments.waveform_override_enabled {
        ui.push_id("waveform-override", |ui| super::waveform::show(app, ui));
    }
    if settings.enabled {
        let config = &mut app.preferences.alignment;
        section(ui, crate::i18n::t("Audio to Notes"));
        toggle(ui, crate::i18n::t("Use TIFA + GAME for Audio Transcription"), &mut config.enabled);
        if config.enabled {
            ui.collapsing("GAME", |ui| {
                super::override_controls::path_field(
                    ui,
                    crate::i18n::t("GAME Executable (Optional)"),
                    &mut config.game_executable,
                    rfd::FileDialog::pick_file,
                );
                transcription_tool(ui, &mut config.game, config.game_executable.as_os_str().is_empty());
            });
            ui.collapsing("TIFA", |ui| transcription_tool(ui, &mut config.tifa, true));
        }
    }
    if settings!=before {app.synthesis.set_experiments(settings);}
    if let Some(error)=app.synthesis.library.settings_error() {ui.colored_label(eframe::egui::Color32::LIGHT_RED,crate::i18n::message(error));}
}

/// Paths for one external transcription tool; `python` adds the repository
/// and interpreter a Python checkout needs.
fn transcription_tool(ui: &mut Ui, tool: &mut crate::audio_analysis::alignment::Tool, python: bool) {
    use super::override_controls::path_field;
    if python {
        path_field(ui, crate::i18n::t("Repository Folder"), &mut tool.repository, rfd::FileDialog::pick_folder);
    }
    path_field(ui, crate::i18n::t("Model File"), &mut tool.model, rfd::FileDialog::pick_file);
    if python {
        path_field(ui, crate::i18n::t("Python Interpreter"), &mut tool.python, rfd::FileDialog::pick_file);
    }
}
