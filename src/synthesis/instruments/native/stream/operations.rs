use super::super::{Result, activation, fourier, program::Node, tensor::{PARALLEL, Tensor, walk}};
use super::{Graph, harmonics};
use rayon::prelude::*;
use std::{borrow::Cow, ops::Range};

impl Graph {
    fn has_imag(&self, port: usize) -> bool {
        if self.plan[port].constant {
            self.constants[port]
                .as_ref()
                .is_some_and(|t| t.imag.is_some())
        } else {
            self.buffers[port].has_imag()
        }
    }

    fn read_imag_slice_or_const<'a>(
        &'a self,
        port: usize,
        frames: Range<usize>,
    ) -> Option<Cow<'a, [f32]>> {
        if self.plan[port].constant {
            self.constants[port].as_ref().and_then(Tensor::imag_slice)
        } else {
            self.buffers[port].read_imag_slice(frames)
        }
    }

    fn read_slice_or_const<'a>(
        &'a self,
        port: usize,
        frames: Range<usize>,
    ) -> Result<(Cow<'a, [f32]>, [usize; 3])> {
        let shape = &self.shapes[port];
        if self.plan[port].constant {
            let tensor = self.constants[port]
                .as_ref()
                .ok_or("Instrument stream constant missing")?;
            let width = shape.get(2).copied().unwrap_or(1);
            return Ok((tensor.real_slice(), [tensor.shape[0], tensor.shape[1], width]));
        }
        let width = shape.get(2..).map_or(1, |s| s.iter().product());
        let slice = self.buffers[port].read_slice(frames.clone())?;
        Ok((slice, [1, frames.len(), width]))
    }

    fn read_tensor_or_const(&self, port: usize, frames: Range<usize>) -> Result<Tensor> {
        if self.plan[port].constant {
            return Ok(self.constants[port]
                .as_ref()
                .ok_or("Instrument stream constant missing")?
                .clone());
        }
        self.buffers[port].read(frames)
    }

    pub(super) fn compute(&mut self, index: usize, range: Range<usize>) -> Result<Tensor> {
        let width = self.shapes[index].get(2..).map_or(1, |shape| shape.iter().product::<usize>());
        let planned_elements = self.plan[index].capacity_frames.max(2).next_power_of_two().saturating_mul(width);
        let opcode = self.nodes[index].opcode;
        let module_idx = self.plan[index].module;
        if (0x804..=0x806).contains(&opcode) {
            let module_idx = module_idx.ok_or("Instrument streaming conditional module")?;
            let network =
                self.program
                    .conditional(module_idx, &self.nodes[module_idx], opcode)?;
            let arg0 = self.plan[index].inputs[0];
            let arg1 = self.plan[index].inputs.get(1).copied();
            let total = self.shapes[index][1];
            let quantum = self.plan[index].quantum;
            let output_elements = range.len() * self.shapes[index].get(2..).map_or(1, |shape| shape.iter().product::<usize>());
            let output = self.pool.take(output_elements.max(planned_elements));
            let state = self.conditional[index].get_or_insert_with(Default::default);
            let plan = &self.plan;
            let constants = &self.constants;
            let buffers = &self.buffers;
            let mut input_fn = |argument: usize, frames: Range<usize>, dst: &mut Vec<f32>| -> Result<()> {
                let port = if argument == 0 {
                    arg0
                } else {
                    arg1.ok_or("Conditional input missing")?
                };
                if plan[port].constant {
                    let t = constants[port]
                        .as_ref()
                        .ok_or("Instrument stream constant missing")?;
                    let slice = t.real_slice();
                    dst.clear();
                    dst.extend_from_slice(&slice);
                } else {
                    let slice = buffers[port].read_slice(frames)?;
                    dst.clear();
                    dst.extend_from_slice(&slice);
                }
                Ok(())
            };
            let output = network.advance(
                state,
                range.clone(),
                total,
                quantum,
                output,
                &mut self.pool,
                &self.cancel,
                &mut input_fn,
            )?;
            let out_ch = output.len() / range.len();
            return Ok(Tensor::new(vec![1, range.len(), out_ch], output));
        }

        if opcode == 0xb00 && self.plan[index].inputs.len() == 1 {
            let source = self.plan[index].inputs[0];
            let total = self.shapes[source][1];
            let hop = self.nodes[index].p(1);
            let sample_rate = self.nodes[index].p(0);
            if !range.start.is_multiple_of(hop) || !range.end.is_multiple_of(hop) {
                return Err("Instrument harmonic output alignment".into());
            }
            let first = if range.start == 0 {
                0
            } else {
                range.start / hop + 1
            };
            let last = range.end / hop;
            let frequencies = self.read_tensor_or_const(
                source,
                first.min(total - 1)..(last + 1).min(total),
            )?;
            let state = self.harmonics[index].get_or_insert_with(harmonics::Harmonics::default);
            return state.advance(
                &frequencies,
                first.min(total - 1),
                last,
                total,
                sample_rate,
                hop,
            );
        }

        if opcode == 0x200 {
            let port = self.plan[index].inputs[0];
            let frames = self
                .required_parent_range(index, 0, port, range.clone())?
                .unwrap_or(0..1);
            let first = if self.plan[port].constant {
                0
            } else {
                frames.start
            };
            let source_frames = self.shapes[port][1];
            let channels = self.shapes[port].get(2).copied().unwrap_or(1);
            let out_elems = range.len() * channels;
            let mut real = self.pool.take(out_elems.max(planned_elements));
            real.resize(out_elems, 0.);
            let im = self.read_imag_slice_or_const(port, frames.clone());
            let (re, _) = self.read_slice_or_const(port, frames)?;
            return pad_into(
                &self.nodes[index],
                &re,
                im.as_deref(),
                channels,
                first,
                source_frames,
                range,
                real,
            );
        }

        if opcode == 0x800 {
            let port = self.plan[index].inputs[0];
            let module_idx = module_idx.ok_or("Convolution module")?;
            let frames = self
                .required_parent_range(index, 0, port, range)?
                .unwrap_or(0..1);
            let conv = self
                .program
                .forward_convolution(module_idx, &self.nodes[module_idx])?;
            let (values, shape) = self.read_slice_or_const(port, frames)?;
            return conv.run_slice(&values, &shape);
        }

        if opcode == 0x801 {
            let port = self.plan[index].inputs[0];
            let module_idx = module_idx.ok_or("Convolution module")?;
            let frames = self
                .required_parent_range(index, 0, port, range.clone())?
                .unwrap_or(0..1);
            let first = if self.plan[port].constant {
                0
            } else {
                frames.start
            };
            let left = self.nodes[index].p(0);
            let conv = self
                .program
                .transpose_convolution(module_idx, &self.nodes[module_idx])?;
            let (values, shape) = self.read_slice_or_const(port, frames)?;
            return conv.run_range_slice(&values, &shape, first, range.start + left..range.end + left);
        }

        if opcode == 0x807 {
            let port = self.plan[index].inputs[0];
            let module_idx = module_idx.ok_or("Instrument stream GRU module")?;
            let frames = self
                .required_parent_range(index, 0, port, range)?
                .unwrap_or(0..1);
            let id = *self.nodes[module_idx]
                .resources
                .get(&1)
                .ok_or("GRU weights")?;
            let gru = self.program.gru(id)?;
            let mut gru_state = std::mem::take(&mut self.gru[index]);
            let result = {
                let (values, shape) = self.read_slice_or_const(port, frames)?;
                gru.advance_slice(&values, &shape, &mut gru_state, &self.cancel)
            };
            self.gru[index] = gru_state;
            return result;
        }

        if (0x600..=0x602).contains(&opcode) {
            let port = self.plan[index].inputs[0];
            if !self.has_imag(port) {
                let frames = if self.plan[port].constant {
                    0..1
                } else {
                    range.clone()
                };
                let mut out_shape = self.shapes[index].clone();
                out_shape[1] = range.len();
                let expected_len: usize = out_shape.iter().product();
                let src = {
                    let (values, _) = self.read_slice_or_const(port, frames)?;
                    values.len() == expected_len
                };
                if src {
                    let mut out = self.pool.take(expected_len.max(planned_elements));
                    out.resize(expected_len, 0.);
                    let frames = if self.plan[port].constant {
                        0..1
                    } else {
                        range
                    };
                    let (values, _) = self.read_slice_or_const(port, frames)?;
                    activation::apply(opcode, &values, &mut out);
                    return Ok(Tensor::new(out_shape, out));
                }
            }
        }

        if opcode == 2 && self.plan[index].inputs.len() == 1 {
            let port = self.plan[index].inputs[0];
            if !self.has_imag(port) && self.shapes[index][0] == 1 {
                let mut out_shape = self.nodes[index]
                    .shape
                    .iter()
                    .enumerate()
                    .map(|(i, &d)| if d == 0 && i < 2 { if i == 0 { 1 } else { range.len() } } else { d })
                    .collect::<Vec<_>>();
                if out_shape.len() == self.nodes[index].strides.len() && !out_shape.contains(&0) {
                    let src_len_frames = if self.plan[port].constant { 1 } else { range.len() };
                    let mut src_shape = self.shapes[port].clone();
                    src_shape[1] = src_len_frames;
                    let src_elems: usize = src_shape.iter().product();
                    let out_len: usize = out_shape.iter().product();
                    let node = &self.nodes[index];
                    let a = node.offset as isize;
                    let lo = a + out_shape
                        .iter()
                        .zip(&node.strides)
                        .map(|(&n, &s)| ((n as isize - 1) * s).min(0))
                        .sum::<isize>();
                    let hi = a + out_shape
                        .iter()
                        .zip(&node.strides)
                        .map(|(&n, &s)| ((n as isize - 1) * s).max(0))
                        .sum::<isize>();
                    if lo >= 0 && hi < src_elems as isize {
                        let mut out = self.pool.take(out_len.max(planned_elements));
                        let frames = if self.plan[port].constant { 0..1 } else { range.clone() };
                        let (src, _) = self.read_slice_or_const(port, frames)?;
                        if out_shape.len() == 3 && node.strides[1] >= 0 && node.strides[2] == 1 {
                            let rows = out_shape[1];
                            let width = out_shape[2];
                            let row_stride = node.strides[1] as usize;
                            out.resize(out_len, 0.);
                            for row in 0..rows {
                                let off = node.offset + row * row_stride;
                                out[row * width..(row + 1) * width]
                                    .copy_from_slice(&src[off..off + width]);
                            }
                        } else {
                            out.clear();
                            out.reserve(out_len);
                            walk(&out_shape, [&node.strides], [a], |[i]| out.push(src[i]));
                        }
                        let _ = &mut out_shape;
                        return Ok(Tensor::new(out_shape, out));
                    }
                }
            }
        }

        if matches!(opcode, 0x300..=0x303 | 0x501..=0x502) && self.plan[index].inputs.len() == 2 {
            let p0 = self.plan[index].inputs[0];
            let p1 = self.plan[index].inputs[1];
            let c0 = self.has_imag(p0);
            let c1 = self.has_imag(p1);
            let complex = c0 || c1;
            if !complex || (0x300..=0x303).contains(&opcode) {
                let out_rank = self.shapes[index].len();
                let mut out_shape = self.shapes[index].clone();
                out_shape[1] = range.len();
                let out_len: usize = out_shape.iter().product();
                let mut out = self.pool.take(out_len.max(planned_elements));
                out.resize(out_len, 0.);
                let mut out_im = if complex {
                    let mut v = self.pool.take(out_len.max(planned_elements));
                    v.resize(out_len, 0.);
                    Some(v)
                } else {
                    None
                };
                let f0 = if self.plan[p0].constant { 0..1 } else { range.clone() };
                let f1 = if self.plan[p1].constant { 0..1 } else { range.clone() };
                let handled = {
                    let (s0, sh0) = self.read_slice_or_const(p0, f0.clone())?;
                    let (s1, sh1) = self.read_slice_or_const(p1, f1.clone())?;
                    if self.shapes[p0].len() == out_rank
                        && self.shapes[p1].len() == out_rank
                        && sh0[0] == 1
                        && sh1[0] == 1
                    {
                        if let Some(im_out) = &mut out_im {
                            let i0 = self.read_imag_slice_or_const(p0, f0);
                            let i1 = self.read_imag_slice_or_const(p1, f1);
                            if sh0 == sh1 && s0.len() == out_len && s1.len() == out_len {
                                eval_complex_same(
                                    opcode,
                                    &s0,
                                    i0.as_deref(),
                                    &s1,
                                    i1.as_deref(),
                                    &mut out,
                                    im_out,
                                );
                                true
                            } else {
                                false
                            }
                        } else {
                            eval_binary_fast(opcode, &s0, sh0, &s1, sh1, &out_shape, &mut out)
                        }
                    } else {
                        false
                    }
                };
                if handled {
                    let mut tensor = Tensor::new(out_shape, out);
                    tensor.imag = out_im.map(std::sync::Arc::new);
                    return Ok(tensor);
                }
                self.pool.recycle(out);
                if let Some(v) = out_im {
                    self.pool.recycle(v);
                }
            }
        }

        if opcode == 3 && self.shapes[index].len() == 3 && self.nodes[index].p(0) == 2 {
            let inputs = &self.plan[index].inputs;
            let all_compat = inputs.iter().all(|&p| {
                !self.has_imag(p)
                    && self.shapes[p].len() == 3
                    && self.shapes[p][0] == 1
                    && (self.plan[p].constant && self.shapes[p][1] == 1 || !self.plan[p].constant)
            });
            if all_compat {
                let rows = range.len();
                let width = self.shapes[index][2];
                let out_len = rows * width;
                let mut out = self.pool.take(out_len.max(planned_elements));
                out.resize(out_len, 0.);
                let mut parts: Vec<(&[f32], usize, bool)> = Vec::with_capacity(inputs.len());
                for &p in inputs {
                    let f = if self.plan[p].constant { 0..1 } else { range.clone() };
                    let (slice, sh) = self.read_slice_or_const(p, f)?;
                    let cow = slice;
                    let part_w = sh[2];
                    let is_scalar_t = sh[1] == 1;
                    // Only borrow `&[f32]` directly when non-Owned (all non-const buffers & contiguous constants).
                    match cow {
                        Cow::Borrowed(b) => parts.push((b, part_w, is_scalar_t)),
                        Cow::Owned(_) => {
                            parts.clear();
                            break;
                        }
                    }
                }
                if parts.len() == inputs.len() {
                    if out_len >= PARALLEL {
                        out.par_chunks_exact_mut(width).enumerate().for_each(|(row, dst)| {
                            let mut col = 0;
                            for &(src, pw, scalar_t) in &parts {
                                let at = if scalar_t { 0 } else { row * pw };
                                dst[col..col + pw].copy_from_slice(&src[at..at + pw]);
                                col += pw;
                            }
                        });
                    } else {
                        for (row, dst) in out.chunks_exact_mut(width).enumerate() {
                            let mut col = 0;
                            for &(src, pw, scalar_t) in &parts {
                                let at = if scalar_t { 0 } else { row * pw };
                                dst[col..col + pw].copy_from_slice(&src[at..at + pw]);
                                col += pw;
                            }
                        }
                    }
                    return Ok(Tensor::new(vec![1, rows, width], out));
                }
                self.pool.recycle(out);
            }
        }

        let input_count = self.plan[index].inputs.len();
        let mut args = Vec::with_capacity(input_count);
        let mut first = 0;
        for arg_idx in 0..input_count {
            let port = self.plan[index].inputs[arg_idx];
            let frames = self
                .required_parent_range(index, arg_idx, port, range.clone())?
                .unwrap_or(0..1);
            if arg_idx == 0 && !self.plan[port].constant {
                first = frames.start;
            }
            args.push(self.read_tensor_or_const(port, frames)?);
        }

        if opcode == 0xa02 {
            let shape = Tensor::broadcast_shape(&args.iter().collect::<Vec<_>>())?;
            let channels = shape[2];
            let state = &mut self.recurrence[index];
            let node = &self.nodes[index];
            if state.is_empty() {
                state.resize(channels, 0.);
                if node.p(0) == 2 {
                    for (channel, value) in state.iter_mut().enumerate() {
                        *value = args[0].broadcast(&[0, 0, channel]) as f64;
                    }
                } else if node.p(0) != 0 {
                    return Err("Instrument recurrence initialization".into());
                }
            }
            let out_len: usize = shape.iter().product();
            let mut result = self.pool.take(out_len.max(planned_elements));
            result.resize(out_len, 0.);
            for channel in 0..channels {
                for frame in 0..shape[1] {
                    state[channel] = state[channel]
                        * args[1].broadcast(&[0, frame, channel]) as f64
                        + args[0].broadcast(&[0, frame, channel]) as f64;
                    result[frame * channels + channel] = state[channel] as f32;
                }
            }
            return Ok(Tensor::new(shape, result));
        }

        if opcode == 0x903 {
            let hop = self.nodes[index].p(0);
            let local_start = usize::try_from(range.start as isize - (first * hop) as isize)
                .map_err(|_| "Instrument stream output origin")?;
            return fourier::istft_range(
                &args[0],
                &args[1],
                hop,
                local_start..local_start + range.len(),
            );
        }

        let node = &self.nodes[index];
        let base = match opcode {
            0x100 => (first * (node.p(2) + 1)) as isize,
            0xb00 | 0xb02 => (first * node.p(1)) as isize,
            _ => range.start as isize,
        };
        let module = module_idx.map(|m| (m, self.nodes[m].clone()));
        let result = self.program.operation(node, &args, module)?;
        let start = usize::try_from(range.start as isize - base)
            .map_err(|_| "Instrument stream output origin")?;
        if start == 0 && result.shape[1] == range.len() {
            return Ok(result);
        }
        super::buffer::slice(&result, start..start + range.len())
    }
}

