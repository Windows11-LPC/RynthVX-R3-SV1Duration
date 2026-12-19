#[path = "conditional/convolution.rs"]
mod convolution;
#[path = "conditional/normalization.rs"]
mod normalization;
#[path = "conditional/stream.rs"]
pub(super) mod stream;

use super::{
    Result, fail, fourier,
    linear::Linear,
    tensor::{PARALLEL, Tensor, accumulate, rows_mut},
    u16at, u32at,
};
use convolution::{Convolution, Parameters};
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    dtype: u8,
}
impl Reader<'_> {
    fn words(&mut self, n: usize) -> Result<Vec<usize>> {
        self.at = self.at.div_ceil(4) * 4;
        if self.at + n * 4 > self.b.len() {
            return fail("Conditional parameter bounds");
        }
        let out = (0..n)
            .map(|i| u32at(self.b, self.at + i * 4) as usize)
            .collect();
        self.at += n * 4;
        Ok(out)
    }
    fn array(&mut self, n: usize, dtype: Option<u8>) -> Result<Vec<f32>> {
        self.at = self.at.div_ceil(4) * 4;
        let dtype = dtype.unwrap_or(self.dtype);
        let size = match dtype {
            1 => 2,
            2 => 4,
            _ => return fail("Conditional tensor dtype"),
        };
        if self.at + n * size > self.b.len() {
            return fail("Conditional tensor bounds");
        }
        let out = self.b[self.at..self.at + n * size]
            .chunks_exact(size)
            .map(|b| {
                if dtype == 1 {
                    half::f16::from_bits(u16at(b, 0)).to_f32()
                } else {
                    f32::from_bits(u32at(b, 0))
                }
            })
            .collect();
        self.at += n * size;
        Ok(out)
    }
    fn linear(&mut self, o: usize, i: usize) -> Result<Linear> {
        let weights = self.array(o * i, None)?;
        let bias = self.array(o, Some(2))?;
        Ok(Linear::new(i, o, &weights, &bias))
    }
}
struct Layer {
    causal: bool,
    k: usize,
    d: usize,
    input: usize,
    norm: Option<Vec<f32>>,
    epsilon: f32,
    convolution: Convolution,
    condition: Option<Linear>,
    pruned: Option<Linear>,
    skip: Linear,
    residual: Option<Linear>,
}
pub struct Conditional {
    h: usize,
    o: usize,
    c: usize,
    normalized: bool,
    direct: Option<Linear>,
    layers: Vec<Layer>,
}
impl Conditional {
    pub fn parse(
        b: &[u8],
        dtype: u8,
        normalized: bool,
        prunable: bool,
        edge: bool,
    ) -> Result<Self> {
        let mut r = Reader { b, at: 0, dtype };
        let v = r.words(5)?;
        let (h, i, o, c, count) = (v[0], v[1], v[2], v[3], v[4]);
        if [h, i, o, count].iter().any(|v| *v == 0 || *v >= 32768) || c >= 32768 {
            return fail("Conditional model dimensions");
        }
        let pruning = if prunable { r.words(1)?[0] } else { 0 };
        let direct = if c != 0 { Some(r.linear(h, c)?) } else { None };
        let mut layers = Vec::new();
        for index in 0..count {
            let v = r.words(4)?;
            if v[3] != 1 || v[1] == 0 || v[2] == 0 {
                return fail("Conditional kernel layout");
            }
            let (causal, k, d) = (v[0] != 0, v[1], v[2]);
            let input = if index == 0 { i } else { o };
            let norm = if normalized { r.words(2)? } else { vec![0, 0] };
            let epsilon = f32::from_bits(norm[1] as u32);
            let norm = if norm[0] != 0 {
                Some(r.array(input, Some(2))?)
            } else {
                None
            };
            let w = r.array(k * 2 * o * input, None)?;
            let bias = r.array(2 * o, Some(2))?;
            let convolution = Convolution::new(
                Parameters {
                    taps: k,
                    input,
                    output: 2 * o,
                    dilation: d,
                    padding: if causal { (k - 1) * d } else { k / 2 * d },
                    edge,
                },
                &w,
                &bias,
            );
            let condition = if c != 0 {
                Some(r.linear(2 * o, c)?)
            } else {
                None
            };
            let pruned = if pruning != 0 && index + 1 < count && (index + 1) % pruning == 0 {
                Some(r.linear((o & !1) + 2, c + (o & !1) + 2)?)
            } else {
                None
            };
            let skip = r.linear(h, o)?;
            let residual = if index + 1 < count {
                Some(r.linear(o, input)?)
            } else {
                None
            };
            layers.push(Layer {
                causal,
                k,
                d,
                input,
                norm,
                epsilon,
                convolution,
                condition,
                pruned,
                skip,
                residual,
            });
        }
        if r.at != b.len() {
            return fail("Conditional model trailing data");
        }
        Ok(Self {
            h,
            o,
            c,
            normalized,
            direct,
            layers,
        })
    }
    pub fn run(&self, x: &Tensor, condition: &Tensor, cancel: &AtomicBool) -> Result<Tensor> {
        if x.shape.len() != 3
            || condition.shape.len() != 3
            || x.shape[..2] != condition.shape[..2]
            || condition.shape[2] != self.c
        {
            return fail("Conditional input shape");
        }
        let (batch, frames) = (x.shape[0], x.shape[1]);
        let rows = batch * frames;
        let cd = condition.real_slice();
        let mut y = self
            .direct
            .as_ref()
            .map_or_else(|| vec![0.; rows * self.h], |p| p.run(&cd, rows));
        let mut state = x.dense();
        let mut scratch = Scratch::default();
        for layer in &self.layers {
            if cancel.load(Ordering::Relaxed) {
                return fail("Instrument render cancelled");
            }
            if state.len() != rows * layer.input {
                return fail("Conditional layer width");
            }
            let normalized = if let Some(w) = &layer.norm {
                scratch.normalized.clear();
                scratch.normalized.extend_from_slice(&state);
                rows_mut(&mut scratch.normalized, layer.input, |_, row| {
                    normalization::normalize(row, w, layer.epsilon);
                });
                scratch.normalized.as_slice()
            } else {
                state.as_slice()
            };
            layer.convolution.run_into(
                normalized,
                batch,
                0..frames,
                0..frames,
                frames,
                &mut scratch.positions,
                &mut scratch.gate,
            )?;
            if let Some(p) = &layer.condition {
                p.run_into(&cd, rows, &mut scratch.proj);
                accumulate(&mut scratch.gate, &scratch.proj);
            }
            self.finish_layer_into(layer, &state, &cd, rows, &mut scratch);
            accumulate(&mut y, &scratch.skip);
            std::mem::swap(&mut state, &mut scratch.residual);
        }
        Ok(Tensor::new(vec![batch, frames, self.h], y))
    }

