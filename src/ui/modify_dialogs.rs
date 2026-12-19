use crate::{
    app::App,
    editor::{
        DEFAULT_SILENCE_THRESHOLD_INDEX, OrnamentOptions, SHORT_SILENCE_THRESHOLDS,
    },
    ui::{piano, prompt, theme::*},
};
use eframe::egui::{
    text::{CCursor, CCursorRange},
    *,
};

#[derive(Clone)]
pub enum ModifyDialog {
    Ornament {
        model: Option<std::path::PathBuf>,
        attack: f32,
        release: f32,
    },
    TracePitch {
        sensitivity: f32,
    },
    SmartQuantize {
        simplicity: f32,
    },
    RemoveSilences {
        threshold_index: usize,
    },
    Transpose {
        text: String,
        focus: bool,
        error: Option<String>,
    },
}

pub fn open_ornament(app: &mut App) {
    prepare_open(app);
    app.modify_dialog = Some(ModifyDialog::Ornament {
        model: app.preferences.ornament_model.clone(),
        attack: app.preferences.ornament_attack_tendency,
        release: app.preferences.ornament_release_tendency,
    });
}

pub fn can_trace_pitch(app: &App) -> bool {
    !app.editor.is_editing()
        && !app.editor.current_track().is_instrumental()
        && app.editor.active_ref().is_some_and(|reference| {
            !reference.mute
                && app.editor.notes().iter().any(|n| {
                    !n.muted()
                        && app.editor.selected.contains(&n.id)
                        && reference.note_range(n).is_some()
                })
        })
        && (app.editor.current_track().is_instrument()
            || app
                .voice_selection()
                .and_then(|key| app.synthesis.library.entry(&key).and_then(|e| e.family))
                == Some(crate::synthesis::voice::VoiceFamily::Sv2))
}

pub fn open_trace_pitch(app: &mut App) {
    prepare_open(app);
    app.modify_dialog = Some(ModifyDialog::TracePitch {
        sensitivity: app.preferences.trace_pitch_sensitivity,
    });
}

pub fn open_smart_quantize(app: &mut App) {
    prepare_open(app);
    app.modify_dialog = Some(ModifyDialog::SmartQuantize {
        simplicity: app.preferences.smart_quantization_simplicity,
    });
}

pub fn open_remove_silences(app: &mut App) {
    prepare_open(app);
    let idx = app
        .preferences
        .short_silence_threshold_index
        .min(SHORT_SILENCE_THRESHOLDS.len() - 1);
    app.modify_dialog = Some(ModifyDialog::RemoveSilences {
        threshold_index: idx,
    });
}

pub fn open_transpose(app: &mut App) {
    prepare_open(app);
    app.modify_dialog = Some(ModifyDialog::Transpose {
        text: "0".into(),
        focus: true,
        error: None,
    });
}

