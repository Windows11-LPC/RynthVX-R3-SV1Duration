#[path = "score/latent.rs"]
pub(super) mod latent;
mod pitch_controls;
pub(super) use pitch_controls::targets as pitch_targets;
use super::{
    Result, fail,
    random::{M, Normal, pcg},
    tensor::Tensor,
};
use serde::Deserialize;
#[derive(Clone, Deserialize)]
pub struct Note {
    #[serde(default)]
    pub id: u64,
    pub start: usize,
    pub length: usize,
    pub pitch: f64,
    #[serde(default)]
    pub score_start: Option<f64>,
    #[serde(default)]
    pub score_end: Option<f64>,
    /// Relative MIDI targets with 100 context frames on each side; null keeps prediction.
    #[serde(default)]
    pub pitch_curve: Vec<Option<f32>>,
    #[serde(default)]
    pub direction: String,
    #[serde(default = "half")]
    pub dynamic: f32,
    #[serde(default)]
    pub automatic_dynamics: bool,
    #[serde(default)]
    pub automatic_articulations: bool,
    #[serde(default)]
    pub articulations: Vec<String>,
    #[serde(default = "one")]
    pub vibrato_depth: f32,
    #[serde(default)]
    pub vibrato_frequency: f32,
    #[serde(default)]
    pub vibrato_hz: Option<f32>,
    #[serde(default)]
    pub vibrato_phase: Option<f32>,
    #[serde(default)]
    pub vibrato_envelope: Vec<f32>,
    /// Per-frame per-note dynamics curve value (already scaled by 0.25); empty without a curve.
    #[serde(default)]
    pub dynamics_curve: Vec<f32>,
    #[serde(default = "four")]
    pub articulation_in: u32,
    #[serde(default = "four")]
    pub articulation_out: u32,
    #[serde(default)]
    pub pitch_seed: u32,
    #[serde(default)]
    pub timbre_seed: u32,
    #[serde(default)]
    pub articulation_seed: u32,
    #[serde(default)]
    pub dynamics_seed: u32,
    #[serde(default)]
    pub duration_ticks: u64,
    pub linked_before: bool,
    pub linked_after: bool,
    /// Shared auxiliary phrase clock, retained when a chord is split into voices.
    #[serde(default)]
    pub performance_origin: Option<usize>,
    #[serde(default = "one")]
    pub time_dispersion: f32,
    #[serde(default)]
    pub pitch_dispersion: f32,
}
fn four() -> u32 {
    4
}

impl Note {
    /// Performance voice identity also seeds solo players.
    pub(super) fn apply_member_seed(&mut self, voice: u32, player: u32) {
        let delta = voice.wrapping_mul(100).wrapping_add(player).wrapping_mul(7919);
        for seed in [&mut self.pitch_seed, &mut self.timbre_seed,
            &mut self.articulation_seed, &mut self.dynamics_seed]
        {
            *seed = seed.wrapping_add(delta);
        }
    }

    pub(super) fn voice_note(&self) -> super::super::VoiceNote {
        super::super::VoiceNote {
            start: self.score_start.unwrap_or(self.start as f64 / 200.0),
            end: self.score_end.unwrap_or((self.start + self.length) as f64 / 200.0),
            pitch: self.pitch,
        }
    }
}

/// Truncate overlaps inside each assigned voice after the search.
/// Keep the original voice identity even when an attack completely hides a note.
pub(super) fn partition(notes: &mut [Note]) -> Vec<Vec<usize>> {
    let rows: Vec<_> = notes.iter().map(Note::voice_note).collect();
    let mut voices = super::super::polyphony::voices(&rows);
    for voice in &mut voices {
        for pair in voice.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            if rows[left].end <= rows[right].start { continue; }
            let length = notes[right].start.saturating_sub(notes[left].start);
            let note = &mut notes[left];
            note.length = note.length.min(length);
            note.score_end = Some(rows[right].start);
            note.pitch_curve.truncate(note.length + 200);
            note.vibrato_envelope.truncate(note.length);
            note.dynamics_curve.truncate(note.length);
        }
        voice.retain(|&index| notes[index].length > 0);
        for &index in voice.iter() {
            notes[index].linked_before = false;
            notes[index].linked_after = false;
        }
        for pair in voice.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            if notes[left].voice_note().end == notes[right].voice_note().start {
                notes[left].linked_after = true;
                notes[right].linked_before = true;
            }
        }
    }
    voices
}
fn half() -> f32 {
    0.5
}
fn one() -> f32 {
    1.0
}
#[derive(Clone, PartialEq)]
pub struct Record {
    pub start: usize,
    pub length: usize,
    pub pitch: f64,
    pub note: Option<usize>,
    pub context: u32,
    pub owner: usize,
}

