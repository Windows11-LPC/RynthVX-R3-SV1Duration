use super::Waveform;
use crate::synthesis::audio::RenderedAudio;

pub struct PitchSignal {
    channels: Vec<Waveform>,
}

impl PitchSignal {
    pub fn new(audio: &RenderedAudio) -> Self {
        Self {
            channels: (0..audio.layout().channels())
                .map(|channel| Waveform::new_channel(audio, channel))
                .collect(),
        }
    }

    pub fn start_seconds(&self) -> f64 {
        self.channels[0].start_seconds()
    }
    pub fn end_seconds(&self) -> f64 {
        self.channels[0].end_seconds()
    }

    pub fn visible(&self, seconds: f64, gain: f32) -> bool {
        gain.is_finite()
            && gain > 0.0
            && self.channels.iter().any(|channel| {
                channel
                    .peak_range(
                        seconds - PITCH_WINDOW_SECONDS,
                        seconds + PITCH_WINDOW_SECONDS,
                    )
                    .is_some_and(|(minimum, maximum)| {
                        has_pitch_signal(minimum * gain, maximum * gain)
                    })
            })
    }
}

// Predictions in the model's silence context are finite but have no audible
// fundamental. Gate only their display; never change the synthesized pitch.
pub const PITCH_WINDOW_SECONDS: f64 = 0.015;
const MINIMUM_EXCURSION: f32 = 0.0002;

pub fn has_pitch_signal(minimum: f32, maximum: f32) -> bool {
    minimum.is_finite() && maximum.is_finite() && maximum - minimum >= MINIMUM_EXCURSION
}

