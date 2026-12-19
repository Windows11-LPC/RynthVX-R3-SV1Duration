use crate::{
    app::{App, ExtractNotesPhase},
    ui::theme::*,
};
use eframe::egui::*;
use rynthvx::audio_analysis::ExtractLanguage;

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut state) = app.extract_notes.take() else {
        return;
    };
    let mut cancel = false;
    let mut submit = false;
    let mut start_extraction = false;
    let mut needs_language = false;
    let is_running = matches!(state.phase, ExtractNotesPhase::Running(_));
    let can_submit = !is_running && !app.editor.is_editing();
    let width = (ctx.content_rect().width() - 96.0).clamp(280.0, 460.0);

    let modal = Modal::new(Id::new("extract-notes"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                .corner_radius(4)
                .inner_margin(24),
        )
        .backdrop_color(Color32::from_black_alpha(30))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.label(
                RichText::new(crate::i18n::t("Extract Notes from Audio"))
                    .font(FontId::new(18.0, FontFamily::Name("SectionTitle".into()))),
            );
            ui.label(
                RichText::new(&state.track_name)
                    .size(11.0)
                    .color(MUTED()),
            );

            match &state.phase {
                ExtractNotesPhase::Running(_) => {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::i18n::t("Extracting notes from audio..."));
                    });
                    ui.add_space(4.0);
                }
                ExtractNotesPhase::Ready => {
                    if state.external {
                        let label = ui.label(crate::i18n::t("Lyrics (Optional)"));
                        ui.add(
                            TextEdit::multiline(&mut state.lyrics)
                                .desired_width(f32::INFINITY)
                                .desired_rows(2),
                        )
                        .labelled_by(label.id);
                        ui.checkbox(
                            &mut state.snap,
                            crate::i18n::t("Snap Nearby Note Boundaries to 1/32 Beat"),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Note Detection Sensitivity"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(
                                    Slider::new(&mut state.options.onset_sensitivity, 0..=100)
                                        .suffix("%")
                                        .integer(),
                                );
                            });
                        });

                        ui.checkbox(
                            &mut state.options.transfer_pitch,
                            crate::i18n::t("Transfer pitch onto converted notes"),
                        );
                        ui.checkbox(
                            &mut state.options.pitch_correction,
                            crate::i18n::t("Round pitch to the nearest semitone"),
                        );
                        ui.checkbox(
                            &mut state.options.enable_lyrics,
                            crate::i18n::t("Phonetic lyrics transcription"),
                        );
                    }

                    // The external aligner needs a named language for lyrics, and
                    // has nothing to detect without them.
                    if !state.external || !state.lyrics.trim().is_empty() {
                        needs_language =
                            state.external && state.options.language == ExtractLanguage::Auto;
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Language"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                crate::ui::theme::dropdown("extract-notes-language")
                                    .width(150.0)
                                    .selected_text(if needs_language {
                                        crate::i18n::t("Not Specified")
                                    } else {
                                        crate::i18n::t(state.options.language.label())
                                    })
                                    .show_ui(ui, |ui| {
                                        for lang in ExtractLanguage::CHOICES {
                                            if !state.external || lang != ExtractLanguage::Auto {
                                                ui.selectable_value(
                                                    &mut state.options.language,
                                                    lang,
                                                    crate::i18n::t(lang.label()),
                                                );
                                            }
                                        }
                                    });
                            });
                        });
                    }
                }
            }

            if needs_language && state.error.is_none() {
                ui.weak(crate::i18n::t("Choose a language for the lyrics."));
            }

            if let Some(error) = &state.error {
                ui.label(
                    RichText::new(crate::i18n::message(error))
                        .color(Color32::from_rgb(232, 147, 127)),
                );
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 34.0);
                cancel = ui.add_sized(size, Button::new(crate::i18n::t("CANCEL"))).clicked();
                ui.add_space(2.0);
                let accent = accent(ui);
                let confirm = Button::new(RichText::new(crate::i18n::t("OK")).color(CANVAS()));
                submit = super::prompt::action_button(ui, confirm, size, can_submit, accent).clicked();
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        cancel |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        submit |= can_submit && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }

    if cancel {
        if is_running {
            app.status = crate::i18n::t("Note extraction cancelled").into();
        }
        return;
    }

    if submit && can_submit {
        start_extraction = true;
    }

    app.extract_notes = Some(state);
    if start_extraction {
        app.begin_extract_notes(ctx);
    }
}
