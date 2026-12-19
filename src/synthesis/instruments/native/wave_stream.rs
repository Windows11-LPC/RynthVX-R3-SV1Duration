#[path = "wave_stream/pitch.rs"]
mod pitch;

use super::{
    Result,
    archive::Archive,
    features::{PhaseCursor, PitchFeatures},
    id,
    program::Program,
    render::{PROGRAMS, WAVE_PROGRAM},
    score::{Note, PitchAssembler},
    stream::{Graph, buffer::slice},
    tensor::Tensor,
};
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Default streaming block length (128 frames).
const BLOCK: usize = 128;
/// Stage-4 floor block profile size (128 frames).
const STAGE4_BLOCK: usize = 128;
const HOP: usize = 240;
/// Warmup length in frames for Stage 5+6+Wave (aligned to 4).
const WAVE_WARMUP_FRAMES: usize = 32;
/// Split silent gaps >= 201 frames and pad active spans by +/-100 frames.
const SILENCE_GAP_FRAMES: usize = 200;
const ISLAND_PAD_FRAMES: usize = 100;

/// The same pitch graph, island clock and assembler as waveform synthesis,
/// without running excitation, timbre or waveform stages during an edit.
pub(super) fn preview_pitch(
    main: &Arc<Archive>,
    notes: &[Note],
    features: &PitchFeatures,
    frames: usize,
    ambient: u32,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<f32>> {
    let mut values = vec![f32::NAN; frames];
    for island in active_islands(notes, 0..frames, frames) {
        let mut stream = pitch::PitchStream::new(
            main, notes, features, frames, island.clone(), ambient, false, cancel.clone(),
        )?;
        let visible_start = island.start - stream.s4_begin;
        stream.ensure_s5(visible_start + island.len() - stream.s4_lead, &[], &cancel)?;
        values[island.clone()].copy_from_slice(
            &stream.display_midi[visible_start..visible_start + island.len()],
        );
    }
    Ok(values)
}

/// Splits `window` into active note islands separated by silences longer than `SILENCE_GAP_FRAMES`,
/// padding each merged note span by `+/-ISLAND_PAD_FRAMES`.
pub(crate) fn active_islands(
    notes: &[Note],
    window: Range<usize>,
    total_frames: usize,
) -> Vec<Range<usize>> {
    if window.start >= window.end || notes.is_empty() {
        return Vec::new();
    }
    let mut spans: Vec<(usize, usize)> = notes
        .iter()
        .filter(|n| n.length > 0)
        .map(|n| (n.start, (n.start + n.length).min(total_frames)))
        .collect();
    if spans.is_empty() {
        return Vec::new();
    }
    spans.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in spans {
        if let Some(last) = merged.last_mut()
            && s <= last.1.saturating_add(SILENCE_GAP_FRAMES)
        {
            last.1 = last.1.max(e);
        } else {
            merged.push((s, e));
        }
    }
    merged
        .into_iter()
        .filter_map(|(s, e)| {
            let ps = s.saturating_sub(ISLAND_PAD_FRAMES).max(window.start);
            let pe = (e.saturating_add(ISLAND_PAD_FRAMES))
                .min(total_frames)
                .min(window.end);
            (ps < pe).then_some(ps..pe)
        })
        .collect()
}

struct SegmentStream {
    seg: Range<usize>,
    s5_begin: usize,
    total_frames: usize,
    pitch_gen: pitch::PitchStream,
    latent: Graph,
    physical: Graph,
    waveform: Graph,
    vibrato: Option<super::resonance::Resonance>,
    skip_samples: usize,
    target_end_samples: usize,
    published: usize,
    pitch_emitted: usize,
}

impl SegmentStream {
    #[allow(clippy::too_many_arguments)]
    fn new(
        main: &Arc<Archive>,
        wave_archive: &Arc<Archive>,
        pitch_gen: pitch::PitchStream,
        features: &super::score::latent::Features,
        total_frames: usize,
        seg: Range<usize>,
        ambient: u32,
        explicit_phase: bool,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self> {
        let s5_begin = if seg.start > WAVE_WARMUP_FRAMES {
            (seg.start - WAVE_WARMUP_FRAMES) & !3
        } else {
            0
        };
        let s5_end = (seg.end + WAVE_WARMUP_FRAMES).min(total_frames);
        let s5_win_frames = s5_end - s5_begin;
        let vibrato = if explicit_phase {
            Some(super::resonance::Resonance::read(main, ambient)?)
        } else {
            None
        };

        let inputs = features.shapes(s5_win_frames);
        let latent = Graph::new(
            Program::new(main.clone(), id(PROGRAMS[5]), cancel.clone())?,
            &inputs,
            &[420, 430],
            BLOCK,
            false,
            cancel.clone(),
        )?;
        let width = latent.shape(420)?[2] + latent.shape(430)?[2] + 1;
        let inputs = HashMap::from([(500, vec![1, s5_win_frames, width])]);
        let physical = Graph::new(
            Program::new(main.clone(), id(PROGRAMS[6]), cancel.clone())?,
            &inputs,
            &[520, 530, 540],
            BLOCK,
            false,
            cancel.clone(),
        )?;
        let width = physical.shape(520)?[2]
            + physical.shape(530)?[2]
            + physical.shape(540)?[2]
            + 2
            + vibrato
                .as_ref()
                .map_or(0, |resonance| resonance.width() + 1);
        let inputs = HashMap::from([
            (900, vec![1, s5_win_frames, width]),
            (910, vec![1, s5_win_frames, 4]),
        ]);
        let waveform = Graph::new(
            Program::new(wave_archive.clone(), id(WAVE_PROGRAM), cancel.clone())?,
            &inputs,
            &[931, 941],
            BLOCK,
            false,
            cancel,
        )?;
        let skip_samples = (seg.start - s5_begin) * HOP;
        let target_end_samples = (seg.end - s5_begin) * HOP;
        Ok(Self {
            seg,
            s5_begin,
            total_frames,
            pitch_gen,
            latent,
            physical,
            waveform,
            vibrato,
            skip_samples,
            target_end_samples,
            published: 0,
            pitch_emitted: 0,
        })
    }

    fn advance(
        &mut self,
        features: &super::score::latent::Features,
        seeds: &Tensor,
        tone: &[f32],
        pitch_out: &mut Vec<f32>,
        cancel: Arc<AtomicBool>,
        emit: &mut impl FnMut(Vec<f32>) -> Result<()>,
    ) -> Result<bool> {
        self.latent.set_cancel(cancel.clone());
        self.physical.set_cancel(cancel.clone());
        self.waveform.set_cancel(cancel.clone());
        self.pitch_gen.set_cancel(cancel.clone());
        let total = self.waveform.shape(931)?[1];
        if self.waveform.shape(941)? != self.waveform.shape(931)? {
            return Err("Instrument source clocks disagree".into());
        }
        let target_total = self.target_end_samples.min(total);
        let end = (self.published + BLOCK * HOP).min(target_total);
        if end == self.published {
            return Ok(true);
        }

        let pitch_gen = &mut self.pitch_gen;
        let latent = &mut self.latent;
        let physical = &mut self.physical;
        let vibrato = &self.vibrato;
        let s5_begin = self.s5_begin;
        let s5_begin4 = s5_begin / 4;
        let mut input = |tag, range: Range<usize>| {
            if tag == 910 {
                return slice(seeds, (s5_begin + range.start)..(s5_begin + range.end));
            }
            if tag != 900 {
                return Err("Unknown instrument waveform input".into());
            }
            let (excitation, timbre, dynamics) = {
                let mut phys_input = |tag, phys_range: Range<usize>| {
                    if tag != 500 {
                        return Err("Unknown instrument physical input".into());
                    }
                    let mut lat_input = |tag, lat_range: Range<usize>| {
                        if tag == 400 {
                            pitch_gen.ensure_s5(lat_range.end, tone, &cancel)?;
                            let s4_a = pitch_gen.s4_lead + lat_range.start;
                            let s4_b = pitch_gen.s4_lead + lat_range.end;
                            features.read(
                                tag,
                                (s5_begin + lat_range.start)..(s5_begin + lat_range.end),
                                &pitch_gen.conditioning_pitch[s4_a..s4_b],
                            )
                        } else {
                            features.read(
                                tag,
                                (s5_begin4 + lat_range.start)..(s5_begin4 + lat_range.end),
                                &[],
                            )
                        }
                    };
                    let excitation = latent.read(420, phys_range.clone(), &mut lat_input)?;
                    let conditioning = latent.read(430, phys_range.clone(), &mut lat_input)?;
                    pitch_gen.ensure_s5(phys_range.end, tone, &cancel)?;
                    let s4_a = pitch_gen.s4_lead + phys_range.start;
                    let s4_b = pitch_gen.s4_lead + phys_range.end;
                    let cond_pitch = Tensor::new(
                        vec![1, phys_range.len(), 1],
                        pitch_gen.conditioning_pitch[s4_a..s4_b].to_vec(),
                    );
                    Tensor::concat(&[&excitation, &conditioning, &cond_pitch], 2)
                };
                let excitation = physical.read(520, range.clone(), &mut phys_input)?;
                let timbre = physical.read(540, range.clone(), &mut phys_input)?;
                let dynamics = physical.read(530, range.clone(), &mut phys_input)?;
                (excitation, timbre, dynamics)
            };
            pitch_gen.ensure_s5(range.end, tone, &cancel)?;
            let s4_a = pitch_gen.s4_lead + range.start;
            let s4_b = pitch_gen.s4_lead + range.end;
            let clock = Tensor::new(
                vec![1, range.len(), 1],
                range.clone().map(|v| (s5_begin + v) as f32).collect(),
            );
            let pitch = Tensor::new(
                vec![1, range.len(), 1],
                pitch_gen.pitch[s4_a..s4_b].to_vec(),
            );
            if let Some(resonance) = vibrato {
                let resonance = resonance.block((s5_begin + range.start)..(s5_begin + range.end));
                let s4_pa = pitch_gen.s4_lead + range.start;
                let s4_pb = pitch_gen.s4_lead + range.end;
                let phase = Tensor::new(
                    vec![1, range.len(), 1],
                    pitch_gen.phase_buf[s4_pa..s4_pb].to_vec(),
                );
                Tensor::concat(
                    &[
                        &excitation,
                        &resonance,
                        &timbre,
                        &pitch,
                        &dynamics,
                        &clock,
                        &phase,
                    ],
                    2,
                )
            } else {
                Tensor::concat(&[&excitation, &timbre, &pitch, &dynamics, &clock], 2)
            }
        };

        let primary = self.waveform.read(931, self.published..end, &mut input)?;
        let noise = self.waveform.read(941, self.published..end, &mut input)?;
        let skip = self.skip_samples.saturating_sub(self.published);
        let produced = end - self.published;
        if skip < produced {
            let mut sources = Vec::with_capacity((produced - skip) * 8);
            for frame in skip..produced {
                for value in [&primary, &noise] {
                    sources.extend((0..4).map(|channel| value.get(frame * 4 + channel)));
                }
            }
            super::completion::apply(
                &mut sources,
                self.s5_begin * HOP + self.published + skip,
                self.total_frames * HOP,
                8,
            );
            emit(sources)?;
        }
        self.published = end;
        self.waveform.release_consumed();
        self.physical.release_consumed();
        self.latent.release_consumed();
        let target_offset = self.seg.start - self.pitch_gen.s4_begin;
        let target_len = self.seg.end - self.seg.start;
        let avail = self
            .pitch_gen
            .pitch
            .len()
            .saturating_sub(target_offset)
            .min(target_len);
        if avail > self.pitch_emitted {
            pitch_out.extend_from_slice(
                &self.pitch_gen.display_midi[target_offset + self.pitch_emitted..target_offset + avail],
            );
            self.pitch_emitted = avail;
        }
        Ok(end == target_total)
    }
}

pub struct WaveStream {
    main: Arc<Archive>,
    wave_archive: Arc<Archive>,
    features: super::score::latent::Features,
    notes: Vec<Note>,
    pitch_features: PitchFeatures,
    tone: Vec<f32>,
    seeds: Tensor,
    total_frames: usize,
    eval_window: Range<usize>,
    ambient: u32,
    explicit_phase: bool,
    islands: VecDeque<Range<usize>>,
    active: Option<SegmentStream>,
    cursor_sample: usize,
    total_window_samples: usize,
    pitch_buf: Vec<f32>,
    pitch_sent: usize,
    pub controls: Vec<super::super::EffectiveNote>,
}

impl WaveStream {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_window(
        main: Arc<Archive>,
        wave_archive: Arc<Archive>,
        notes: Vec<Note>,
        pitch_features: PitchFeatures,
        features: super::score::latent::Features,
        seeds: Tensor,
        tone: Vec<f32>,
        total_frames: usize,
        eval_window: Range<usize>,
        ambient: u32,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self> {
        let explicit_phase = super::protocol::Protocol::waveform(&wave_archive)?.explicit_vibrato();
        let ranges = active_islands(&notes, eval_window.clone(), total_frames);
        if cancel.load(Ordering::Acquire) {
            return Err("Instrument synthesis cancelled".into());
        }
        let islands = ranges.into();
        let total_window_samples = eval_window.len() * HOP;
        Ok(Self {
            main,
            wave_archive,
            features,
            notes,
            pitch_features,
            tone,
            seeds,
            total_frames,
            eval_window,
            ambient,
            explicit_phase,
            islands,
            active: None,
            cursor_sample: 0,
            total_window_samples,
            pitch_buf: Vec::new(),
            pitch_sent: 0,
            controls: Vec::new(),
        })
    }

    pub fn ready(&self) -> usize {
        self.cursor_sample
    }

    pub fn take_new_pitch(&mut self) -> (usize, &[f32]) {
        let start = self.pitch_sent;
        self.pitch_sent = self.pitch_buf.len();
        (
            self.eval_window.start + start,
            &self.pitch_buf[start..self.pitch_sent],
        )
    }

    pub fn advance(
        &mut self,
        cancel: Arc<AtomicBool>,
        emit: &mut impl FnMut(usize, Vec<f32>) -> Result<()>,
    ) -> Result<bool> {
        if cancel.load(Ordering::Acquire) {
            return Err("Instrument synthesis cancelled".into());
        }
        if self.cursor_sample >= self.total_window_samples {
            return Ok(true);
        }
        loop {
            if let Some(seg) = &mut self.active {
                let cursor_at = self.cursor_sample;
                let mut produced = 0usize;
                let seg_done = seg.advance(
                    &self.features,
                    &self.seeds,
                    &self.tone,
                    &mut self.pitch_buf,
                    cancel.clone(),
                    &mut |sources| {
                        let count = sources.len() / 8;
                        if count > 0 {
                            emit(cursor_at + produced, sources)?;
                            produced += count;
                        }
                        Ok(())
                    },
                )?;
                self.cursor_sample += produced;
                if seg_done {
                    self.active = None;
                }
                if produced > 0 || self.cursor_sample >= self.total_window_samples {
                    return Ok(self.cursor_sample >= self.total_window_samples);
                }
                // Warmup-only chunk (< skip_samples): advance once more to emit real samples.
                continue;
            }

            let next_start_sample = self
                .islands
                .front()
                .map_or(self.total_window_samples, |r| {
                    (r.start - self.eval_window.start) * HOP
                });
            if self.cursor_sample < next_start_sample {
                let end = (self.cursor_sample + BLOCK * HOP).min(next_start_sample);
                let count = end - self.cursor_sample;
                let cur_frame = self.eval_window.start + self.cursor_sample / HOP;
                let end_frame = self.eval_window.start + end.div_ceil(HOP);
                if end_frame > self.eval_window.start + self.pitch_buf.len() {
                    let need = end_frame - (self.eval_window.start + self.pitch_buf.len());
                    self.pitch_buf.resize(self.pitch_buf.len() + need, f32::NAN);
                }
                let _ = cur_frame;
                emit(self.cursor_sample, vec![0.0; count * 8])?;
                self.cursor_sample = end;
                return Ok(self.cursor_sample >= self.total_window_samples);
            }

            if let Some(island) = self.islands.pop_front() {
                let pitch = pitch::PitchStream::new(
                    &self.main,
                    &self.notes,
                    &self.pitch_features,
                    self.total_frames,
                    island.clone(),
                    self.ambient,
                    self.explicit_phase,
                    cancel.clone(),
                )?;
                self.active = Some(SegmentStream::new(
                    &self.main,
                    &self.wave_archive,
                    pitch,
                    &self.features,
                    self.total_frames,
                    island,
                    self.ambient,
                    self.explicit_phase,
                    cancel.clone(),
                )?);
            } else {
                return Ok(true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note_at(start: usize, length: usize) -> Note {
        Note {
            id: 0,
            start,
            length,
            pitch: 60.0,
            score_start: None,
            score_end: None,
            pitch_curve: Vec::new(),
            direction: String::new(),
            dynamic: 0.5,
            automatic_dynamics: false,
            automatic_articulations: false,
            articulations: Vec::new(),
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
            duration_ticks: 705_600_000,
            linked_before: false,
            linked_after: false,
            performance_origin: None,
            time_dispersion: 1.0,
            pitch_dispersion: 0.0,
        }
    }

    #[test]
    fn active_islands_splits_long_silence_gaps_and_pads_islands() {
        let notes = vec![
            note_at(200, 100), // 200..300
            note_at(500, 100), // gap = 200 <= 200 -> merges! 200..600 -> pad 100..700
            note_at(901, 100), // gap = 301 >= 201 -> splits! 901..1001 -> pad 801..1101
        ];
        let islands = active_islands(&notes, 0..1200, 1200);
        assert_eq!(islands, vec![100..700, 801..1101]);

        let sub = active_islands(&notes, 250..850, 1200);
        assert_eq!(sub, vec![250..700, 801..850]);
    }
}