fn eval_binary_fast(
    opcode: u16,
    s0: &[f32],
    sh0: [usize; 3],
    s1: &[f32],
    sh1: [usize; 3],
    out_shape: &[usize],
    out: &mut [f32],
) -> bool {
    let rows = out_shape[1];
    let width = out_shape.get(2..).map_or(1, |s| s.iter().product());
    macro_rules! dispatch_op {
        ($fn_expr:expr) => {{
            let op = $fn_expr;
            if sh0 == sh1 && s0.len() == out.len() && s1.len() == out.len() {
                if out.len() >= PARALLEL {
                    out.par_chunks_mut(4096)
                        .zip(s0.par_chunks(4096))
                        .zip(s1.par_chunks(4096))
                        .for_each(|((d, a), b)| {
                            for ((dst, &x), &y) in d.iter_mut().zip(a).zip(b) {
                                *dst = op(x, y);
                            }
                        });
                } else {
                    for ((dst, &x), &y) in out.iter_mut().zip(s0).zip(s1) {
                        *dst = op(x, y);
                    }
                }
                true
            } else if sh0[1] == rows && sh0[2] == width && sh1 == [1, 1, 1] {
                let c = s1[0];
                if out.len() >= PARALLEL {
                    out.par_chunks_mut(4096)
                        .zip(s0.par_chunks(4096))
                        .for_each(|(d, a)| {
                            for (dst, &x) in d.iter_mut().zip(a) {
                                *dst = op(x, c);
                            }
                        });
                } else {
                    for (dst, &x) in out.iter_mut().zip(s0) {
                        *dst = op(x, c);
                    }
                }
                true
            } else if sh1[1] == rows && sh1[2] == width && sh0 == [1, 1, 1] {
                let c = s0[0];
                if out.len() >= PARALLEL {
                    out.par_chunks_mut(4096)
                        .zip(s1.par_chunks(4096))
                        .for_each(|(d, b)| {
                            for (dst, &y) in d.iter_mut().zip(b) {
                                *dst = op(c, y);
                            }
                        });
                } else {
                    for (dst, &y) in out.iter_mut().zip(s1) {
                        *dst = op(c, y);
                    }
                }
                true
            } else if sh0[1] == rows && sh0[2] == width && sh1 == [1, 1, width] {
                if out.len() >= PARALLEL {
                    out.par_chunks_exact_mut(width)
                        .zip(s0.par_chunks_exact(width))
                        .for_each(|(d, a)| {
                            for ((dst, &x), &y) in d.iter_mut().zip(a).zip(s1) {
                                *dst = op(x, y);
                            }
                        });
                } else {
                    for (d, a) in out.chunks_exact_mut(width).zip(s0.chunks_exact(width)) {
                        for ((dst, &x), &y) in d.iter_mut().zip(a).zip(s1) {
                            *dst = op(x, y);
                        }
                    }
                }
                true
            } else if sh1[1] == rows && sh1[2] == width && sh0 == [1, 1, width] {
                if out.len() >= PARALLEL {
                    out.par_chunks_exact_mut(width)
                        .zip(s1.par_chunks_exact(width))
                        .for_each(|(d, b)| {
                            for ((dst, &x), &y) in d.iter_mut().zip(s0).zip(b) {
                                *dst = op(x, y);
                            }
                        });
                } else {
                    for (d, b) in out.chunks_exact_mut(width).zip(s1.chunks_exact(width)) {
                        for ((dst, &x), &y) in d.iter_mut().zip(s0).zip(b) {
                            *dst = op(x, y);
                        }
                    }
                }
                true
            } else if sh0[1] == rows && sh0[2] == width && sh1 == [1, rows, 1] {
                if out.len() >= PARALLEL {
                    out.par_chunks_exact_mut(width)
                        .zip(s0.par_chunks_exact(width))
                        .zip(s1.par_iter())
                        .for_each(|((d, a), &y)| {
                            for (dst, &x) in d.iter_mut().zip(a) {
                                *dst = op(x, y);
                            }
                        });
                } else {
                    for ((d, a), &y) in out
                        .chunks_exact_mut(width)
                        .zip(s0.chunks_exact(width))
                        .zip(s1.iter())
                    {
                        for (dst, &x) in d.iter_mut().zip(a) {
                            *dst = op(x, y);
                        }
                    }
                }
                true
            } else if sh1[1] == rows && sh1[2] == width && sh0 == [1, rows, 1] {
                if out.len() >= PARALLEL {
                    out.par_chunks_exact_mut(width)
                        .zip(s1.par_chunks_exact(width))
                        .zip(s0.par_iter())
                        .for_each(|((d, b), &x)| {
                            for (dst, &y) in d.iter_mut().zip(b) {
                                *dst = op(x, y);
                            }
                        });
                } else {
                    for ((d, b), &x) in out
                        .chunks_exact_mut(width)
                        .zip(s1.chunks_exact(width))
                        .zip(s0.iter())
                    {
                        for (dst, &y) in d.iter_mut().zip(b) {
                            *dst = op(x, y);
                        }
                    }
                }
                true
            } else {
                false
            }
        }};
    }
    match opcode {
        0x300 => dispatch_op!(|a: f32, b: f32| a + b),
        0x301 => dispatch_op!(|a: f32, b: f32| a - b),
        0x302 => dispatch_op!(|a: f32, b: f32| a * b),
        0x303 => dispatch_op!(|a: f32, b: f32| a / b),
        0x501 => dispatch_op!(f32::min),
        0x502 => dispatch_op!(f32::max),
        _ => false,
    }
}

