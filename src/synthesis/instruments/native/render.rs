use super::super::{
    EffectiveNote, Entry, InstrumentSettings,
    stitch::{BLOCK_CONTROL_FRAMES, Fnv1a64},
};
use super::{
    Result,
    archive::Archive,
    fail, id,
    model_cache::ModelCache,
    program::Program,
    score::{self, Note},
    tensor::Tensor,
    wave_stream::WaveStream,
};
use std::{
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};
pub(super) const WAVE_PROGRAM: &str = "b91417eb25d7f3796045f72ff65617cd";
pub(super) const PROGRAMS: [&str; 8] = [
    "6995abb671c2e5f5b08621023e47c736",
    "6d673c66a228e5d47c9a714619edef29",
    "23427d13c400cd9437f395c86a04446a",
    "304a86b7e7f09fa529dcd663d97bcd3c",
    "1ecb4be14e20de0bcb9a0e7651a12d71",
    "5eb9686f7ad39224759662e106fc3ecb",
    "df17b7b15e9945762a89f92323bde349",
    WAVE_PROGRAM,
];

fn cached_stage(
    archive: &Arc<Archive>,
    stage_index: usize,
    inputs: Vec<(u32, Tensor)>,
    output_tag: u32,
    cancel: Arc<AtomicBool>,
) -> Result<Tensor> {
    let stage_id = PROGRAMS[stage_index];
    let key_inputs: Vec<(u32, &Tensor)> = inputs.iter().map(|(tag, t)| (*tag, t)).collect();
    let cache_key = ModelCache::stage_key(stage_id, &key_inputs);
    if let Some(hit) = archive.model_cache.get_stage(cache_key) {
        return Ok(hit);
    }
    let out = Program::new(archive.clone(), id(stage_id), cancel)?
        .run(inputs, &[])
        .map_err(|e| format!("Instrument stage {stage_index}: {e}"))?
        .remove(&output_tag)
        .ok_or_else(|| format!("Instrument output {output_tag} absent"))?;
    archive.model_cache.put_stage(cache_key, out.clone());
    Ok(out)
}

#[derive(Clone)]
pub(crate) struct PreparedMember {
    pub notes: Vec<Note>,
    pub records: Vec<score::Record>,
    pub timing: Tensor,
    pub pitch_encoded: Tensor,
    pub latent_encoded: Tensor,
    pub controls: Vec<EffectiveNote>,
    pub frames: usize,
    pub ambient: u32,
    pub players: usize,
    pub explicit_vibrato: bool,
    pub trill_vibrato: bool,
}

