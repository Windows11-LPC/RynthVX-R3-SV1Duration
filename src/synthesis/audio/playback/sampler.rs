use super::Retired;
use super::effects::EffectState;
use crate::synthesis::audio::PlaybackSource;
use crate::synthesis::audio::live::{LIVE_BLOCK_FRAMES, LiveAudio, LiveBlock};
use crate::synthesis::audio::metronome::MetronomeSampler;
use crate::synthesis::audio::source::MorphAudio;
use std::sync::{Arc, mpsc::SyncSender};

type Block = (usize, u64, Arc<LiveBlock>);

pub(super) struct VocalState {
    source_ptr: usize,
    current: Option<Block>,
    next: Option<Block>,
    gains: Option<[f32; 2]>,
}

pub(super) struct MorphState {
    key: u64,
    snapshot: Option<(u64, Arc<MorphAudio>)>,
    gains: Option<[f32; 2]>,
}

pub(super) struct ActiveLayer {
    index: usize,
    gain_slot: usize,
    target: [f32; 2],
}

#[derive(Default)]
pub(super) struct MixState {
    session_ptr: usize,
    vocals: Vec<VocalState>,
    morphs: Vec<MorphState>,
    layer_gains: Vec<(u64, [f32; 2])>,
    active_layers: Vec<ActiveLayer>,
    effects: Vec<EffectState>,
}

impl MixState {
    pub fn reset_session(&mut self, session_ptr: usize, drop_tx: &SyncSender<Retired>) {
        if self.session_ptr != session_ptr {
            for vocal in self.vocals.drain(..) {
                if let Some((_, _, b)) = vocal.current {
                    let _ = drop_tx.try_send(Retired::Block(b));
                }
                if let Some((_, _, b)) = vocal.next {
                    let _ = drop_tx.try_send(Retired::Block(b));
                }
            }
            for morph in self.morphs.drain(..) {
                if let Some((_, m)) = morph.snapshot {
                    let _ = drop_tx.try_send(Retired::Morph(m));
                }
            }
            self.layer_gains.clear();
            for effect in self.effects.drain(..) { effect.retire(drop_tx); }
            self.active_layers.clear();
            self.session_ptr = session_ptr;
        }
    }

    fn layer_gain_slot(&mut self, key: u64, initial: [f32; 2]) -> usize {
        if let Some(pos) = self.layer_gains.iter().position(|(k, _)| *k == key) {
            pos
        } else {
            self.layer_gains.push((key, initial));
            self.layer_gains.len() - 1
        }
    }
}

pub(super) struct Sampler<'a> {
    source: &'a LiveAudio,
    state: &'a mut VocalState,
    drop_tx: &'a SyncSender<Retired>,
}

impl<'a> Sampler<'a> {
    fn fetch_block(&self, index: usize, cached: &Option<Block>) -> Option<Block> {
        let seq = self.source.block_seq(index)?;
        if let Some((cached_idx, cached_seq, block)) = cached
            && *cached_idx == index
            && *cached_seq == seq
        {
            return Some((*cached_idx, *cached_seq, Arc::clone(block)));
        }
        let (seq, block) = self.source.block_snapshot(index)?;
        Some((index, seq, block))
    }

    fn swap_block(slot: &mut Option<Block>, new: Block, drop_tx: &SyncSender<Retired>) {
        if let Some((_, _, old)) = slot.replace(new) {
            let _ = drop_tx.try_send(Retired::Block(old));
        }
    }