fn eval_complex_same(
    opcode: u16,
    ar: &[f32],
    ai: Option<&[f32]>,
    br: &[f32],
    bi: Option<&[f32]>,
    re: &mut [f32],
    im: &mut [f32],
) {
    let run = |(r_chunk, i_chunk): (&mut [f32], &mut [f32]), start: usize| {
        for k in 0..r_chunk.len() {
            let idx = start + k;
            let (xr, xi) = (ar[idx], ai.map_or(0., |v| v[idx]));
            let (yr, yi) = (br[idx], bi.map_or(0., |v| v[idx]));
            let (rr, ri) = match opcode {
                0x300 => (xr + yr, xi + yi),
                0x301 => (xr - yr, xi - yi),
                0x302 => (xr * yr - xi * yi, xr * yi + xi * yr),
                _ => {
                    let d = yr * yr + yi * yi;
                    ((xr * yr + xi * yi) / d, (xi * yr - xr * yi) / d)
                }
            };
            r_chunk[k] = rr;
            i_chunk[k] = ri;
        }
    };
    if re.len() >= PARALLEL {
        re.par_chunks_mut(4096)
            .zip(im.par_chunks_mut(4096))
            .enumerate()
            .for_each(|(block, pair)| run(pair, block * 4096));
    } else {
        run((re, im), 0);
    }
}