#[expect(clippy::too_many_arguments, reason = "Native synthesis contract keeps independent signal inputs, output buffers and cancellation explicit")]
pub(super) fn prepare_member_inputs(
    settings: &InstrumentSettings,
    entry: &Entry,
    mut notes: Vec<Note>,
    ambient: u32,
    players: usize,
    cancel: Arc<AtomicBool>,
    main: &Arc<Archive>,
    aux: Option<&Arc<Archive>>,
    frames: usize,
) -> Result<PreparedMember> {
    let protocol = super::protocol::Protocol::from_main(main)?;
    let recs = score::records(&notes)?;
    let mut timing = super::performance::prepare(
        settings,
        entry,
        aux,
        &mut notes,
        &recs,
        protocol.explicit_vibrato(),
        cancel.clone(),
    )?;
    let timing_width = if protocol.explicit_vibrato() { 5 } else { 2 };
    if timing.shape != [1, recs.len(), timing_width] {
        return fail("Instrument timing output shape");
    }
    let mut effective_controls: Vec<_> = notes
        .iter()
        .map(|note| EffectiveNote {
            id: note.id,
            dynamic: note.dynamic,
            articulations: note.articulations.clone(),
            vibrato_hz: None,
            vibrato_phase: None,
        })
        .collect();
    for (row, record) in recs.iter().enumerate() {
        if let Some(index) = record.note
            && notes[index].automatic_dynamics
        {
            let value = timing.get(row * timing_width);
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return fail("Invalid instrument dynamics prediction");
            }
            notes[index].dynamic = value;
            effective_controls[index].dynamic = value;
        }
    }
    if protocol.explicit_vibrato() {
        for (row, record) in recs.iter().enumerate() {
            if let Some(index) = record.note
                && let Some((hz, phase)) = super::features::vibrato(&timing, row, &notes[index])
            {
                effective_controls[index].vibrato_hz = Some(hz);
                effective_controls[index].vibrato_phase = Some(phase);
            }
        }
    }
    if players > 1 {
        let values = Arc::make_mut(&mut timing.data);
        for (row, record) in recs.iter().enumerate() {
            if let Some(index) = record.note {
                let value = &mut values[row * timing_width + 1];
                if value.is_nan() {
                    *value = 0.;
                }
                *value *= notes[index].time_dispersion;
            }
        }
    }
    let pitch_basic = score::basic(
        &recs,
        8 + entry.articulations.pitch_channels(),
        &notes,
        &entry.articulations.pitch,
    )?;
    let latent_basic = score::basic(
        &recs,
        8 + entry.articulations.latent_channels(),
        &notes,
        &entry.articulations.latent,
    )?;
    let cancel_pitch = cancel.clone();
    let (pitch_res, latent_res) = super::compute::join(
        cancel.clone(),
        || cached_stage(main, 2, vec![(100, pitch_basic)], 110, cancel_pitch),
        || cached_stage(main, 3, vec![(300, latent_basic)], 310, cancel),
    );
    Ok(PreparedMember {
        notes,
        records: recs,
        timing,
        pitch_encoded: pitch_res?,
        latent_encoded: latent_res?,
        controls: effective_controls,
        frames,
        ambient,
        players,
        explicit_vibrato: protocol.explicit_vibrato(),
        trill_vibrato: settings.trill_vibrato,
    })
}

pub(super) fn build_member_stream(
    member: &PreparedMember,
    tone: &[f32],
    eval_window: Range<usize>,
    cancel: Arc<AtomicBool>,
    main: Arc<Archive>,
    wave_archive: Arc<Archive>,
) -> Result<WaveStream> {
    let pitch_features = super::features::PitchFeatures::new(
        member.notes.clone(),
        member.records.clone(),
        member.pitch_encoded.clone(),
        member.timing.clone(),
        member.trill_vibrato,
        member.players,
        member.explicit_vibrato,
    );
    let waveform_seeds = score::wave_seeds(&member.notes, member.frames, member.ambient);
    let latent_features = score::latent::Features::new(
        member.notes.clone(),
        member.records.clone(),
        member.latent_encoded.clone(),
        member.timing.clone(),
        member.frames,
        member.players,
        member.explicit_vibrato,
    );
    let mut stream = WaveStream::new_window(
        main,
        wave_archive,
        member.notes.clone(),
        pitch_features,
        latent_features,
        waveform_seeds,
        tone.to_vec(),
        member.frames,
        eval_window,
        member.ambient,
        cancel,
    )?;
    stream.controls = member.controls.clone();
    Ok(stream)
}