    pub fn sample(&mut self, position: f64) -> Option<[f32; 2]> {
        let left = position.floor() as usize;
        if left >= self.source.total_frames() {
            return Some([0.0; 2]);
        }
        let index = left / LIVE_BLOCK_FRAMES;
        let expected_seq = self.source.block_seq(index)?;
        let need_current = self
            .state
            .current
            .as_ref()
            .is_none_or(|(block, seq, _)| *block != index || *seq != expected_seq);
        if need_current {
            if let Some(next) = self.state.next.take() {
                if next.0 == index && next.1 == expected_seq {
                    Self::swap_block(&mut self.state.current, next, self.drop_tx);
                } else {
                    let _ = self.drop_tx.try_send(Retired::Block(next.2));
                    let fetched = self.fetch_block(index, &self.state.current)?;
                    Self::swap_block(&mut self.state.current, fetched, self.drop_tx);
                }
            } else {
                let fetched = self.fetch_block(index, &self.state.current)?;
                Self::swap_block(&mut self.state.current, fetched, self.drop_tx);
            }
        }
        let a = frame(&self.state.current.as_ref()?.2, left % LIVE_BLOCK_FRAMES)?;
        let fraction = position.fract();
        if fraction == 0.0 || left + 1 == self.source.total_frames() {
            return Some(a);
        }
        let right = left + 1;
        let b = if right / LIVE_BLOCK_FRAMES == index {
            frame(&self.state.current.as_ref()?.2, right % LIVE_BLOCK_FRAMES)?
        } else {
            let next_seq = self.source.block_seq(index + 1)?;
            if self
                .state
                .next
                .as_ref()
                .is_none_or(|(idx, seq, _)| *idx != index + 1 || *seq != next_seq)
            {
                let fetched = self.fetch_block(index + 1, &self.state.next)?;
                Self::swap_block(&mut self.state.next, fetched, self.drop_tx);
            }
            frame(&self.state.next.as_ref()?.2, 0)?
        };
        Some(std::array::from_fn(|channel| {
            (f64::from(a[channel]) * (1.0 - fraction) + f64::from(b[channel]) * fraction) as f32
        }))
    }
}

pub(super) struct MixSampler<'a> {
    source: &'a PlaybackSource,
    state: &'a mut MixState,
    drop_tx: &'a SyncSender<Retired>,
    metronome: Option<MetronomeSampler<'a>>,
    gain_coeff: f32,
}

