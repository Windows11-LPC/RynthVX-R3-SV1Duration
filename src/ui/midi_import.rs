use crate::{
    app::{App, MidiImportMode, MidiImportPhase},
    midi::{MidiTrack, MidiTrackKind},
    ui::theme::*,
};
use eframe::egui::*;
pub mod cleanup;

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut import) = app.midi_import.take() else {
        return;
    };
    if import.cleanup_prompt {
        match cleanup::show(
            ctx,
            &mut import.overlap_handling,
            &mut import.remember_overlap_handling,
        ) {
            Some(true) => {
                if import.remember_overlap_handling {
                    app.preferences.editor.import_overlap_handling =
                        match import.overlap_handling {
                            Some(crate::midi::OverlapHandling::Automatic) => {
                                crate::ui::settings::ImportCleanupHandling::AlwaysCleanUp
                            }
                            _ => crate::ui::settings::ImportCleanupHandling::KeepManual,
                        };
                }
                finish_import(app, import);
            }
            Some(false) => {
                import.cleanup_prompt = false;
                import.overlap_handling = None;
                import.remember_overlap_handling = false;
                app.midi_import = Some(import);
            }
            None => app.midi_import = Some(import),
        }
        return;
    }
    let mut cancel = false;
    let mut submit = false;
    let mut can_import = false;
    let width = (ctx.content_rect().width() - 96.0).clamp(250.0, 560.0);
    let height = (ctx.content_rect().height() - 420.0).clamp(60.0, 280.0);
    let modal = Modal::new(Id::new("midi-import"))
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
                RichText::new(crate::i18n::t("Import Midi"))
                    .font(FontId::new(18.0, FontFamily::Name("SectionTitle".into()))),
            );
            ui.label(
                RichText::new(
                    import
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
                .size(11.0)
                .color(MUTED()),
            )
            .on_hover_text(import.path.display().to_string());
            match &mut import.phase {
                MidiImportPhase::Loading(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::i18n::t("Reading MIDI tracks..."));
                    });
                }
                MidiImportPhase::Failed(error) => {
                    ui.label(RichText::new(crate::i18n::message(error)).color(Color32::from_rgb(232, 147, 127)));
                }
                MidiImportPhase::Ready { file, selected, kinds } => {
                    let rows = file.tracks.iter().map(|track| super::import_tracks::TrackRow {
                        label: track_label(track),
                        has_notes: !track.notes.is_empty(),
                    }).collect::<Vec<_>>();
                    if super::import_tracks::show(ui, "midi-import-tracks", &rows, selected, kinds, height) {
                        import.validation_error = None;
                    }
                    can_import = file
                        .tracks
                        .iter()
                        .zip(selected.iter())
                        .any(|(track, &selected)| selected && !track.notes.is_empty());
                    ui.label(
                        RichText::new(match import.mode {
                            MidiImportMode::NewProject => crate::i18n::t("Create a new project using the MIDI tempo and time signatures."),
                            MidiImportMode::Tracks => crate::i18n::t("Append tracks from the project start, preserving the current tempo and time signatures."),
                        })
                        .size(11.0)
                        .color(MUTED()),
                    );
                    ui.checkbox(&mut import.split_voices, "Split Voices into Tracks")
                        .on_hover_text("Keep every note and distribute overlapping notes across separate monophonic tracks.");
                    if !file.warnings.is_empty() {
                        CollapsingHeader::new(crate::lformat!("Import Notices ({})", file.warnings.len())).show(
                            ui,
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("midi-import-warnings")
                                    .max_height(100.0)
                                    .show(ui, |ui| {
                                        for warning in &file.warnings {
                                            ui.label(
                                                RichText::new(crate::i18n::message(warning)).size(11.0).color(MUTED()),
                                            );
                                        }
                                    });
                            },
                        );
                    }
                    if file.tracks.iter().all(|track| track.notes.is_empty()) {
                        ui.label(crate::i18n::t("The file contains no notes to import."));
                    }
                }
            }
            if let Some(error) = &import.validation_error {
                ui.label(RichText::new(crate::i18n::message(error)).color(Color32::from_rgb(232, 147, 127)));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 34.0);
                cancel = ui.add_sized(size, Button::new(crate::i18n::t("CANCEL"))).clicked();
                ui.add_space(2.0);
                let accent = accent(ui);
                let confirm = Button::new(RichText::new(crate::i18n::t("Import")).color(CANVAS()));
                submit = super::prompt::action_button(ui, confirm, size, can_import, accent).clicked();
            });
        });
    if modal.is_top_modal && !modal.any_popup_open {
        cancel |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        submit |= can_import && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }
    if cancel {
        app.status.clear();
        return;
    }
    if submit && can_import {
        let needs_cleanup = !import.split_voices
            && match &import.phase {
                MidiImportPhase::Ready { file, selected, .. } => {
                    file.tracks.iter().zip(selected).any(|(track, selected)| {
                        *selected && crate::midi::cleanup::needs_cleanup(&track.notes)
                    })
                }
                _ => false,
            };
        if needs_cleanup {
            use crate::ui::settings::ImportCleanupHandling;
            match app.preferences.editor.import_overlap_handling {
                ImportCleanupHandling::AlwaysCleanUp => {
                    import.overlap_handling = Some(crate::midi::OverlapHandling::Automatic);
                    finish_import(app, import);
                }
                ImportCleanupHandling::KeepManual => {
                    import.overlap_handling = Some(crate::midi::OverlapHandling::Manual);
                    finish_import(app, import);
                }
                ImportCleanupHandling::AlwaysAsk => {
                    import.cleanup_prompt = true;
                    app.midi_import = Some(import);
                }
            }
        } else {
            finish_import(app, import);
        }
    } else {
        app.midi_import = Some(import);
    }
}

fn finish_import(app: &mut App, mut import: crate::app::MidiImport) {
    if let Err(error) = app.apply_midi_import(&import) {
        import.cleanup_prompt = false;
        import.validation_error = Some(error);
        app.midi_import = Some(import);
    }
}

fn track_label(track: &MidiTrack) -> String {
    let mut details = crate::lformat!("{} notes", track.notes.len());
    if let Some(low) = track.notes.iter().map(|note| note.pitch).min() {
        let high = track.notes.iter().map(|note| note.pitch).max().unwrap();
        details.push_str(&format!(
            "，{} – {}",
            crate::ui::pitch_name(low),
            crate::ui::pitch_name(high)
        ));
    }
    if !track.instrument.is_empty() {
        details.push_str(&format!("，{}", track.instrument));
    }
    format!("{}（{details}）", track.name)
}
