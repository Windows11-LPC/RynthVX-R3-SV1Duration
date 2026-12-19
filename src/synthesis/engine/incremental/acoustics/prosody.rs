use crate::synthesis::{
    advanced_dictionary::prosody,
    score::PreparedPhrase,
    stages::{duration::DurationResult, f0::PitchResult},
    voice::{Result, VoiceError},
};
use std::ops::Range;

fn pitch_active(phrase: &PreparedPhrase) -> bool {
    phrase
        .dictionary_marks
        .values()
        .any(|mark| mark.voiced.is_some() && mark.targets.pitch_active())
}

/// Reapplies RNNI dictionary pitch prosody after a local pitch patch, matching
/// a whole-owner render.
///
/// Prosody runs on raw model pitch, which the note pitch cache keeps for the
/// whole phrase. A syllable's adjustment depends on all of its frames, so a
/// patch can move frames outside the patched interval. The result raw pitch is
/// written into `pitch` over the returned range: the patched interval widened
/// to every frame whose prosody output differs from the previous render. The
/// caller applies deviation, tones and growl over that range.
///
/// `base` is the previous render's phrase and durations; `previous` and
/// `current` are the raw model pitch before and after the patch.
pub(super) fn pitch(
    phrase: &mut PreparedPhrase,
    duration: &DurationResult,
    base: (&PreparedPhrase, &DurationResult),
    previous: &[f32],
    current: &[f32],
    pitch: &mut PitchResult,
    write: Range<usize>,
) -> Result<Range<usize>> {
    let (base_phrase, base_duration) = base;
    if !pitch_active(phrase) && !pitch_active(base_phrase) {
        return Ok(write);
    }
    let total = pitch.pitch.len();
    if current.len() != total || previous.len() != total || write.end > total {
        return Err(VoiceError::new(
            "Saved note pitch differs from the phrase clock",
        ));
    }
    let mut next = pitch.clone();
    next.pitch.copy_from_slice(current);
    prosody::pitch(phrase, duration, &mut next)?;

    let mut before = pitch.clone();
    before.pitch.copy_from_slice(previous);
    let mut before_phrase = base_phrase.clone();
    prosody::pitch(&mut before_phrase, base_duration, &mut before)?;

    let mut range = write.clone();
    for frame in (0..total).filter(|frame| !write.contains(frame)) {
        if next.pitch[frame].to_bits() != before.pitch[frame].to_bits() {
            range.start = range.start.min(frame);
            range.end = range.end.max(frame + 1);
        }
    }
    pitch.pitch[range.clone()].copy_from_slice(&next.pitch[range.clone()]);
    Ok(range)
}
