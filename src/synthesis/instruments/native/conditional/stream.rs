type InputCallback<'a> = dyn FnMut(usize, Range<usize>, &mut Vec<f32>) -> Result<()> + 'a;

use super::super::{
    Result,
    stream::buffer::{Buffer, Pool},
    tensor::{accumulate, rows_mut},
};
use super::{Conditional, Scratch};
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

struct LayerState {
    residual: Buffer,
    skip: Buffer,
}

#[derive(Default)]
pub(crate) struct State {
    layers: Vec<LayerState>,
    source: Vec<f32>,
    scratch: Scratch,
}

impl Conditional {
    pub(crate) fn reach(&self) -> (usize, usize) {
        self.layers.iter().fold((0, 0), |(left, right), layer| {
            let pad = if layer.causal {
                (layer.k - 1) * layer.d
            } else {
                layer.k / 2 * layer.d
            };
            (left + pad, right + (layer.k - 1) * layer.d - pad)
        })
    }

    pub(crate) fn max_input_ends(
        &self,
        target_end: usize,
        total: usize,
        quantum: usize,
    ) -> (usize, usize) {
        let quantum = quantum.clamp(1, 128);
        let mut needed = target_end.div_ceil(quantum).saturating_mul(quantum).min(total);
        let mut max_cond_end = needed;
        for layer in self.layers.iter().rev() {
            let pad = if layer.causal {
                (layer.k - 1) * layer.d
            } else {
                layer.k / 2 * layer.d
            };
            needed = needed.div_ceil(quantum).saturating_mul(quantum).min(total);
            max_cond_end = max_cond_end.max(needed);
            needed = (needed + (layer.k - 1) * layer.d - pad).min(total);
        }
        (needed, max_cond_end)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn advance(
        &self,
        state: &mut State,
        range: Range<usize>,
        total: usize,
        quantum: usize,
        mut output: Vec<f32>,
        pool: &mut Pool,
        cancel: &AtomicBool,
        input: &mut InputCallback<'_>,
    ) -> Result<Vec<f32>> {
        let sub_quantum = quantum.clamp(1, 128);
        if state.layers.is_empty() {
            state.layers = (0..self.layers.len())
                .map(|_| LayerState {
                    residual: Buffer::default(),
                    skip: Buffer::default(),
                })
                .collect();
        }
        let rows = range.len();
        if let Some(p) = &self.direct {
            input(1, range.clone(), &mut state.scratch.condition)?;
            p.run_into(&state.scratch.condition, rows, &mut output);
        } else {
            output.resize(rows * self.h, 0.0);
        }
        let step = 4096.min(rows).max(1);
        let mut pos = range.start;
        while pos < range.end {
            let sub_end = (pos + step).min(range.end);
            let sub_range = pos..sub_end;
            self.ensure_layer(
                state,
                self.layers.len() - 1,
                sub_range.end,
                total,
                sub_quantum,
                pool,
                cancel,
                input,
            )?;
            let out_off = (pos - range.start) * self.h;
            let out_end = (sub_end - range.start) * self.h;
            for layer in &mut state.layers {
                accumulate(
                    &mut output[out_off..out_end],
                    &layer.skip.read_slice(sub_range.clone())?,
                );
                layer.skip.discard_before_pooled(sub_range.end, pool);
            }
            for index in 0..state.layers.len() {
                let keep = if let Some(next) = self.layers.get(index + 1) {
                    let pad = if next.causal {
                        (next.k - 1) * next.d
                    } else {
                        next.k / 2 * next.d
                    };
                    state.layers[index + 1].residual.end.saturating_sub(pad)
                } else {
                    sub_range.end
                };
                state.layers[index].residual.discard_before_pooled(keep, pool);
            }
            pos = sub_end;
        }
        Ok(output)
    }

    #[allow(clippy::too_many_arguments)]
    fn ensure_layer(
        &self,
        state: &mut State,
        index: usize,
        until: usize,
        total: usize,
        quantum: usize,
        pool: &mut Pool,
        cancel: &AtomicBool,
        input: &mut InputCallback<'_>,
    ) -> Result<()> {
        let start = state.layers[index].residual.end;
        let end = until.div_ceil(quantum).saturating_mul(quantum).min(total);
        if end <= start {
            return Ok(());
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("Instrument render cancelled".into());
        }
        let layer = &self.layers[index];
        let pad = if layer.causal {
            (layer.k - 1) * layer.d
        } else {
            layer.k / 2 * layer.d
        };
        let source_range =
            start.saturating_sub(pad)..(end + (layer.k - 1) * layer.d - pad).min(total);
        if index == 0 {
            input(0, source_range.clone(), &mut state.source)?;
        } else {
            self.ensure_layer(
                state,
                index - 1,
                source_range.end,
                total,
                quantum,
                pool,
                cancel,
                input,
            )?;
        }
        let rows = end - start;
        let unnormalized_off = (start - source_range.start) * layer.input;
        let unnormalized_end = (end - source_range.start) * layer.input;
        let source_slice = if index == 0 {
            std::borrow::Cow::Borrowed(state.source.as_slice())
        } else {
            state.layers[index - 1]
                .residual
                .read_slice(source_range.clone())?
        };
        let unnormalized = &source_slice[unnormalized_off..unnormalized_end];
        let convolved_input = if let Some(weights) = &layer.norm {
            state.scratch.normalized.resize(source_slice.len(), 0.);
            state.scratch.normalized.copy_from_slice(&source_slice);
            rows_mut(&mut state.scratch.normalized, layer.input, |_, row| {
                super::normalization::normalize(row, weights, layer.epsilon);
            });
            state.scratch.normalized.as_slice()
        } else {
            source_slice.as_ref()
        };
        layer.convolution.run_into(
            convolved_input,
            1,
            source_range,
            start..end,
            total,
            &mut state.scratch.positions,
            &mut state.scratch.gate,
        )?;
        if let Some(projection) = &layer.condition {
            input(1, start..end, &mut state.scratch.condition)?;
            projection.run_into(&state.scratch.condition, rows, &mut state.scratch.proj);
            accumulate(&mut state.scratch.gate, &state.scratch.proj);
        } else if layer.pruned.is_some() && self.c != 0 {
            input(1, start..end, &mut state.scratch.condition)?;
        } else {
            state.scratch.condition.clear();
        }
        let condition = std::mem::take(&mut state.scratch.condition);
        let cd_slice = if self.c == 0 { &[][..] } else { &condition };
        self.finish_layer_into(layer, unnormalized, cd_slice, rows, &mut state.scratch);
        state.scratch.condition = condition;
        state.layers[index]
            .skip
            .append_slice_pooled(&state.scratch.skip, rows, self.h, pool)?;
        state.layers[index]
            .residual
            .append_slice_pooled(&state.scratch.residual, rows, self.o, pool)?;
        Ok(())
    }
}
