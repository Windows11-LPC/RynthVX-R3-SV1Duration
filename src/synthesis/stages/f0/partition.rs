//! Note partitioning for R3 F0 feature encoding and conditioning.
use crate::synthesis::{
    score::F0PostRestSplit,
    stages::f0::{
        TimedPhone,
        condition::NoteModulation,
        frontend::{FrontendNote, frame_count},
    },
    voice::{Result, VoiceError},
};

pub(super) struct CodaPartition {
    pub notes: Vec<FrontendNote>,
    pub phones: Vec<TimedPhone>,
    pub per_source_parts: Vec<usize>,
    pub encoding_frames: Vec<usize>,
}

pub(super) struct ConditioningPartition {
    pub notes: Vec<FrontendNote>,
    pub modulation: Vec<NoteModulation>,
    pub transpose: Vec<f32>,
}

pub(super) fn partition_coda(
    notes: &[FrontendNote],
    phones: &[TimedPhone],
    split_nuclei: &[bool],
) -> Result<CodaPartition> {
    if phones.len() != split_nuclei.len() {
        return Err(VoiceError::new(
            "F0 phone nucleus mask differs from phone timeline",
        ));
    }
    let ranges = phone_ranges(notes.len(), phones)?;
    let mut out_notes = Vec::with_capacity(notes.len());
    let mut out_phones = Vec::with_capacity(phones.len());
    let mut per_source_parts = Vec::with_capacity(notes.len());
    let mut encoding_frames = Vec::with_capacity(notes.len());

    for (note_idx, note) in notes.iter().enumerate() {
        let range = ranges[note_idx].clone();
        let nucleus_offsets: Vec<usize> = if !note.even_syllable_duration
            || note.kind == 1
            // Splitting a record rewrites its phone list without carrying the
            // trailing gap-suffix tokens; keep gap-related notes as one part.
            || note.gap_suffix > 0
            || note.leading_gap_seconds > 0.0
            || range.is_empty()
        {
            Vec::new()
        } else {
            (range.start..range.end)
                .filter(|&i| split_nuclei[i])
                .collect()
        };
        let slices = coda_slices(&range, &nucleus_offsets, phones);
        let parts = slices.len();
        per_source_parts.push(parts);

        if parts == 1 {
            let new_idx = out_notes.len();
            let frames = frame_count(note)?;
            out_notes.push(note.clone());
            encoding_frames.push(frames);
            for mut phone in phones[range].iter().cloned() {
                phone.note_index = new_idx;
                out_phones.push(phone);
            }
            continue;
        }

        let use_parent_duration = note.parts == 1 && note.appended_durations.is_empty();
        let parent_frames = frame_count(note)?;
        for (part_i, slice) in slices.into_iter().enumerate() {
            let new_idx = out_notes.len();
            let slice_phones = &phones[slice.clone()];
            let slice_frames: usize = slice_phones.iter().map(|p| p.frames).sum();
            let mut sub = note.clone();
            sub.phones = slice_phones.iter().map(|p| p.token.clone()).collect();
            if use_parent_duration {
                sub.parts = parts as u32;
                sub.part_index = part_i as u32;
            } else {
                sub.duration_seconds = slice_frames as f64 * note.frame_seconds;
                sub.parts = 1;
                sub.part_index = 0;
                sub.appended_durations.clear();
            }
            let frames = frame_count(&sub)?;
            encoding_frames.push(frames);
            out_notes.push(sub);
            for mut phone in slice_phones.iter().cloned() {
                phone.note_index = new_idx;
                out_phones.push(phone);
            }
        }
        let encoded_sum: usize = encoding_frames[encoding_frames.len() - parts..].iter().sum();
        if encoded_sum != parent_frames {
            return Err(VoiceError::new("F0 coda partition changed note frames"));
        }
    }

    Ok(CodaPartition {
        notes: out_notes,
        phones: out_phones,
        per_source_parts,
        encoding_frames,
    })
}

