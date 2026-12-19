//! Onset timing the duration model gets wrong for Vietnamese. It gives v the
//! length of a stop, so v sounds like b; it gives a /w/ medial the length of
//! a full consonant, so "đoàn" sounds like "dwan"; and it holds the glottal
//! closure of a vowel-initial syllable like a pause. Each onset keeps the vowel's start fixed
//! and trades time with the syllable before it.
use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase, ScoreNote},
    stages::duration::DurationResult,
};
use std::collections::BTreeSet;

const GLOTTAL_TOKEN: &str = "cl";
const V_TOKEN: &str = "ARP_v";
const MEDIAL_TOKEN: &str = "w";
/// A glottal closure longer than this is heard as a pause.
const GLOTTAL_SECONDS: f64 = 0.06;
/// A v shorter than this is heard as a stop.
const V_SECONDS: f64 = 0.10;
/// A medial /w/ longer than this rounds the start of the vowel.
const MEDIAL_SECONDS: f64 = 0.04;

pub(super) fn apply(phrase: &PreparedPhrase, duration: &mut DurationResult) {
    let flagged = |flag: fn(&ScoreNote) -> bool| -> BTreeSet<u64> {
        phrase.provider_source.iter().filter(|note| flag(note)).filter_map(|note| note.source_note_id).collect()
    };
    let glottal_notes = flagged(|note| note.glottal_onset);
    let v_notes = flagged(|note| note.v_onset);
    let medial_notes = flagged(|note| note.rounded_medial);
    if glottal_notes.is_empty() && v_notes.is_empty() && medial_notes.is_empty() {
        return;
    }
    for index in 1..duration.durations.len() {
        let Some(start) = syllable_start(phrase, duration, index) else { continue };
        let note = note_id(phrase, duration, index);
        let token = token(phrase, duration, index);
        let first = |notes: &BTreeSet<u64>, onset: &str| {
            token == onset && start == index && note.is_some_and(|id| notes.contains(&id))
        };
        let target = if first(&glottal_notes, GLOTTAL_TOKEN) {
            GLOTTAL_SECONDS
        } else if first(&v_notes, V_TOKEN) {
            V_SECONDS
        } else if token == MEDIAL_TOKEN && note.is_some_and(|id| medial_notes.contains(&id)) {
            MEDIAL_SECONDS
        } else {
            continue;
        };
        if manual(phrase, duration, start - 1..=index) {
            continue;
        }
        let target = (target / FRAME_SECONDS).round() as usize;
        let frames = duration.durations[index].frames;
        if frames < target {
            let taken = super::borrow::take(duration, start, target - frames);
            super::borrow::set(duration, index, frames + taken);
        } else {
            let preceding = duration.durations[start - 1].frames;
            super::borrow::set(duration, index, target);
            super::borrow::set(duration, start - 1, preceding + frames - target);
        }
    }
}

/// The first phone of the syllable that sings `index`, when a sound of the
/// same record comes before that syllable.
fn syllable_start(phrase: &PreparedPhrase, duration: &DurationResult, index: usize) -> Option<usize> {
    let note = note_id(phrase, duration, index)?;
    let record = duration.durations[index].record_index;
    let mut start = index;
    while start > 0
        && duration.durations[start - 1].record_index == record
        && note_id(phrase, duration, start - 1) == Some(note)
    {
        start -= 1;
    }
    (start > 0 && duration.durations[start - 1].record_index == record).then_some(start)
}

fn note_id(phrase: &PreparedPhrase, duration: &DurationResult, index: usize) -> Option<u64> {
    let phone = &duration.durations[index];
    phrase.phone_sources[phone.record_index][phone.phone_index].map(|source| source.note_id)
}

fn token<'a>(phrase: &'a PreparedPhrase, duration: &DurationResult, index: usize) -> &'a str {
    let phone = &duration.durations[index];
    &phrase.records[phone.record_index].phones[phone.phone_index].token
}

/// Manual phoneme timing overrides the onset timing.
fn manual(phrase: &PreparedPhrase, duration: &DurationResult, phones: std::ops::RangeInclusive<usize>) -> bool {
    phones.into_iter().any(|index| {
        let phone = &duration.durations[index];
        phrase.phone_sources[phone.record_index][phone.phone_index]
            .and_then(|source| phrase.phoneme_controls.get(&source))
            .is_some_and(|control| control.onset_seconds.is_some())
    })
}
