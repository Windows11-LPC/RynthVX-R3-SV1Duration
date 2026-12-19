use super::cache::{self, RATE, RELEASE};
use crate::synthesis::audio::{ChannelLayout, TrackGains};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) struct PianoNote {
    pub pitch: u8,
    pub start: usize,
    pub end: usize,
    pub gains: Arc<TrackGains>,
}

pub(crate) struct PianoScore {
    notes: Vec<PianoNote>,
    blocks: BTreeMap<usize, Vec<usize>>,
    end: usize,
}

impl PianoScore {
    pub fn new(notes: Vec<PianoNote>) -> Result<Self, String> {
        cache::warm(notes.iter().map(|note| note.pitch))?;
        let mut score = Self {
            notes,
            blocks: BTreeMap::new(),
            end: 0,
        };
        for (index, note) in score.notes.iter().enumerate() {
            let end = note.end.saturating_add(RELEASE);
            for block in note.start / RATE..end.div_ceil(RATE) {
                score.blocks.entry(block).or_default().push(index);
            }
            score.end = score.end.max(end);
        }
        Ok(score)
    }

    pub fn end_frame(&self) -> usize {
        self.end
    }

    pub fn sample(&self, position: f64) -> Option<[f32; 2]> {
        let mut output = [0.0; 2];
        let frame = position as usize;
        if let Some(notes) = self.blocks.get(&(frame / RATE)) {
            for &index in notes {
                let note = &self.notes[index];
                if frame < note.start || frame >= note.end.saturating_add(RELEASE) {
                    continue;
                }
                let gains = note.gains.get(ChannelLayout::Mono);
                if gains == [0.0; 2] {
                    continue;
                }
                let local = position - note.start as f64;
                let samples = cache::get(note.pitch)?;
                let first = local as usize;
                let Some(&a) = samples.get(first) else {
                    continue;
                };
                let b = samples.get(first + 1).copied().unwrap_or(0.0);
                let release = (position - note.end as f64).max(0.0) as f32;
                let envelope = (-6.907_755 * release / RELEASE as f32).exp();
                let sample = (a + (b - a) * local.fract() as f32) * envelope;
                output[0] += sample * gains[0];
                output[1] += sample * gains[1];
            }
        }
        Some(output)
    }
}
