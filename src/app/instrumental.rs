use super::App;
use crate::model::{AudioClip, EntityId};
use eframe::egui::Context;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, mpsc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const EXTENSIONS: &[&str] = &["wav", "mp3", "flac", "ogg", "aif", "aiff"];

pub(super) fn supports(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        EXTENSIONS.iter().any(|candidate| extension.eq_ignore_ascii_case(candidate))
    })
}

pub struct AudioImport {
    pub track: EntityId,
    path: PathBuf,
    onset: f64,
}

pub struct TempoDetection {
    instance: EntityId,
    track: EntityId,
    path: PathBuf,
    source_range: (f64, f64),
    rx: mpsc::Receiver<Result<rynthvx::audio_analysis::TempoAnalysis, String>>,
}

impl App {
    pub fn import_audio(&mut self, target: Option<EntityId>, ctx: &Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(crate::i18n::t("Import Instrumental"))
            .add_filter(crate::i18n::t("Audio File"), EXTENSIONS)
            .pick_file()
        else {
            return;
        };
        self.import_audio_path(target, path, ctx);
    }

    pub(super) fn import_audio_path(&mut self, target: Option<EntityId>, path: PathBuf, ctx: &Context) {
        if !supports(&path) {
            self.error = Some("PROJECT_UNSUPPORTED_FORMAT".into());
            return;
        }
        self.commit_lyric();
        self.editor.finish();
        let track = target.unwrap_or_else(|| self.editor.add_instrumental_track());
        self.begin_audio_import(track, path, ctx);
    }

