use std::ops::Range;

use crate::synthesis::{
    score::{F0PostRestSplit, PreparedPhrase},
    stages::{duration::DurationResult, f0::frontend::frame_count},
    voice::{Result, VoiceError},
};

pub(super) struct RestWindows {
    pub intervals: Vec<Range<usize>>,
    pub post_rest_splits: Vec<F0PostRestSplit>,
}

pub(super) fn locate(phrase: &PreparedPhrase, duration: &DurationResult) -> Result<RestWindows> {
    let mut note_ends = vec![0_usize];
    for note in &phrase.notes {
        let end = note_ends
            .last()
            .unwrap()
            .checked_add(frame_count(note)?)
            .ok_or_else(|| VoiceError::new("Articulation clock overflow"))?;
        note_ends.push(end);
    }
    let total = *note_ends.last().unwrap();
    if duration
        .durations
        .iter()
        .map(|phone| phone.frames)
        .sum::<usize>()
        != total
    {
        return Err(VoiceError::new("Articulation and phoneme clocks differ"));
    }

    let mut intervals: Vec<Range<usize>> = Vec::with_capacity(phrase.f0_short_rests.len());
    let mut post_rest_splits = Vec::new();
    for rest in &phrase.f0_short_rests {
        if rest.note_range.is_empty() || rest.note_range.end > phrase.notes.len() {
            return Err(VoiceError::new("Articulation rest range is out of bounds"));
        }
        let end = note_ends[rest.note_range.end];
        let before = end - note_ends[rest.note_range.start];
        let mut after = 0_usize;
        for note in &phrase.notes[rest.note_range.clone()] {
            let mut shortened = note.clone();
            shortened.duration_seconds -= rest.duration_seconds;
            after += frame_count(&shortened)?;
        }
        let frames = before
            .checked_sub(after)
            .ok_or_else(|| VoiceError::new("Articulation rest increased note duration"))?;
        if frames == 0 {
            continue;
        }

        // Sustains own no phones. Locate their vowel and the following onset
        // on the complete clock rather than on the empty sustain record.
        let next_source = phrase
            .source_note_ids
            .get(rest.note_range.end)
            .copied()
            .flatten();
        let mut attack = end;
        let mut cursor = 0_usize;
        for phone in &duration.durations {
            let source = phrase.phone_sources[phone.record_index][phone.phone_index];
            if next_source.is_some() && source.is_some_and(|s| Some(s.note_id) == next_source) {
                attack = attack.min(cursor);
                break;
            }
            cursor += phone.frames;
        }
        let frames = frames.min(attack);
        let start = attack - frames;
        intervals.push(start..attack);
        if phrase
            .notes
            .get(rest.note_range.end)
            .is_some_and(|note| note.kind == 0)
        {
            post_rest_splits.push(F0PostRestSplit {
                note_index: rest.note_range.end,
                rest_prefix: attack == end,
            });
        }
    }

    intervals.sort_by_key(|interval| interval.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(intervals.len());
    for interval in intervals {
        if let Some(previous) = merged.last_mut()
            && interval.start <= previous.end
        {
            previous.end = previous.end.max(interval.end);
        } else {
            merged.push(interval);
        }
    }
    Ok(RestWindows {
        intervals: merged,
        post_rest_splits,
    })
}
