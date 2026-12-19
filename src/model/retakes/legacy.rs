use super::{Extra, Take, TakeSet};
use serde_json::Value;

/// Retain the active legacy pair as modern Take 1.
/// Inactive legacy takes and their expression/liked values are not copied.
pub(super) fn import(extra: &Extra) -> Result<TakeSet, String> {
    let (pitch_id, pitch_seed) = active_seed(extra.get("pitchTakes"))?;
    let (timbre_id, timbre_seed) = active_seed(extra.get("timbreTakes"))?;
    let mut set = TakeSet::default();
    if pitch_id != 0 || timbre_id != 0 {
        set.takes.push(Take {
            id: 1,
            seed_duration: 0,
            seed_pitch: pitch_seed,
            seed_timbre: timbre_seed,
            liked: false,
        });
        set.active_take_id = 1;
    }
    Ok(set)
}

fn active_seed(value: Option<&Value>) -> Result<(u32, u32), String> {
    let Some(value) = value else { return Ok((0, 0)); };
    let invalid = || "Invalid legacy retake list".to_owned();
    let active = value.get("activeTakeId").and_then(Value::as_u64)
        .and_then(|id| u32::try_from(id).ok()).ok_or_else(invalid)?;
    let take = value.get("takes").and_then(Value::as_array)
        .and_then(|takes| takes.iter().find(|take| take.get("id").and_then(Value::as_u64) == Some(u64::from(active))))
        .ok_or_else(invalid)?;
    let seed = match take.get("seed") {
        None => active,
        Some(value) => value.as_u64().and_then(|seed| u32::try_from(seed).ok())
            .ok_or_else(invalid)?,
    };
    Ok((active, if seed == 0 { active } else { seed }))
}
