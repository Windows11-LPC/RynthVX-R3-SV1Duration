mod interaction;
mod manual;
mod rap;
pub(crate) mod spread;
mod widgets;

pub(crate) use interaction::end_frame;

use crate::{
    app::App,
    editor::{PerformanceParameter, PerformanceSelection},
    model::{NoteMode, NotePerformance, Sv1NoteMode},
    synthesis::voice::VoiceFamily,
    ui::theme::*,
};
use eframe::egui::*;

pub(super) fn mode(app: &mut App, ui: &mut Ui) {
    let selection = app.editor.performance_selection();
    let selected = selection.as_ref().ok().and_then(Option::as_ref);
    let group_default = app.editor.selected.is_empty();
    let has_group = app.editor.group().is_some()
        && !app.editor.current_track().is_instrument()
        && !app.editor.current_track().is_instrumental();
    let enabled = editable(app, ui) && has_group && (selected.is_some() || group_default);
    let rap_supported = supports_rap(app);
    let manual_supported = supports_manual(app);
    let default = app
        .editor
        .default_note_mode()
        .unwrap_or(if app.preferences.editor.default_rap {
            NoteMode::Rap
        } else {
            NoteMode::Singing
        });
    let mode = if manual_supported {
        if group_default {
            Some(
                app.editor
                    .group()
                    .and_then(|group| group.default_sv1_note_mode())
                    .unwrap_or(if default == NoteMode::Rap {
                        Sv1NoteMode::Rap
                    } else {
                        Sv1NoteMode::Singing
                    }),
            )
        } else {
            app.editor.sv1_note_mode()
        }
    } else {
        selected
            .map_or(Some(default), |selection| selection.mode)
            .map(|mode| {
                if mode == NoteMode::Rap {
                    Sv1NoteMode::Rap
                } else {
                    Sv1NoteMode::Singing
                }
            })
    };
    let choices: &[(Sv1NoteMode, &str)] = if manual_supported {
        &[
            (Sv1NoteMode::Singing, crate::i18n::t("Sing")),
            (Sv1NoteMode::Rap, crate::i18n::t("Rap")),
            (Sv1NoteMode::Manual, crate::i18n::t("Manual")),
        ]
    } else {
        &[
            (Sv1NoteMode::Singing, crate::i18n::t("Sing")),
            (Sv1NoteMode::Rap, crate::i18n::t("Rap")),
        ]
    };
    let clicked = ui
        .add_enabled_ui(enabled, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            ui.painter().rect_filled(rect, 3, BACKGROUND());
            let mut clicked = None;
            for (index, &(value, label)) in choices.iter().enumerate() {
                let half = Rect::from_min_max(
                    pos2(
                        rect.left() + rect.width() * index as f32 / choices.len() as f32,
                        rect.top(),
                    ),
                    pos2(
                        rect.left() + rect.width() * (index + 1) as f32 / choices.len() as f32,
                        rect.bottom(),
                    ),
                )
                .shrink(3.0);
                let supported = value != Sv1NoteMode::Rap || rap_supported;
                let mut button_ui = ui.new_child(UiBuilder::new().max_rect(half));
                if !supported {
                    button_ui.disable();
                }
                let response =
                    button_ui.interact(half, ui.id().with(("mode", index)), Sense::click());
                if mode == Some(value) || response.hovered() {
                    ui.painter().rect_filled(
                        half,
                        3,
                        if response.hovered() {
                            BUTTON_HOVER()
                        } else {
                            BUTTON()
                        },
                    );
                }
                ui.painter().text(
                    half.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(12.0),
                    if !supported {
                        MUTED().gamma_multiply(0.5)
                    } else if mode == Some(value) {
                        TEXT()
                    } else {
                        MUTED()
                    },
                );
                if response.clicked() {
                    clicked = Some(value);
                }
                if !supported {
                    response.on_disabled_hover_text(crate::i18n::t(
                        "Rap mode is not supported for this voice",
                    ));
                }
            }
            clicked
        })
        .inner;
    if let Some(mode) = clicked {
        app.commit_lyric();
        if manual_supported {
            if group_default {
                app.editor.set_default_sv1_note_mode(mode);
            } else {
                app.change_sv1_note_mode(mode);
            }
        } else if group_default {
            app.editor.set_default_note_mode(mode.musical_mode());
        } else {
            app.editor.set_note_mode(mode.musical_mode());
        }
    }
    if selected.is_some() && mode.is_none() {
        ui.weak(crate::i18n::t("Multiple Modes"));
    } else if group_default && has_group {
        ui.weak(crate::i18n::t("Default for new notes in this group"));
    }
}

pub(super) fn manual_controls(app: &mut App, ui: &mut Ui) -> bool {
    if supports_manual(app) && app.editor.sv1_note_mode() == Some(Sv1NoteMode::Manual) {
        manual::show(app, ui);
        true
    } else {
        false
    }
}