pub(super) fn partition_conditioning(
    notes: &[FrontendNote],
    coda: &CodaPartition,
    post_rest_splits: &[F0PostRestSplit],
    modulation: &[NoteModulation],
    transpose_shift: f32,
) -> Result<ConditioningPartition> {
    if notes.len() != modulation.len() || notes.len() != coda.per_source_parts.len() {
        return Err(VoiceError::new(
            "F0 conditioning partition inputs have inconsistent note counts",
        ));
    }
    let mut out_notes = Vec::with_capacity(coda.notes.len() + post_rest_splits.len());
    let mut out_mod = Vec::with_capacity(coda.notes.len() + post_rest_splits.len());
    let mut coda_cursor = 0_usize;

    for (note_idx, (note, &coda_parts)) in
        notes.iter().zip(&coda.per_source_parts).enumerate()
    {
        let post_rest = post_rest_splits.iter().find(|s| {
            s.note_index == note_idx && note.gap_suffix == 0 && note.leading_gap_seconds <= 0.0
        });
        let Some(split) = post_rest else {
            for offset in 0..coda_parts {
                let coda_note = &coda.notes[coda_cursor + offset];
                let frames = frame_count(coda_note)?;
                out_notes.push(coda_note.clone());
                let mut m = modulation[note_idx].clone();
                m.frames = frames;
                out_mod.push(m);
            }
            coda_cursor += coda_parts;
            continue;
        };

        let total_parts = coda_parts + 1;
        let orig_frames = frame_count(note)?;
        let use_parent_duration = note.parts == 1 && note.appended_durations.is_empty();
        for part_i in 0..total_parts {
            let mut sub = note.clone();
            if use_parent_duration {
                sub.parts = total_parts as u32;
                sub.part_index = part_i as u32;
            } else {
                sub.duration_seconds = orig_frames as f64 * note.frame_seconds;
                sub.parts = total_parts as u32;
                sub.part_index = part_i as u32;
                sub.appended_durations.clear();
            }
            if part_i == 0 && split.rest_prefix {
                sub.phones = Vec::new();
            } else if sub.phones.is_empty()
                || (sub.phones.len() == 1
                    && matches!(sub.phones[0].as_str(), "br" | "sil" | "pau"))
            {
                sub.phones = vec!["a".to_owned()];
            }
            let frames = frame_count(&sub)?;
            out_notes.push(sub);
            let mut m = modulation[note_idx].clone();
            m.frames = frames;
            out_mod.push(m);
        }
        coda_cursor += coda_parts;
    }

    let transpose = vec![transpose_shift; out_notes.len()];
    Ok(ConditioningPartition {
        notes: out_notes,
        modulation: out_mod,
        transpose,
    })
}

fn phone_ranges(note_count: usize, phones: &[TimedPhone]) -> Result<Vec<std::ops::Range<usize>>> {
    let mut ranges = vec![0..0; note_count];
    let mut last_note = 0_usize;
    let mut start = 0_usize;
    for (idx, phone) in phones.iter().enumerate() {
        if phone.note_index >= note_count || phone.note_index < last_note {
            return Err(VoiceError::new(
                "F0 phones are not ordered by their prepared note records",
            ));
        }
        if phone.note_index > last_note {
            ranges[last_note] = start..idx;
            for note_range in ranges.iter_mut().take(phone.note_index).skip(last_note + 1) {
                (*note_range) = idx..idx;
            }
            last_note = phone.note_index;
            start = idx;
        }
    }
    if note_count > 0 && last_note < note_count {
        ranges[last_note] = start..phones.len();
        for note_range in ranges.iter_mut().take(note_count).skip(last_note + 1) {
            (*note_range) = phones.len()..phones.len();
        }
    }
    Ok(ranges)
}

fn coda_slices(
    range: &std::ops::Range<usize>,
    nucleus_offsets: &[usize],
    phones: &[TimedPhone],
) -> Vec<std::ops::Range<usize>> {
    if nucleus_offsets.len() <= 1 {
        return vec![range.clone()];
    }
    let mut slices = Vec::with_capacity(nucleus_offsets.len());
    for (idx, &nuc_pos) in nucleus_offsets.iter().enumerate() {
        let start = if idx == 0 { range.start } else { nuc_pos };
        let end = if idx + 1 < nucleus_offsets.len() {
            nucleus_offsets[idx + 1]
        } else {
            range.end
        };
        if start < end {
            let frames: usize = phones[start..end].iter().map(|p| p.frames).sum();
            if frames > 0 {
                slices.push(start..end);
                continue;
            }
        }
        return vec![range.clone()];
    }
    if slices.is_empty() {
        vec![range.clone()]
    } else {
        slices
    }
}
