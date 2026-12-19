use super::MidiNote;
use crate::model::{QUARTER, TimeAxis};
mod onsets;

// Default MIDI import cleanup threshold is 88,200,000 blicks (one eighth of a beat).
pub const SHORT_SILENCE: i64 = QUARTER / 8;

pub fn needs_cleanup(notes: &[MidiNote]) -> bool {
    let mut ordered: Vec<_> = notes.iter().collect();
    ordered.sort_by_key(|note| (note.onset, note.pitch));
    let mut short_silences = 0;
    for pair in ordered.windows(2) {
        let Some(end) = pair[0].onset.checked_add(pair[0].duration) else {
            return true;
        };
        let gap = pair[1].onset - end;
        if gap < 0 {
            return true;
        }
        if (1..=SHORT_SILENCE).contains(&gap) {
            short_silences += 1;
        }
    }
    short_silences > notes.len() / 10
}

pub fn automatic(notes: &mut [MidiNote], time: &TimeAxis) {
    onsets::prepare(notes, time);
    let mut begin = 0;
    while begin < notes.len() {
        let start = notes[begin].onset;
        let end = begin + notes[begin..].partition_point(|note| note.onset == start);
        let Some(next_start) = notes.get(end).map(|note| note.onset) else {
            break;
        };
        for note in &mut notes[begin..end] {
            if next_start - note.onset.saturating_add(note.duration) <= SHORT_SILENCE {
                note.duration = next_start - start;
            }
        }
        begin = end;
    }
}
