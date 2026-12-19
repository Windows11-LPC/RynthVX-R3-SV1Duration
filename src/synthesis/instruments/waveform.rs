use crate::synthesis::{audio::{ChannelLayout, RenderedAudio}, rendered::Waveform};
use std::sync::Arc;

pub(super) fn from_mixed(origin: i64, samples: Vec<f32>) -> Result<Option<Arc<Waveform>>, String> {
    let skip = origin.min(0).unsigned_abs().min(samples.len() as u64) as usize;
    if skip == samples.len() {
        return Ok(None);
    }
    let audio = RenderedAudio::new(48000, origin.max(0) as f64 / 48000.0, ChannelLayout::Mono,
        samples.into_iter().skip(skip).collect()).map_err(|error| error.to_string())?;
    Ok(Some(Arc::new(Waveform::new(&audio))))
}

pub(super) fn accumulate(frames: &[[f32; 4]], samples: &mut [f32]) {
    // Displays the signed source sum / sqrt(channel_count / 2).
    // Performance already applied 1/sqrt(players) and the +9 dB playback preamp.
    let normalization = 1.0 / (2.0 * 10f32.powf(0.450_000_02));
    for (frame, sample) in frames.iter().zip(samples) {
        *sample += frame.iter().sum::<f32>() * normalization;
    }
}
