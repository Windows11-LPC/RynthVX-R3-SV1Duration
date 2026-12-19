use super::SHORT_SILENCE;
use crate::{midi::MidiNote, model::TimeAxis};

// Keep at least two 5 ms synthesis frames when cleanup shortens an attack.
// Notes originally shorter than this retain their original duration.
const MINIMUM_ATTACK_SECONDS: f64 = 0.010;

pub(super) fn prepare(notes: &mut [MidiNote], time: &TimeAxis) {
    notes.sort_by_key(|note| (note.onset, note.duration, note.pitch));
    separate_graces(notes);
    notes.sort_by_key(|note| (note.onset, note.pitch));
    let mut groups = Vec::new();
    let mut begin = 0;
    while begin < notes.len() {
        let end = begin + notes[begin..].partition_point(|note| note.onset == notes[begin].onset);
        groups.push(begin..end);
        begin = end;
    }
    let mut next_start = None;
    for group in groups.into_iter().rev() {
        let original_start = notes[group.start].onset;
        let start = if let Some(next) = next_start {
            let minimum = notes[group.clone()]
                .iter()
                .map(|note| note.duration)
                .min()
                .unwrap();
            let attack = (next - time.position_at(time.seconds_at(next) - MINIMUM_ATTACK_SECONDS))
                .max(1)
                .min(minimum);
            original_start.min(next.saturating_sub(attack).max(0))
        } else {
            original_start
        };
        for note in &mut notes[group] {
            note.onset = start;
        }
        next_start = Some(start);
    }
}

fn separate_graces(notes: &mut [MidiNote]) {
    let mut begin = 0;
    while begin < notes.len() {
        let onset = notes[begin].onset;
        let end = begin + notes[begin..].partition_point(|note| note.onset == onset);
        let longest = notes[end - 1].duration;
        let grace_end = begin
            + notes[begin..end].partition_point(|note| {
                note.duration <= SHORT_SILENCE && note.duration <= longest / 4
            });
        // A brief attack overlapping a much longer note is a grace gesture.
        // Comparable durations are a chord and stay simultaneous for partitioning.
        let mut boundary = onset;
        for note in notes[begin..grace_end].iter_mut().rev() {
            note.onset = boundary.saturating_sub(note.duration).max(0);
            boundary = note.onset;
        }
        begin = end;
    }
}
