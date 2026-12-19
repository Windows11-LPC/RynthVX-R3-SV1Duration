mod context;
mod effects;
mod control;
mod events;
mod export;
mod library;
mod metronome;
mod mixer;
mod output;
mod rendering_status;
mod playback;
mod recordings;
mod piano;
mod pitch_preview;
mod routing;
mod rocoflex;
mod transport;
mod visuals;
mod voices;
mod worker;
mod diagnostics;
#[cfg(feature="acoustic-diagnostic")]
pub use worker::scheduling_diagnostic;

use super::{
    plan::{OwnerId, Planner},
    render_cache::{CacheStats, PublishedOwner},
    rendered::VisualTimeline,
    settings::VoiceSelection,
    voice::VoiceInventory,
};
pub use context::{ContextImport, ContextImportDialog, ContextImportPhase, ContextImportSource};
pub use export::{ExportRequest, export_directory};
pub use library::VoiceLibrary;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

pub enum VoiceState {
    Unloaded,
    Loading,
    Loaded(Box<VoiceInventory>),
    Failed(String),
}

pub struct Runtime {
    pub instruments: super::instruments::Instruments,
    morphs: rocoflex::Morphs,
    effects: effects::Effects,
    pub library: VoiceLibrary,
    pub context_import: ContextImport,
    pub planner: Planner,
    pub stats: CacheStats,
    pub progress: Option<String>,
    pub error: Option<String>,
    pub failures: Vec<(OwnerId, String)>,
    pub export_result: Option<Result<Vec<PathBuf>, String>>,
    pub instrumentals: super::instrumental::AudioLibrary,
    pub recording_error: Option<String>,
    voices: BTreeMap<VoiceSelection, voices::VoiceSlot>,
    routes: BTreeMap<OwnerId, VoiceSelection>,
    binding_errors: BTreeMap<OwnerId, String>,
    pending_voices: BTreeSet<OwnerId>,
    project_error: Option<String>,
    recordings: mixer::RecordingMix,
    piano: Option<std::sync::Arc<super::audio::piano::score::PianoScore>>,
    track_gains: BTreeMap<u64, std::sync::Arc<super::audio::TrackGains>>,
    last_audio_generation: u64,
    metronome: metronome::MetronomeState,
    playback: playback::Playback,
    output: Option<super::audio::output::OutputSettings>,
    export_owners: Vec<PublishedOwner>,
    visuals: BTreeMap<OwnerId, VisualTimeline>,
    phonemes: BTreeMap<OwnerId, crate::synthesis::rendered::PhonemeSnapshot>,
    export: Option<Receiver<Result<Vec<PathBuf>, String>>>,
    last_revision: Option<u64>,
    last_time: Option<crate::model::TimeAxis>,
    request_serial: u64,
    desired_playing: bool,
    desired_seconds: f64,
    loop_range: Option<(f64, f64)>,
    demand_block: Option<u64>,
    solo_tracks: BTreeSet<u64>,
    repaint: eframe::egui::Context,
    render_wake: events::RenderWake,
    last_voice_polled: Option<VoiceSelection>,
    instruments_changed: bool,
    diagnostics: diagnostics::PipelineDiagnostics,
    plugin_host: Option<std::sync::Arc<crate::plugin::PluginHostBridge>>,
}

impl Runtime {
    pub fn new(repaint: eframe::egui::Context) -> Self {
        let library=VoiceLibrary::new(repaint.clone());
        let instruments=super::instruments::Instruments::deferred(library.settings.instruments.clone());
        Self {
            instruments,
            morphs: Default::default(),
            effects: Default::default(),
            library,
            context_import: ContextImport::default(),
            planner: Planner::default(),
            stats: CacheStats::default(),
            progress: None,
            error: None,
            failures: Vec::new(),
            export_result: None,
            instrumentals: super::instrumental::AudioLibrary::default(),
            recording_error: None,
            voices: BTreeMap::new(),
            routes: BTreeMap::new(),
            binding_errors: BTreeMap::new(),
            pending_voices: BTreeSet::new(),
            project_error: None,
            recordings: mixer::RecordingMix::default(),
            piano: None,
            track_gains: BTreeMap::new(),
            last_audio_generation: 0,
            metronome: metronome::MetronomeState::default(),
            playback: playback::Playback::new(repaint.clone()),
            output: None,
            export_owners: Vec::new(),
            visuals: BTreeMap::new(),
            phonemes: BTreeMap::new(),
            export: None,
            last_revision: None,
            last_time: None,
            request_serial: 0,
            desired_playing: false,
            desired_seconds: 0.0,
            loop_range: None,
            demand_block: None,
            solo_tracks: BTreeSet::new(),
            render_wake: events::RenderWake::new(repaint.clone()),
            last_voice_polled: None,
            instruments_changed: false,
            diagnostics: Default::default(),
            plugin_host: None,
            repaint,
        }
    }

