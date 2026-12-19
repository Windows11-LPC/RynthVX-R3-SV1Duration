mod callback;
mod controls;
mod looping;
mod sampler;
mod effects;

use super::{AudioError, LiveAudio, PianoControl, PlaybackSource, RenderedAudio, output::{self, OutputSettings}};
use controls::{Controls, DeviceState};
use cpal::traits::StreamTrait;
pub(crate) use looping::LoopControl;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, SyncSender},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Clone)]
pub struct PlaybackControl {
    controls: Arc<Controls>,
}

impl PlaybackControl {
    pub fn pause(&self) {
        self.controls.playing.store(false, Ordering::Release);
        self.controls.buffering.store(false, Ordering::Release);
    }

    pub fn request(&self, playing: bool, seek: Option<f64>) -> Result<(), AudioError> {
        if !playing {

            self.pause();
        }
        if let Some(seconds) = seek {
            self.controls.seek(seconds)?;
        }
        if playing {
            self.controls.playing.store(true, Ordering::Release);
        }
        Ok(())
    }

    pub fn is_playing(&self) -> bool {
        self.controls.is_playing()
    }

    pub fn position_seconds(&self) -> f64 {
        self.controls.position_seconds()
    }

    pub fn buffering(&self) -> bool {
        self.is_playing() && self.controls.buffering.load(Ordering::Acquire)
    }
}

struct Session {
    audio: Mutex<Arc<PlaybackSource>>,
    audio_seq: AtomicU64,
    controls: Arc<Controls>,
}

#[allow(dead_code)]
enum Retired {
    Session(Arc<Session>),
    Source(Arc<PlaybackSource>),
    Block(Arc<super::live::LiveBlock>),
    Morph(Arc<super::source::MorphAudio>),
    EffectInput(Arc<dyn super::effects::VoiceInput>),
    EffectSource(super::effects::VoiceEffects),
    EffectProcessor(Box<crate::synthesis::effects::voice::VoiceProcessor>),
}

/// Self-contained stateful mixer usable by plugin processors outside CPAL threads.
pub(crate) struct PluginMixer {
    state: sampler::MixState,
    drop_tx: SyncSender<Retired>,
    drop_rx: Receiver<Retired>,
}

impl Default for PluginMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginMixer {
    pub fn new() -> Self {
        let (drop_tx, drop_rx) = mpsc::sync_channel(256);
        Self {
            state: sampler::MixState::default(),
            drop_tx,
            drop_rx,
        }
    }

    pub fn reset(&mut self) {
        self.state.reset_session(0, &self.drop_tx);
    }

    pub fn render_block(
        &mut self,
        source: &PlaybackSource,
        session_ptr: usize,
        start_sample: f64,
        step_48k: f64,
        gain_coeff: f32,
        frames: usize,
        isolate_aspiration: bool,
        per_track: bool,
        track_bus: impl Fn(u64) -> usize,
        buses: &mut [[f32; 2]],
        out_bus_frames: &mut [&mut [f32]],
    ) {
        self.state.reset_session(session_ptr, &self.drop_tx);
        let start_48k = start_sample.max(0.0).floor() as usize;
        let end_48k = (start_sample.max(0.0) + step_48k * frames as f64).ceil() as usize + 1;
        let mut sampler = sampler::MixSampler::new(
            source,
            &mut self.state,
            &self.drop_tx,
            start_48k,
            end_48k,
            gain_coeff,
        );
        let bus_pairs = out_bus_frames.len() / 2;
        if bus_pairs == 0 {
            return;
        }
        let active_buses = bus_pairs.min(buses.len());
        for frame in 0..frames {
            for b in &mut buses[..active_buses] {
                *b = [0.0; 2];
            }
            let pos = start_sample + step_48k * frame as f64;
            if pos >= 0.0 && pos < source.total_frames() as f64 {
                let _ = sampler.sample_routed(
                    pos,
                    isolate_aspiration,
                    per_track,
                    &track_bus,
                    &mut buses[..active_buses],
                );
            }
            for (bus_idx, pair) in buses[..active_buses].iter().enumerate() {
                let l_idx = bus_idx * 2;
                let r_idx = l_idx + 1;
                if frame < out_bus_frames[l_idx].len() {
                    out_bus_frames[l_idx][frame] += pair[0];
                }
                if frame < out_bus_frames[r_idx].len() {
                    out_bus_frames[r_idx][frame] += pair[1];
                }
            }
        }
    }

