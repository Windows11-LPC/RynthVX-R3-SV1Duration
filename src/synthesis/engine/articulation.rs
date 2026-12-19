//! Restore rests on the phoneme clock, including vowels spanning sustain notes.
mod rests;

use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::duration::{DurationPrediction, DurationResult, ExplicitPhone, PhoneDuration},
    voice::{Result, VoiceError},
};

pub(super) fn restore(phrase: &mut PreparedPhrase, duration: &mut DurationResult) -> Result<()> {
    if phrase.f0_short_rests.is_empty() {
        return Ok(());
    }
    // Make room for folded rests by proportionally shrinking only the pre-attack
    // host phones in the rested note range, leaving redistributed onsets intact.
    let first = rests::locate(phrase, duration)?;
    scale_hosts(phrase, duration, &first.intervals);
    let windows = rests::locate(phrase, duration)?;
    let old_records = phrase.records.clone();
    let old_sources = phrase.phone_sources.clone();
    let old_durations = std::mem::take(&mut duration.durations);
    let old_prediction = std::mem::replace(
        &mut duration.prediction,
        DurationPrediction {
            phones: Vec::new(),
            scalars: Vec::new(),
            impulse_values: Vec::new(),
            impulse_positions: Vec::new(),
        },
    );
    for record in &mut phrase.records {
        record.phones.clear();
    }
    for sources in &mut phrase.phone_sources {
        sources.clear();
    }

    let mut cursor = 0_usize;
    let mut window_index = 0_usize;
    let mut previous_silent = false;
    for (index, allocation) in old_durations.iter().enumerate() {
        let end = cursor + allocation.frames;
        let original_phone = &old_records[allocation.record_index].phones[allocation.phone_index];
        let original_source = old_sources[allocation.record_index][allocation.phone_index];
        let mut pending_zero = allocation.frames == 0;
        while cursor < end || pending_zero {
            let zero_length = pending_zero;
            pending_zero = false;
            while window_index < windows.intervals.len()
                && windows.intervals[window_index].end <= cursor
            {
                window_index += 1;
            }
            let window = windows.intervals.get(window_index);
            let silent = !zero_length && window.is_some_and(|window| window.start <= cursor);
            let stop = match window {
                Some(window) if silent => end.min(window.end),
                Some(window) if !zero_length => end.min(window.start),
                _ => end,
            };
            if !zero_length && stop <= cursor {
                return Err(VoiceError::new(
                    "Articulation contains an empty intersection",
                ));
            }
            let frames = stop - cursor;
            let record_index = allocation.record_index;
            // A rest that swallows several phones of one record is one silence,
            // not a run of fragments with their own phoneme rows.
            if silent
                && previous_silent
                && duration
                    .durations
                    .last()
                    .is_some_and(|last| last.record_index == record_index)
            {
                let last = duration.durations.last_mut().unwrap();
                last.frames += frames;
                last.duration_seconds = last.frames as f64 * FRAME_SECONDS;
                duration.prediction.phones.last_mut().unwrap().duration = last.frames as f32;
                cursor = stop;
                continue;
            }
            previous_silent = silent;
            let phone_index = phrase.records[record_index].phones.len();
            phrase.records[record_index].phones.push(if silent {
                ExplicitPhone {
                    separator: false,
                    xsampa: false,
                    language: original_phone.language.clone(),
                    token: "sil".into(),
                    onset_offset_seconds: None,
                }
            } else {
                original_phone.clone()
            });
            phrase.phone_sources[record_index].push(if silent { None } else { original_source });
            duration.durations.push(PhoneDuration {
                record_index,
                phone_index,
                duration_seconds: frames as f64 * FRAME_SECONDS,
                frames,
            });
            let mut features = old_prediction.phones[index].clone();
            if silent {
                features.duration = frames as f32;
                features.used_silence_fallback = false;
            }
            duration.prediction.phones.push(features);
            duration.prediction.scalars.push(if silent {
                0.0
            } else {
                old_prediction.scalars[index]
            });
            duration.prediction.impulse_values.push(if silent {
                0.0
            } else {
                old_prediction.impulse_values[index]
            });
            duration.prediction.impulse_positions.push(if silent {
                0.5
            } else {
                old_prediction.impulse_positions[index]
            });
            cursor = stop;
        }
    }
    for (note, record) in phrase.notes.iter_mut().zip(&phrase.records) {
        note.phones = record
            .phones
            .iter()
            .map(|phone| phone.token.clone())
            .collect();
        // Restored/merged silence fragments can shorten the phone list; keep
        // the gap suffix from overrunning it during F0 gap-part expansion.
        note.gap_suffix = note.gap_suffix.min(note.phones.len());
    }
    if duration
        .durations
        .iter()
        .map(|phone| phone.frames)
        .sum::<usize>()
        != cursor
    {
        return Err(VoiceError::new("Articulation changed the phrase length"));
    }
    phrase.f0_post_rest_splits = windows.post_rest_splits;
    phrase.f0_short_rests.clear();
    duration.natural_frames = duration
        .durations
        .iter()
        .map(|phone| phone.frames)
        .collect();
    Ok(())
}

