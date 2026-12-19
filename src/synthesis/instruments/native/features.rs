use super::{
    Result,
    score::{self, Note, Record},
    stream::buffer::slice,
    tensor::Tensor,
};
use std::{collections::HashMap, ops::Range};

pub(super) fn vibrato(timing: &Tensor, row: usize, note: &Note) -> Option<(f32, f32)> {
    let x = timing.get(row * 5 + 2);
    let y = timing.get(row * 5 + 3);
    Some(match (note.vibrato_hz, note.vibrato_phase) {
        (Some(hz), Some(phase)) => (hz, phase),
        (Some(hz), None) => (hz, 0.),
        (None, Some(phase)) => (5., phase),
        (None, None) => {
            if x.hypot(y) <= 0.5 {
                return None;
            }
            (timing.get(row * 5 + 4).clamp(4., 8.), y.atan2(x))
        }
    })
}

pub(crate) struct PitchFeatures {
    notes: Vec<Note>,
    records: Vec<Record>,
    segments: Vec<(usize, usize, usize, u32)>,
    note_to_row: Vec<usize>,
    vibratos: Vec<Option<(f32, f32)>>,
    encoded: Tensor,
    timing: Tensor,
    seeds: Tensor,
    seed_begin: usize,
    trill_vibrato: bool,
    players: usize,
    explicit_vibrato: bool,
    frames: usize,
    width: usize,
    targets: Vec<f32>,
}

impl PitchFeatures {
    pub fn new(
        notes: Vec<Note>,
        records: Vec<Record>,
        encoded: Tensor,
        timing: Tensor,
        trill_vibrato: bool,
        players: usize,
        explicit_vibrato: bool,
    ) -> Self {
        let frames = records.last().unwrap().start + records.last().unwrap().length;
        Self::new_range(
            notes,
            records,
            encoded,
            timing,
            trill_vibrato,
            players,
            explicit_vibrato,
            0..frames,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Native feature inputs and absolute frame interval"
    )]
    fn new_range(
        notes: Vec<Note>,
        records: Vec<Record>,
        encoded: Tensor,
        timing: Tensor,
        trill_vibrato: bool,
        players: usize,
        explicit_vibrato: bool,
        range: Range<usize>,
    ) -> Self {
        let frames = range.end;
        let segments = score::segments(&notes, frames);
        let note_to_row = score::note_to_row(notes.len(), &records);
        let mut seeds = vec![0.; range.len() * 4];
        for &(begin, end, i, context) in &segments {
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
            let draws = score::segment_seeds(&notes, i, context, 5, count);
            for t in first..last {
                let draw = if context == 1 { end - 1 - t } else { t - begin };
                let output = t - range.start;
                seeds[output * 4..(output + 1) * 4]
                    .copy_from_slice(&draws[draw * 4..(draw + 1) * 4]);
            }
        }
        let vibratos = if explicit_vibrato {
            notes
                .iter()
                .enumerate()
                .map(|(i, note)| vibrato(&timing, note_to_row[i], note))
                .collect()
        } else {
            Vec::new()
        };
        let width = if explicit_vibrato { 523 } else { 522 };
        let targets = score::pitch_targets(&notes, range.start, range.end);
        Self {
            notes,
            records,
            segments,
            note_to_row,
            vibratos,
            encoded,
            timing,
            seeds: Tensor::new(vec![1, range.len(), 4], seeds),
            seed_begin: range.start,
            trill_vibrato,
            players,
            explicit_vibrato,
            frames,
            width,
            targets,
        }
    }

