//! Route pitch controls to one voice and sample them on each note's
//! written-time clock before model conditioning.

use crate::model::{Group, Note, PitchControl, PitchCurve, QUARTER};
use serde_json::Value;

pub(super) fn apply(group: &Group, notes: &mut [Value]) -> Result<(), String> {
    if group.pitch_controls.is_empty() {
        return Ok(());
    }
    for control in &group.pitch_controls {
        let valid = match control {
            PitchControl::Curve(curve) => curve.valid(),
            PitchControl::Point(point) => point.valid(),
            PitchControl::Unsupported(_) => false,
        };
        if !valid {
            return Err("Invalid or unsupported instrument pitch control".into());
        }
    }
    let by_id: std::collections::BTreeMap<_, _> =
        group.notes.iter().map(|note| (note.id, note)).collect();
    let written: Vec<&Note> = notes
        .iter()
        .map(|input| {
            let id = input["id"]
                .as_u64()
                .ok_or("Instrument pitch note identity is absent")?;
            by_id
                .get(&id)
                .copied()
                .ok_or("Instrument pitch note is absent")
        })
        .collect::<Result<_, _>>()?;
    let rows = notes
        .iter()
        .map(|note| {
            let start = note["start"]
                .as_i64()
                .ok_or("Invalid instrument note clock")?;
            let length = note["length"]
                .as_i64()
                .filter(|length| *length > 0)
                .ok_or("Invalid instrument note length")?;
            let pitch = note["pitch"]
                .as_f64()
                .ok_or("Invalid instrument note pitch")?;
            let end = start.checked_add(length).ok_or("Instrument pitch clock overflow")?;
            Ok(super::VoiceNote {
                start: note["score_start"].as_f64().unwrap_or(start as f64 / 200.0),
                end: note["score_end"].as_f64().unwrap_or(end as f64 / 200.0),
                pitch,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let voices = super::polyphony::voices(&rows);
    let mut lengths = notes.iter().map(|note| note["length"].as_u64().unwrap() as usize).collect::<Vec<_>>();
    for voice in &voices {
        for pair in voice.windows(2) {
            if rows[pair[0]].end > rows[pair[1]].start {
                let next = notes[pair[1]]["start"].as_u64().unwrap();
                let current = notes[pair[0]]["start"].as_u64().unwrap();
                lengths[pair[0]] = lengths[pair[0]].min(next.saturating_sub(current) as usize);
            }
        }
    }
    let mut assignments = vec![0; notes.len()];
    for (voice, indices) in voices.iter().enumerate() {
        for &index in indices {
            assignments[index] = voice;
        }
    }
    let routes: Vec<_> = group
        .pitch_controls
        .iter()
        .map(|control| {
            if voices.len() == 1 {
                return 0;
            }
            let mut best = -1e30_f32;
            let mut selected = 0;
            for (index, note) in written.iter().enumerate() {
                let pitch = note.pitch as f32 + detune_cents(note) as f32 / 100.0;
                let score = score(control, note.onset, note.onset + note.duration, pitch);
                if score > best {
                    best = score;
                    selected = assignments[index];
                }
            }
            selected
        })
        .collect();
    for (index, (note, input)) in written.iter().zip(notes).enumerate() {
        let original_length = input["length"]
            .as_u64()
            .ok_or("Invalid instrument note length")? as usize;
        if original_length > 2_000_000 {
            return Err("Instrument pitch timeline is too large".into());
        }
        let base = f64::from(note.pitch) + detune(note);
        let length = lengths[index];
        let mut targets = vec![None; original_length + 200];
        if length == 0 {
            input["pitch_curve"] = serde_json::to_value(targets).map_err(|error| error.to_string())?;
            continue;
        }
        for (control, &voice) in group.pitch_controls.iter().zip(&routes) {
            if voice != assignments[index] {
                continue;
            }
            let PitchControl::Curve(curve) = control else {
                continue;
            };
            let (left, right) = curve
                .range()
                .ok_or("Invalid instrument pitch curve range")?;
            for (frame, target) in targets.iter_mut().take(length + 200).enumerate() {
                // Interpolate in written ticks within the note (truncating position),
                // even when tempo changes inside it.
                let position = (note.duration as f64 * ((frame as f64 - 100.0) / length as f64)
                    + note.onset as f64) as i64;
                if position >= left && position < right {
                    *target = Some((f64::from(sample(curve, position)) - base) as f32);
                }
            }
        }
        for (control, &voice) in group.pitch_controls.iter().zip(&routes) {
            if voice != assignments[index] {
                continue;
            }
            let PitchControl::Point(point) = control else {
                continue;
            };
            let frame = 100
                + (((point.pos - note.onset) as f64 / note.duration as f64) * length as f64).round()
                    as i64;
            if frame >= 0
                && let Some(target) = targets.get_mut(frame as usize)
            {
                // Isolated controls fill only frames not supplied by a curve.
                target.get_or_insert(
                    point.pitch as f32 - (note.pitch as f32 + detune_cents(note) as f32 / 100.0),
                );
            }
        }
        if targets.iter().any(Option::is_some) {
            input["pitch_curve"] =
                serde_json::to_value(targets).map_err(|error| error.to_string())?;
        }
    }
    // Reference pitch offset and track tuning are already present in input.pitch.
    // Keeping these targets relative preserves each ensemble player's spread.
    Ok(())
}

fn detune(note: &Note) -> f64 {
    detune_cents(note) / 100.0
}

fn detune_cents(note: &Note) -> f64 {
    note.extra
        .get("detune")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

/// Sums the negative distance of every written curve point rather than
/// choosing one nearby point or evaluating a fitted substitute.
fn score(control: &PitchControl, begin: i64, end: i64, pitch: f32) -> f32 {
    let distance = |position: i64, value: f32| {
        let time = if position < begin {
            begin - position
        } else if position > end {
            position - end
        } else {
            0
        };
        let time = time as f64 / (QUARTER as f64 / 32.0);
        let difference = f64::from(value - pitch);
        (difference * difference + time * time).sqrt() as f32
    };
    match control {
        PitchControl::Point(point) => -distance(point.pos, point.pitch as f32),
        PitchControl::Curve(curve) => {
            let mut result = 0.0_f32;
            for &(offset, value) in &curve.points {
                result -= distance(curve.pos + offset, value as f32 + curve.pitch as f32);
            }
            result
        }
        PitchControl::Unsupported(_) => f32::NEG_INFINITY,
    }
}

/// Evaluates linear `f32` interpolation of relative curve points, then adds the `f32` base.
fn sample(curve: &PitchCurve, position: i64) -> f32 {
    let position = position - curve.pos;
    let index = curve.points.partition_point(|point| point.0 < position);
    let relative = if index == 0 {
        curve.points[0].1 as f32
    } else if let Some(right) = curve.points.get(index) {
        let left = curve.points[index - 1];
        ((right.1 as f32 - left.1 as f32) * (position - left.0) as f32) / (right.0 - left.0) as f32
            + left.1 as f32
    } else {
        curve.points.last().expect("validated curve").1 as f32
    };
    relative + curve.pitch as f32
}
