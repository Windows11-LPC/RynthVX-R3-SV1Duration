use crate::synthesis::{
    stages::{duration::DurationRecord, f0::frontend::FrontendNote},
    voice::{PreparedTree, Result, VoiceError, VoiceFamily},
};

pub(super) fn link_sustains(
    records: &mut [DurationRecord],
    notes: &[FrontendNote],
    family: VoiceFamily,
) -> Result<()> {
    // Append every kind-2 sustain row to its
    // preceding owner. Retake seeds and phone edits do not break the tie.
    // Pitch/timbre note rows remain separate from this duration allocation.
    let mut previous: Option<usize> = None;
    for (index, note) in notes.iter().enumerate() {
        if note.kind == 2 {
            let previous = previous.ok_or_else(|| VoiceError::new("A sustain note lacks a preceding note record"))?;
            let seconds = if family == VoiceFamily::Sv1 {
                note.duration_seconds
            } else {
                crate::synthesis::stages::f0::frontend::frame_count(note)? as f64 * note.frame_seconds
            };
            records[previous].linked_durations_seconds.push(seconds);
        } else if !records[index].phones.is_empty() {
            previous = Some(index);
        }
    }
    Ok(())
}

pub(super) fn redistribute_onsets_with_sv1_vibmod(
    tree: &PreparedTree,
    records: &mut [DurationRecord],
    notes: &mut [FrontendNote],
    phone_sources:&mut [Vec<Option<super::PhoneSource>>],
    family: VoiceFamily,
    sv1_f0_vibmod: bool,
) -> Result<()> {
    if records.len() != notes.len() || records.len()!=phone_sources.len() {
        return Err(VoiceError::new(
            "Onset redistribution requires matching frontend records",
        ));
    }

    let mut prefixes = Vec::with_capacity(records.len());
    for record in records.iter() {
        let classes = record
            .phones
            .iter()
            .map(|phone| -> Result<(Option<&str>, bool)> {
                if phone.separator {
                    return Ok((None, false));
                }
                let resolved = tree.resolve_phone_alphabet(&phone.language, &phone.token, phone.xsampa)?;
                let sv2_break = matches!(phone.token.as_str(), "sil" | "pau")
                    || matches!(resolved.source_class, Some("silence" | "breath"));
                Ok((resolved.source_class, sv2_break))
            })
            .collect::<Result<Vec<_>>>()?;
        prefixes.push(onset_prefix_len(&classes, family, sv1_f0_vibmod));
    }

    let mut previous: Option<usize> = None;
    for (index, &prefix) in prefixes.iter().enumerate() {

        if notes[index].kind == 2 {
            continue;
        }
        if let Some(previous) = previous {
            let drain = if notes[index].leading_gap_seconds > 0.0 {
                if !records[index].phones[0].separator {
                    return Err(VoiceError::new("Gap prefix lacks its source separator"));
                }
                let take = prefix
                    .max(1)
                    .min(records[index].phones.len().saturating_sub(1));
                if take == 0 {
                    return Err(VoiceError::new("Gap note lacks source phones"));
                }
                notes[index].gap_prefix = records[index].phones[..take]
                    .iter()
                    .map(|p| p.token.clone())
                    .collect();
                notes[previous].gap_suffix = take;
                take
            } else {
                prefix
            };
            if drain > 0 {
                let (earlier, current) = records.split_at_mut(index);
                earlier[previous]
                    .phones
                    .extend(current[0].phones.drain(..drain));
                let (earlier, current) = phone_sources.split_at_mut(index);
                earlier[previous].extend(current[0].drain(..drain));
            }
        }
        previous = Some(index);
    }

    if matches!(family, VoiceFamily::R1Std | VoiceFamily::R2Std) {
        return Err(VoiceError::new("STD banks use their own phoneme allocation"));
    }

    for (record, note) in records.iter().zip(notes) {
        note.phones = record
            .phones
            .iter()
            .map(|phone| phone.token.clone())
            .collect();
    }
    Ok(())
}