/// Auxiliary requests retain one phrase clock across every performance voice.
pub(super) fn assign_performance_origins(notes: &mut [Note]) {
    let mut ordered: Vec<_> = (0..notes.len()).collect();
    ordered.sort_by_key(|&index| notes[index].start);
    let mut phrase_end = 0;
    let mut phrase_origin = 0;
    for (position, index) in ordered.into_iter().enumerate() {
        let note = &mut notes[index];
        if position == 0 || note.start.saturating_sub(phrase_end) >= 200 {
            phrase_origin = note.start.saturating_sub(100) / 8 * 8;
        }
        note.performance_origin = Some(phrase_origin);
        phrase_end = phrase_end.max(note.start + note.length);
    }
}

pub fn records(notes: &[Note]) -> Result<Vec<Record>> {
    validate(notes)?;
    if notes
        .windows(2)
        .any(|pair| pair[0].start + pair[0].length > pair[1].start)
    {
        return fail("Instrument performance voice contains overlapping or unsorted notes");
    }
    records_validated(notes)
}

/// Native note admission allows up to one million notes and ends up to
/// two million control frames. Polyphonic scores are partitioned before records.
pub(super) fn validate(notes: &[Note]) -> Result<()> {
    if notes.is_empty() || notes.len() > 1_000_000 {
        return fail("Instrument score must contain between one and one million notes");
    }
    for note in notes {
        if note.length == 0
            || note.score_start.is_some_and(|value| !value.is_finite())
            || note.score_end.is_some_and(|value| !value.is_finite())
            || !note.pitch.is_finite()
            || !note.dynamic.is_finite()
            || !(0.0..=1.0).contains(&note.dynamic)
        {
            return fail(
                "Instrument notes must have finite pitch and dynamics and positive length",
            );
        }
        if note
            .start
            .checked_add(note.length)
            .is_none_or(|end| end > 2_000_000)
        {
            return fail("Instrument note exceeds the native two-million-frame timeline limit");
        }
        if !note.time_dispersion.is_finite()
            || !(0.0..=2.0).contains(&note.time_dispersion)
            || !note.pitch_dispersion.is_finite()
            || !(0.0..=2.0).contains(&note.pitch_dispersion)
        {
            return fail("Invalid instrument ensemble spread");
        }
        super::super::direction::index(&note.direction)?;
        super::super::articulation::validate(&note.articulations)?;
        if !note.vibrato_depth.is_finite()
            || !(0.0..=2.0).contains(&note.vibrato_depth)
            || !note.vibrato_frequency.is_finite()
            || !(-1.0..=1.0).contains(&note.vibrato_frequency)
            || note
                .vibrato_hz
                .is_some_and(|hz| !hz.is_finite() || !(4.0..=8.0).contains(&hz))
            || note
                .vibrato_phase
                .is_some_and(|phase| !phase.is_finite() || !(-std::f32::consts::PI..=std::f32::consts::PI).contains(&phase))
        {
            return fail("Invalid instrument vibrato depth or frequency");
        }
        if !note.vibrato_envelope.is_empty()
            && (note.vibrato_envelope.len() != note.length
                || note.vibrato_envelope.iter().any(|value| !value.is_finite()))
        {
            return fail("Invalid instrument vibrato envelope");
        }
        if !note.dynamics_curve.is_empty()
            && (note.dynamics_curve.len() != note.length
                || note.dynamics_curve.iter().any(|value| !value.is_finite()))
        {
            return fail("Invalid instrument note dynamics curve");
        }
        if !note.pitch_curve.is_empty()
            && (note.pitch_curve.len() != note.length + 200
                || note.pitch_curve.iter().flatten().any(|value| !value.is_finite()))
        {
            return fail("Invalid instrument note pitch curve");
        }
    }
    Ok(())
}

