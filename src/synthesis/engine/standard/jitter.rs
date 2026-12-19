//! STD jitter scales the original pronunciation's retained pitch contour.
//! Uses the legacy note control domain 0..2 with an unchanged source at 1.
//! It is independent of the authored pitch and vibrato envelopes.

use crate::synthesis::{
    plan::{GlobalBlick, OwnerInput},
    sv1_defaults::JITTER,
    voice::{Result, VoiceError},
};

struct NoteJitter {
    start_seconds: f64,
    amount: f64,
}

pub(super) struct JitterControls {
    notes: Vec<NoteJitter>,
}

impl JitterControls {
    pub(super) fn new(input: &OwnerInput) -> Result<Self> {
        let mut notes = Vec::new();
        for note in &input.notes {
            if note
                .attributes
                .get("muted")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            {
                continue;
            }
            let position = note
                .onset
                .0
                .checked_add(input.content_offset.0)
                .ok_or_else(|| VoiceError::new("STD jitter note position overflows"))?;
            let start_seconds = input.tempo.seconds_at(GlobalBlick(position));
            if !start_seconds.is_finite() {
                return Err(VoiceError::new("STD jitter note time must be finite"));
            }
            notes.push(NoteJitter {
                start_seconds,
                amount: crate::synthesis::sv1_defaults::note_jitter(
                    &note.attributes,
                    &note.extensions,
                )
                .map_err(VoiceError::new)?,
            });
        }
        notes.sort_by(|a, b| a.start_seconds.total_cmp(&b.start_seconds));
        Ok(Self { notes })
    }

    pub(super) fn sample(&self, seconds: f64) -> f64 {
        let after = self
            .notes
            .partition_point(|note| note.start_seconds <= seconds);
        // A note's consonant may precede its nominal onset. Extend the first
        // value into that leading context, and the final value through its tail.
        self.notes
            .get(after.saturating_sub(1))
            .map_or(JITTER.initial, |note| note.amount)
    }
}
