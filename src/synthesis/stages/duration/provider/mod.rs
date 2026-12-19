mod protocol;

use super::DurationResult;
use crate::synthesis::{
    duration_models, optional_modules,
    score::PreparedPhrase,
    voice::{PreparedTree, Result, VoiceError},
};

pub(crate) fn predict(
    tree: &PreparedTree,
    phrase: &PreparedPhrase,
    seeds: &[u32],
    consonant_duration: f32,
) -> Result<DurationResult> {
    if phrase.records.len() != seeds.len() || !consonant_duration.is_finite() {
        return Err(VoiceError::new("Invalid duration provider conditions"));
    }
    let request = protocol::request(tree, phrase, seeds, consonant_duration)?;
    let input = serde_json::to_vec(&request).map_err(|error| VoiceError::new(error.to_string()))?;
    let path = duration_models::module_path().map_err(VoiceError::new)?;
    let output = optional_modules::evaluate(&path, &input).map_err(VoiceError::new)?;
    let result: DurationResult = serde_json::from_slice(&output)
        .map_err(|error| VoiceError::new(format!("Invalid duration provider response: {error}")))?;
    let count: usize = phrase
        .records
        .iter()
        .map(|record| record.phones.len())
        .sum();
    if result.durations.len() != count
        || result.natural_frames.len() != count
        || result.prediction.phones.len() != count
        || result.prediction.scalars.len() != count
        || result.prediction.impulse_values.len() != count
        || result.prediction.impulse_positions.len() != count
        || result.prediction.scalars.iter().any(|v| !v.is_finite())
        || result
            .prediction
            .impulse_values
            .iter()
            .any(|v| !v.is_finite())
        || result
            .prediction
            .impulse_positions
            .iter()
            .any(|v| !v.is_finite())
    {
        return Err(VoiceError::new(
            "Duration provider response dimensions or values are invalid",
        ));
    }
    let mut index = 0;
    for (record_index, record) in phrase.records.iter().enumerate() {
        let (step, _) = record.timing()?;
        for phone_index in 0..record.phones.len() {
            let phone = &result.durations[index];
            if phone.record_index != record_index
                || phone.phone_index != phone_index
                || !phone.duration_seconds.is_finite()
                || phone.frames > i32::MAX as usize
                || (phone.duration_seconds - phone.frames as f64 * step).abs() > 1e-9
                || result.natural_frames[index] != phone.frames
            {
                return Err(VoiceError::new(
                    "Duration provider returned invalid phone allocation",
                ));
            }
            index += 1;
        }
    }
    Ok(result)
}
