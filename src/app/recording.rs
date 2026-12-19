use super::App;
use crate::{
    midi::recording::{Capture, Quantization},
    model::{EntityId, Note},
};
use std::time::Instant;

#[derive(Default)]
pub struct Recording {
    active: Option<Session>,
    pending: Option<Take>,
}

struct Session {
    instance: EntityId,
    track: EntityId,
    reference: Option<EntityId>,
    start: i64,
    end: i64,
    capture: Capture,
    quantization: Quantization,
    overwrite: bool,
}

struct Take {
    session: Session,
    notes: Vec<Note>,
}

impl Recording {
    pub fn active(&self) -> bool {
        self.active.is_some()
    }

    pub fn has_dialog(&self) -> bool {
        self.pending.is_some()
    }

    pub fn preview(&self, track: EntityId) -> impl Iterator<Item = (i64, i64, i32)> + '_ {
        self.active
            .iter()
            .filter(move |session| session.track == track)
            .flat_map(|session| session.capture.preview())
    }
}

impl App {
    pub fn toggle_midi_recording(&mut self) {
        if self.recording.active() {
            self.stop_midi_recording(true);
            self.editor.transport.pause();
            return;
        }
        if self.recording.has_dialog()
            || self.editor.is_editing()
            || self.editor.current_track().is_instrumental()
        {
            return;
        }
        let midi_input = self
            .preferences
            .active_midi_input(self.host.is_plugin())
            .to_owned();
        if let Err(error) = self.synthesis.set_midi_input(&midi_input) {
            self.error = Some(error);
            return;
        }
        let was_playing = self.editor.transport.playing;
        self.editor.transport.play();
        let start = self.editor.transport.position;
        let seconds = self.editor.project.time.seconds_at(start);
        self.synthesis.sync_transport(true, seconds, !was_playing);
        let started = Instant::now();
        if let Err(error) = self.synthesis.start_midi_recording() {
            if !was_playing {
                self.editor.transport.pause();
            }
            self.error = Some(error);
            return;
        }
        let loop_range = self.editor.transport.looping.then(|| {
            (
                self.editor.transport.loop_region.start(),
                self.editor.transport.loop_region.end(),
            )
        });
        self.recording.active = Some(Session {
            instance: self.editor.instance,
            track: self.editor.track,
            reference: self.editor.group_at(start),
            start,
            end: start,
            capture: Capture::new(self.editor.project.time.clone(), start, loop_range, started),
            quantization: self.preferences.recording_quantization,
            overwrite: self.preferences.recording_overwrite,
        });
        self.status = "Recording MIDI…".into();
    }

    pub fn poll_midi_recording(&mut self) {
        let events = self.synthesis.take_midi_events();
        let Some(session) = &mut self.recording.active else {
            return;
        };
        for event in events {
            session.capture.push(event);
        }
        if session.instance != self.editor.instance {
            self.synthesis.stop_midi_recording();
            self.recording.active = None;
            return;
        }
        if !self.editor.transport.playing {
            self.stop_midi_recording(true);
            return;
        }
        let position = self.editor.transport.position;
        session.capture.advance(position);
        session.end = session.end.max(position);
    }

    pub fn stop_midi_recording(&mut self, ask: bool) {
        self.synthesis.stop_midi_recording();
        if let Some(mut session) = self.recording.active.take() {
            for event in self.synthesis.take_midi_events() {
                session.capture.push(event);
            }
            if self.editor.transport.playing {
                let position = self
                    .synthesis
                    .playback_clock(true)
                    .map(|seconds| self.editor.project.time.position_at(seconds))
                    .unwrap_or(self.editor.transport.position);
                session.capture.advance(position);
                session.end = session.end.max(position);
            }
            let empty = Capture::new(
                self.editor.project.time.clone(),
                session.start,
                None,
                Instant::now(),
            );
            let notes = std::mem::replace(&mut session.capture, empty).finish();
            if !notes.is_empty() {
                let quantization = session.quantization;
                self.recording.pending = Some(Take { session, notes });
                if !ask || quantization != Quantization::Ask {
                    self.finish_midi_take(if quantization == Quantization::Ask {
                        Quantization::None
                    } else {
                        quantization
                    });
                }
            } else {
                self.status = "MIDI recording finished; no notes received.".into();
            }
        }
        if !ask && self.recording.pending.is_some() {
            self.finish_midi_take(Quantization::None);
        }
    }

    pub fn finish_midi_take(&mut self, quantization: Quantization) {
        let Some(take) = self.recording.pending.take() else {
            return;
        };
        let session = take.session;
        if session.instance != self.editor.instance {
            return;
        }
        let count = take.notes.len();
        if let Err(error) = self.editor.insert_recording(
            session.track,
            session.reference,
            session.start,
            session.end,
            take.notes,
            session.overwrite,
        ) {
            self.error = Some(error);
            return;
        }
        if let Err(error) = self.editor.quantize_recording(
            quantization,
            crate::model::ticks(self.view.step()),
            self.preferences.smart_quantization_simplicity,
        ) {
            self.error = Some(error);
        }
        crate::ui::lanes::parameter_deactivate(self);
        self.phoneme_focus = None;
        self.status = format!("Recorded {count} MIDI notes.");
    }
}