    /// Native 73380 supplies one contiguous island of notes to feature factory 4fdb0.
    pub(super) fn island(&self, note_range: Range<usize>) -> Result<(Self, Range<usize>)> {
        let notes = self.notes[note_range.clone()].to_vec();
        let records = score::records(&notes)?;
        let range = notes[0].start.saturating_sub(100)
            ..notes.last().unwrap().start + notes.last().unwrap().length + 120;
        let rows: Vec<_> = records
            .iter()
            .map(|record| {
                record
                    .note
                    .map(|note| self.note_to_row[note_range.start + note])
            })
            .collect();
        let select = |tensor: &Tensor| {
            let width = tensor.shape[2];
            let mut values = vec![0.0; rows.len() * width];
            for (index, row) in rows.iter().enumerate() {
                if let Some(row) = row {
                    for channel in 0..width {
                        values[index * width + channel] = tensor.get(row * width + channel);
                    }
                }
            }
            Tensor::new(vec![1, rows.len(), width], values)
        };
        let encoded = select(&self.encoded);
        let timing = select(&self.timing);
        let features = Self::new_range(
            notes,
            records,
            encoded,
            timing,
            self.trill_vibrato,
            self.players,
            self.explicit_vibrato,
            range.clone(),
        );
        Ok((features, range))
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn shapes(&self, win_frames: usize) -> HashMap<u32, Vec<usize>> {
        HashMap::from([
            (200, vec![1, win_frames, self.width]),
            (201, vec![1, win_frames, 4]),
        ])
    }

    pub fn read(&self, tag: u32, global_range: Range<usize>) -> Result<Tensor> {
        match tag {
            201 => slice(
                &self.seeds,
                (global_range.start - self.seed_begin)..(global_range.end - self.seed_begin),
            ),
            200 => {
                let expanded =
                    score::expand_range(&self.encoded, &self.records, global_range.clone());
                let w = self.width;
                let mut out = vec![0.; global_range.len() * w];
                let pitch_nat = super::naturalness::pitch(self.players);
                for t in 0..global_range.len() {
                    out[t * w..t * w + 512].copy_from_slice(&expanded.data[t * 512..(t + 1) * 512]);
                    out[t * w + 512] = 0.5;
                    out[t * w + 517] = pitch_nat;
                    if let Some(&target) = self.targets.get(global_range.start + t - self.seed_begin)
                        && target.is_finite()
                    {
                        out[t * w + 515] = (((f64::from(target) - 69.0) / 12.0).exp2() * 440.0) as f32;
                        out[t * w + 516] = 1.0;
                    }
                }
                let first_seg = self
                    .segments
                    .partition_point(|&(_, end, _, _)| end <= global_range.start);
                for &(begin, end, i, context) in &self.segments[first_seg..] {
                    if begin >= global_range.end {
                        break;
                    }
                    let row = self.note_to_row[i];
                    let note = &self.notes[i];
                    let timing_row = self.timing.shape[2];
                    let timing_val = self.timing.get(row * timing_row + 1);
                    let trill = note
                        .articulations
                        .iter()
                        .find_map(|name| match name.as_str() {
                            "Trill Minor" => Some(0.5),
                            "Trill Major" => Some(1.),
                            _ => None,
                        });
                    if self.explicit_vibrato {
                        let vib = self.vibratos[i];
                        let auto_vib = self
                            .timing
                            .get(row * 5 + 2)
                            .hypot(self.timing.get(row * 5 + 3))
                            > 0.5;
                        for t in begin.max(global_range.start)..end.min(global_range.end) {
                            let row_out = &mut out
                                [(t - global_range.start) * w..(t - global_range.start + 1) * w];
                            row_out[512] = note.dynamic;
                            row_out[513] = timing_val;
                            let local_env = t.saturating_sub(note.start).min(note.length - 1);
                            let envelope =
                                note.vibrato_envelope.get(local_env).copied().unwrap_or(1.);
                            if trill.is_none() || self.trill_vibrato {
                                row_out[518] = note.vibrato_depth * envelope - 1.;
                            }
                            if context != 0 {
                                continue;
                            }
                            let local = t - begin;
                            row_out[514] = 1.;
                            row_out[519] = local as f32;
                            row_out[520] = (end - t - 1) as f32;
                            if let Some(interval) = trill
                                && local % 30 >= 14
                            {
                                row_out[521] = interval;
                            }
                            if (trill.is_none() || self.trill_vibrato)
                                && note.length > 20
                                && local >= 10
                                && local < note.length - 10
                                && let Some((hz, phase)) = vib
                            {
                                let lead = ((local as f32 - 10.) / 10.).clamp(0., 1.);
                                let tail =
                                    ((note.length as f32 - 10. - local as f32) / 10.).clamp(0., 1.);
                                let depth = note.vibrato_depth * envelope - 1.;
                                let gain = (lead * tail)
                                    * (depth + if auto_vib { 1. } else { 0. }).clamp(0., 1.);
                                let angle =
                                    (local as f64 * (f64::from(hz) * std::f64::consts::TAU)) / 200.
                                        - f64::from(phase);
                                row_out[522] = (angle.cos() * f64::from(gain)) as f32;
                            }
                        }
                    } else {
                        for t in begin.max(global_range.start)..end.min(global_range.end) {
                            let row_out = &mut out
                                [(t - global_range.start) * w..(t - global_range.start + 1) * w];
                            row_out[512] = note.dynamic;
                            let local_env = t.saturating_sub(note.start).min(note.length - 1);
                            let envelope = if note.vibrato_envelope.is_empty() {
                                1.0
                            } else {
                                note.vibrato_envelope[local_env]
                            };
                            if trill.is_none() || self.trill_vibrato {
                                row_out[518] = note.vibrato_depth * envelope - 1.0;
                                row_out[519] = note.vibrato_frequency;
                            }
                            row_out[513] = timing_val;
                            if context == 0 {
                                row_out[514] = 1.;
                                row_out[520] = (t - begin) as f32;
                                row_out[521] = (end - t - 1) as f32;
                            }
                        }
                    }
                }
                Ok(Tensor::new(vec![1, global_range.len(), w], out))
            }
            _ => Err("Unknown instrument pitch input".into()),
        }
    }
}

pub(super) struct PhaseCursor {
    seed: u32,
    previous: Option<f64>,
    angle: f64,
}

impl PhaseCursor {
    pub fn new(seed: u32) -> Self {
        Self {
            seed,
            previous: None,
            angle: 0.0,
        }
    }

    pub fn advance(&mut self, pitches: &[f32], out: &mut Vec<f32>) {
        use super::random::{M, pcg};
        let tau = std::f64::consts::TAU;
        out.reserve(pitches.len());
        let mut iter = pitches.iter().copied();
        if self.previous.is_none()
            && let Some(first) = iter.next()
        {
            let state = u64::from(self.seed)
                .wrapping_mul(M)
                .wrapping_add(0xc294138371cfd702);
            let next = state.wrapping_mul(M).wrapping_add(0xaca090a7);
            let uniform =
                (f64::from(pcg(next)) * 4294967296. + f64::from(pcg(state))) * 2f64.powi(-64);
            let prev = f64::from(first);
            let angle = super::oscillators::remainder(
                prev * tau / 48000. + (uniform * 840.) * std::f64::consts::PI,
                tau,
            );
            self.previous = Some(prev);
            self.angle = angle;
            out.push(angle as f32);
        }
        let mut prev = self.previous.unwrap_or(0.0);
        for value in iter {
            let current = f64::from(value);
            self.angle = super::oscillators::remainder(
                (prev + current) * 753.9822368615503 / 48000. + self.angle,
                tau,
            );
            out.push(self.angle as f32);
            prev = current;
        }
        self.previous = Some(prev);
    }
}