    pub fn reload_audio(&mut self, track: EntityId, ctx: &Context) {
        if let Some(path) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track)
            .and_then(|t| t.audio_clip())
            .map(|c| c.path.clone())
        {
            self.begin_audio_import(track, path, ctx);
        }
    }

    fn begin_audio_import(&mut self, track: EntityId, path: PathBuf, ctx: &Context) {
        let onset = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track)
            .and_then(|t| t.audio_clip())
            .map_or(0.0, |c| c.onset_seconds);
        self.synthesis.instrumentals.begin_import(path.clone(), ctx);
        self.audio_import = Some(AudioImport { track, path, onset });
        self.status = crate::i18n::t("Importing instrumental audio...").into();
    }

    pub(super) fn poll_audio_import(&mut self, ctx: &Context) {
        let Some(import) = &self.audio_import else {
            return;
        };
        if !self
            .editor
            .project
            .tracks
            .iter()
            .any(|t| t.id == import.track && t.is_instrumental())
        {
            self.audio_import = None;
            self.synthesis.instrumentals.finish_import();
            self.status.clear();
            return;
        }
        if let Some(error) = self.synthesis.instrumentals.error(&import.path) {
            self.error = Some(error.to_owned());
            self.audio_import = None;
            self.synthesis.instrumentals.finish_import();
            self.status = crate::i18n::t("Failed to import instrumental audio").into();
            return;
        }
        let Some(asset) = self.synthesis.instrumentals.asset(&import.path) else {
            return;
        };

        if self.editor.is_editing() {
            return;
        }
        let duration = asset.audio.duration_seconds();
        let import = self.audio_import.take().unwrap();
        let track_id = import.track;
        self.editor.set_audio_clip(
            track_id,
            Some(AudioClip {
                path: import.path,
                onset_seconds: import.onset,
                duration_seconds: duration,
                trim_begin_seconds: None,
                trim_end_seconds: None,
                bpm: 0.0,
                alternative_bpms: Vec::new(),
                beat_locations: Vec::new(),
            }),
        );
        self.synthesis.instrumentals.finish_import();
        self.status = crate::i18n::t("Instrumental audio imported; drag the clip to move it").into();
        if self.preferences.auto_detect_tempo {
            self.detect_track_tempo(track_id, ctx);
        }
    }

    pub fn target_audio_track(&self) -> Option<EntityId> {
        let current = self.editor.current_track();
        if current.is_instrumental()
            && current
                .instrumental
                .as_ref()
                .and_then(|i| i.clip.as_ref())
                .is_some()
        {
            return Some(current.id);
        }
        self.editor
            .project
            .tracks
            .iter()
            .find(|t| {
                t.is_instrumental()
                    && t.instrumental
                        .as_ref()
                        .and_then(|i| i.clip.as_ref())
                        .is_some()
            })
            .map(|t| t.id)
    }

    pub fn detect_track_tempo(&mut self, track_id: EntityId, ctx: &Context) {
        let Some(clip) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track_id)
            .and_then(|t| t.instrumental.as_ref())
            .and_then(|i| i.clip.as_ref())
            .cloned()
        else {
            return;
        };
        let Some(asset) = self.synthesis.instrumentals.asset(&clip.path) else {
            self.synthesis.instrumentals.reconcile(&self.editor.project, ctx);
            self.status = crate::i18n::t("Audio is still loading, please try again shortly.").into();
            return;
        };
        let audio = asset.audio.clone();
        let (begin, end) = clip.window();
        let source_range = (begin - clip.onset_seconds, end - clip.onset_seconds);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let analysis = rynthvx::audio_analysis::tempo_file::analyze_audio(&audio, Some(source_range));
            let _ = tx.send(analysis);
            wake.request_repaint();
        });
        self.tempo_detection = Some(TempoDetection {
            instance: self.editor.instance,
            track: track_id,
            path: clip.path,
            source_range,
            rx,
        });
        self.status = crate::i18n::t("Detecting Tempo...").into();
    }

    pub fn poll_tempo_detection(&mut self) {
        if self.editor.is_editing() { return; }
        let Some(job) = &self.tempo_detection else {
            return;
        };
        let Ok(analysis) = job.rx.try_recv() else {
            return;
        };
        let track_id = job.track;
        let current = self.editor.project.tracks.iter().find(|track| track.id == track_id)
            .and_then(|track| track.audio_clip());
        let matches = self.editor.instance == job.instance && current.is_some_and(|clip| {
            let (begin, end) = clip.window();
            clip.path == job.path
                && (begin - clip.onset_seconds, end - clip.onset_seconds) == job.source_range
        });
        self.tempo_detection = None;
        if !matches { return; }
        let analysis = match analysis {
            Ok(analysis) => analysis,
            Err(error) => { self.error = Some(error); return; }
        };
        let bpm = analysis.bpm;
        if let Err(error) = self.editor.apply_audio_tempo(&[(track_id, analysis)]) {
            self.error = Some(error);
            return;
        }
        self.status = format!("{}: {:.2} BPM", crate::i18n::t("Detected tempo"), bpm);
    }

    pub fn select_detected_tempo(&mut self, track_id: EntityId, bpm_hint: f64) {
        if self.editor.is_editing() {
            return;
        }
        let Some(clip) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track_id)
            .and_then(|t| t.instrumental.as_ref())
            .and_then(|i| i.clip.as_ref())
            .cloned()
        else {
            return;
        };
        let (refined_bpm, beat_locations) =
            if let Some(asset) = self.synthesis.instrumentals.asset(&clip.path) {
                rynthvx::audio_analysis::track_beats_for_bpm(
                    &asset.audio,
                    bpm_hint,
                    0.0,
                )
            } else {
                (bpm_hint, clip.beat_locations)
            };
        self.editor.begin(crate::i18n::t("Select Tempo"));
        if let Some(target_clip) = self
            .editor
            .project
            .tracks
            .iter_mut()
            .find(|t| t.id == track_id)
            .and_then(|t| t.instrumental.as_mut())
            .and_then(|i| i.clip.as_mut())
        {
            target_clip.bpm = refined_bpm;
            target_clip.beat_locations = beat_locations;
        }
        self.editor.finish();
        self.status = format!("{}: {:.2} BPM", crate::i18n::t("Selected tempo"), refined_bpm);
    }

    pub fn apply_tempo_to_project(&mut self, bpm: f64) {
        match self.editor.set_tempo(0, bpm) {
            Ok(()) => {
                self.status = format!("{}: {:.2} BPM", crate::i18n::t("Applied tempo to project"), bpm);
            }
            Err(error) => {
                self.error = Some(error);
            }
        }
    }

    pub fn open_extract_notes(&mut self, track_id: EntityId, ctx: &Context) {
        let Some(track) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track_id)
        else {
            return;
        };
        let Some(_clip) = track.instrumental.as_ref().and_then(|i| i.clip.as_ref()) else {
            return;
        };
        self.synthesis.instrumentals.reconcile(&self.editor.project, ctx);
        self.extract_notes = Some(ExtractNotesState {
            track_id,
            track_name: track.name.clone(),
            options: rynthvx::audio_analysis::ExtractNotesOptions::default(),
            phase: ExtractNotesPhase::Ready,
            error: None,
            external: self.preferences.alignment.enabled
                && self.synthesis.library.settings.experiments.enabled,
            lyrics: String::new(),
            snap: true,
            cancel: Arc::default(),
        });
    }

    pub fn begin_extract_notes(&mut self, ctx: &Context) {
        let Some(mut state) = self.extract_notes.take() else {
            return;
        };
        let Some(clip) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == state.track_id)
            .and_then(|t| t.instrumental.as_ref())
            .and_then(|i| i.clip.as_ref())
            .cloned()
        else {
            return;
        };
        let Some(asset) = self.synthesis.instrumentals.asset(&clip.path) else {
            self.synthesis.instrumentals.reconcile(&self.editor.project, ctx);
            state.error = Some("Audio is still loading, please try again shortly.".into());
            self.extract_notes = Some(state);
            return;
        };
        let mut audio = (*asset.audio).clone();
        // Honor track clip timing so extracted notes align to project timeline
        if let Ok(shifted) = crate::synthesis::audio::RenderedAudio::new(
            audio.sample_rate(),
            clip.onset_seconds,
            audio.layout(),
            audio.samples().to_vec(),
        ) {
            audio = shifted;
        }
        let settings = self.preferences.alignment.clone();
        if state.external
            && !(settings.enabled && self.synthesis.library.settings.experiments.enabled)
        {
            state.error = Some("Enable TIFA + GAME in experimental settings.".into());
            self.extract_notes = Some(state);
            return;
        }
        let options = state.options.clone();
        let external = state.external.then(|| (state.lyrics.clone(), state.snap));
        let time = self.editor.project.time.clone();
        let origin = clip.onset_seconds;
        // A fresh flag per run, so a cancelled run cannot stop the next one.
        state.cancel = Arc::default();
        let cancel = Arc::clone(&state.cancel);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = match external {
                Some((lyrics, snap)) => rynthvx::audio_analysis::alignment::extract(
                    &settings,
                    &audio,
                    origin,
                    options.language,
                    &lyrics,
                    &time,
                    snap,
                    &cancel,
                ),
                None => rynthvx::audio_analysis::extract_notes_from_audio(&audio, &options),
            };
            let _ = tx.send(result);
            wake.request_repaint();
        });
        state.error = None;
        state.phase = ExtractNotesPhase::Running(rx);
        self.extract_notes = Some(state);
        self.status = crate::i18n::t("Extracting notes from audio...").into();
    }

    pub fn poll_extract_notes(&mut self) {
        let Some(mut state) = self.extract_notes.take() else {
            return;
        };
        let ExtractNotesPhase::Running(rx) = &state.phase else {
            self.extract_notes = Some(state);
            return;
        };
        // Leave a completed result in the channel until it can enter its own undo edit.
        if self.editor.is_editing() {
            self.extract_notes = Some(state);
            return;
        }
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                self.extract_notes = Some(state);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.phase = ExtractNotesPhase::Ready;
                state.error = Some("Note extraction thread stopped unexpectedly".into());
                self.extract_notes = Some(state);
                return;
            }
        };
        match result {
            Err(error) => {
                state.phase = ExtractNotesPhase::Ready;
                state.error = Some(error);
                self.extract_notes = Some(state);
            }
            Ok(score) => {
                let count = score.notes.len();
                self.editor.insert_extracted_notes(&score);
                self.status = crate::lformat!("Extracted {} notes", count);
            }
        }
    }
}

pub struct ExtractNotesState {
    pub track_id: EntityId,
    pub track_name: String,
    pub options: rynthvx::audio_analysis::ExtractNotesOptions,
    pub phase: ExtractNotesPhase,
    pub error: Option<String>,
    /// Transcribe with the experimental GAME and TIFA tools.
    pub external: bool,
    pub lyrics: String,
    pub snap: bool,
    cancel: Arc<AtomicBool>,
}

impl Drop for ExtractNotesState {
    // Closing the dialog stops any external transcription tool still running.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub enum ExtractNotesPhase {
    Ready,
    Running(mpsc::Receiver<Result<rynthvx::audio_analysis::ExtractedScore, String>>),
}