fn records_validated(notes: &[Note]) -> Result<Vec<Record>> {
    let mut out = Vec::new();
    let (mut last, mut pitch) = (0, 666.);
    for (i, n) in notes.iter().enumerate() {
        if n.start > last {
            out.push(Record {
                start: last,
                length: n.start - last,
                pitch,
                note: None,
                context: if i == 0 { 1 } else { 2 },
                owner: i.saturating_sub(1),
            });
        }
        out.push(Record {
            start: n.start,
            length: n.length,
            pitch: n.pitch,
            note: Some(i),
            context: 0,
            owner: i,
        });
        last = n.start + n.length;
        pitch = n.pitch;
    }
    out.push(Record {
        start: last,
        length: 120,
        pitch,
        note: None,
        context: 2,
        owner: notes.len() - 1,
    });
    Ok(out)
}
/// Record features: rest flag, pitch, length, articulation channels from `vocabulary`, then 5 direction flags.
pub fn basic(
    recs: &[Record],
    width: usize,
    notes: &[Note],
    vocabulary: &[super::super::articulation::Row],
) -> Result<Tensor> {
    let mut a = vec![0.; recs.len() * width];
    for (i, r) in recs.iter().enumerate() {
        a[i * width] = if r.note.is_none() { 1. } else { 0. };
        a[i * width + 1] = r.pitch as f32;
        a[i * width + 2] = r.length as f32;
        if let Some(note) = r.note
            && let Some(direction) =
                super::super::direction::index(&notes[note].direction).expect("validated direction")
        {
            a[i * width + width - 5 + direction] = 1.;
        }
        if let Some(note) = r.note {
            let flags = super::super::articulation::features(
                &notes[note].articulations,
                vocabulary,
                width - 8,
            )?;
            a[i * width + 3..i * width + width - 5].copy_from_slice(&flags);
        }
    }
    Ok(Tensor::new(vec![1, recs.len(), width], a))
}
pub fn segments(notes: &[Note], frames: usize) -> Vec<(usize, usize, usize, u32)> {
    let mut s = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        let before = if i == 0 {
            0
        } else {
            (notes[i - 1].start + notes[i - 1].length + n.start).div_ceil(2)
        };
        let after = if i + 1 == notes.len() {
            frames
        } else {
            (n.start + n.length + notes[i + 1].start).div_ceil(2)
        };
        if before < n.start {
            s.push((before, n.start, i, 1));
        }
        s.push((n.start, n.start + n.length, i, 0));
        if after > n.start + n.length {
            s.push((n.start + n.length, after, i, 2));
        }
    }
    s
}
fn domain(base: u64, seed: u32) -> u64 {
    let inc = 2 * base + 1;
    (seed as u64)
        .wrapping_add(inc)
        .wrapping_mul(M)
        .wrapping_add(inc)
}
fn note_hash(notes: &[Note], index: usize, context: u32, kind: Option<u32>) -> [u8; 16] {
    let mut text = String::new();
    for n in &notes[index.saturating_sub(1)..notes.len().min(index + 2)] {
        text.push_str(&format!(
            "@{:x}>{:x}?{:x}/{:x}",
            n.start, n.length, n.articulation_in, n.articulation_out
        ));
        if let Some(k) = kind {
            text.push_str(&format!(
                "*{:x}",
                domain(
                    if k == 0 { 1 } else { 3 },
                    if k == 0 {
                        n.articulation_seed
                    } else {
                        n.dynamics_seed
                    }
                )
            ));
        }
        text.push_str(&format!(".{context:x}"));
    }
    xxhash_rust::xxh3::xxh3_128(text.as_bytes()).to_le_bytes()
}
fn words(hash: [u8; 16], count: usize) -> Vec<f32> {
    let mut state = u64::from_le_bytes(hash[..8].try_into().unwrap());
    let inc = u64::from_le_bytes(hash[8..].try_into().unwrap()) | 1;
    (0..count * 4)
        .map(|_| {
            let v = pcg(state);
            state = state.wrapping_mul(M).wrapping_add(inc);
            f32::from_bits(v)
        })
        .collect()
}
pub fn record_seeds(notes: &[Note], recs: &[Record], kind: u32) -> Tensor {
    Tensor::new(
        vec![1, recs.len(), 4],
        recs.iter()
            .flat_map(|r| words(note_hash(notes, r.owner, r.context, Some(kind)), 1))
            .collect(),
    )
}
pub fn timing_seeds(notes: &[Note], recs: &[Record], explicit_vibrato: bool) -> Tensor {
    if !explicit_vibrato {
        return record_seeds(notes, recs, 1);
    }
    let mut data = Vec::with_capacity(recs.len() * 8);
    for record in recs {
        let dynamics = note_hash(notes, record.owner, record.context, Some(1));
        data.extend(words(dynamics, 1));
        let mut input = dynamics.to_vec();
        input.extend(11u64.to_le_bytes());
        data.extend(words(xxhash_rust::xxh3::xxh3_128(&input).to_le_bytes(), 1));
    }
    Tensor::new(vec![1, recs.len(), 8], data)
}
fn segment_hash(notes: &[Note], index: usize, context: u32, base: u64) -> [u8; 16] {
    let mut h = note_hash(notes, index, context, None).to_vec();
    let seed = if base == 5 {
        notes[index].pitch_seed
    } else {
        notes[index].timbre_seed
    };
    h.extend(domain(base, seed).to_le_bytes());
    xxhash_rust::xxh3::xxh3_128(&h).to_le_bytes()
}
pub(super) fn segment_seeds(
    notes: &[Note],
    index: usize,
    context: u32,
    base: u64,
    count: usize,
) -> Vec<f32> {
    words(segment_hash(notes, index, context, base), count)
}
fn fallback_pitch(notes: &[Note], range: std::ops::Range<usize>) -> Vec<f32> {
    let mut output = vec![0.; range.len()];
    for (begin, end, index, context) in segments(notes, range.end) {
        let first = begin.max(range.start);
        let last = end.min(range.end);
        if first >= last {
            continue;
        }
        let count = if context == 1 {
            end - first
        } else {
            last - begin
        };
        let mut input = segment_hash(notes, index, context, 5).to_vec();
        input.extend(0x46304649u64.to_le_bytes());
        let hash = xxhash_rust::xxh3::xxh3_128(&input).to_le_bytes();
        let state = u64::from_le_bytes(hash[..8].try_into().unwrap());
        let increment = u64::from_le_bytes(hash[8..].try_into().unwrap()) | 1;
        let mut random = Normal::new(state, increment, false);
        let mut walk = 0f32;
        for local in 0..count {
            walk += random.next();
            if walk.abs() > 5. {
                walk = 0.;
            }
            let frame = if context == 1 {
                end - 1 - local
            } else {
                begin + local
            };
            if frame >= first && frame < last {
                output[frame - range.start] = walk + 40.;
            }
        }
    }
    output
}
pub fn clock_seeds(notes: &[Note], frames: usize, base: u64, step: usize) -> Tensor {
    let mut a = vec![0.; frames / step * 4];
    for (begin, end, i, context) in segments(notes, frames) {
        let (b, e) = (begin / step, end / step);
        let q = segment_seeds(notes, i, context, base, e - b);
        for t in 0..e - b {
            let s = if context == 1 { e - b - 1 - t } else { t };
            a[(b + t) * 4..(b + t + 1) * 4].copy_from_slice(&q[s * 4..(s + 1) * 4]);
        }
    }
    Tensor::new(vec![1, frames / step, 4], a)
}
pub fn wave_seeds(notes: &[Note], frames: usize, source_seed: u32) -> Tensor {
    let mut output = vec![0.; frames * 4];
    let salt = u64::from(source_seed)
        .wrapping_mul(M)
        .wrapping_add(0x86d247d3a65e6b6a);
    for (begin, end, owner, context) in segments(notes, frames) {
        let mut input = segment_hash(notes, owner, context, 9).to_vec();
        input.extend(salt.to_le_bytes());
        let hash = xxhash_rust::xxh3::xxh3_128(&input).to_le_bytes();
        let values = words(hash, end - begin);
        for frame in begin..end {
            let local = if context == 1 {
                end - 1 - frame
            } else {
                frame - begin
            };
            output[frame * 4..(frame + 1) * 4].copy_from_slice(&values[local * 4..(local + 1) * 4]);
        }
    }
    Tensor::new(vec![1, frames, 4], output)
}
pub(super) fn note_to_row(notes_len: usize, recs: &[Record]) -> Vec<usize> {
    let mut map = vec![0; notes_len];
    for (row, r) in recs.iter().enumerate() {
        if let Some(i) = r.note {
            map[i] = row;
        }
    }
    map
}