pub(super) fn expression(app: &mut App, ui: &mut Ui) {
    let selection = app.editor.performance_selection();
    let selected = selection.as_ref().ok().and_then(Option::as_ref);
    let enabled = editable(app, ui) && selected.is_some();
    let defaults = NotePerformance::default();
    let mut value = [
        normalize_expression(
            selected
                .and_then(|s| s.expression_x)
                .unwrap_or(defaults.expression_x),
        ),
        normalize_expression(
            selected
                .and_then(|s| s.expression_y)
                .unwrap_or(defaults.expression_y),
        ),
    ];
    let mixed = selected.is_some_and(|s| s.expression_x.is_none() || s.expression_y.is_none());
    let native_voice = uses_native_voice(app);
    let rap_supported = supports_rap(app);
    let response = ui
        .add_enabled_ui(enabled && !native_voice, |ui| {
            widgets::expression(ui, &mut value, mixed)
        })
        .inner;
    interaction::apply(
        app,
        ui.ctx(),
        &response,
        PerformanceParameter::Expression,
        |editor| {
            editor.update_performance_expression(
                denormalize_expression(value[0]),
                denormalize_expression(value[1]),
            );
        },
    );
    if native_voice {
        ui.weak(crate::i18n::t(
            "Expression coordinates are not supported for this voice",
        ));
    }
    ui.add_space(8.0);
    if selected.is_none_or(|selection| selection.mode != Some(NoteMode::Rap)) {
        vibrato(
            app,
            ui,
            selected,
            enabled && !crate::ui::phoneme_candidates::standard_voice(app),
        );
    }
    if let Some(selection) = selected.filter(|selection| selection.mode != Some(NoteMode::Singing))
    {
        rap::show(app, ui, selection, enabled && rap_supported);
        if !rap_supported {
            ui.weak(crate::i18n::t("Rap mode is not supported for this voice"));
        }
    }
    manual::jitter(app, ui);
    if let Err(error) = &selection {
        ui.weak(crate::i18n::message(error));
    } else if selected.is_none() {
        ui.weak(crate::i18n::t("Select notes in the piano roll"));
    }
}

fn vibrato(app: &mut App, ui: &mut Ui, selection: Option<&PerformanceSelection>, enabled: bool) {
    let inherited = app
        .editor
        .inherited_vibrato_modulation()
        .unwrap_or(NotePerformance::default().vibrato);
    let current = selection.and_then(|selection| selection.vibrato);
    let mixed = selection.is_some() && current.is_none();
    let minimum = NotePerformance::VIBRATO_MIN;
    let span = NotePerformance::VIBRATO_MAX - minimum;
    let mut value = (current.unwrap_or(inherited) - minimum) / span;
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            widgets::labeled_slider(
                ui,
                crate::i18n::t("Vibrato Modulation"),
                if mixed {
                    crate::i18n::t("Multiple Values").into()
                } else {
                    format!("{:.0}%", current.unwrap_or(inherited) * 100.0)
                },
                &mut value,
                mixed,
                (inherited - minimum) / span,
            )
        })
        .inner;
    interaction::apply(
        app,
        ui.ctx(),
        &response,
        PerformanceParameter::Vibrato,
        |editor| {
            editor.update_performance_vibrato(minimum + value * span);
        },
    );
}

fn editable(app: &App, ui: &Ui) -> bool {
    !interaction::blocked(app)
        && app.gesture.is_none()
        && (!app.editor.is_editing() || app.editor.has_performance_edit())
        && ui.input(|input| input.focused)
}

fn uses_native_voice(app: &App) -> bool {
    app.voice_selection()
        .and_then(|voice| app.synthesis.library.entry(&voice))
        .is_some_and(|entry| {
            matches!(
                entry.family,
                Some(VoiceFamily::Sv1 | VoiceFamily::R1Std | VoiceFamily::R2Std)
            )
        })
}

pub(super) fn supports_manual(app: &App) -> bool {
    app.voice_selection()
        .and_then(|voice| app.synthesis.library.entry(&voice))
        .is_some_and(|entry| matches!(entry.family, Some(VoiceFamily::Sv1 | VoiceFamily::R2Std)))
}

fn supports_rap(app: &App) -> bool {
    let Some(entry) = app
        .voice_selection()
        .and_then(|voice| app.synthesis.library.entry(&voice))
    else {
        return true;
    };
    match entry.family {
        Some(VoiceFamily::R1Std | VoiceFamily::R2Std) => false,
        Some(VoiceFamily::Sv1) => app
            .voice_inventory()
            .and_then(|inventory| inventory.configuration.as_ref())
            .is_some_and(|configuration| {
                !configuration.sv1_features.rap_languages.is_empty()
                    || configuration.sv1_features.musical_preference == "rap"
            }),
        _ => true,
    }
}

fn normalize_expression(value: f64) -> f64 {
    (value - NotePerformance::EXPRESSION_MIN)
        / (NotePerformance::EXPRESSION_MAX - NotePerformance::EXPRESSION_MIN)
}

fn denormalize_expression(value: f64) -> f64 {
    NotePerformance::EXPRESSION_MIN
        + value * (NotePerformance::EXPRESSION_MAX - NotePerformance::EXPRESSION_MIN)
}