fn prepare_open(app: &mut App) {
    super::tempo_input::finish(app);
    app.commit_lyric();
    app.editor.finish();
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut dialog) = app.modify_dialog.take() else {
        return;
    };
    const WIDTH: f32 = 360.0;
    let mut submit = false;
    let mut cancel = false;
    let mut can_confirm = true;

    let modal_id = match &dialog {
        ModifyDialog::Ornament { .. } => "modify-ornament",
        ModifyDialog::TracePitch { .. } => "modify-trace-pitch",
        ModifyDialog::SmartQuantize { .. } => "modify-smart-quantize",
        ModifyDialog::RemoveSilences { .. } => "modify-remove-silences",
        ModifyDialog::Transpose { .. } => "modify-transpose",
    };

    let modal = Modal::new(Id::new(modal_id))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                .corner_radius(4)
                .inner_margin(24),
        )
        .backdrop_color(Color32::from_black_alpha(30))
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 10.0;
            match &mut dialog {
                ModifyDialog::Ornament { model, attack, release } => {
                    title(ui, crate::i18n::t("Ornament Selected Notes"));
                    if ui.button(crate::i18n::t("Select Model...")).clicked()
                        && let Some(path) = rfd::FileDialog::new().add_filter("DNNI", &["dnni"]).pick_file() {
                        *model = Some(path);
                    }
                    if let Some(path) = model { ui.label(path.display().to_string()); }
                    slider_field(
                        ui,
                        WIDTH,
                        crate::i18n::t("Tendency to split on the left"),
                        attack,
                        50.0..=150.0,
                        1.0,
                        0,
                        "%",
                        None,
                    );
                    slider_field(
                        ui,
                        WIDTH,
                        crate::i18n::t("Tendency to split on the right"),
                        release,
                        50.0..=150.0,
                        1.0,
                        0,
                        "%",
                        None,
                    );
                }
                ModifyDialog::TracePitch { sensitivity } => {
                    title(ui, crate::i18n::t("Trace Pitch into Control Points"));
                    ui.label(
                        RichText::new(crate::i18n::t(
                            "Place pitch control points along the generated pitch curve. Use this to create a basis for detailed pitch editing, or for switching to a different voice while retaining the pitch curve.",
                        ))
                        .color(MUTED()),
                    );
                    slider_field(
                        ui,
                        WIDTH,
                        crate::i18n::t("Sensitivity"),
                        sensitivity,
                        0.0..=1.0,
                        0.1,
                        1,
                        "",
                        Some((crate::i18n::t("Fewer points"), crate::i18n::t("More points"))),
                    );
                }
                ModifyDialog::SmartQuantize { simplicity } => {
                    title(ui, crate::i18n::t("Smart Quantization"));
                    ui.label(
                        RichText::new(crate::i18n::t(
                            "Snap the selected notes to places of rhythmic importance.",
                        ))
                        .color(MUTED()),
                    );
                    slider_field(
                        ui,
                        WIDTH,
                        crate::i18n::t("Rhythmic Simplification"),
                        simplicity,
                        -5.0..=5.0,
                        0.1,
                        1,
                        "",
                        Some((crate::i18n::t("Conservative"), crate::i18n::t("Aggressive"))),
                    );
                }
                ModifyDialog::RemoveSilences { threshold_index } => {
                    title(ui, crate::i18n::t("Remove Short Silences"));
                    *threshold_index = (*threshold_index).min(SHORT_SILENCE_THRESHOLDS.len() - 1);
                    let (current_label, threshold_blicks) = SHORT_SILENCE_THRESHOLDS[*threshold_index];
                    ui.label(RichText::new(crate::i18n::t("Threshold")).color(MUTED()));
                    crate::ui::theme::dropdown("remove-silences-threshold")
                        .width(WIDTH)
                        .selected_text(crate::i18n::t(current_label))
                        .show_ui(ui, |ui| {
                            for (idx, (label, _)) in SHORT_SILENCE_THRESHOLDS.iter().enumerate() {
                                ui.selectable_value(
                                    threshold_index,
                                    idx,
                                    crate::i18n::t(label),
                                );
                            }
                        });
                    let found = app.editor.count_short_silences(threshold_blicks);
                    ui.small(RichText::new(crate::lformat!("{} short silences detected", found)).color(MUTED()));
                }
                ModifyDialog::Transpose { text, focus, error } => {
                    title(ui, crate::i18n::t("Transpose"));
                    ui.label(RichText::new(crate::i18n::t("Pitch Shift (semitones)")).color(MUTED()));
                    let input_id = Id::new("transpose-semitones-value");
                    if *focus {
                        TextEdit::store_state(ctx, input_id, Default::default());
                    }
                    let input = ui.add_sized(
                        vec2(WIDTH, 28.0),
                        TextEdit::singleline(text)
                            .id(input_id)
                            .margin(vec2(6.0, 0.0))
                            .horizontal_align(Align::Center)
                            .vertical_align(Align::Center),
                    );
                    if *focus {
                        input.request_focus();
                        if let Some(mut state) = TextEdit::load_state(ctx, input.id) {
                            state.cursor.set_char_range(Some(CCursorRange::two(
                                CCursor::new(0),
                                CCursor::new(text.chars().count()),
                            )));
                            state.store(ctx, input.id);
                        }
                        *focus = false;
                        ctx.request_repaint();
                    }
                    let parsed = text.trim().parse::<i32>();
                    can_confirm = parsed
                        .as_ref()
                        .is_ok_and(|&semitones| (-127..=127).contains(&semitones));
                    if let Some(err) = error {
                        ui.label(RichText::new(err.as_str()).color(Color32::from_rgb(230, 110, 100)));
                    }
                }
            }

            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let size = vec2(96.0, 32.0);
                let accent = accent(ui);
                let confirm = Button::new(RichText::new(crate::i18n::t("OK")).color(CANVAS()));
                submit |= prompt::action_button(ui, confirm, size, can_confirm, accent).clicked();
                cancel |= ui
                    .add_sized(size, Button::new(crate::i18n::t("CANCEL")))
                    .clicked();
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        cancel |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if can_confirm {
            submit |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
    }

    if cancel {
        ctx.memory_mut(|m| m.surrender_focus(Id::new("transpose-semitones-value")));
        return;
    }

    if submit && can_confirm {
        ctx.memory_mut(|m| m.surrender_focus(Id::new("transpose-semitones-value")));
        match dialog {
            ModifyDialog::Ornament { model, attack, release } => {
                app.preferences.ornament_model = model.clone();
                app.preferences.ornament_attack_tendency = attack;
                app.preferences.ornament_release_tendency = release;
                match app.editor.ornament_selected_notes(OrnamentOptions {
                    model,
                    attack_tendency: attack,
                    release_tendency: release,
                }) {
                    Ok(count) if count > 0 => {
                        app.status = crate::lformat!("Added {} ornaments", count);
                    }
                    Ok(_) => {
                        app.status = crate::i18n::t("No eligible notes were split").into();
                    }
                    Err(error) => app.error = Some(error),
                }
            }
            ModifyDialog::TracePitch { sensitivity } => {
                app.preferences.trace_pitch_sensitivity = sensitivity;
                if let Some(reference) = app.editor.active_ref().cloned() {
                    let segments = piano::sample_pitch_deviation_segments(app, &reference);
                    if segments.is_empty() {
                        app.status = crate::i18n::t("The selected notes have no rendered pitch curve yet").into();
                    } else {
                        match app
                            .editor
                            .trace_pitch_to_control_points(&segments, sensitivity)
                        {
                            Ok(count) => {
                                app.status = crate::lformat!(
                                    "Traced {} pitch control points",
                                    count
                                );
                            }
                            Err(error) => app.error = Some(error),
                        }
                    }
                }
            }
            ModifyDialog::SmartQuantize { simplicity } => {
                app.preferences.smart_quantization_simplicity = simplicity;
                match app.editor.smart_quantize_selected(simplicity) {
                    Ok(changed) => app.status = crate::lformat!("Quantized {} notes", changed),
                    Err(error) => app.error = Some(error),
                }
            }
            ModifyDialog::RemoveSilences { threshold_index } => {
                let idx = threshold_index.min(SHORT_SILENCE_THRESHOLDS.len() - 1);
                app.preferences.short_silence_threshold_index = idx;
                let threshold = SHORT_SILENCE_THRESHOLDS
                    .get(idx)
                    .copied()
                    .unwrap_or(SHORT_SILENCE_THRESHOLDS[DEFAULT_SILENCE_THRESHOLD_INDEX])
                    .1;
                let changed = app.editor.remove_short_silences(threshold);
                app.status = crate::lformat!("Extended {} notes to remove short silences", changed);
            }
            ModifyDialog::Transpose { text, .. } => {
                if let Ok(semitones) = text.trim().parse::<i32>() {
                    if app.piano_tool == piano::Tool::PitchAnchor {
                        piano::anchor_transpose(app, f64::from(semitones));
                    } else {
                        app.editor.transpose(semitones);
                    }
                    if semitones != 0 {
                        app.status = crate::lformat!("Transposed by {} semitones", semitones);
                    }
                }
            }
        }
        return;
    }

    app.modify_dialog = Some(dialog);
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(FontId::new(17.0, FontFamily::Name("SectionTitle".into()))));
}

#[allow(clippy::too_many_arguments)]
fn slider_field(
    ui: &mut Ui,
    width: f32,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    decimals: usize,
    suffix: &str,
    ends: Option<(&str, &str)>,
) {
    ui.label(RichText::new(label).color(TEXT()));
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = (width - 90.0).max(120.0);
        ui.add(
            Slider::new(value, range)
                .step_by(step)
                .fixed_decimals(decimals)
                .suffix(suffix),
        );
    });
    if let Some((left, right)) = ends {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.small(RichText::new(left).color(MUTED()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.small(RichText::new(right).color(MUTED()));
            });
        });
    }
}