fn expand_table_512() -> &'static [f32] {
    static TABLE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        const WIDTH: usize = 512;
        const QUARTER: usize = 128;
        let mut table = vec![0f32; 101 * WIDTH];
        for pos in 0..=100 {
            let p = pos as f32;
            for c in 0..WIDTH {
                let j = c % QUARTER;
                let freq = (1. + (j as f32 * 7.) / (QUARTER - 1) as f32).round_ties_even();
                let angle = (((freq / 100.) * p) * 2.) * std::f32::consts::PI;
                table[pos * WIDTH + c] = if (c / QUARTER).is_multiple_of(2) {
                    angle.sin()
                } else {
                    angle.cos()
                };
            }
        }
        table
    })
}

pub(super) fn expand_range(
    encoded: &Tensor,
    recs: &[Record],
    range: std::ops::Range<usize>,
) -> Tensor {
    let width = encoded.shape[2];
    let quarter = width / 4;
    let mut out = vec![0.; range.len() * width];
    let first_record = recs.partition_point(|r| r.start + r.length <= range.start);
    if width == 512 {
        let table = expand_table_512();
        let mut row_buf = [0f32; 512];
        for (idx, r) in recs[first_record..].iter().enumerate() {
            if r.start >= range.end {
                break;
            }
            if r.note.is_none() {
                continue;
            }
            let i = first_record + idx;
            for (c, dst) in row_buf.iter_mut().enumerate() {
                *dst = encoded.get(i * 512 + c);
            }
            for frame in range.start.max(r.start)..range.end.min(r.start + r.length) {
                let t = frame - r.start;
                let first_half = &table[t.min(100) * 512..t.min(100) * 512 + 256];
                let second_half = &table[(r.length - 1 - t).min(100) * 512 + 256
                    ..(r.length - 1 - t).min(100) * 512 + 512];
                let dst = &mut out[(frame - range.start) * 512..(frame - range.start + 1) * 512];
                for ((d, &b), &e) in dst[..256].iter_mut().zip(first_half).zip(&row_buf[..256]) {
                    *d = half::f16::from_f32(b * e).to_f32();
                }
                for ((d, &b), &e) in dst[256..].iter_mut().zip(second_half).zip(&row_buf[256..]) {
                    *d = half::f16::from_f32(b * e).to_f32();
                }
            }
        }
        return Tensor::new(vec![1, range.len(), width], out);
    }
    for (idx, r) in recs[first_record..].iter().enumerate() {
        if r.start >= range.end {
            break;
        }
        if r.note.is_none() {
            continue;
        }
        let i = first_record + idx;
        for frame in range.start.max(r.start)..range.end.min(r.start + r.length) {
            let t = frame - r.start;
            for c in 0..width {
                let j = c % quarter;
                let freq = (1. + (j as f32 * 7.) / (quarter - 1) as f32).round_ties_even();
                let pos = if c < 2 * quarter { t } else { r.length - 1 - t }.min(100) as f32;
                let angle = (((freq / 100.) * pos) * 2.) * std::f32::consts::PI;
                let basis = if (c / quarter).is_multiple_of(2) {
                    angle.sin()
                } else {
                    angle.cos()
                };
                out[(frame - range.start) * width + c] =
                    half::f16::from_f32(basis * encoded.get(i * width + c)).to_f32();
            }
        }
    }
    Tensor::new(vec![1, range.len(), width], out)
}
pub(super) struct PitchAssembler {
    notes: Vec<Note>,
    frames: usize,
    offset: usize,
    raw_midi: Vec<f32>,
    fallback: Vec<f32>,
    targets: Vec<f32>,
    controlled: Option<Vec<f32>>,
}

