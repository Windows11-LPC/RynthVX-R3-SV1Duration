use super::{App, MidiImportMode};
use crate::{editor::Editor, ui};
use eframe::egui::Context;
use rynthvx::{
    midi::OverlapHandling,
    project_import::Imported,
    storage::{LoadedProject, Sv1MigrationOptions, apply_sv1_migration},
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

enum Phase {
    Loading(Receiver<Result<(Imported, Option<PathBuf>), String>>),
    MusicXml {
        imported: Imported,
        saved_path: Option<PathBuf>,
        include_expression: bool,
        selected: Vec<bool>,
        kinds: Vec<rynthvx::midi::MidiTrackKind>,
    },
    Sv1Migration {
        imported: Imported,
        saved_path: Option<PathBuf>,
        options: Sv1MigrationOptions,
        remember: bool,
    },
    /// Waiting for the voice catalog scan before checking for missing voices.
    VoiceScan {
        imported: Imported,
        saved_path: Option<PathBuf>,
        modified_on_open: bool,
    },
    MissingVoices {
        imported: Imported,
        saved_path: Option<PathBuf>,
        modified_on_open: bool,
        rows: Vec<ui::missing_voices::Row>,
    },
    Cleanup {
        imported: Imported,
        saved_path: Option<PathBuf>,
        handling: Option<OverlapHandling>,
        remember: bool,
        modified_on_open: bool,
    },
}

/// Checks run on an opened project, in order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Sv1,
    Voices,
    Cleanup,
}

pub(super) struct Import {
    source: PathBuf,
    mode: MidiImportMode,
    phase: Phase,
    revision: u64,
    mark_imported_on_open: bool,
}

impl Import {
    pub(super) fn has_dialog(&self) -> bool {
        !matches!(self.phase, Phase::Loading(_))
    }
}

impl App {
    pub(super) fn project_import_has_dialog(&self) -> bool {
        self.project_import
            .as_ref()
            .is_some_and(Import::has_dialog)
    }

    pub(super) fn queue_project_open(&mut self, path: PathBuf, loaded: LoadedProject) {
        let svp_source_version = loaded
            .needs_sv1_migration()
            .then_some(loaded.source_version);
        let imported = Imported {
            musicxml: false,
            project: loaded.project,
            assets: Vec::new(),
            source: path.clone(),
            svp_source_version,
        };
        self.advance_project_import(
            path,
            MidiImportMode::NewProject,
            false,
            false,
            imported,
            None,
            Step::Sv1,
        );
    }