/// Shrinks the host record phones preceding a folded rest (`ends <= attack`) so the
/// restored silence does not push or compress the following note's redistributed onset.
fn scale_hosts(
    phrase: &PreparedPhrase,
    duration: &mut DurationResult,
    windows: &[std::ops::Range<usize>],
) {
    for window in windows {
        let rest = window.end - window.start;
        let attack = window.end;
        if rest == 0 || attack == 0 {
            continue;
        }
        let mut starts = Vec::with_capacity(duration.durations.len());
        let mut cursor = 0;
        for phone in &duration.durations {
            starts.push(cursor);
            cursor += phone.frames;
        }
        let Some(covering) = (0..duration.durations.len())
            .find(|&i| starts[i] < attack && attack - 1 < starts[i] + duration.durations[i].frames)
        else {
            continue;
        };
        let host = duration.durations[covering].record_index;
        let note_range = phrase
            .f0_short_rests
            .iter()
            .filter(|r| r.note_range.start <= host && host < r.note_range.end)
            .map(|r| r.note_range.clone())
            .fold(host..host + 1, |acc, r| acc.start.min(r.start)..acc.end.max(r.end));
        let members: Vec<usize> = (0..duration.durations.len())
            .filter(|&i| {
                let record = duration.durations[i].record_index;
                note_range.contains(&record) && starts[i] + duration.durations[i].frames <= attack
            })
            .collect();
        let Some(&last_before) = members.last() else {
            continue;
        };
        let total: usize = members.iter().map(|&i| duration.durations[i].frames).sum();
        if total <= rest {
            continue;
        }
        let target = (total - rest) as f64;
        let mut accumulated = 0.0;
        let mut previous = 0usize;
        for (k, &i) in members.iter().enumerate() {
            accumulated += duration.durations[i].frames as f64 * target / total as f64;
            let end = if k + 1 == members.len() { total - rest } else { accumulated.round() as usize };
            duration.durations[i].frames = end - previous;
            previous = end;
        }
        duration.durations[last_before].frames += rest;
        for &i in &members {
            duration.durations[i].duration_seconds = duration.durations[i].frames as f64 * FRAME_SECONDS;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::NotePerformance,
        synthesis::{
            score::{legato::FoldedRest, PhoneSource, ScoreNote},
            stages::{
                duration::{DurationNote, DurationRecord, ExplicitPhone},
                f0::frontend::FrontendNote,
            },
        },
    };

    fn test_note(_id: u64, duration_seconds: f64, parts: u32, part_index: u32, phones: &[&str]) -> FrontendNote {
        FrontendNote {
            leading_gap_seconds: 0.0,
            gap_prefix: Vec::new(),
            gap_suffix: 0,
            phones: phones.iter().map(|s| (*s).to_owned()).collect(),
            pitch: 60.0,
            pitch_offset: 0.0,
            duration_seconds,
            frame_seconds: FRAME_SECONDS,
            kind: 0,
            flag: false,
            even_syllable_duration: true,
            sv2_parts: true,
            tag: None,
            parts,
            part_index,
            appended_durations: Vec::new(),
            performance: NotePerformance::default(),
        }
    }

    fn test_record(duration_seconds: f64, parts: u32, part_index: u32, phones: &[&str]) -> DurationRecord {
        DurationRecord {
            phones: phones
                .iter()
                .map(|token| ExplicitPhone {
                    separator: false,
                    xsampa: false,
                    language: "english".into(),
                    token: (*token).to_owned(),
                    onset_offset_seconds: None,
                })
                .collect(),
            note: DurationNote {
                sample_rate: 48_000,
                hop_samples: 240.0,
                duration_seconds,
                pitch: 60.0,
            },
            linked_durations_seconds: Vec::new(),
            parts,
            part_index,
            pitch_offset: 0.0,
        }
    }

    fn make_duration(items: &[(usize, usize, usize)]) -> DurationResult {
        let durations: Vec<_> = items
            .iter()
            .map(|&(record_index, phone_index, frames)| PhoneDuration {
                record_index,
                phone_index,
                duration_seconds: frames as f64 * FRAME_SECONDS,
                frames,
            })
            .collect();
        let n = durations.len();
        DurationResult {
            natural_frames: durations.iter().map(|d| d.frames).collect(),
            durations,
            prediction: DurationPrediction {
                phones: (0..n)
                    .map(|i| crate::synthesis::stages::duration::PhoneFeatures {
                        unified_phone_index: 1,
                        language_index: 0,
                        left_index: 0,
                        right_index: 0,
                        pitch: 60.0,
                        duration: 10.0,
                        record_index: items[i].0,
                        used_silence_fallback: false,
                    })
                    .collect(),
                scalars: vec![1.0; n],
                impulse_values: vec![0.0; n],
                impulse_positions: vec![0.5; n],
            },
        }
    }

    #[test]
    fn restore_leaves_redistributed_next_onset_uncompressed() {
        // Note 1 (0.40s + 0.05s gap = 90 frames): [b (20), aa (54)] + redistributed Note 2 onset [m (16)].
        let mut phrase = PreparedPhrase {
            sv1_controls: None,
            sv1_features: Default::default(),
            provider_source: Vec::<ScoreNote>::new(),
            experimental_dds_expression: false,
            experimental_style_range: None,
            unison_notes: Vec::new(),
            unison: Default::default(),
            note_errors: Default::default(),
            phone_labels: Default::default(),
            vocoder_phone_labels: Default::default(),
            automation: None,
            voice_parameters: Default::default(),
            vocal_modes: None,
            mode_coefficients: None,
            pitch_controls: None,
            performance_controls: None,
            records: vec![
                test_record(0.45, 1, 0, &["b", "aa", "m"]),
                test_record(0.50, 1, 0, &["aa"]),
            ],
            notes: vec![
                test_note(1, 0.45, 1, 0, &["b", "aa", "m"]),
                test_note(2, 0.50, 1, 0, &["aa"]),
            ],
            f0_short_rests: vec![FoldedRest {
                note_range: 0..1,
                duration_seconds: 0.05,
            }],
            f0_post_rest_splits: Vec::new(),
            source_note_ids: vec![Some(1), Some(2)],
            dictionary_fallbacks: Default::default(),
            dictionary_marks: Default::default(),
            dictionary_timing_changes: Default::default(),
            dictionary_pitch_changes: Default::default(),
            phone_sources: vec![
                vec![
                    Some(PhoneSource { note_id: 1, phone_index: 0 }),
                    Some(PhoneSource { note_id: 1, phone_index: 1 }),
                    Some(PhoneSource { note_id: 2, phone_index: 0 }),
                ],
                vec![Some(PhoneSource { note_id: 2, phone_index: 1 })],
            ],
            phoneme_controls: Default::default(),
            retake_seeds: vec![None, None],
            choir_timbre_seeds: None,
            start_seconds: 0.0,
            visible_begin_seconds: 0.0,
            visible_end_seconds: None,
        };
        let mut duration = make_duration(&[(0, 0, 20), (0, 1, 54), (0, 2, 16), (1, 0, 100)]);
        restore(&mut phrase, &mut duration).unwrap();

        assert_eq!(
            phrase.records[0].phones.iter().map(|p| p.token.as_str()).collect::<Vec<_>>(),
            vec!["b", "aa", "sil", "m"]
        );
        // Redistributed 'm' keeps all 16 frames and starts at frame 74 (end of sil), not pushed late.
        assert_eq!(duration.durations[2].frames, 10);
        assert_eq!(duration.durations[3].frames, 16);
        let m_start: usize = duration.durations[..3].iter().map(|d| d.frames).sum();
        assert_eq!(m_start, 74);
    }

    #[test]
    fn restore_scales_all_parts_of_multipart_note_equally() {
        // Two-part note (0.40s + 0.10s gap = 100 frames) followed by vowel-initial note 2.
        let mut phrase = PreparedPhrase {
            sv1_controls: None,
            sv1_features: Default::default(),
            provider_source: Vec::<ScoreNote>::new(),
            experimental_dds_expression: false,
            experimental_style_range: None,
            unison_notes: Vec::new(),
            unison: Default::default(),
            note_errors: Default::default(),
            phone_labels: Default::default(),
            vocoder_phone_labels: Default::default(),
            automation: None,
            voice_parameters: Default::default(),
            vocal_modes: None,
            mode_coefficients: None,
            pitch_controls: None,
            performance_controls: None,
            records: vec![
                test_record(0.50, 2, 0, &["ae"]),
                test_record(0.50, 2, 1, &["p", "ax"]),
                test_record(0.40, 1, 0, &["ay"]),
            ],
            notes: vec![
                test_note(1, 0.50, 2, 0, &["ae"]),
                test_note(1, 0.50, 2, 1, &["p", "ax"]),
                test_note(2, 0.40, 1, 0, &["ay"]),
            ],
            f0_short_rests: vec![FoldedRest {
                note_range: 0..2,
                duration_seconds: 0.10,
            }],
            f0_post_rest_splits: Vec::new(),
            source_note_ids: vec![Some(1), Some(1), Some(2)],
            dictionary_fallbacks: Default::default(),
            dictionary_marks: Default::default(),
            dictionary_timing_changes: Default::default(),
            dictionary_pitch_changes: Default::default(),
            phone_sources: vec![
                vec![Some(PhoneSource { note_id: 1, phone_index: 0 })],
                vec![
                    Some(PhoneSource { note_id: 1, phone_index: 1 }),
                    Some(PhoneSource { note_id: 1, phone_index: 2 }),
                ],
                vec![Some(PhoneSource { note_id: 2, phone_index: 0 })],
            ],
            phoneme_controls: Default::default(),
            retake_seeds: vec![None, None, None],
            choir_timbre_seeds: None,
            start_seconds: 0.0,
            visible_begin_seconds: 0.0,
            visible_end_seconds: None,
        };
        let mut duration = make_duration(&[(0, 0, 50), (1, 0, 15), (1, 1, 35), (2, 0, 80)]);
        restore(&mut phrase, &mut duration).unwrap();

        // Both parts shrink by 20% (50 -> 40, 15 -> 12, 35 -> 28) plus 20-frame sil at 80..100.
        assert_eq!(duration.durations[0].frames, 40);
        assert_eq!(duration.durations[1].frames, 12);
        assert_eq!(duration.durations[2].frames, 28);
        assert_eq!(duration.durations[3].frames, 20);
        assert_eq!(phrase.records[1].phones.last().unwrap().token, "sil");
    }
}