impl PitchAssembler {
    pub fn new(notes: Vec<Note>, frames: usize, offset: usize) -> Self {
        let fallback = fallback_pitch(&notes, offset..frames);
        let targets = pitch_controls::targets(&notes, offset, frames);
        Self {
            notes,
            frames,
            offset,
            raw_midi: Vec::new(),
            fallback,
            targets,
            controlled: None,
        }
    }

    pub fn push_raw(&mut self, raw: &Tensor) {
        self.raw_midi.extend(
            (0..raw.len()).map(|i| (((raw.get(i) as f64 / 440.).log2() * 12.) + 69.) as f32),
        );
    }

    pub fn raw_len(&self) -> usize {
        self.raw_midi.len()
    }

    /// Boundary corrections interpolate between all targets in the native island.
    /// Only islands containing edits need the complete raw pitch horizon.
    pub fn required_raw_end(&self, streaming_end: usize) -> usize {
        if self.targets.is_empty() { streaming_end } else { self.frames }
    }

    pub fn assemble_until(&mut self, assembled_end_local: usize, out_pitch: &mut Vec<f32>, out_midi: &mut Vec<f32>) {
        if !self.targets.is_empty() && self.controlled.is_none() {
            let mut values = (0..self.frames - self.offset)
                .map(|frame| self.generated_pitch(frame))
                .collect::<Vec<_>>();
            pitch_controls::blend(&mut values, &self.targets);
            self.controlled = Some(values);
        }
        let start = out_pitch.len();
        out_pitch.reserve(assembled_end_local.saturating_sub(start));
        for frame in start..assembled_end_local {
            let midi = self.controlled.as_ref().map_or_else(
                || self.generated_pitch(frame), |values| values[frame],
            );
            out_midi.push(midi);
            out_pitch.push((((midi as f64 - 69.) / 12.).exp2() * 440.) as f32);
        }
    }

