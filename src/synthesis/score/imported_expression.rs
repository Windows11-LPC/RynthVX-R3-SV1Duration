use crate::synthesis::{plan::NoteInput, voice::{Result, VoiceError}};
use serde_json::{Map, Value};

/// Imports R2 strength multipliers as R3 offsets (`value - 1`).
/// This runs only for an R3 voice; native R2 keeps its original multipliers.
pub(super) fn prepare(note: &mut NoteInput) -> Result<()> {
    let Some(value) = note.attributes.get("strength") else { return Ok(()); };
    let strengths = value.as_array().ok_or_else(|| VoiceError::new("Invalid legacy phoneme strengths"))?;
    let strengths = strengths.iter().map(|value| {
        if value.is_null() { return Ok(None); }
        value.as_f64().filter(|value| (*value as f32).is_finite() && *value >= 0.0)
            .map(|value| Some((value as f32 - 1.0) as f64))
            .ok_or_else(|| VoiceError::new("Invalid legacy phoneme strength"))
    }).collect::<Result<Vec<_>>>()?;
    let rows = note.attributes.entry("phonemes".into())
        .or_insert_with(|| Value::Array(Vec::new())).as_array_mut()
        .ok_or_else(|| VoiceError::new("Phoneme attributes must be an array"))?;
    rows.resize_with(rows.len().max(strengths.len()), || Value::Object(Map::new()));
    for (row, strength) in rows.iter_mut().zip(strengths) {
        let row = row.as_object_mut().ok_or_else(|| VoiceError::new("Phoneme attributes must be objects"))?;
        if let Some(strength) = strength {
            row.entry("strength").or_insert(Value::from(strength));
        }
    }
    Ok(())
}
