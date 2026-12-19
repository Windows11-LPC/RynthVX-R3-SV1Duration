use crate::{
    app::App,
    synthesis::sv1_defaults::{self, Sv1Default},
    ui::slider::Slider,
};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    super::super::section(ui, crate::i18n::t("Pitch Transition"), |ui| {
        control(app, ui, sv1_defaults::PITCH_OFFSET);
        for setting in sv1_defaults::PITCH_TRANSITION {
            control(app, ui, setting);
        }
    });
    super::super::section(ui, crate::i18n::t("Vibrato"), |ui| {
        for setting in sv1_defaults::VIBRATO {
            control(app, ui, setting);
        }
        control(app, ui, sv1_defaults::VIBRATO_PHASE);
        jitter(app, ui);
    });
}

pub(super) fn jitter(app: &mut App, ui: &mut Ui) {
    if crate::ui::phoneme_candidates::standard_voice(app) {
        control(app, ui, sv1_defaults::JITTER);
    }
}

fn control(app: &mut App, ui: &mut Ui, setting: Sv1Default) {
    let selection = app.editor.sv1_note_control(setting);
    let selected = selection.as_ref().ok().and_then(Option::as_ref);
    let (current, inherited) = selected
        .copied()
        .unwrap_or((Some(setting.initial), setting.initial));
    let scale = if setting.key == "pF0Vbr" {
        std::f64::consts::PI
    } else {
        1.0
    };
    let source = current.unwrap_or(inherited) / scale;
    let format = |value: f64| {
        if selected.is_some() && current.is_none() && value == source {
            crate::i18n::t("Multiple Values").into()
        } else {
            format!("{value:.*}", setting.decimals)
        }
    };
    let enabled = selected.is_some() && super::editable(app, ui);
    let output = ui
        .add_enabled_ui(enabled, |ui| {
            Slider::new(
                ui.id()
                    .with((setting.key, app.editor.reference, &app.editor.selected)),
                crate::i18n::t(setting.label),
                source,
                setting.min,
                setting.max,
                inherited / scale,
            )
            .step(setting.step)
            .suffix(setting.unit)
            .numeric(true)
            .format(&format)
            .show(ui)
        })
        .inner;
    if selected.is_some() && current.is_none() {
        output
            .response
            .on_hover_text(crate::i18n::t("Multiple Values"));
    }
    if let Some(change) = output.change {
        app.commit_lyric();
        app.editor
            .set_sv1_note_control(setting, (!change.reset).then_some(change.value * scale));
    }
    if let Err(error) = selection {
        ui.weak(crate::i18n::message(&error));
    }
}
