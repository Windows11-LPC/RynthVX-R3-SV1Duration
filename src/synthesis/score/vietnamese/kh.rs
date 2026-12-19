use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::duration::DurationResult,
};
use std::collections::BTreeSet;

const CLOSURE_SECONDS: f64 = 0.015;

pub(super) fn apply(phrase: &PreparedPhrase, duration: &mut DurationResult) {
    let notes: BTreeSet<_> = phrase
        .provider_source
        .iter()
        .filter(|note| note.kh_onset)
        .filter_map(|note| note.source_note_id)
        .collect();
    if notes.is_empty() {
        return;
    }
    for index in 1..duration.durations.len().saturating_sub(1) {
        let closure = &duration.durations[index];
        let aspiration = &duration.durations[index + 1];
        let previous = &duration.durations[index - 1];
        if previous.record_index != closure.record_index
            || closure.record_index != aspiration.record_index
        {
            continue;
        }
        let record = closure.record_index;
        let stop = &phrase.records[record].phones[closure.phone_index];
        let fricative = &phrase.records[record].phones[aspiration.phone_index];
        if stop.token != "k" || fricative.token != "x" {
            continue;
        }
        let source = phrase.phone_sources[record][closure.phone_index];
        let next_source = phrase.phone_sources[record][aspiration.phone_index];
        if source.is_none_or(|source| !notes.contains(&source.note_id))
            || source.map(|source| source.note_id) != next_source.map(|source| source.note_id)
        {
            continue;
        }
        let manual = [previous, closure, aspiration].iter().any(|phone| {
            phrase.phone_sources[record][phone.phone_index]
                .and_then(|source| phrase.phoneme_controls.get(&source))
                .is_some_and(|control| control.onset_seconds.is_some())
        });
        if manual {
            continue;
        }
        let target = (CLOSURE_SECONDS / FRAME_SECONDS).round() as usize;
        let Some(moved) = closure
            .frames
            .checked_sub(target)
            .filter(|&frames| frames > 0)
        else {
            continue;
        };
        // Onsets are borrowed from the preceding record. Return the saved
        // closure time to its held sound or rest, keeping the note grid fixed.
        for (phone, frames) in [(index, target), (index - 1, previous.frames + moved)] {
            duration.durations[phone].frames = frames;
            duration.durations[phone].duration_seconds = frames as f64 * FRAME_SECONDS;
        }
    }
}