    fn generated_pitch(&self, local_t: usize) -> f32 {
        const WEIGHTS: [f32; 6] = [
            0.146_446_62_f32,
            0.499_999_97,
            0.853_553_4,
            0.853_553_4,
            0.499_999_97,
            0.146_446_62,
        ];
        let raw_len = self.raw_midi.len();
        let v = self.raw_midi[local_t];
        let smoothed = if !v.is_finite() {
            v
        } else {
            let (mut sum, mut total) = (0f32, 0f32);
            for (delta, w) in [-3isize, -2, -1, 1, 2, 3].into_iter().zip(WEIGHTS) {
                let j = local_t as isize + delta;
                if j < 0 || j >= raw_len as isize || !self.raw_midi[j as usize].is_finite() {
                    continue;
                }
                let mut diff = self.raw_midi[j as usize] - v;
                let mag = diff.abs();
                if mag > 0.06 {
                    diff = if mag >= 0.149_999_99 {
                        0.
                    } else {
                        (((0.149_999_99 - mag) * 0.06) / 0.089_999_99).copysign(diff)
                    };
                }
                sum += w * diff;
                total += w;
            }
            if total > 0. { v + sum / total } else { v }
        };
        let global_t = (self.offset + local_t).min(self.frames.saturating_sub(1));
        let first_note = self
            .notes
            .partition_point(|n| n.start + n.length + 100 <= global_t);
        let (mut sums, mut ws) = (0f64, 0f64);
        for n in &self.notes[first_note..] {
            if n.start.saturating_sub(100) > global_t {
                break;
            }
            let w = if global_t < n.start {
                ((global_t as f64 - (n.start as f64 - 100.)) / 100.).powi(4)
            } else if global_t >= n.start + n.length {
                ((n.start + n.length + 100 - global_t) as f64 / 100.).powi(4)
            } else {
                1.
            };
            let relative = smoothed - n.pitch as f32;
            let restored = relative + n.pitch as f32;
            sums += restored as f64 * w;
            ws += w;
        }
        if ws > 1e-5 {
            (sums / ws.max(1e-5)) as f32
        } else {
            self.fallback[global_t - self.offset]
        }
    }
}