impl<'a> MixSampler<'a> {
    pub fn new(
        source: &'a PlaybackSource,
        state: &'a mut MixState,
        drop_tx: &'a SyncSender<Retired>,
        start_frame: usize,
        end_frame: usize,
        gain_coeff: f32,
    ) -> Self {
        while state.vocals.len() > source.vocals.len() {
            if let Some(vocal) = state.vocals.pop() {
                if let Some((_, _, b)) = vocal.current {
                    let _ = drop_tx.try_send(Retired::Block(b));
                }
                if let Some((_, _, b)) = vocal.next {
                    let _ = drop_tx.try_send(Retired::Block(b));
                }
            }
        }
        for (idx, vocal) in source.vocals.iter().enumerate() {
            let ptr = Arc::as_ptr(vocal) as usize;
            let initial = vocal.gains();
            if idx < state.vocals.len() {
                if state.vocals[idx].source_ptr != ptr {
                    state.vocals[idx].source_ptr = ptr;
                    if let Some((_, _, b)) = state.vocals[idx].current.take() {
                        let _ = drop_tx.try_send(Retired::Block(b));
                    }
                    if let Some((_, _, b)) = state.vocals[idx].next.take() {
                        let _ = drop_tx.try_send(Retired::Block(b));
                    }
                }
                if state.vocals[idx].gains.is_none() {
                    state.vocals[idx].gains = Some(initial);
                }
            } else {
                state.vocals.push(VocalState {
                    source_ptr: ptr,
                    current: None,
                    next: None,
                    gains: Some(initial),
                });
            }
        }

        while state.morphs.len() > source.morphs.len() {
            if let Some(morph) = state.morphs.pop()
                && let Some((_, m)) = morph.snapshot
            {
                let _ = drop_tx.try_send(Retired::Morph(m));
            }
        }
        for (idx, morph) in source.morphs.iter().enumerate() {
            let key = morph.track_id;
            if idx < state.morphs.len() {
                if state.morphs[idx].key != key {
                    state.morphs[idx].key = key;
                    if let Some((_, m)) = state.morphs[idx].snapshot.take() {
                        let _ = drop_tx.try_send(Retired::Morph(m));
                    }
                    state.morphs[idx].gains = None;
                }
            } else {
                state.morphs.push(MorphState {
                    key,
                    snapshot: None,
                    gains: None,
                });
            }
        }

        while state.effects.len() > source.effects.len() {
            if let Some(effect) = state.effects.pop() { effect.retire(drop_tx); }
        }
        for (index, effect) in source.effects.iter().enumerate() {
            if index == state.effects.len() {
                state.effects.push(EffectState::new(effect.clone()));
            } else if state.effects[index].source.key() != effect.key() {
                let previous = std::mem::replace(&mut state.effects[index], EffectState::new(effect.clone()));
                previous.retire(drop_tx);
            } else {
                state.effects[index].source.gains = effect.gains;
                state.effects[index].source.pan_layout = effect.pan_layout;
                state.effects[index].source.live_gains = effect.live_gains.clone();
            }
            state.effects[index].begin_buffer(drop_tx);
        }
        state.active_layers.clear();
        for (index, (layer, gains)) in source.layers.iter().zip(&source.layer_gains).enumerate() {
            let layer_start = layer.start_frame.max(0) as usize;
            let layer_end = layer.end_frame();
            if layer_end < start_frame || layer_start > end_frame {
                continue;
            }
            let track = gains
                .as_ref()
                .map_or(layer.gains, |tg| tg.get(layer.pan_layout()));
            let mic = layer.mic_gains.as_ref().map_or([1.0; 2], |mg| mg.get());
            let target = [track[0] * mic[0], track[1] * mic[1]];
            let mic_key = layer
                .mic_gains
                .as_ref()
                .map_or(0, |mg| Arc::as_ptr(mg) as u64);
            let key = layer.track_id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ mic_key;
            let gain_slot = state.layer_gain_slot(key, target);
            state.active_layers.push(ActiveLayer {
                index,
                gain_slot,
                target,
            });
        }

        Self {
            source,
            state,
            drop_tx,
            metronome: source.metronome.as_deref().map(MetronomeSampler::new),
            gain_coeff,
        }
    }

    pub fn sample(&mut self, position: f64) -> Option<[f32; 2]> {
        let mut output = [0.0; 2];
        self.sample_internal(position, |_, primary, aspiration| {
            output[0] += primary[0] + aspiration[0];
            output[1] += primary[1] + aspiration[1];
        })?;
        Some(output)
    }

    pub(crate) fn sample_routed(
        &mut self,
        position: f64,
        isolate_aspiration: bool,
        per_track: bool,
        mut track_bus: impl FnMut(u64) -> usize,
        out_buses: &mut [[f32; 2]],
    ) -> bool {
        let bus_count = out_buses.len();
        if bus_count == 0 {
            return true;
        }
        self.sample_internal(position, |track_id, primary, aspiration| {
            if per_track {
                let slot = if track_id == 0 { 0 } else { track_bus(track_id) };
                if isolate_aspiration {
                    let p_bus = (slot * 2).min(bus_count - 1);
                    let a_bus = (slot * 2 + 1).min(bus_count - 1);
                    out_buses[p_bus][0] += primary[0];
                    out_buses[p_bus][1] += primary[1];
                    out_buses[a_bus][0] += aspiration[0];
                    out_buses[a_bus][1] += aspiration[1];
                } else {
                    let bus = slot.min(bus_count - 1);
                    out_buses[bus][0] += primary[0] + aspiration[0];
                    out_buses[bus][1] += primary[1] + aspiration[1];
                }
            } else if isolate_aspiration {
                out_buses[0][0] += primary[0];
                out_buses[0][1] += primary[1];
                let asp_bus = 1.min(bus_count - 1);
                out_buses[asp_bus][0] += aspiration[0];
                out_buses[asp_bus][1] += aspiration[1];
            } else {
                out_buses[0][0] += primary[0] + aspiration[0];
                out_buses[0][1] += primary[1] + aspiration[1];
            }
        })
        .is_some()
    }

