use super::{FrontendNote, frame_count};
use crate::synthesis::voice::{Result, VoiceError};

pub(crate) struct Part {
    pub source: usize,
    pub note: FrontendNote,
    pub frames: usize,
}

fn phones(note: &FrontendNote) -> Result<Vec<String>> {
    // F0 coda partitioning and restored short rests may re-slice / merge a
    // record's phones; clamp a stale suffix instead of failing the whole note.
    let suffix = note.gap_suffix.min(note.phones.len());
    Ok(note.phones[..note.phones.len() - suffix].to_vec())
}

pub(crate) fn prepare(notes: &[FrontendNote]) -> Result<Option<Vec<Part>>> {
    if !notes.iter().any(|n| n.leading_gap_seconds > 0.0) {
        return Ok(None);
    }
    let mut result = Vec::new();
    let mut index = 0;
    while index < notes.len() {
        let note = &notes[index];
        if note.leading_gap_seconds <= 0.0 {
            let mut cached = note.clone();
            cached.phones = phones(note)?;
            result.push(Part {
                source: index,
                note: cached,
                frames: frame_count(note)?,
            });
            index += 1;
            continue;
        }
        if !note.leading_gap_seconds.is_finite() || note.part_index != 0 || note.parts == 0 {
            return Err(VoiceError::new("Invalid cached syllable gap clock"));
        }
        let end = index
            .checked_add(note.parts as usize)
            .filter(|&end| end <= notes.len())
            .ok_or_else(|| VoiceError::new("Cached syllable word extent exceeds notes"))?;
        if notes[index..end]
            .iter()
            .enumerate()
            .any(|(i, n)| n.parts != note.parts || n.part_index != i as u32)
        {
            return Err(VoiceError::new("Cached syllable word partition changed"));
        }
        let count = note
            .parts
            .checked_add(1)
            .ok_or_else(|| VoiceError::new("Cached syllable count overflow"))?;
        let before = result.len();
        for part_index in 0..count {
            let mut part = note.clone();
            part.parts = count;
            part.part_index = part_index;
            let source = index + part_index.saturating_sub(1) as usize;
            part.phones = if part_index == 0 {
                note.gap_prefix.clone()
            } else {
                phones(&notes[source])?
            };
            if part.phones.is_empty() {
                return Err(VoiceError::new("Cached gap syllable has no source phones"));
            }
            result.push(Part {
                source,
                frames: frame_count(&part)?,
                note: part,
            });
        }
        let old = notes[index..end]
            .iter()
            .map(frame_count)
            .collect::<Result<Vec<_>>>()?
            .iter()
            .sum::<usize>();
        if result[before..].iter().map(|p| p.frames).sum::<usize>() != old {
            return Err(VoiceError::new(
                "Cached syllable partition changed the model clock",
            ));
        }
        index = end;
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NotePerformance;

    fn frontend_note(
        phones: &[&str],
        leading_gap_seconds: f64,
        gap_prefix: &[&str],
        gap_suffix: usize,
    ) -> FrontendNote {
        FrontendNote {
            leading_gap_seconds,
            gap_prefix: gap_prefix.iter().map(|s| (*s).to_owned()).collect(),
            gap_suffix,
            phones: phones.iter().map(|s| (*s).to_owned()).collect(),
            pitch: 60.0,
            pitch_offset: 0.0,
            duration_seconds: 0.1,
            frame_seconds: 0.005,
            kind: 0,
            flag: false,
            even_syllable_duration: true,
            sv2_parts: true,
            tag: None,
            parts: 1,
            part_index: 0,
            appended_durations: Vec::new(),
            performance: NotePerformance::default(),
        }
    }

    #[test]
    fn prepare_handles_non_vowel_gap_note_with_separator_prefix() {
        // Simulates あ -> (gap) -> っ -> (gap) -> た after onset redistribution:
        // Previous note holds [a, sil], gap note holds [cl, sil, t] with gap_prefix=["sil"], gap_suffix=2.
        let notes = [
            frontend_note(&["a", "sil"], 0.0, &[], 1),
            frontend_note(&["cl", "sil", "t"], 0.016, &["sil"], 2),
            frontend_note(&["a"], 0.016, &["sil", "t"], 0),
        ];
        let parts = prepare(&notes).unwrap().expect("gap parts should be prepared");
        assert_eq!(parts[0].note.phones, vec!["a"]);
        assert_eq!(parts[1].note.phones, vec!["sil"]);
        assert_eq!(parts[2].note.phones, vec!["cl"]);
        assert_eq!(parts[3].note.phones, vec!["sil", "t"]);
        assert_eq!(parts[4].note.phones, vec!["a"]);
    }
}
