mod components;
mod format;
mod labels;
mod request;
mod sources;

pub use request::{ExportRequest, export_directory};

use super::{Runtime, events::WakeOnExit, mixer};
use std::{sync::mpsc, thread};

impl Runtime {
    pub fn export_ready(&self, revision: u64, audio: bool, effects: bool) -> bool {
        self.last_revision == Some(revision)
            && self.export.is_none()
            && self.project_error.is_none()
            && (!audio
                || (self.recording_error.is_none()
                    && self.morph_ready()
                    && (!effects || self.effects.ready())
                    && self.instruments.ready()
                    && self.recordings.pending.is_empty()))
            && self.pending_voices.is_empty()
            && (self.planner.plan().requests.keys().all(|id| {
                !self.routes.contains_key(&id.reference())
                    && !self.binding_errors.contains_key(&id.reference())
            }) || (self.voices.values().all(|voice| {
                !voice.waiting
                    && (voice.worker.is_none() || voice.ready)
                    && voice.stats.running == 0
                    && voice.stats.queued == 0
                    && voice.error.is_none()
            }) && self.stats.failed == 0))
            && (!self.export_owners.is_empty() || (audio && !self.recordings.layers.is_empty()))
    }

    pub fn export_project(&mut self, request: ExportRequest, revision: u64) {
        if !self.export_ready(revision, request.audio.is_some(), !request.bypass_effects) {
            self.export_result = Some(Err(
                "Wait for the current project synthesis to finish before exporting".into(),
            ));
            return;
        }
        let mut snapshot = match sources::ExportSources::snapshot(self, &request) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.export_result = Some(Err(error));
                return;
            }
        };
        let solo = self.solo_tracks.clone();
        let repaint = self.repaint.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.export_result = None;
        match thread::Builder::new()
            .name("audio-export".into())
            .spawn(move || {
                let _wake = WakeOnExit(repaint);
                let sender = tx;
                let result = (|| {

                    snapshot.render_instruments(&request)?;
                    let split = request.audio.as_ref().is_some_and(|audio| {
                        audio.components != format::ComponentExport::Combined
                    });
                    let components = if split {
                        Some(components::Components::prepare(&snapshot, &solo)?)
                    } else {
                        None
                    };
                    let owners = snapshot.owners;
                    let recordings = snapshot.recordings;
                    let mut sources = Vec::new();
                    for (path, track, part) in request.outputs {
                        let (output_owners, output_recordings) = if part == format::AudioPart::Combined {
                            (&owners, &recordings)
                        } else {
                            let source = components.as_ref()
                                .ok_or("Component export sources are missing")?
                                .sources(part);
                            (&source.owners, &source.recordings)
                        };
                        let audio = if let Some(track) = track {
                            let stems: Vec<_> = output_owners
                                .iter()
                                .filter(|owner| owner.controls.track_id == track)
                                .cloned()
                                .collect();
                            let backing: Vec<_> = output_recordings
                                .iter()
                                .filter(|layer| layer.track_id == track)
                                .cloned()
                                .collect();
                            mixer::mix_with_recordings(&stems, &solo, &backing)?
                        } else {
                            mixer::mix_with_recordings(output_owners, &solo, output_recordings)?
                        };
                        let audio = audio.ok_or_else(|| {
                            format!(
                                "{} has no audio to export; check whether the track is empty, muted, or excluded by solo",
                                path.display()
                            )
                        })?;
                        sources.push((path, track, audio));
                    }
                    let mut label_files = Vec::new();
                    for (path, track) in request.labels {
                        let duration = sources.iter().find(|(_, id, _)| *id == Some(track))
                            .or_else(|| sources.iter().find(|(_, id, _)| id.is_none()))
                            .map_or_else(|| labels::duration(track, &owners), |(_, _, audio)| audio.duration_seconds());
                        let text = labels::render(track, &owners, &solo, duration)
                            .map_err(|error| format!("{}: {error}", path.display()))?;
                        label_files.push((path, text));
                    }
                    let mut written = Vec::new();
                    for (path, _, audio) in sources {
                        let settings = request.audio.as_ref().ok_or("Audio output has no format settings")?;
                        settings.file_format.save(&path, &audio, settings.format, settings.converter.as_deref())
                            .map_err(|e| format!("{e} ({} files completed earlier)", written.len()))?;
                        written.push(path);
                    }
                    for (path, text) in label_files {
                        std::fs::write(&path, text)
                            .map_err(|error| format!("Could not write {}: {error} ({} files completed earlier)", path.display(), written.len()))?;
                        written.push(path);
                    }
                    Ok(written)
                })();
                let _ = sender.send(result);
            }) {
            Ok(_) => self.export = Some(rx),
            Err(error) => self.export_result = Some(Err(format!("Could not start audio export: {error}"))),
        }
    }
}
