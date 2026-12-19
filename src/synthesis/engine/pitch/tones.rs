//! Sung Vietnamese tones. The model sings each syllable on its note pitch;
//! this adds the movement of the syllable's tone on top of that curve.
//! Movements are short ornaments at the start and end of the syllable, so
//! long notes keep a steady pitch between them.
use crate::{
    model::{SungTone, VietnameseDialect, VietnameseTone},
    synthesis::{
        score::PreparedPhrase,
        stages::f0::{PitchResult, frontend::frame_count},
        voice::{Result, VoiceError},
    },
};
use std::ops::Range;

/// Longest time one ornament takes, in seconds.
const ORNAMENT_SECONDS: f64 = 0.15;
/// Largest share of a syllable one ornament takes.
const ORNAMENT_SHARE: f64 = 0.35;

/// Adds the tone movements of the frames in `frames` to the phrase pitch.
pub(in crate::synthesis::engine) fn apply(
    phrase: &PreparedPhrase,
    pitch: &mut PitchResult,
    frames: Range<usize>,
) -> Result<()> {
    let source = &phrase.provider_source;
    if source.iter().all(|note| note.tone.is_none()) {
        return Ok(());
    }
    if source.len() != phrase.notes.len() {
        return Err(VoiceError::new("Sung tones differ from the phrase notes"));
    }
    let mut starts = Vec::with_capacity(phrase.notes.len() + 1);
    starts.push(0_usize);
    for note in &phrase.notes {
        let last = *starts.last().expect("starts begins with zero");
        starts.push(last + frame_count(note)?);
    }
    if starts.last() != Some(&pitch.pitch.len()) || frames.end > pitch.pitch.len() {
        return Err(VoiceError::new("Sung tones differ from the pitch timeline"));
    }
    let step = pitch.frame_seconds;
    let mut index = 0;
    while index < source.len() {
        let Some(tone) = source[index].tone else {
            index += 1;
            continue;
        };
        // The tone carries on through the sustains of its syllable.
        let mut end = index + 1;
        while end < source.len() && source[end].kind == 2 && source[end].tone.is_none() {
            end += 1;
        }
        // An absorbed rest belongs to this syllable's frames but is silent.
        let rest = source.get(end).map_or(0, |next| (next.leading_gap_seconds / step).round() as usize);
        let span = starts[index]..starts[end].saturating_sub(rest).max(starts[index]);
        let length = span.len() as f64 * step;
        for frame in span.start.max(frames.start)..span.end.min(frames.end) {
            let time = (frame - span.start) as f64 * step;
            pitch.pitch[frame] += semitones(tone, time, length) as f32;
        }
        index = end;
    }
    Ok(())
}

/// Pitch movement of a tone `time` seconds into a syllable `length` long.
fn semitones(tone: SungTone, time: f64, length: f64) -> f64 {
    let edge = (ORNAMENT_SHARE * length).min(ORNAMENT_SECONDS);
    let ramp = |from: f64, to: f64| smoothstep((time - from) / (to - from));
    // 1 at the start of the syllable, fading out over one ornament.
    let onset = 1.0 - ramp(0.0, edge);
    // 0 until the last ornament, reaching 1 at the end of the syllable.
    let tail = ramp(length - edge, length);
    // A dip in and back out over the first two ornaments.
    let dip = ramp(0.0, edge) - ramp(edge, 2.0 * edge);
    match (tone.tone, tone.dialect) {
        (VietnameseTone::Ngang, _) => 0.0,
        (VietnameseTone::Huyen, _) => 1.2 * onset - 0.8 * tail,
        (VietnameseTone::Sac, _) => -1.2 * onset + 0.4 * tail,
        (VietnameseTone::Hoi, VietnameseDialect::Northern) => -1.5 * dip,
        // Sài Gòn merges hỏi and ngã into one dipping-rising tone.
        (VietnameseTone::Hoi | VietnameseTone::Nga, VietnameseDialect::Southern) => -1.2 * dip + 0.8 * tail,
        (VietnameseTone::Nga, VietnameseDialect::Northern) => {
            -0.6 * dip + 1.2 * ramp(length - 2.0 * edge, length)
        }
        (VietnameseTone::Nang, VietnameseDialect::Northern) => -1.8 * tail,
        (VietnameseTone::Nang, VietnameseDialect::Southern) => -tail,
    }
}

fn smoothstep(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}
