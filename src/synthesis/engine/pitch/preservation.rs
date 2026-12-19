use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::synthesis::{
    score::PreparedPhrase,
    stages::f0::{frontend::frame_count, postprocess::NOTE_CONTEXT_FRAMES},
    voice::{Result, VoiceError},
};

#[derive(Clone, Debug)]
struct NoteCurve {
    body_frames: usize,
    offsets: Vec<f32>,
}

type NoteKey = (u64, u32, u32, u32, usize);

/// Model pitch before deviation, Vietnamese tones and growl. Each note retains
/// its own relative curve, including a 100-frame context on either side.
#[derive(Debug)]
pub(crate) struct NotePitchCache {
    pitch: Vec<f32>,
    curves: BTreeMap<NoteKey, NoteCurve>,
}

impl NotePitchCache {
    pub(crate) fn capture(phrase: &PreparedPhrase, pitch: &[f32]) -> Result<Self> {
        let boundaries = boundaries(phrase)?;
        if boundaries.last().copied() != Some(pitch.len())
            || pitch.is_empty()
            || pitch.iter().any(|value| !value.is_finite())
        {
            return Err(VoiceError::new(
                "Saved note pitch differs from the phrase clock",
            ));
        }
        let mut curves = BTreeMap::new();
        let keys = keys(phrase);
        for (index, note) in phrase.notes.iter().enumerate() {
            let Some(key) = keys[index] else { continue };
            let begin = boundaries[index];
            let count = boundaries[index + 1] - begin;
            let baseline = note.pitch + note.pitch_offset;
            let offsets = (0..count + 2 * NOTE_CONTEXT_FRAMES)
                .map(|offset| {
                    let frame = (begin as i64 + offset as i64 - NOTE_CONTEXT_FRAMES as i64)
                        .clamp(0, pitch.len() as i64 - 1) as usize;
                    pitch[frame] - baseline
                })
                .collect();
            curves.insert(
                key,
                NoteCurve {
                    body_frames: count,
                    offsets,
                },
            );
        }
        Ok(Self {
            pitch: pitch.to_vec(),
            curves,
        })
    }

    pub(crate) fn controls(
        &self,
        phrase: &PreparedPhrase,
        changed: &BTreeSet<u64>,
        explicit: Option<Vec<f32>>,
    ) -> Result<Vec<f32>> {
        let boundaries = boundaries(phrase)?;
        let total = *boundaries.last().unwrap();
        if total != self.pitch.len()
            || explicit
                .as_ref()
                .is_some_and(|values| values.len() != total)
        {
            return Err(VoiceError::new(
                "Saved pitch controls differ from the phrase clock",
            ));
        }
        let mut accumulated = vec![0.0; total];
        let mut weights = vec![0.0; total];
        let keys = keys(phrase);
        for (index, note) in phrase.notes.iter().enumerate() {
            let Some(key) = keys[index].filter(|key| !changed.contains(&key.0)) else {
                continue;
            };
            let Some(curve) = self.curves.get(&key) else {
                continue;
            };
            let begin = boundaries[index];
            let end = boundaries[index + 1];
            if curve.body_frames != end - begin || curve.body_frames == 0 {
                continue;
            }
            let baseline = note.pitch + note.pitch_offset;
            for frame in begin.saturating_sub(NOTE_CONTEXT_FRAMES)
                ..end.saturating_add(NOTE_CONTEXT_FRAMES).min(total)
            {
                let fraction = if frame < begin {
                    (frame + NOTE_CONTEXT_FRAMES - begin) as f32 / NOTE_CONTEXT_FRAMES as f32
                } else if frame >= end {
                    (end + NOTE_CONTEXT_FRAMES - frame) as f32 / NOTE_CONTEXT_FRAMES as f32
                } else {
                    1.0
                };
                let squared = fraction * fraction;
                let weight = squared * squared;
                let offset = frame + NOTE_CONTEXT_FRAMES - begin;
                accumulated[frame] += (curve.offsets[offset] + baseline) * weight;
                weights[frame] += weight;
            }
        }
        for (value, weight) in accumulated.iter_mut().zip(weights) {
            // Emit NaN when overlap weight is at most 1e-5;
            // those frames remain unconstrained inputs to the F0 sampler.
            *value = if weight > 0.000_01 {
                *value / weight
            } else {
                f32::NAN
            };
        }
        // Explicit pitch controls always take precedence over retained AI curves.
        if let Some(explicit) = explicit {
            for (value, control) in accumulated.iter_mut().zip(explicit) {
                if control.is_finite() {
                    *value = control;
                }
            }
        }
        Ok(accumulated)
    }

    /// Raw model pitch for the whole phrase.
    pub(crate) fn pitch(&self) -> &[f32] {
        &self.pitch
    }

    pub(crate) fn update(
        &self,
        phrase: &PreparedPhrase,
        changed: &BTreeSet<u64>,
        frames: Range<usize>,
        patch: &[f32],
    ) -> Result<Self> {
        if frames.start > frames.end || frames.end > self.pitch.len() || frames.len() != patch.len()
        {
            return Err(VoiceError::new(
                "Saved pitch patch is outside the phrase clock",
            ));
        }
        let mut pitch = self.pitch.clone();
        pitch[frames].copy_from_slice(patch);
        let mut next = Self::capture(phrase, &pitch)?;
        for (key, curve) in &mut next.curves {
            if !changed.contains(&key.0)
                && let Some(previous) = self.curves.get(key)
                && curve.body_frames == previous.body_frames
            {
                curve.clone_from(previous);
            }
        }
        Ok(next)
    }

    pub(crate) fn memory_bytes(&self) -> usize {
        self.pitch.capacity() * std::mem::size_of::<f32>()
            + self
                .curves
                .values()
                .map(|curve| {
                    std::mem::size_of::<(NoteKey, NoteCurve)>()
                        + curve.offsets.capacity() * std::mem::size_of::<f32>()
                })
                .sum::<usize>()
    }
}

fn keys(phrase: &PreparedPhrase) -> Vec<Option<NoteKey>> {
    let mut occurrences = BTreeMap::new();
    phrase
        .notes
        .iter()
        .zip(&phrase.source_note_ids)
        .map(|(note, source)| {
            let id = (*source)?;
            let part = (id, note.part_index, note.parts, note.kind);
            let occurrence = occurrences.entry(part).or_insert(0);
            let key = (id, note.part_index, note.parts, note.kind, *occurrence);
            *occurrence += 1;
            Some(key)
        })
        .collect()
}

fn boundaries(phrase: &PreparedPhrase) -> Result<Vec<usize>> {
    if phrase.notes.len() != phrase.source_note_ids.len() {
        return Err(VoiceError::new(
            "Saved note pitch lacks source correspondence",
        ));
    }
    let mut boundaries = vec![0_usize];
    for note in &phrase.notes {
        let end = boundaries
            .last()
            .unwrap()
            .checked_add(frame_count(note)?)
            .ok_or_else(|| VoiceError::new("Saved note pitch clock overflow"))?;
        boundaries.push(end);
    }
    Ok(boundaries)
}
