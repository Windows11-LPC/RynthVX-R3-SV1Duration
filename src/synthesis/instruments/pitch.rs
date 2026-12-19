//! Instrument piano-roll ensemble pitch display aggregation.

#[derive(Clone)]
pub struct DisplayNote {
    pub start: usize,
    pub length: usize,
    pub compiled: f32,
    pub restored: f64,
}

#[derive(Clone, Copy)]
pub struct Sample {
    pub center: f32,
    pub lower: f32,
    pub upper: f32,
}

pub(crate) fn hz(midi: f32) -> f32 {
    if midi.is_finite() {
        (((f64::from(midi) - 69.0) / 12.0).exp2() * 440.0) as f32
    } else {
        0.0
    }
}

/// Samples one compiled voice, combining its players and overlapping note contexts.
/// Native visibility requires accumulated context weight >= 0.01, independently of PCM.
pub fn frame(
    notes: &[Vec<DisplayNote>],
    members: &[Vec<f32>],
    players: usize,
    voice: usize,
    frame: usize,
) -> Option<Sample> {
    let first = voice.checked_mul(players)?;
    let voice_notes = notes.get(first)?;
    let first_note = voice_notes.partition_point(|note| note.start + note.length + 100 <= frame);
    let mut center = 0.0_f32;
    let mut lower = 0.0_f32;
    let mut upper = 0.0_f32;
    let mut weight = 0.0_f32;
    for (index, note) in voice_notes.iter().enumerate().skip(first_note) {
        if note.start.saturating_sub(100) > frame {
            break;
        }
        let distance = if frame < note.start {
            frame as i64 - note.start as i64
        } else if frame >= note.start + note.length {
            (note.start + note.length) as i64 - frame as i64
        } else {
            0
        };
        let support = if distance < 0 {
            (distance as f32 * 0.5).exp()
        } else {
            1.0
        };
        let member_weight = support * (1.0 / players as f32);
        let mut note_weight = 0.0_f32;
        let mut note_center = 0.0_f32;
        let mut note_lower = f32::MAX;
        let mut note_upper = f32::MIN_POSITIVE;
        for member in first..first + players {
            let Some(metadata) = notes.get(member).and_then(|notes| notes.get(index)) else {
                continue;
            };
            let Some(&midi) = members.get(member).and_then(|values| values.get(frame)) else {
                continue;
            };
            if !midi.is_finite() {
                continue;
            }
            // Combine relative pitch offsets with each note's written double base.
            let value = (f64::from(midi - metadata.compiled) + metadata.restored) as f32;
            note_center += value * member_weight;
            note_lower = note_lower.min(value);
            note_upper = note_upper.max(value);
            note_weight += member_weight;
        }
        if note_weight >= 1e-6 {
            center += note_center;
            lower += note_lower * note_weight;
            upper += note_upper * note_weight;
            weight += note_weight;
        }
    }
    if weight < 0.01 {
        return None;
    }
    let normalize = 1.0 / (weight + 1e-5);
    Some(Sample {
        center: center * normalize,
        lower: lower * normalize,
        upper: upper * normalize,
    })
}

/// 10e2ae0 interpolates the MIDI display record only when both neighbors are valid.
pub fn sample(
    notes: &[Vec<DisplayNote>],
    members: &[Vec<f32>],
    players: usize,
    voice: usize,
    position: f64,
) -> Option<Sample> {
    if !position.is_finite() || position < 0.0 {
        return None;
    }
    let index = position.floor() as usize;
    let left = frame(notes, members, players, voice, index)?;
    let right = frame(notes, members, players, voice, index.checked_add(1)?)?;
    let fraction = (position - index as f64) as f32;
    let interpolate = |left, right| (right - left) * fraction + left;
    Some(Sample {
        center: interpolate(left.center, right.center),
        lower: interpolate(left.lower, right.lower),
        upper: interpolate(left.upper, right.upper),
    })
}