    /// Reclaims retired DSP processors and PCM blocks safely outside realtime audio callbacks.
    pub fn drain_retired(&self) {
        while self.drop_rx.try_recv().is_ok() {}
    }
}

type SharedSource = Mutex<Option<Arc<Session>>>;

pub struct Player {
    stream: Option<cpal::Stream>,
    source: Arc<SharedSource>,
    drop_tx: SyncSender<Retired>,
    drop_rx: Mutex<Receiver<Retired>>,
    state: Arc<DeviceState>,
    piano: PianoControl,
    looping: LoopControl,
    device: cpal::Device,
    config: cpal::StreamConfig,
    fallback_config: cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    gain: f32,
}

impl Player {
    pub(crate) fn new(
        settings: &OutputSettings,
        piano: PianoControl,
        looping: LoopControl,
    ) -> Result<Self, AudioError> {
        let device = output::device(settings)?;
        let supported = output::stream_config(&device, settings)?;
        let sample_format = supported.sample_format();
        // If the requested buffer size is refused, retry with the driver's own.
        let fallback_config = supported.config();
        let mut config = fallback_config;
        config.buffer_size = output::buffer_size(supported.buffer_size(), settings);
        if !output::supported_format(sample_format) {
            return Err(AudioError::Device(format!(
                "Unsupported output format {sample_format}"
            )));
        }
        if config.channels == 0 || !(1..=384_000).contains(&config.sample_rate) {
            return Err(AudioError::Device(
                "Invalid output configuration".into(),
            ));
        }
        let (drop_tx, drop_rx) = mpsc::sync_channel(128);
        Ok(Self {
            stream: None,
            source: Arc::new(Mutex::new(None)),
            drop_tx,
            drop_rx: Mutex::new(drop_rx),
            state: Arc::new(DeviceState::default()),
            piano,
            looping,
            device,
            config,
            fallback_config,
            sample_format,
            gain: settings.linear_gain(),
        })
    }

    pub fn output_format(&self) -> OutputFormat {
        OutputFormat {
            sample_rate: self.config.sample_rate,
            channels: self.config.channels,
        }
    }

    pub fn control(&self) -> Option<PlaybackControl> {
        self.source
            .lock()
            .ok()?
            .as_ref()
            .map(|session| PlaybackControl {
                controls: Arc::clone(&session.controls),
            })
    }

    pub fn piano_control(&self) -> PianoControl {
        self.piano.clone()
    }

    pub fn drain_retired(&self) {
        if let Ok(rx) = self.drop_rx.lock() {
            while rx.try_recv().is_ok() {}
        }
    }

    pub fn load(&mut self, audio: Arc<RenderedAudio>) -> Result<(), AudioError> {
        self.load_source(Arc::new(LiveAudio::from_rendered(&audio)?))
    }

    pub fn load_source(&mut self, audio: Arc<LiveAudio>) -> Result<(), AudioError> {
        self.load_project(Arc::new(PlaybackSource::new(
            vec![audio],
            Vec::new(),
            Vec::new(),
            0,
        )))
    }

    pub fn load_project(&mut self, audio: Arc<PlaybackSource>) -> Result<(), AudioError> {
        self.drain_retired();
        self.start_output()?;
        let controls = Arc::new(Controls::new(
            self.gain,
            audio.total_frames(),
            self.config.sample_rate,
            self.looping.clone(),
        )?);
        let session = Arc::new(Session {
            audio: Mutex::new(audio),
            audio_seq: AtomicU64::new(0),
            controls,
        });
        let previous = {
            let mut source = self
                .source
                .lock()
                .map_err(|_| AudioError::Device("Playback source lock poisoned".into()))?;
            source.replace(session)
        };

        drop(previous);
        Ok(())
    }