    fn finish_layer_into(
        &self,
        layer: &Layer,
        original: &[f32],
        cd: &[f32],
        rows: usize,
        scratch: &mut Scratch,
    ) {
        scratch.g.resize(rows * self.o, 0.);
        let activate = |(dest, row): (&mut [f32], &[f32])| {
            super::activation::gated(&row[..self.o], &row[self.o..], dest, self.normalized);
        };
        if scratch.g.len() >= PARALLEL {
            scratch
                .g
                .par_chunks_exact_mut(self.o)
                .zip(scratch.gate.par_chunks_exact(2 * self.o))
                .for_each(activate);
        } else {
            scratch
                .g
                .chunks_exact_mut(self.o)
                .zip(scratch.gate.chunks_exact(2 * self.o))
                .for_each(activate);
        }
        if let Some(p) = &layer.pruned {
            let width = self.o & !1;
            scratch.pruned_trimmed.resize(rows * width, 0.);
            rows_mut(&mut scratch.pruned_trimmed, width, |row, out| {
                out.copy_from_slice(&scratch.g[row * self.o..row * self.o + width]);
            });
            let (re, im) = fourier::forward_rows(&scratch.pruned_trimmed, width);
            let bins = width / 2 + 1;
            scratch.pruned_packed.resize(rows * (width + 2 + self.c), 0.);
            rows_mut(&mut scratch.pruned_packed, width + 2 + self.c, |row, out| {
                for j in 0..bins {
                    out[2 * j] = re[row * bins + j];
                    out[2 * j + 1] = im[row * bins + j];
                }
                out[2 * bins..].copy_from_slice(&cd[row * self.c..(row + 1) * self.c]);
            });
            p.run_into(&scratch.pruned_packed, rows, &mut scratch.pruned_coeff);
            scratch.pruned_re.resize(re.len(), 0.);
            rows_mut(&mut scratch.pruned_re, bins, |row, out| {
                for (j, v) in out.iter_mut().enumerate() {
                    let i = row * bins + j;
                    let a = scratch.pruned_coeff[row * (width + 2) + 2 * j];
                    let b = scratch.pruned_coeff[row * (width + 2) + 2 * j + 1];
                    *v = re[i] * a - im[i] * b;
                }
            });
            scratch.pruned_im.resize(re.len(), 0.);
            rows_mut(&mut scratch.pruned_im, bins, |row, out| {
                for (j, v) in out.iter_mut().enumerate() {
                    let i = row * bins + j;
                    let a = scratch.pruned_coeff[row * (width + 2) + 2 * j];
                    let b = scratch.pruned_coeff[row * (width + 2) + 2 * j + 1];
                    *v = re[i] * b + im[i] * a;
                }
            });
            let correction = fourier::inverse_rows(&scratch.pruned_re, &scratch.pruned_im, width);
            rows_mut(&mut scratch.g, self.o, |row, out| {
                for (v, c) in out[..width]
                    .iter_mut()
                    .zip(&correction[row * width..(row + 1) * width])
                {
                    *v += c;
                }
            });
        }
        layer.skip.run_into(&scratch.g, rows, &mut scratch.skip);
        if let Some(projection) = &layer.residual {
            projection.run_into(original, rows, &mut scratch.residual);
            accumulate(&mut scratch.residual, &scratch.g);
        } else {
            std::mem::swap(&mut scratch.residual, &mut scratch.g);
        }
    }
}

#[derive(Default)]
pub(crate) struct Scratch {
    normalized: Vec<f32>,
    condition: Vec<f32>,
    gate: Vec<f32>,
    proj: Vec<f32>,
    g: Vec<f32>,
    skip: Vec<f32>,
    residual: Vec<f32>,
    positions: Vec<usize>,
    pruned_trimmed: Vec<f32>,
    pruned_packed: Vec<f32>,
    pruned_coeff: Vec<f32>,
    pruned_re: Vec<f32>,
    pruned_im: Vec<f32>,
}