    pub(super) fn begin_project_import(&mut self, path: PathBuf, mode: MidiImportMode, ctx: &Context) {
        if self.project_import.is_some() {
            self.error = Some(crate::i18n::t("A project import is already running.").into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let source = path.clone();
        let wake = ctx.clone();
        match std::thread::Builder::new()
            .name("project-import".into())
            .spawn(move || {
                let _ = tx.send(rynthvx::project_import::convert(&source).map(|p| (p, None)));
                wake.request_repaint();
            }) {
            Ok(_) => {
                self.project_import = Some(Import {
                    source: path,
                    mode,
                    phase: Phase::Loading(rx),
                    revision: self.editor.revision,
                    mark_imported_on_open: true,
                });
                self.status = crate::i18n::t("Importing project...").into();
            }
            Err(e) => self.error = Some(crate::lformat!("Could not start project import: {e}")),
        }
    }

    pub(super) fn poll_project_import(&mut self, ctx: &Context) {
        let Some(import) = self.project_import.take() else {
            return;
        };
        let rx = match import.phase {
            Phase::Loading(rx) => rx,
            other => {
                self.project_import = Some(Import {
                    phase: other,
                    ..import
                });
                return;
            }
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                self.project_import = Some(Import {
                    phase: Phase::Loading(rx),
                    ..import
                });
                return;
            }
            Err(TryRecvError::Disconnected) => Err(crate::i18n::t("The project import thread stopped unexpectedly.").into()),
        };
        let (mut converted, path) = match result {
            Ok(r) => r,
            Err(e) => {
                self.status.clear();
                self.error = Some(e);
                return;
            }
        };
        if matches!(import.mode, MidiImportMode::NewProject) && self.editor.revision != import.revision {
            self.status.clear();
            self.error = Some(
                crate::i18n::t(
                    "The current project changed during import and was preserved. Save it before reopening the file to import.",
                )
                .into(),
            );
            return;
        }
        if !converted.assets.is_empty() {
            let Some(destination) = rfd::FileDialog::new()
                .set_title(crate::i18n::t("Select Folder for Imported Project and Audio"))
                .pick_folder()
            else {
                self.status = crate::i18n::t("Import canceled").into();
                return;
            };
            let (tx, rx) = mpsc::channel();
            let wake = ctx.clone();
            let new_project = import.mode == MidiImportMode::NewProject;
            match std::thread::Builder::new()
                .name("project-audio-extract".into())
                .spawn(move || {
                    let result = (|| {
                        let folder = converted.extract(&destination)?;
                        if !new_project {
                            return Ok((converted, None));
                        }
                        let stem = converted.source.file_stem().unwrap_or_default();
                        let path = folder.join(format!("{}.rvp", stem.to_string_lossy()));
                        crate::storage::save(&path, &converted.project)?;
                        Ok((converted, Some(path)))
                    })();
                    let _ = tx.send(result);
                    wake.request_repaint();
                }) {
                Ok(_) => {
                    self.project_import = Some(Import {
                        phase: Phase::Loading(rx),
                        ..import
                    });
                }
                Err(e) => self.error = Some(crate::lformat!("Could not start audio extraction: {e}")),
            }
            return;
        }

        if converted.musicxml {
            let selected = converted.project.tracks.iter().map(|track| !track.main_group.notes.is_empty()).collect();
            let kinds = converted.project.tracks.iter().map(|track| {
                if track.is_instrument() { rynthvx::midi::MidiTrackKind::Instrument }
                else { rynthvx::midi::MidiTrackKind::Voice }
            }).collect();
            self.project_import = Some(Import {
                phase: Phase::MusicXml {
                    imported: converted,
                    saved_path: path,
                    include_expression: self.preferences.editor.musicxml_import_expression,
                    selected,
                    kinds,
                },
                ..import
            });
        } else {
            self.advance_project_import(
                import.source,
                import.mode,
                import.mark_imported_on_open,
                false,
                converted,
                path,
                Step::Sv1,
            );
        }
    }

    pub(super) fn project_import_dialogs(&mut self, ctx: &Context) {
        let Some(import) = self.project_import.take() else {
            return;
        };
        match import.phase {
            Phase::MusicXml {
                mut imported,
                saved_path,
                mut include_expression,
                mut selected,
                mut kinds,
            } => {
                match ui::musicxml_import::dialog(ctx, &import.source, &imported.project,
                    &mut selected, &mut kinds, &mut include_expression) {
                    Some(true) => {
                        if let Err(error) = rynthvx::project_import::musicxml::apply_options(
                            &mut imported.project, &selected, &kinds, include_expression,
                            &self.preferences.editor.default_lyrics,
                        ) {
                            self.error = Some(error);
                            return;
                        }
                        self.preferences.editor.musicxml_import_expression = include_expression;
                        self.advance_project_import(
                            import.source,
                            import.mode,
                            import.mark_imported_on_open,
                            false,
                            imported,
                            saved_path,
                            Step::Sv1,
                        );
                    }
                    Some(false) => self.status = crate::i18n::t("Import canceled").into(),
                    None => {
                        self.project_import = Some(Import {
                            phase: Phase::MusicXml { imported, saved_path, include_expression, selected, kinds },
                            ..import
                        });
                    }
                }
            }
            Phase::Sv1Migration {
                mut imported,
                saved_path,
                mut options,
                mut remember,
            } => match ui::sv1_migration::dialog(ctx, &mut options, &mut remember) {
                Some(ui::sv1_migration::ConversionAction::ApplyChanges) => {
                    let source_version = imported.svp_source_version.unwrap_or(179);
                    apply_sv1_migration(&mut imported.project, source_version, options);
                    if remember {
                        rynthvx::storage::sv1_migration::remember_decision(&mut imported.project, true);
                    }
                    self.advance_project_import(
                        import.source,
                        import.mode,
                        import.mark_imported_on_open,
                        true,
                        imported,
                        saved_path,
                        Step::Voices,
                    );
                }
                Some(ui::sv1_migration::ConversionAction::ImportWithoutChanges) => {
                    if remember {
                        rynthvx::storage::sv1_migration::remember_decision(&mut imported.project, false);
                    }
                    self.advance_project_import(
                        import.source,
                        import.mode,
                        import.mark_imported_on_open,
                        remember,
                        imported,
                        saved_path,
                        Step::Voices,
                    );
                }
                Some(ui::sv1_migration::ConversionAction::Cancel) => {
                    self.status.clear();
                }
                None => {
                    self.project_import = Some(Import {
                        phase: Phase::Sv1Migration {
                            imported,
                            saved_path,
                            options,
                            remember,
                        },
                        ..import
                    });
                }
            },
            phase @ Phase::VoiceScan { .. } if self.synthesis.library.is_scanning() => {
                self.project_import = Some(Import { phase, ..import });
            }
            Phase::VoiceScan {
                imported,
                saved_path,
                modified_on_open,
            } => {
                self.advance_project_import(
                    import.source,
                    import.mode,
                    import.mark_imported_on_open,
                    modified_on_open,
                    imported,
                    saved_path,
                    Step::Voices,
                );
            }
            Phase::MissingVoices {
                mut imported,
                saved_path,
                modified_on_open,
                mut rows,
            } => {
                let candidates = self
                    .synthesis
                    .library
                    .catalog()
                    .map(crate::editor::missing_voices::replacement_candidates)
                    .unwrap_or_default();
                let action = ui::missing_voices::dialog(ctx, &mut rows, &candidates);
                let replaced = match action {
                    None => {
                        self.project_import = Some(Import {
                            phase: Phase::MissingVoices {
                                imported,
                                saved_path,
                                modified_on_open,
                                rows,
                            },
                            ..import
                        });
                        return;
                    }
                    Some(ui::missing_voices::Action::Cancel) => {
                        self.status.clear();
                        return;
                    }
                    Some(ui::missing_voices::Action::OpenAsIs) => false,
                    Some(ui::missing_voices::Action::Replace) => {
                        self.apply_voice_replacements(&mut imported.project, rows)
                    }
                };
                self.advance_project_import(
                    import.source,
                    import.mode,
                    import.mark_imported_on_open,
                    modified_on_open || replaced,
                    imported,
                    saved_path,
                    Step::Cleanup,
                );
            }
            Phase::Cleanup {
                mut imported,
                saved_path,
                mut handling,
                mut remember,
                modified_on_open,
            } => match ui::midi_import::cleanup::dialog(
                ctx,
                "project-import-cleanup",
                "Import Project",
                None,
                &mut handling,
                &mut remember,
            ) {
                Some(true) => {
                    if remember {
                        self.preferences.editor.import_overlap_handling =
                            match handling.unwrap_or(OverlapHandling::Manual) {
                                OverlapHandling::Automatic => {
                                    ui::settings::ImportCleanupHandling::AlwaysCleanUp
                                }
                                _ => ui::settings::ImportCleanupHandling::KeepManual,
                            };
                    }
                    let cleaned = handling.unwrap_or(OverlapHandling::Manual) == OverlapHandling::Automatic
                        && crate::editor::cleanup_project(&mut imported.project) > 0;
                    self.finalize_project_import(
                        import.source,
                        import.mode,
                        import.mark_imported_on_open,
                        modified_on_open || cleaned,
                        imported,
                        saved_path,
                    );
                }
                Some(false) => {
                    self.status = crate::i18n::t("Import canceled").into();
                }
                None => {
                    self.project_import = Some(Import {
                        phase: Phase::Cleanup {
                            imported,
                            saved_path,
                            handling,
                            remember,
                            modified_on_open,
                        },
                        ..import
                    });
                }
            },
            Phase::Loading(rx) => {
                self.project_import = Some(Import {
                    phase: Phase::Loading(rx),
                    ..import
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn advance_project_import(
        &mut self,
        source: PathBuf,
        mode: MidiImportMode,
        mark_imported_on_open: bool,
        mut modified_on_open: bool,
        mut imported: Imported,
        saved_path: Option<PathBuf>,
        from: Step,
    ) {
        use rynthvx::storage::sv1_migration::Sv1ProjectHandling;
        let needs_migration = from <= Step::Sv1 && imported.needs_sv1_migration();
        let handling = self.preferences.editor.sv1_project_handling;
        if needs_migration && handling == Sv1ProjectHandling::AlwaysMigrate {
            let source_version = imported.svp_source_version.unwrap_or(179);
            apply_sv1_migration(&mut imported.project, source_version, Sv1MigrationOptions::default());
            modified_on_open = true;
        }
        let phase = if needs_migration && handling == Sv1ProjectHandling::AlwaysAsk {
            Phase::Sv1Migration {
                imported,
                saved_path,
                options: Sv1MigrationOptions::default(),
                remember: false,
            }
        } else if from <= Step::Voices && self.synthesis.library.is_scanning() {
            Phase::VoiceScan {
                imported,
                saved_path,
                modified_on_open,
            }
        } else if from <= Step::Voices
            && let Some(rows) = self.missing_voice_rows(&imported.project)
        {
            Phase::MissingVoices {
                imported,
                saved_path,
                modified_on_open,
                rows,
            }
        } else if from <= Step::Cleanup && crate::editor::project_needs_cleanup(&imported.project) {
            match self.preferences.editor.import_overlap_handling {
                ui::settings::ImportCleanupHandling::AlwaysCleanUp => {
                    let cleaned = crate::editor::cleanup_project(&mut imported.project) > 0;
                    self.finalize_project_import(
                        source,
                        mode,
                        mark_imported_on_open,
                        modified_on_open || cleaned,
                        imported,
                        saved_path,
                    );
                    return;
                }
                ui::settings::ImportCleanupHandling::KeepManual => {
                    self.finalize_project_import(
                        source,
                        mode,
                        mark_imported_on_open,
                        modified_on_open,
                        imported,
                        saved_path,
                    );
                    return;
                }
                ui::settings::ImportCleanupHandling::AlwaysAsk => Phase::Cleanup {
                    imported,
                    saved_path,
                    handling: Some(OverlapHandling::Automatic),
                    remember: false,
                    modified_on_open,
                },
            }
        } else {
            self.finalize_project_import(
                source,
                mode,
                mark_imported_on_open,
                modified_on_open,
                imported,
                saved_path,
            );
            return;
        };
        self.project_import = Some(Import {
            source,
            mode,
            phase,
            revision: self.editor.revision,
            mark_imported_on_open,
        });
    }

    fn finalize_project_import(
        &mut self,
        source: PathBuf,
        mode: MidiImportMode,
        mark_imported_on_open: bool,
        modified_on_open: bool,
        converted: Imported,
        saved_path: Option<PathBuf>,
    ) {
        match mode {
            MidiImportMode::NewProject => {
                self.stop_midi_recording(false);
                self.scripts.stop();
                self.synthesis.reset_project();
                self.rocoflex.clear();
                self.language_detection = Default::default();
                self.editor = Editor::new(converted.project);
                self.restore_transport_choices();
                if saved_path.is_none() && (mark_imported_on_open || modified_on_open) {
                    self.editor.mark_imported();
                }
                self.preferences.remember_project(&source);
                self.path = saved_path.or_else(|| Some(source.clone()));
                self.gesture = None;
                self.group_gesture = None;
                self.audio_drag = None;
                self.audio_import = None;
                self.piano_anchor = ui::piano::AnchorSelection::default();
                self.parameter_lane = Default::default();
                self.phoneme_focus = None;
                self.view_pan = ui::view_pan::ViewPan::default();
                self.rename = None;
                self.time_edit = None;
                self.bpm_edit = None;
                self.lyric = None;
                self.fill_lyrics = None;
                self.modify_dialog = None;
            }
            MidiImportMode::Tracks => self.editor.import_project_tracks(converted.project),
        }

        self.piano_collapsed = false;
        self.view.arrangement_collapsed = false;
        if let Some(first) = self.editor.notes().first() {
            let reference = self.editor.active_ref();
            let offset = reference.map_or(0, |r| r.blick_offset);
            let pitch = first.pitch + reference.map_or(0, |r| r.pitch_offset);
            let start = crate::model::beats(first.onset + offset).floor().max(0.0);
            self.view.piano.start = start;
            self.view.arrangement.start = start;
            self.view.top_pitch = (pitch + 9).clamp(12, 127) as f32;
        } else if let Some(clip) = self.editor.current_track().audio_clip() {
            self.view.arrangement.start = crate::model::beats(
                self.editor.project.time.position_at(clip.onset_seconds),
            )
            .max(0.0);
        }
        self.status = if mark_imported_on_open {
            crate::lformat!(
                "Imported {}",
                source.file_name().unwrap_or_default().to_string_lossy()
            )
        } else {
            String::new()
        };
    }
}
