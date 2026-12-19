//! Final p. The closure of an unreleased p hums like m and every release of it
//! sounds like b, so the closure is kept short and ends in a short breath sung
//! quietly, which silences the hum without sounding like a gasp.
use super::super::{PhoneSource, PreparedPhrase};
use crate::synthesis::{score::FRAME_SECONDS, stages::duration::DurationResult};
use std::collections::BTreeSet;

const CLOSURE_TOKEN: &str = ":p_}";
const BREATH_TOKEN: &str = "br";
const CLOSURE_SECONDS: f64 = 0.08;
const BREATH_SECONDS: f64 = 0.04;
/// The breath's strength: enough to stop the hum, too quiet to be heard as one.
const BREATH_STRENGTH: f32 = -1.0;

fn notes(phrase: &PreparedPhrase) -> BTreeSet<u64> {
    phrase.provider_source.iter().filter(|note| note.breathed_p).filter_map(|note| note.source_note_id).collect()
}

/// Each final-p breath this phrase sings, by the note phone that sings it.
fn breaths(phrase: &PreparedPhrase) -> Vec<PhoneSource> {
    let notes = notes(phrase);
    phrase.records.iter().zip(&phrase.phone_sources)
        .flat_map(|(record, sources)| record.phones.iter().zip(sources))
        .filter(|(phone, _)| phone.token == BREATH_TOKEN)
        .filter_map(|(_, source)| *source)
        .filter(|source| notes.contains(&source.note_id))
        .collect()
}

/// Gives each final-p breath its quiet strength, unless the note sets one.
pub(in crate::synthesis::score) fn quiet_breaths(phrase: &mut PreparedPhrase) {
    for source in breaths(phrase) {
        let control = phrase.phoneme_controls.entry(source).or_default();
        control.strength.get_or_insert(BREATH_STRENGTH);
    }
}

pub(super) fn apply(phrase: &PreparedPhrase, duration: &mut DurationResult) {
    let notes = notes(phrase);
    if notes.is_empty() {
        return;
    }
    let closure = (CLOSURE_SECONDS / FRAME_SECONDS).round() as usize;
    let breath = (BREATH_SECONDS / FRAME_SECONDS).round() as usize;
    for index in 1..duration.durations.len().saturating_sub(1) {
        let phones = [index - 1, index, index + 1];
        let record = duration.durations[index].record_index;
        if phones.iter().any(|&phone| duration.durations[phone].record_index != record) {
            continue;
        }
        let sources = phones.map(|phone| phrase.phone_sources[record][duration.durations[phone].phone_index]);
        let Some(source) = sources[1] else { continue };
        let tokens = phones.map(|phone| phrase.records[record].phones[duration.durations[phone].phone_index].token.as_str());
        if !notes.contains(&source.note_id)
            || tokens[1..] != [CLOSURE_TOKEN, BREATH_TOKEN]
            || sources.iter().any(|candidate| candidate.map(|value| value.note_id) != Some(source.note_id))
            || sources.iter().flatten().any(|source| {
                phrase.phoneme_controls.get(source).is_some_and(|control| control.onset_seconds.is_some())
            })
        {
            continue;
        }
        // The vowel gives up or takes back the difference, so the syllable
        // keeps its length.
        let total: usize = phones.iter().map(|&phone| duration.durations[phone].frames).sum();
        let Some(vowel) = total.checked_sub(closure + breath).filter(|&frames| frames > 0) else { continue };
        for (phone, frames) in phones.into_iter().zip([vowel, closure, breath]) {
            duration.durations[phone].frames = frames;
            duration.durations[phone].duration_seconds = frames as f64 * FRAME_SECONDS;
        }
    }
}