    /// Replaces the active `PlaybackSource` in place without pausing, seeking, or resetting playback position.
    pub fn update_project(&mut self, audio: Arc<PlaybackSource>) -> Result<(), AudioError> {
        self.drain_retired();
        let current = self
            .source
            .lock()
            .map_err(|_| AudioError::Device("Playback source lock poisoned".into()))?
            .as_ref()
            .map(Arc::clone);
        let Some(session) = current else {
            return self.load_project(audio);
        };
        session.controls.update_length(audio.total_frames())?;
        let previous = {
            let mut guard = session
                .audio
                .lock()
                .map_err(|_| AudioError::Device("Playback audio lock poisoned".into()))?;
            let old = std::mem::replace(&mut *guard, audio);
            session.audio_seq.fetch_add(1, Ordering::Release);
            old
        };
        drop(previous);
        Ok(())
    }

    fn build_stream(&self, config: cpal::StreamConfig) -> Result<cpal::Stream, cpal::Error> {
        match self.sample_format {
            cpal::SampleFormat::F32 => callback::build::<f32>(
                &self.device,
                config,
                self.source.clone(),
                self.state.clone(),
                self.piano.clone(),
                self.drop_tx.clone(),
            ),
            cpal::SampleFormat::I16 => callback::build::<i16>(
                &self.device,
                config,
                self.source.clone(),
                self.state.clone(),
                self.piano.clone(),
                self.drop_tx.clone(),
            ),
            cpal::SampleFormat::U16 => callback::build::<u16>(
                &self.device,
                config,
                self.source.clone(),
                self.state.clone(),
                self.piano.clone(),
                self.drop_tx.clone(),
            ),
            _ => unreachable!("Player::new validates sample formats"),
        }
    }

    pub fn start_output(&mut self) -> Result<(), AudioError> {
        if let Some(error) = self.state.error() {
            return Err(error);
        }
        if self.stream.is_some() {
            return Ok(());
        }
        let stream = match self.build_stream(self.config) {
            Ok(stream) => stream,
            Err(_) if self.config != self.fallback_config => {
                self.config = self.fallback_config;
                self.build_stream(self.config)
                    .map_err(|error| AudioError::Device(format!("Cannot create output stream: {error}")))?
            }
            Err(error) => {
                return Err(AudioError::Device(format!(
                    "Cannot create output stream: {error}"
                )));
            }
        };
        stream
            .play()
            .map_err(|error| AudioError::Device(format!("Cannot start output stream: {error}")))?;
        self.stream = Some(stream);
        Ok(())
    }

    pub fn play(&self) -> Result<(), AudioError> {
        if let Some(error) = self.error() {
            return Err(error);
        }
        self.control()
            .ok_or_else(|| AudioError::InvalidControl("No audio source has been loaded".into()))?
            .request(true, None)
    }

    pub fn pause(&self) {
        if let Some(control) = self.control() {
            control.pause();
        }
    }

    pub fn seek(&self, seconds: f64) -> Result<(), AudioError> {
        let control = self
            .control()
            .ok_or_else(|| AudioError::InvalidControl("No audio source has been loaded".into()))?;
        control.controls.seek(seconds)
    }

    pub fn set_gain(&mut self, gain: f32) -> Result<(), AudioError> {
        if !gain.is_finite() || !(0.0..=16.0).contains(&gain) {
            return Err(AudioError::InvalidControl(
                "Linear gain must be finite and in 0..=16".into(),
            ));
        }
        self.gain = gain;
        if let Some(control) = self.control() {
            control
                .controls
                .gain
                .store(gain.to_bits(), Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn is_playing(&self) -> bool {
        self.error().is_none() && self.control().is_some_and(|control| control.is_playing())
    }

    pub fn buffering(&self) -> bool {
        self.control().is_some_and(|control| {
            control.is_playing() && control.controls.buffering.load(Ordering::Acquire)
        })
    }

    pub fn position_seconds(&self) -> Option<f64> {
        self.control()
            .map(|control| control.controls.position_seconds())
    }

    pub fn error(&self) -> Option<AudioError> {
        self.state.error()
    }
    pub fn underruns(&self) -> u64 {
        self.state.underruns.load(Ordering::Relaxed)
    }

    pub fn clear(&mut self) {
        self.pause();
        let previous = self
            .source
            .lock()
            .ok()
            .and_then(|mut source| source.take());
        drop(previous);
        self.drain_retired();
    }
}
