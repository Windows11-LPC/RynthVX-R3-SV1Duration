use super::App;
use crate::{
    editor::Editor,
    midi::{MidiFile, MidiTrackKind, OverlapHandling},
    model::beats,
    ui,
};
use eframe::egui::Context;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MidiImportMode {
    NewProject,
    Tracks,
}

pub enum MidiImportPhase {
    Loading(Receiver<Result<MidiFile, String>>),
    Ready {
        file: MidiFile,
        selected: Vec<bool>,
        kinds: Vec<MidiTrackKind>,
    },
    Failed(String),
}

pub struct MidiImport {
    pub path: PathBuf,
    pub mode: MidiImportMode,
    pub phase: MidiImportPhase,
    pub validation_error: Option<String>,
    pub cleanup_prompt: bool,
    pub overlap_handling: Option<OverlapHandling>,
    pub remember_overlap_handling: bool,
    pub split_voices: bool,
    default_kind: MidiTrackKind,
    revision: u64,
}

impl App {
    pub fn begin_midi_import(&mut self, mode: MidiImportMode, ctx: &Context) {
        ui::piano::cancel_audition(self);
        ui::tempo_input::finish(self);
        self.commit_lyric();
        self.editor.finish();
        let Some(path) = rfd::FileDialog::new()
            .set_title(crate::i18n::t("Import Project"))
            .add_filter(
                crate::i18n::t("Vocal Project"),
                rynthvx::project_import::EXTENSIONS,
            )
            .pick_file()
        else {
            return;
        };
        self.import_project_path(path, mode, ctx);
    }

    pub(super) fn import_project_path(
        &mut self,
        path: PathBuf,
        mode: MidiImportMode,
        ctx: &Context,
    ) {
        if mode == MidiImportMode::NewProject {
            self.open_path(path);
            return;
        }
        if crate::storage::ProjectFormat::from_path(&path)
            == Some(crate::storage::ProjectFormat::Rvp)
        {
            self.request_file(super::FileAction::OpenPath(path), ctx);
            return;
        }
        ui::piano::cancel_audition(self);
        ui::tempo_input::finish(self);
        self.commit_lyric();
        self.editor.finish();
        if rynthvx::project_import::is_midi(&path) {
            self.begin_midi_path(path, mode, ctx);
        } else if rynthvx::project_import::supports(&path) {
            self.begin_project_import(path, mode, ctx);
        } else {
            self.error = Some("PROJECT_UNSUPPORTED_FORMAT".into());
        }
    }

    pub(super) fn begin_midi_path(&mut self, path: PathBuf, mode: MidiImportMode, ctx: &Context) {
        let (tx, rx) = mpsc::channel();
        let source = path.clone();
        let repaint = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("midi-import".into())
            .spawn(move || {
                let _ = tx.send(crate::midi::load(&source));
                repaint.request_repaint();
            });
        let phase = match worker {
            Ok(_) => MidiImportPhase::Loading(rx),
            Err(error) if mode == MidiImportMode::NewProject => {
                self.error = Some(crate::lformat!("Could not start the MIDI reader thread: {error}"));
                return;
            }
            Err(error) => {
                MidiImportPhase::Failed(crate::lformat!("Could not start the MIDI reader thread: {error}"))
            }
        };
        if mode == MidiImportMode::NewProject {
            self.status = crate::i18n::t("Importing project...").into();
        }
        self.midi_import = Some(MidiImport {
            path,
            mode,
            phase,
            validation_error: None,
            cleanup_prompt: false,
            overlap_handling: None,
            remember_overlap_handling: false,
            split_voices: false,
            default_kind: if self.editor.current_track().is_instrument() {
                MidiTrackKind::Instrument
            } else {
                MidiTrackKind::Voice
            },
            revision: self.editor.revision,
        });
    }

    pub(super) fn poll_midi_import(&mut self) {
        let Some(import) = &mut self.midi_import else {
            return;
        };
        let MidiImportPhase::Loading(receiver) = &import.phase else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(crate::i18n::t("The MIDI reader thread stopped unexpectedly.").into())
            }
        };
        import.phase = match result {
            Ok(file) => {
                let selected = file
                    .tracks
                    .iter()
                    .map(|track| !track.notes.is_empty())
                    .collect();
                let kinds = vec![import.default_kind; file.tracks.len()];
                MidiImportPhase::Ready {
                    file,
                    selected,
                    kinds,
                }
            }
            Err(error) => MidiImportPhase::Failed(error),
        };
    }

    pub fn apply_midi_import(&mut self, import: &MidiImport) -> Result<(), String> {
        let MidiImportPhase::Ready {
            file,
            selected,
            kinds,
        } = &import.phase
        else {
            return Err(crate::i18n::t("MIDI reading has not finished.").into());
        };
        if import.mode == MidiImportMode::NewProject && self.editor.revision != import.revision {
            return Err(crate::i18n::t(
                "The current project changed during import and was preserved. Save it before reopening the file to import.",
            )
            .into());
        }
        let handling = if import.split_voices {
            OverlapHandling::SplitVoices
        } else {
            import.overlap_handling.unwrap_or(OverlapHandling::Manual)
        };
        let indices: Vec<_> = selected
            .iter()
            .enumerate()
            .filter_map(|(index, &selected)| selected.then_some(index))
            .collect();
        self.commit_lyric();
        self.editor.finish();
        let summary: crate::editor::ImportSummary = match import.mode {
            MidiImportMode::NewProject => {
                self.stop_midi_recording(false);
                self.scripts.stop();

                let (editor, summary) = Editor::from_midi(file, &indices, kinds, handling)?;
                self.synthesis.reset_project();
                self.rocoflex.clear();
                self.language_detection = Default::default();
                self.editor = editor;
                self.restore_transport_choices();
                self.preferences.remember_project(&import.path);
                self.path = Some(import.path.clone());
                self.audio_import = None;
                self.gesture = None;
                self.piano_anchor = crate::ui::piano::AnchorSelection::default();
                self.group_gesture = None;
                self.audio_drag = None;
                self.view_pan = ui::view_pan::ViewPan::default();
                self.rename = None;
                self.time_edit = None;
                self.bpm_edit = None;
                self.fill_lyrics = None;
                self.modify_dialog = None;
                summary
            }
            MidiImportMode::Tracks => self
                .editor
                .import_midi_tracks(file, &indices, kinds, handling)?,
        };
        self.piano_collapsed = false;
        self.view.arrangement_collapsed = false;
        if let Some(first) = self.editor.notes().first() {
            let offset = self
                .editor
                .active_ref()
                .map_or(0, |reference| reference.blick_offset);
            let start = beats(first.onset + offset).floor().max(0.0);
            self.view.piano.start = start;
            self.view.arrangement.start = start;
            self.view.top_pitch = (first.pitch + 9).clamp(12, 127) as f32;
        }
        self.status = crate::lformat!(
            "Imported {} notes into {} tracks",
            summary.notes,
            summary.tracks
        );
        if summary.split_tracks > 0 {
            self.status.push_str(&crate::lformat!(
                " · overlapping notes split into {} parts",
                summary.split_tracks
            ));
        }
        Ok(())
    }
}