fn onset_prefix_len(
    classes: &[(Option<&str>, bool)],
    family: VoiceFamily,
    sv1_f0_vibmod: bool,
) -> usize {
    let mut has_core = false;
    let mut first_stop = None;
    for (index, &(source_class, sv2_break)) in classes.iter().enumerate() {
        let vowel = matches!(source_class, Some("vowel" | "diphthong"));
        let core = match family {
            VoiceFamily::Sv1 | VoiceFamily::R1Std | VoiceFamily::R2Std => vowel,
            VoiceFamily::Sv2Compatible | VoiceFamily::Sv2 => vowel || sv2_break,
        };
        let stop = core
            || (family == VoiceFamily::Sv1
                && !sv1_f0_vibmod
                && index > 0
                && source_class == Some("semivowel"));
        if core {
            has_core = true;
        }
        if stop && first_stop.is_none() {
            first_stop = Some(index);
        }
    }
    if has_core {
        first_stop.unwrap_or(0)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NotePerformance;
    use crate::synthesis::stages::duration::{DurationNote, ExplicitPhone};

    #[test]
    fn sv1_onset_redistribution_stops_on_medial_semivowel_without_vibmod() {
        let classes = [
            (Some("stop"), false),
            (Some("semivowel"), false),
            (Some("vowel"), false),
        ];
        assert_eq!(onset_prefix_len(&classes, VoiceFamily::Sv1, false), 1);
        assert_eq!(onset_prefix_len(&classes, VoiceFamily::Sv1, true), 2);
        let initial_glide = [(Some("semivowel"), false), (Some("vowel"), false)];
        assert_eq!(onset_prefix_len(&initial_glide, VoiceFamily::Sv1, false), 1);
        let no_vowel = [(Some("stop"), false), (Some("semivowel"), false)];
        assert_eq!(onset_prefix_len(&no_vowel, VoiceFamily::Sv1, false), 0);
    }

    #[test]
    fn link_sustains_preserves_unrounded_seconds_for_sv1() {
        let dur = 120.0 / 137.0 * 0.5;
        let notes = [0_u32, 2]
            .into_iter()
            .map(|kind| FrontendNote {
                leading_gap_seconds: 0.0,
                gap_prefix: Vec::new(),
                gap_suffix: 0,
                phones: if kind == 2 { Vec::new() } else { vec!["a".into()] },
                pitch: 60.0,
                pitch_offset: 0.0,
                duration_seconds: dur,
                frame_seconds: 0.005,
                kind,
                flag: false,
                even_syllable_duration: false,
                sv2_parts: false,
                tag: None,
                parts: 1,
                part_index: 0,
                appended_durations: Vec::new(),
                performance: NotePerformance::default(),
            })
            .collect::<Vec<_>>();
        let record_for = |empty: bool| DurationRecord {
            phones: if empty {
                Vec::new()
            } else {
                vec![ExplicitPhone {
                    separator: false,
                    xsampa: false,
                    language: "japanese".into(),
                    token: "a".into(),
                    onset_offset_seconds: None,
                }]
            },
            note: DurationNote {
                sample_rate: 44_100,
                hop_samples: 220.5,
                duration_seconds: dur,
                pitch: 60.0,
            },
            linked_durations_seconds: Vec::new(),
            parts: 1,
            part_index: 0,
            pitch_offset: 0.0,
        };

        let mut sv1 = vec![record_for(false), record_for(true)];
        link_sustains(&mut sv1, &notes, VoiceFamily::Sv1).unwrap();
        assert_eq!(sv1[0].linked_durations_seconds, vec![dur]);

        let mut sv2 = vec![record_for(false), record_for(true)];
        link_sustains(&mut sv2, &notes, VoiceFamily::Sv2).unwrap();
        assert!((sv2[0].linked_durations_seconds[0] - 0.440).abs() < 1e-12);
    }
}
