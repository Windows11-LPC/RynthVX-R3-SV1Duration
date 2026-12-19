use crate::synthesis::{
    score::{PreparedPhrase, FRAME_SECONDS},
    stages::f0::frontend::FrontendNote,
    voice::{Result, VoiceError},
};

pub(super) fn dispersed_boundaries(
    notes: &[FrontendNote],
    variations: &[[f64; 2]],
) -> Result<Vec<f64>> {
    if notes.is_empty() || notes.len() != variations.len() {
        return Err(VoiceError::new("Unison dispersion and note timelines differ"));
    }
    let mut central = Vec::with_capacity(notes.len() + 1);
    central.push(0.0);
    for note in notes {
        central.push(central.last().unwrap() + note.duration_seconds);
    }
    for index in 1..notes.len() {
        let shift = variations[index][0];
        let bounded = if shift < 0.0 {
            shift.max(-(central[index] - central[index - 1]) * 0.5)
        } else {
            shift.min((central[index + 1] - central[index]) * 0.5)
        };
        central[index] += bounded;
    }
    for index in 0..notes.len() {
        central[index] = (central[index] / FRAME_SECONDS).round() * FRAME_SECONDS;
        if index > 0 {
            central[index] = central[index].max(central[index - 1]);
        }
    }
    let mut boundaries = Vec::with_capacity(central.len());
    boundaries.push(0.0);
    for pair in central.windows(2) {
        let duration = ((pair[1] - pair[0]) / FRAME_SECONDS).round() * FRAME_SECONDS;
        boundaries.push(boundaries.last().unwrap() + duration);
    }
    Ok(boundaries)
}

pub(super) fn apply(
    phrase: &mut PreparedPhrase,
    boundaries: &[f64],
    variations: &[[f64; 2]],
) -> Result<()> {
    let count = phrase.notes.len();
    if boundaries.len() != count + 1
        || variations.len() != count
        || phrase.unison_notes.len() != count
        || phrase.provider_source.len() != count
        || phrase.records.len() != count
    {
        return Err(VoiceError::new("Unison member timelines differ"));
    }

    for index in 0..count {
        let duration = boundaries[index + 1] - boundaries[index];
        let source = &mut phrase.unison_notes[index];
        let pitch = (f64::from(source.pitch) + variations[index][1]) as f32;
        let pitch_delta = pitch - source.pitch;
        source.duration_seconds = duration;
        source.pitch = pitch;

        let note = &mut phrase.notes[index];
        note.duration_seconds = duration;
        note.pitch = (f64::from(note.pitch) + f64::from(pitch_delta)) as f32;

        let record = &mut phrase.records[index];
        record.note.duration_seconds = duration;
        record.note.pitch = note.pitch;

        let provider = &mut phrase.provider_source[index];
        provider.duration_seconds = duration;
        provider.pitch = (f64::from(provider.pitch) + f64::from(pitch_delta)) as f32;
    }
    Ok(())
}
