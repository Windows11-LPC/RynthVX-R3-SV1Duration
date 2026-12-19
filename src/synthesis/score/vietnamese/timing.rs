//! Vietnamese contrasts long a with short ă and â mostly by length: "nam"
//! holds its vowel, "năm" moves quickly onto its final m. The duration model
//! holds both vowels alike, so a short vowel hands its extra time to the
//! syllable's final sound.
use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::duration::DurationResult,
    voice::{PreparedTree, Result},
};

/// Share of the vowel and the sounds after it that a short vowel keeps.
const SHORT_SHARE: f64 = 0.35;
/// A short vowel is never cut below this many seconds.
const SHORT_MINIMUM_SECONDS: f64 = 0.09;

pub(crate) fn apply(
    phrase: &PreparedPhrase,
    duration: &mut DurationResult,
    tree: &PreparedTree,
) -> Result<()> {
    super::kh::apply(phrase, duration);
    super::onset::apply(phrase, duration);
    super::coda::apply(phrase, duration);
    let source = &phrase.provider_source;
    for (record, note) in source.iter().enumerate() {
        // A held syllable over sustain notes keeps the model's timing.
        if !note.short_vowel || source.get(record + 1).is_some_and(|next| next.kind == 2) {
            continue;
        }
        // A record also carries the next syllable's onset; only this
        // syllable's own sounds take part.
        let phones: Vec<usize> = (0..duration.durations.len())
            .filter(|&index| duration.durations[index].record_index == record)
            .filter(|&index| {
                let phone = &duration.durations[index];
                phrase.phone_sources[record][phone.phone_index].map(|source| source.note_id) == note.source_note_id
            })
            .collect();
        // Manual phoneme timing overrides the short-vowel timing.
        let manual = phones.iter().any(|&index| {
            phrase.phone_sources[record][duration.durations[index].phone_index]
                .and_then(|source| phrase.phoneme_controls.get(&source))
                .is_some_and(|control| control.onset_seconds.is_some())
        });
        if manual {
            continue;
        }
        let mut vowel = None;
        for (position, &index) in phones.iter().enumerate() {
            let phone = &phrase.records[record].phones[duration.durations[index].phone_index];
            let class = tree
                .resolve_phone_alphabet(&phone.language, &phone.token, phone.xsampa)?
                .source_class;
            if matches!(class, Some("vowel" | "diphthong")) {
                vowel = Some(position);
                break;
            }
        }
        let Some(position) = vowel else { continue };
        let mut tail = None;
        for end in (position + 1..phones.len()).rev() {
            let phone = &phrase.records[record].phones[duration.durations[phones[end]].phone_index];
            let resolved =
                tree.resolve_phone_alphabet(&phone.language, &phone.token, phone.xsampa)?;
            if matches!(resolved.source_class, Some("nasal" | "coda" | "semivowel"))
                && !matches!(resolved.unified_symbol, "cl" | "sil" | "pau" | "br")
                && !resolved.unified_symbol.ends_with("_}")
            {
                tail = Some(end);
                break;
            }
        }
        let Some(end) = tail else { continue };
        let (vowel, tail) = (phones[position], phones[end]);
        let held: usize = phones[position..=end]
            .iter()
            .map(|&index| duration.durations[index].frames)
            .sum();
        let target = (held as f64 * SHORT_SHARE)
            .max(SHORT_MINIMUM_SECONDS / FRAME_SECONDS)
            .round() as usize;
        let Some(moved) = duration.durations[vowel]
            .frames
            .checked_sub(target)
            .filter(|&moved| moved > 0)
        else {
            continue;
        };
        for (index, frames) in [
            (vowel, target),
            (tail, duration.durations[tail].frames + moved),
        ] {
            duration.durations[index].frames = frames;
            duration.durations[index].duration_seconds = frames as f64 * FRAME_SECONDS;
        }
    }
    Ok(())
}