#[allow(clippy::too_many_arguments)]
fn pad_into(
    node: &Node,
    src_re: &[f32],
    src_im: Option<&[f32]>,
    channels: usize,
    first: usize,
    source_frames: usize,
    range: Range<usize>,
    mut real: Vec<f32>,
) -> Result<Tensor> {
    let mut imaginary = src_im.map(|_| vec![0.; real.len()]);
    for (row, frame) in range.clone().enumerate() {
        let (source_frame, fill) = if frame < node.p(2) {
            ((node.p(0) == 1).then_some(0), node.f(1))
        } else if frame - node.p(2) < source_frames {
            (Some(frame - node.p(2)), 0.)
        } else {
            ((node.p(3) == 1).then_some(source_frames - 1), node.f(4))
        };
        let dst_base = row * channels;
        if let Some(frame) = source_frame {
            let src_base = (frame - first) * channels;
            real[dst_base..dst_base + channels]
                .copy_from_slice(&src_re[src_base..src_base + channels]);
            if let (Some(output), Some(input)) = (&mut imaginary, src_im) {
                output[dst_base..dst_base + channels]
                    .copy_from_slice(&input[src_base..src_base + channels]);
            }
        } else {
            let fill = if node.dtype == 242 {
                f32::from_bits(fill as u32)
            } else {
                fill
            };
            real[dst_base..dst_base + channels].fill(fill);
            if let Some(output) = &mut imaginary {
                output[dst_base..dst_base + channels].fill(fill);
            }
        }
    }
    let mut result = Tensor::new(vec![1, range.len(), channels], real);
    result.imag = imaginary.map(std::sync::Arc::new);
    Ok(result)
}