    fn sample_internal(
        &mut self,
        position: f64,
        mut sink: impl FnMut(u64, [f32; 2], [f32; 2]),
    ) -> Option<()> {
        let frame_idx = position.floor() as usize;
        if self.source.pending.iter().any(|r| r.contains(&frame_idx)) {
            return None;
        }
        if let Some(piano) = &self.source.piano {
            let s = piano.sample(position)?;
            sink(0, s, [0.0; 2]);
        }
        let coeff = self.gain_coeff;
        for (vocal_source, vocal_state) in self.source.vocals.iter().zip(&mut self.state.vocals) {
            let sample = {
                let mut sampler = Sampler {
                    source: vocal_source,
                    state: vocal_state,
                    drop_tx: self.drop_tx,
                };
                sampler.sample(position)?
            };
            let target = vocal_source.gains();
            let smoothed = vocal_state.gains.get_or_insert(target);
            smoothed[0] += (target[0] - smoothed[0]) * coeff;
            smoothed[1] += (target[1] - smoothed[1]) * coeff;
            sink(
                vocal_source.track_id,
                [sample[0] * smoothed[0], sample[1] * smoothed[1]],
                [0.0; 2],
            );
        }
        for active in &self.state.active_layers {
            let layer = &self.source.layers[active.index];
            let smoothed = &mut self.state.layer_gains[active.gain_slot].1;
            smoothed[0] += (active.target[0] - smoothed[0]) * coeff;
            smoothed[1] += (active.target[1] - smoothed[1]) * coeff;
            if smoothed[0].abs() < 1e-6 && smoothed[1].abs() < 1e-6
                && active.target[0] == 0.0
                && active.target[1] == 0.0
            {
                continue;
            }
            let (p, a) = layer.sample_components_with_gains(position, *smoothed);
            sink(layer.track_id, p, a);
        }
        for (morph, morph_state) in self.source.morphs.iter().zip(&mut self.state.morphs) {
            let seq = morph.seq();
            if morph_state
                .snapshot
                .as_ref()
                .is_none_or(|(cached_seq, _)| *cached_seq != seq)
            {
                let fresh = morph.snapshot()?;
                if let Some((_, old)) = morph_state.snapshot.replace(fresh) {
                    let _ = self.drop_tx.try_send(Retired::Morph(old));
                }
            }
            let snapshot = &morph_state.snapshot.as_ref()?.1;
            let (raw, target) = snapshot.sample(position, morph.live_gains_ref())?;
            let smoothed = morph_state.gains.get_or_insert(target);
            smoothed[0] += (target[0] - smoothed[0]) * coeff;
            smoothed[1] += (target[1] - smoothed[1]) * coeff;
            sink(
                morph.track_id,
                [raw[0] * smoothed[0], raw[1] * smoothed[1]],
                [0.0; 2],
            );
        }
        for effect in &mut self.state.effects {
            let (p, a) = effect.sample_components(position, coeff, self.drop_tx)?;
            sink(effect.source.track_id, p, a);
        }
        if let Some(metronome) = &mut self.metronome {
            let click = metronome.sample(position);
            sink(0, [click, click], [0.0; 2]);
        }
        Some(())
    }
}

fn frame(block: &LiveBlock, frame: usize) -> Option<[f32; 2]> {
    match block {
        LiveBlock::Pending => None,
        LiveBlock::Silence => Some([0.0; 2]),
        LiveBlock::Pcm(samples) => Some([samples[frame * 2], samples[frame * 2 + 1]]),
    }
}
