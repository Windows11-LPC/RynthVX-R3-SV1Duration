pub(crate) mod conversion;
pub(crate) mod effects;
mod export;
pub mod live;
pub mod metronome;
pub mod output;
pub(crate) mod piano;
mod playback;
mod source;
mod mixing;
mod wav;

pub use live::LiveAudio;
pub use export::AudioFileFormat;
pub use piano::PianoControl;
pub(crate) use playback::{LoopControl, PluginMixer};
pub use playback::{OutputFormat, PlaybackControl, Player};
pub use source::{AudioLayer, PlaybackSource};
pub(crate) use source::MorphLayer;
pub(crate) use mixing::{OutputGains, TrackGains};
pub use wav::{WaveFormat, save_wav, save_wav_as};

use std::{fmt, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelLayout {
    Mono,
    Stereo,
}

impl ChannelLayout {
    pub fn channels(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderedAudio {
    sample_rate: u32,
    start_seconds: f64,
    layout: ChannelLayout,
    samples: Arc<[f32]>,
    components: Option<ComponentSamples>,
}

#[derive(Clone, Debug)]
struct ComponentSamples { primary: Arc<[f32]>, aspiration: Arc<[f32]>, offset: usize }

impl RenderedAudio {
    pub fn new(
        sample_rate: u32,
        start_seconds: f64,
        layout: ChannelLayout,
        samples: Vec<f32>,
    ) -> Result<Self, AudioError> {
        if !(1..=384_000).contains(&sample_rate) {
            return Err(AudioError::InvalidPcm(
                "Sample rate must be 1..=384000 Hz".into(),
            ));
        }
        if !start_seconds.is_finite() || start_seconds < 0.0 {
            return Err(AudioError::InvalidPcm(
                "PCM start must be finite and nonnegative".into(),
            ));
        }
        if samples.is_empty() || !samples.len().is_multiple_of(layout.channels()) {
            return Err(AudioError::InvalidPcm(
                "PCM must contain complete, nonempty interleaved frames".into(),
            ));
        }
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err(AudioError::InvalidPcm(
                "Rendered PCM contains a nonfinite sample".into(),
            ));
        }
        let frames = samples.len() / layout.channels();
        if !(start_seconds + frames as f64 / f64::from(sample_rate)).is_finite() {
            return Err(AudioError::InvalidPcm("PCM end time is not finite".into()));
        }
        Ok(Self {
            sample_rate,
            start_seconds,
            layout,
            samples: samples.into(),
            components: None,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn start_seconds(&self) -> f64 {
        self.start_seconds
    }
    pub fn end_seconds(&self) -> f64 {
        self.start_seconds + self.duration_seconds()
    }
    pub fn layout(&self) -> ChannelLayout {
        self.layout
    }
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }
    pub fn frames(&self) -> usize {
        self.samples.len() / self.layout.channels()
    }
    pub fn duration_seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.sample_rate)
    }

    pub(crate) fn with_components(mut self, primary:Arc<[f32]>, aspiration:Arc<[f32]>, offset:usize) -> Result<Self,AudioError> {
        if primary.len()!=aspiration.len() || !primary.len().is_multiple_of(self.layout.channels())
            || offset.checked_add(self.frames()).and_then(|end| end.checked_mul(self.layout.channels())).is_none_or(|end|end>primary.len()) {
            return Err(AudioError::InvalidPcm("Invalid primary/aspiration slice".into()));
        }
        self.components=Some(ComponentSamples {primary,aspiration,offset});Ok(self)
    }

    pub(crate) fn components_parts(&self) -> Option<(&[f32], &[f32], usize)> {
        self.components
            .as_ref()
            .map(|c| (c.primary.as_ref(), c.aspiration.as_ref(), c.offset))
    }

    pub(crate) fn voice_sample(&self, frame:usize)->[[f32;2];2] {
        let channels = self.layout.channels();
        if let Some(c)=&self.components {
            let first = (c.offset + frame) * channels;
            [[c.primary[first], c.primary[first + channels - 1]],
             [c.aspiration[first], c.aspiration[first + channels - 1]]]
        } else {
            let first = frame * channels;
            [[self.samples[first], self.samples[first + channels - 1]], [0.0; 2]]
        }
    }
}

#[derive(Debug)]
pub enum AudioError {
    InvalidPcm(String),
    InvalidControl(String),
    Wave(String),
    Device(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, detail) = match self {
            Self::InvalidPcm(detail) => ("Invalid PCM", detail),
            Self::InvalidControl(detail) => ("Invalid playback control", detail),
            Self::Wave(detail) => ("WAV export", detail),
            Self::Device(detail) => ("Audio output device", detail),
        };
        write!(f, "{kind}: {detail}")
    }
}

impl std::error::Error for AudioError {}
