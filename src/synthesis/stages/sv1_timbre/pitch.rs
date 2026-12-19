use super::Contract;
use crate::synthesis::{
    stages::f0::PitchResult,
    voice::{Result, VoiceError},
};

pub(super) fn sample_log_hz(
    pitch: &PitchResult,
    acoustic_pitch: &[f32],
    frames: usize,
    frame_seconds: f32,
    contract: Contract,
) -> Result<Vec<f32>> {
    if pitch.pitch.is_empty()
        || pitch.pitch.iter().any(|value| !value.is_finite())
        || !pitch.frame_seconds.is_finite()
        || pitch.frame_seconds <= 0.0
    {
        return Err(VoiceError::new("Invalid DDS acoustic pitch timeline"));
    }
    let output = match contract {
        Contract::Compatible => {
            if acoustic_pitch.len() != frames || acoustic_pitch.iter().any(|p| !p.is_finite()) {
                return Err(VoiceError::new("Compatible acoustic pitch differs from its phone timeline"));
            }

            (0..frames)
                .map(|frame| {
                    let midi = acoustic_pitch[frame];
                    (((midi - 69.0) / 12.0).exp2() * 440.0).ln()
                })
                .collect::<Vec<_>>()
        }
        Contract::Native => native(&pitch.pitch, pitch.frame_seconds, frames, f64::from(frame_seconds)),
    };
    if output.iter().any(|value| !value.is_finite()) {
        return Err(VoiceError::new(
            "DDS acoustic pitch produced invalid log-Hz",
        ));
    }
    Ok(output)
}

pub(super) fn conditioning_log_hz<'a>(
    pitch: &PitchResult,
    acoustic_pitch: &[f32],
    synthesized: &'a [f32],
    frame_seconds: f32,
    contract: Contract,
) -> Result<std::borrow::Cow<'a, [f32]>> {
    if contract != Contract::Native || acoustic_pitch == pitch.pitch {
        return Ok(std::borrow::Cow::Borrowed(synthesized));
    }
    if acoustic_pitch.len() != pitch.pitch.len() || acoustic_pitch.iter().any(|pitch| !pitch.is_finite()) {
        return Err(VoiceError::new("SV1 tone-shift conditioning differs from the pitch clock"));
    }
    Ok(std::borrow::Cow::Owned(native(acoustic_pitch, pitch.frame_seconds, synthesized.len(), f64::from(frame_seconds))))
}

fn native(pitch: &[f32], pitch_step: f64, frames: usize, frame_seconds: f64) -> Vec<f32> {
    let hz: Vec<_> = pitch
        .iter()
        .map(|&midi| 440.0 * ((f64::from(midi) - 69.0) / 12.0).exp2())
        .collect();
    let mut right = 0;
    (0..frames)
        .map(|frame| {

            let time = frame as f64 * frame_seconds;
            while right < hz.len() && right as f64 * pitch_step < time {
                right += 1;
            }
            let (left, right) = if right == hz.len() {
                (hz.len() - 1, hz.len() - 1)
            } else {
                (right.saturating_sub(1), right)
            };
            let left_time = left as f64 * pitch_step;
            let span = (right - left) as f64 * pitch_step;
            let mut weight = ((time - left_time) / (span + 0.00001)).clamp(0.0, 1.0);
            if span > 0.05 {
                let exponential = (20.0 * weight - 10.0).exp();
                weight = exponential / (1.0 + exponential);
            }

            ((hz[left] * (1.0 - weight) + hz[right] * weight) as f32).ln()
        })
        .collect()
}