pub(super) fn preview_pitch(
    member: &PreparedMember,
    main: &Arc<Archive>,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<f32>> {
    let features = super::features::PitchFeatures::new(
        member.notes.clone(), member.records.clone(), member.pitch_encoded.clone(),
        member.timing.clone(), member.trill_vibrato, member.players, member.explicit_vibrato,
    );
    super::wave_stream::preview_pitch(
        main, &member.notes, &features, member.frames, member.ambient, cancel,
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PartialPlan {
    Unchanged,
    Full,
    Window {
        eval_begin: usize,
        eval_end: usize,
        dirty_begin: usize,
        dirty_end: usize,
        reuse_suffix: bool,
    },
}

fn note_eq(a: &Note, b: &Note) -> bool {
    a.start == b.start
        && a.length == b.length
        && a.pitch.to_bits() == b.pitch.to_bits()
        && a.pitch_curve == b.pitch_curve
        && a.direction == b.direction
        && a.dynamic.to_bits() == b.dynamic.to_bits()
        && a.automatic_dynamics == b.automatic_dynamics
        && a.automatic_articulations == b.automatic_articulations
        && a.articulations == b.articulations
        && a.vibrato_depth.to_bits() == b.vibrato_depth.to_bits()
        && a.vibrato_frequency.to_bits() == b.vibrato_frequency.to_bits()
        && a.vibrato_hz.map(f32::to_bits) == b.vibrato_hz.map(f32::to_bits)
        && a.vibrato_phase.map(f32::to_bits) == b.vibrato_phase.map(f32::to_bits)
        && a.vibrato_envelope == b.vibrato_envelope
        && a.dynamics_curve == b.dynamics_curve
        && a.articulation_in == b.articulation_in
        && a.articulation_out == b.articulation_out
        && a.pitch_seed == b.pitch_seed
        && a.timbre_seed == b.timbre_seed
        && a.articulation_seed == b.articulation_seed
        && a.dynamics_seed == b.dynamics_seed
        && a.duration_ticks == b.duration_ticks
        && a.linked_before == b.linked_before
        && a.linked_after == b.linked_after
        && a.performance_origin == b.performance_origin
        && a.time_dispersion.to_bits() == b.time_dispersion.to_bits()
        && a.pitch_dispersion.to_bits() == b.pitch_dispersion.to_bits()
}

fn row_approx_eq(a: &Tensor, row_a: usize, b: &Tensor, row_b: usize, tol: f32) -> bool {
    let w = a.shape[2];
    if b.shape[2] != w {
        return false;
    }
    (0..w).all(|c| {
        let va = a.get(row_a * w + c);
        let vb = b.get(row_b * w + c);
        (va - vb).abs() <= tol || (va.is_nan() && vb.is_nan())
    })
}

/// Converts `+/- 1.0 beat` (`705_600_000` ticks) + `+/- 0.05s` (`10` frames) edit padding into control frames.
fn beat_pad_frames(note: &Note) -> usize {
    const TICKS_PER_BEAT: f64 = 705_600_000.0;
    const CONTROL_PAD_FRAMES: usize = 10;
    let beat = if note.duration_ticks > 0 && note.length > 0 {
        ((note.length as f64) * TICKS_PER_BEAT / (note.duration_ticks as f64))
            .round()
            .clamp(40.0, 240.0) as usize
    } else {
        100
    };
    beat + CONTROL_PAD_FRAMES
}

pub(crate) fn partial_eval_window(
    prev_members: &[PreparedMember],
    new_members: &[PreparedMember],
    prev_tone: &[f32],
    new_tone: &[f32],
) -> PartialPlan {
    if prev_members.len() != new_members.len() || new_members.is_empty() {
        return PartialPlan::Full;
    }
    let prev_frames = prev_members[0].frames;
    let new_frames = new_members[0].frames;
    const TIMING_TOL: f32 = 1e-4;
    const PITCH_TOL: f32 = 5e-2;
    const TONE_PAD_FRAMES: usize = 10;
    /// Extra overlap margin on each side of `dirty_begin..dirty_end` for `20-30ms` seam alignment.
    const SEAM_OVERLAP_FRAMES: usize = 12;

    let mut dirty_begin = new_frames;
    let mut dirty_end = 0usize;
    let mut can_reuse_suffix = prev_frames == new_frames;

    if prev_tone.len() != new_tone.len() {
        let min_len = prev_tone.len().min(new_tone.len());
        let first_diff = (0..min_len)
            .position(|i| (prev_tone[i] - new_tone[i]).abs() > 1e-5)
            .unwrap_or(min_len);
        dirty_begin = dirty_begin.min(first_diff.saturating_sub(TONE_PAD_FRAMES));
        dirty_end = dirty_end.max(new_tone.len().max(prev_tone.len()));
        can_reuse_suffix = false;
    } else if let Some(first) = (0..new_tone.len()).position(|i| (prev_tone[i] - new_tone[i]).abs() > 1e-5) {
        let last = (0..new_tone.len())
            .rposition(|i| (prev_tone[i] - new_tone[i]).abs() > 1e-5)
            .unwrap();
        dirty_begin = dirty_begin.min(first.saturating_sub(TONE_PAD_FRAMES));
        dirty_end = dirty_end.max(last + 1 + TONE_PAD_FRAMES);
    }

    let note_changed = |pm: &PreparedMember,
                        p_rows: &[usize],
                        pi: usize,
                        nm: &PreparedMember,
                        n_rows: &[usize],
                        ni: usize| {
        !note_eq(&pm.notes[pi], &nm.notes[ni])
            || !row_approx_eq(&pm.timing, p_rows[pi], &nm.timing, n_rows[ni], TIMING_TOL)
            || !row_approx_eq(&pm.pitch_encoded, p_rows[pi], &nm.pitch_encoded, n_rows[ni], PITCH_TOL)
    };

    for (pm, nm) in prev_members.iter().zip(new_members) {
        let pn = &pm.notes;
        let nn = &nm.notes;
        let min_n = pn.len().min(nn.len());
        let p_rows = score::note_to_row(pn.len(), &pm.records);
        let n_rows = score::note_to_row(nn.len(), &nm.records);
        let prefix = (0..min_n)
            .position(|i| note_changed(pm, &p_rows, i, nm, &n_rows, i))
            .unwrap_or(min_n);
        if prefix < min_n || pn.len() != nn.len() {
            let start_frame = if let Some(note) = nn.get(prefix) {
                note.start.saturating_sub(beat_pad_frames(note))
            } else {
                new_frames.min(prev_frames).saturating_sub(100)
            };
            dirty_begin = dirty_begin.min(start_frame);
            if !can_reuse_suffix {
                dirty_end = new_frames;
            } else {
                let suffix = (0..min_n)
                    .position(|k| {
                        let pi = pn.len() - 1 - k;
                        let ni = nn.len() - 1 - k;
                        note_changed(pm, &p_rows, pi, nm, &n_rows, ni)
                    })
                    .unwrap_or(min_n);
                let changed_tail = nn.len().saturating_sub(suffix);
                let end_frame = if let Some(note) = changed_tail.checked_sub(1).and_then(|idx| nn.get(idx)) {
                    note.start + note.length + beat_pad_frames(note)
                } else {
                    nn.first().map_or(0, |n| n.start + n.length + beat_pad_frames(n))
                };
                dirty_end = dirty_end.max(end_frame);
            }
        }
    }

    if dirty_begin >= new_frames && dirty_end == 0 && prev_frames == new_frames {
        return PartialPlan::Unchanged;
    }
    let dirty_end = dirty_end.max(dirty_begin).min(new_frames);
    let mut eval_begin = (dirty_begin.saturating_sub(SEAM_OVERLAP_FRAMES)) & !3;
    if eval_begin < 16 {
        eval_begin = 0;
    }
    let mut eval_end = if can_reuse_suffix {
        ((dirty_end + SEAM_OVERLAP_FRAMES).div_ceil(4) * 4).min(new_frames)
    } else {
        new_frames
    };
    let reuse_suffix = can_reuse_suffix && eval_end + 16 < new_frames;
    if !reuse_suffix {
        eval_end = new_frames;
    }
    if eval_begin == 0 && !reuse_suffix {
        PartialPlan::Full
    } else {
        PartialPlan::Window {
            eval_begin,
            eval_end,
            dirty_begin,
            dirty_end,
            reuse_suffix,
        }
    }
}

fn hash_note(h: &mut Fnv1a64, n: &Note) {
    h.write_usize(n.start);
    h.write_usize(n.length);
    h.write_f64(n.pitch);
    h.write_usize(n.pitch_curve.len());
    for value in &n.pitch_curve {
        h.write_u32(value.map_or(u32::MAX, f32::to_bits));
    }
    h.write_str(&n.direction);
    h.write_f32(n.dynamic);
    h.write(&[n.automatic_dynamics as u8, n.automatic_articulations as u8]);
    h.write_usize(n.articulations.len());
    for a in &n.articulations {
        h.write_str(a);
    }
    h.write_f32(n.vibrato_depth);
    h.write_f32(n.vibrato_frequency);
    h.write_u32(n.vibrato_hz.map_or(u32::MAX, f32::to_bits));
    h.write_u32(n.vibrato_phase.map_or(u32::MAX, f32::to_bits));
    h.write_usize(n.vibrato_envelope.len());
    for &v in &n.vibrato_envelope {
        h.write_f32(v);
    }
    h.write_usize(n.dynamics_curve.len());
    for &v in &n.dynamics_curve {
        h.write_f32(v);
    }
    h.write_u32(n.articulation_in);
    h.write_u32(n.articulation_out);
    h.write_u32(n.pitch_seed);
    h.write_u32(n.timbre_seed);
    h.write_u32(n.articulation_seed);
    h.write_u32(n.dynamics_seed);
    h.write_u64(n.duration_ticks);
    h.write(&[n.linked_before as u8, n.linked_after as u8]);
    h.write_f32(n.time_dispersion);
    h.write_f32(n.pitch_dispersion);
}

/// Computes per-5.0s (`1000`-frame) FNV-1a 64-bit hashes for render-block caching.
pub(crate) fn block_hashes(
    members: &[PreparedMember],
    tone: &[f32],
    identity: &str,
    ambient: u32,
) -> Vec<u64> {
    let frames = members.first().map_or(0, |m| m.frames);
    if frames == 0 || members.is_empty() {
        return Vec::new();
    }
    let blocks = frames.div_ceil(BLOCK_CONTROL_FRAMES);
    let mut out = Vec::with_capacity(blocks);
    for b in 0..blocks {
        let b_start = b * BLOCK_CONTROL_FRAMES;
        let b_end = (b_start + BLOCK_CONTROL_FRAMES).min(frames);
        let mut h = Fnv1a64::new();
        h.write_str(identity);
        h.write_u32(ambient);
        h.write_usize(frames);
        h.write_usize(b_start);
        h.write_usize(b_end);
        h.write_usize(members.len());
        for (mi, m) in members.iter().enumerate() {
            h.write_usize(mi);
            h.write_usize(m.players);
            h.write_u32(m.ambient);
            for n in &m.notes {
                let pad = beat_pad_frames(n);
                if n.start + n.length + pad >= b_start && n.start.saturating_sub(pad) <= b_end {
                    hash_note(&mut h, n);
                }
            }
        }
        h.write(&[!tone.is_empty() as u8]);
        if !tone.is_empty() {
            let t_lo = b_start.saturating_sub(10).min(tone.len());
            let t_hi = (b_end + 10).min(tone.len());
            h.write_usize(t_hi - t_lo);
            for &v in &tone[t_lo..t_hi] {
                h.write_f32(v);
            }
        }
        out.push(h.finish());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_member(notes: Vec<Note>) -> PreparedMember {
        let records = score::records(&notes).unwrap();
        let frames = notes.last().unwrap().start + notes.last().unwrap().length + 100;
        let rows = records.len();
        PreparedMember {
            notes,
            records,
            timing: Tensor::new(vec![1, rows, 2], vec![0.5; rows * 2]),
            pitch_encoded: Tensor::new(vec![1, rows, 4], vec![0.1; rows * 4]),
            latent_encoded: Tensor::new(vec![1, rows, 4], vec![0.2; rows * 4]),
            controls: Vec::new(),
            frames,
            ambient: 0,
            players: 1,
            explicit_vibrato: false,
            trill_vibrato: false,
        }
    }

    #[test]
    fn partial_eval_window_scopes_middle_note_edit() {
        let make_notes = |mid_art: Option<&str>| -> Vec<Note> {
            (0..20)
                .map(|i| Note {
                    id: (i + 1) as u64,
                    start: 100 + i * 200,
                    length: 150,
                    pitch: 60.0,
                    score_start: None,
                    score_end: None,
                    pitch_curve: Vec::new(),
                    direction: String::new(),
                    dynamic: 0.5,
                    automatic_dynamics: false,
                    automatic_articulations: false,
                    articulations: if i == 10 {
                        mid_art.into_iter().map(str::to_string).collect()
                    } else {
                        Vec::new()
                    },
                    vibrato_depth: 1.0,
                    vibrato_frequency: 0.0,
                    vibrato_hz: None,
                    vibrato_phase: None,
                    vibrato_envelope: Vec::new(),
                    dynamics_curve: Vec::new(),
                    articulation_in: 4,
                    articulation_out: 4,
                    pitch_seed: 0,
                    timbre_seed: 0,
                    articulation_seed: 0,
                    dynamics_seed: 0,
                    duration_ticks: 705600000,
                    linked_before: false,
                    linked_after: false,
                    performance_origin: None,
                    time_dispersion: 1.0,
                    pitch_dispersion: 0.0,
                })
                .collect()
        };
        let prev = vec![test_member(make_notes(None))];
        let same = vec![test_member(make_notes(None))];
        assert_eq!(partial_eval_window(&prev, &same, &[], &[]), PartialPlan::Unchanged);

        let edited = vec![test_member(make_notes(Some("Accent")))];
        match partial_eval_window(&prev, &edited, &[], &[]) {
            PartialPlan::Window {
                eval_begin,
                eval_end,
                reuse_suffix,
                ..
            } => {
                assert!(eval_begin > 0);
                assert!(reuse_suffix);
                assert!(eval_end < prev[0].frames);
            }
            other => panic!("Expected middle PartialPlan::Window, got {other:?}"),
        }
    }

    #[test]
    fn block_hashes_changes_only_affected_blocks() {
        let make_notes = |mid_art: Option<&str>| -> Vec<Note> {
            (0..20)
                .map(|i| Note {
                    id: (i + 1) as u64,
                    start: 100 + i * 200,
                    length: 150,
                    pitch: 60.0,
                    score_start: None,
                    score_end: None,
                    pitch_curve: Vec::new(),
                    direction: String::new(),
                    dynamic: 0.5,
                    automatic_dynamics: false,
                    automatic_articulations: false,
                    articulations: if i == 10 {
                        mid_art.into_iter().map(str::to_string).collect()
                    } else {
                        Vec::new()
                    },
                    vibrato_depth: 1.0,
                    vibrato_frequency: 0.0,
                    vibrato_hz: None,
                    vibrato_phase: None,
                    vibrato_envelope: Vec::new(),
                    dynamics_curve: Vec::new(),
                    articulation_in: 4,
                    articulation_out: 4,
                    pitch_seed: 0,
                    timbre_seed: 0,
                    articulation_seed: 0,
                    dynamics_seed: 0,
                    duration_ticks: 705600000,
                    linked_before: false,
                    linked_after: false,
                    performance_origin: None,
                    time_dispersion: 1.0,
                    pitch_dispersion: 0.0,
                })
                .collect()
        };
        let a = vec![test_member(make_notes(None))];
        let b = vec![test_member(make_notes(Some("Accent")))];
        let ha = block_hashes(&a, &[], "inst", 0);
        let hb = block_hashes(&b, &[], "inst", 0);
        assert_eq!(ha.len(), 5);
        assert_eq!(ha[0], hb[0]);
        assert_ne!(ha[1], hb[1]);
        assert_ne!(ha[2], hb[2]);
        assert_eq!(ha[3], hb[3]);
        assert_eq!(ha[4], hb[4]);
    }
}
