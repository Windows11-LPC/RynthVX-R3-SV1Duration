//! Per-note "dynamics" curve (note-relative automation offsetting the note dynamic).
//! Sampled once per 200 Hz frame and scaled by 0.25;
//! notes whose curve has fewer than two points contribute nothing.
use crate::model::{Automation, Note};
use serde_json::Value;

pub(super) fn frames(note: &Note, frames: usize) -> Vec<f32> {
    if frames > 120_000 { return Vec::new(); }
    let Some(curve) = note.extra.get("dynamics").cloned().and_then(|v: Value| serde_json::from_value::<Automation>(v).ok())
        .filter(|curve| curve.points.len() > 1 && curve.validate().is_ok())
    else {
        return Vec::new();
    };
    (0..frames)
        .map(|frame| {
            let offset = (frame as f64 / frames as f64 * note.duration as f64).round() as i64;
            curve.sample_handled(offset, 0.0) * 0.25
        })
        .collect()
}
