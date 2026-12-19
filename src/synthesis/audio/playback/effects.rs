use super::Retired;
use crate::synthesis::audio::effects::{BLOCK_FRAMES, VoiceEffects, VoiceInput};
use std::sync::{Arc, mpsc::SyncSender};

struct Block {
    start: usize,
    frames: usize,
    primary: [[f32; 2]; BLOCK_FRAMES],
    aspiration: [[f32; 2]; BLOCK_FRAMES],
}

impl Default for Block {
    fn default() -> Self {
        Self {
            start: 0,
            frames: 0,
            primary: [[0.0; 2]; BLOCK_FRAMES],
            aspiration: [[0.0; 2]; BLOCK_FRAMES],
        }
    }
}

impl Block {
    fn sample_components(&self, frame: usize) -> Option<([f32; 2], [f32; 2])> {
        frame
            .checked_sub(self.start)
            .filter(|offset| *offset < self.frames)
            .map(|offset| (self.primary[offset], self.aspiration[offset]))
    }
}

pub(super) struct EffectState {
    pub source: VoiceEffects,
    input: Option<Arc<dyn VoiceInput>>,
    current: Block,
    next: Block,
    gains: Option<[f32; 2]>,
}

impl EffectState {
    pub fn new(source: VoiceEffects) -> Self {
        Self {
            source,
            input: None,
            current: Block::default(),
            next: Block::default(),
            gains: None,
        }
    }

    pub fn begin_buffer(&mut self, drop_tx: &SyncSender<Retired>) {
        let Some(input) = self.source.input() else {
            return;
        };
        if self
            .input
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, &input))
        {
            return;
        }
        if let Some(previous) = self.input.replace(input) {
            let _ = drop_tx.try_send(Retired::EffectInput(previous));
        }
    }

    pub fn retire(self, drop_tx: &SyncSender<Retired>) {
        if let Some(input) = self.input {
            let _ = drop_tx.try_send(Retired::EffectInput(input));
        }
        let _ = drop_tx.try_send(Retired::EffectSource(self.source));
    }

    fn load(
        &mut self,
        start: usize,
        next: bool,
        drop_tx: &SyncSender<Retired>,
    ) -> Option<([f32; 2], [f32; 2])> {
        let input = self.input.as_deref()?;
        if start >= input.end_frame() {
            return Some(([0.0; 2], [0.0; 2]));
        }
        let block = if next {
            &mut self.next
        } else {
            &mut self.current
        };
        let (frames, retired) = self.source.process_components(
            input,
            start,
            &mut block.primary,
            &mut block.aspiration,
        )?;
        if let Some(processor) = retired {
            let _ = drop_tx.try_send(Retired::EffectProcessor(processor));
        }
        block.start = start;
        block.frames = frames;
        block.sample_components(start)
    }

    fn frame(
        &mut self,
        frame: usize,
        drop_tx: &SyncSender<Retired>,
    ) -> Option<([f32; 2], [f32; 2])> {
        if let Some(sample) = self.current.sample_components(frame) {
            return Some(sample);
        }
        if let Some(sample) = self.next.sample_components(frame) {
            std::mem::swap(&mut self.current, &mut self.next);
            self.next.frames = 0;
            return Some(sample);
        }
        self.next.frames = 0;
        self.load(frame, false, drop_tx)
    }

    pub fn sample(
        &mut self,
        position: f64,
        coefficient: f32,
        drop_tx: &SyncSender<Retired>,
    ) -> Option<[f32; 2]> {
        let (p, a) = self.sample_components(position, coefficient, drop_tx)?;
        Some([p[0] + a[0], p[1] + a[1]])
    }

    pub fn sample_components(
        &mut self,
        position: f64,
        coefficient: f32,
        drop_tx: &SyncSender<Retired>,
    ) -> Option<([f32; 2], [f32; 2])> {
        let frame = position.floor() as usize;
        let (mut p_val, mut a_val) = self.frame(frame, drop_tx)?;
        let fraction = position.fract() as f32;
        if fraction > 0.0 {
            let (next_p, next_a) = self
                .current
                .sample_components(frame + 1)
                .or_else(|| self.next.sample_components(frame + 1))
                .or_else(|| self.load(frame + 1, true, drop_tx))?;
            for channel in 0..2 {
                p_val[channel] += (next_p[channel] - p_val[channel]) * fraction;
                a_val[channel] += (next_a[channel] - a_val[channel]) * fraction;
            }
        }
        let target = self
            .source
            .live_gains
            .as_ref()
            .map_or(self.source.gains, |gains| {
                gains.get(self.source.pan_layout)
            });
        let gains = self.gains.get_or_insert(target);
        for channel in 0..2 {
            gains[channel] += (target[channel] - gains[channel]) * coefficient;
            p_val[channel] *= gains[channel];
            a_val[channel] *= gains[channel];
        }
        Some((p_val, a_val))
    }
}