    pub fn set_plugin_host(&mut self, host: std::sync::Arc<crate::plugin::PluginHostBridge>) {
        self.playback.set_plugin_host(std::sync::Arc::clone(&host));
        if host.is_plugin() {
            self.plugin_host = Some(host);
        }
    }

    pub fn poll(&mut self) {
        if let Some(host) = &self.plugin_host {
            host.audio.drain_retired();
        }
        let playhead = self.playback_clock(self.desired_playing).unwrap_or(self.desired_seconds);
        if self.instruments.poll(&self.repaint, (playhead * 48000.) as i64){self.instruments_changed=true;}
        self.render_wake.begin_poll();
        self.instrumentals.poll();
        self.poll_library();
        self.poll_context_import();
        self.poll_voices();
        self.update_morphs();
        self.update_effects();
        self.update_pipeline_diagnostics();
        if let Some(rx) = &self.export {
            match rx.try_recv() {
                Ok(result) => {
                    self.export_result = Some(result);
                    self.export = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.export_result = Some(Err("The audio export thread stopped unexpectedly.".into()));
                    self.export = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    pub fn voice_state(&self, key: &VoiceSelection) -> &VoiceState {
        self.voices
            .get(key)
            .map_or(&VoiceState::Unloaded, |v| &v.state)
    }
    pub fn inventory(&self, key: &VoiceSelection) -> Option<&VoiceInventory> {
        match self.voice_state(key) {
            VoiceState::Loaded(v) => Some(v),
            _ => None,
        }
    }
    pub fn voice_error(&self, key: &VoiceSelection) -> Option<&str> {
        self.voices.get(key).and_then(|v| match &v.state {
            VoiceState::Failed(error) => Some(error.as_str()),
            _ => v.error.as_deref(),
        })
    }
    pub fn load_elapsed(&self, key: &VoiceSelection) -> Option<Duration> {
        self.voices.get(key).and_then(|v| v.elapsed)
    }
    pub fn reload_voice(&mut self, key: &VoiceSelection) {
        if let Some(voice) = self.voices.remove(key) {
            self.morphs.forget_voice(voice.plan.requests.keys().copied());
            self.effects.forget_sources(voice.plan.requests.keys().copied());
        }
        self.last_revision = None;
        self.last_time = None;
        self.export_owners
            .retain(|owner| self.routes.get(&owner.owner.reference()) != Some(key));
        self.morphs.dirty = true;
        self.update_morphs();
        self.refresh_playback();
    }
    pub fn reset_project(&mut self) {
        self.last_revision = None;
        self.last_time = None;
        self.last_audio_generation = 0;
        self.instruments.reset();
        self.morphs.reset();
        self.effects=Default::default();
        self.audition_key(None);
        self.clear_voices();
        self.instrumentals = super::instrumental::AudioLibrary::default();
        self.recordings = mixer::RecordingMix::default();
        self.piano = None;
        self.track_gains.clear();
        self.recording_error = None;
        self.planner.reset();
        self.routes.clear();
        self.binding_errors.clear();
        self.pending_voices.clear();
        self.project_error = None;
        self.solo_tracks.clear();
        self.visuals.clear();
        self.phonemes.clear();
        self.desired_playing = false;
        self.desired_seconds = 0.0;
        self.loop_range = None;
        let _ = self.playback.set_loop_range(None);
        self.playback.clear();
    }
    pub fn retry(&mut self) {
        self.morphs.retry();
        self.effects.retry();
        let mut reload = Vec::new();
        for (key, voice) in &mut self.voices {
            if let Some(worker) = voice.worker.as_ref().filter(|_| voice.ready) {
                voice.error = None;
                voice.waiting = worker.send(worker::Command::Retry);
            } else {
                reload.push(key.clone());
            }
        }
        for key in reload {
            self.reload_voice(&key);
        }
        self.last_revision = None;
        self.aggregate_voices();
    }
    pub fn playback_error(&self) -> Option<String> {
        self.recording_error
            .clone()
            .or_else(|| self.playback.snapshot().error)
    }
    pub fn project_error(&self) -> Option<&str> {
        self.project_error.as_deref()
    }
    pub fn audition_key(&self, note: Option<u8>) {
        self.playback.audition_key(note);
    }
    /// The key held on the connected MIDI keyboard, for lighting the piano roll keys.
    pub fn midi_note(&self) -> Option<u8> {
        self.playback.midi_note()
    }

    pub fn midi_notes(&self) -> [u64; 2] {
        self.playback.midi_notes()
    }
    pub fn is_loading(&self) -> bool {
        self.voices
            .values()
            .any(|v| matches!(v.state, VoiceState::Loading))
    }
    pub fn is_busy(&self) -> bool {
        self.effects.busy() || self.instruments.busy() || self.library.is_scanning()
            || self.export.is_some()
            || self.morphs.busy()
            || self.voices.values().any(|v| {
                v.waiting
                    || (v.worker.is_some() && !v.ready)
                    || v.stats.running > 0
                    || v.stats.queued > 0
            })
    }
    pub fn has_audio(&self) -> bool {
        self.voices.values().any(|v| v.audio.is_some()) || !self.recordings.layers.is_empty() || self.piano.is_some()
    }
    pub fn is_synthesizing(&self) -> bool {
        self.effects.busy()
            || self.instruments.busy()
            || self.voices.values().any(|voice| {
                voice.ready && (voice.stats.running > 0 || voice.stats.queued > 0)
            })
    }
    pub fn visuals(&self, owner: OwnerId) -> impl Iterator<Item = &VisualTimeline> {
        self.visuals.range(owner.reference()..=owner.reference().section(u64::MAX)).map(|(_, visuals)| visuals)
    }
    pub fn phonemes(&self, owner: OwnerId) -> impl Iterator<Item = &crate::synthesis::rendered::PhonemeSnapshot> {
        self.phonemes.range(owner.reference()..=owner.reference().section(u64::MAX)).map(|(_, phones)| phones)
    }
    pub fn is_exporting(&self) -> bool {
        self.export.is_some()
    }
    pub fn audio_duration(&self) -> Option<f64> {
        let seconds = self
            .voices
            .values()
            .filter_map(|v| v.audio.as_ref())
            .map(|a| a.duration_seconds())
            .fold(self.recordings.end.max(self.piano.as_ref().map_or(0, |piano| piano.end_frame())) as f64 / 48_000.0, f64::max);
        (seconds > 0.0).then_some(seconds)
    }
    pub fn failure_status(&self) -> Option<&'static str> {
        if self.recording_error.is_some() {
            Some("Instrumental mixing failed · see Render panel")
        } else if !self.instruments.errors.is_empty() {
            Some("Instrument rendering failed")
        } else if self.error.is_some() || self.stats.failed > 0
            || self.project_error.is_some() || !self.binding_errors.is_empty()
            || !self.failures.is_empty()
        {
            Some("Voice synthesis failed · see Render panel")
        } else {
            None
        }
    }

    pub fn status(&self) -> &'static str {
        if let Some(failure) = self.failure_status() {
            failure
        } else if self.instruments.busy(){
            "Rendering Instrument"
        } else if !self.recordings.pending.is_empty() {
            "Instrumental audio not ready · see instrumental track"
        } else if self.library.is_scanning() {
            "Scanning voice directories"
        } else if self.is_loading() {
            "Loading voice"
        } else if self.voices.values().any(|voice| voice.context_required) {
            "This voice requires imported model context"
        } else if self.desired_playing && self.playback.snapshot().buffering {
            "Preparing audio near the playback position"
        } else if self.stats.running > 0 || self.stats.queued > 0 {
            "Synthesizing voice"
        } else if self.has_audio() {
            "Audio ready"
        } else if self.voices.values().any(|v| v.ready) {
            "Waiting for notes"
        } else if self
            .voices
            .values()
            .any(|v| matches!(v.state, VoiceState::Loaded(_)))
        {
            "Preparing synthesis"
        } else {
            "The track has no voice selected"
        }
    }
}
