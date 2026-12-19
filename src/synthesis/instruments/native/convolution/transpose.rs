use super::super::{Result, fail, linear::Linear, tensor::{PARALLEL, Tensor}};
use super::forward::Key;
use rayon::prelude::*;
use std::ops::Range;

/// Packed `0x801` transposed convolution supporting exact requested output-range evaluation
/// for zero-skirt streaming.
pub(crate) struct Transpose {
    key: Key,
    kernel: Kernel,
}

enum Kernel {
    Scalar8 {
        tp_count: usize,
        packed: Vec<f32>,
        bias: f32,
    },
    Depthwise {
        weights: Vec<f32>,
        bias: Vec<f32>,
    },
    General {
        phases: Vec<Vec<(usize, usize)>>,
        projections: Vec<Option<Vec<Linear>>>,
        bias: Vec<f32>,
    },
}

impl Transpose {
    pub fn new(key: Key, weights: &[f32], bias: Option<&[f32]>) -> Result<Self> {
        key.validate(weights, bias)?;
        let [k, output, input] = key.shape;
        let bias_vec = bias.map_or_else(|| vec![0.; output], |v| v.to_vec());
        let kernel = if output == 1
            && input == 8
            && key.stride == 8
            && key.dilation == 1
            && key.groups == 1
        {
            let tp_count = k.div_ceil(8);
            let mut packed = vec![0.; tp_count * 64];
            for tp in 0..tp_count {
                for phase in 0..8 {
                    let j = tp * 8 + phase;
                    if j < k {
                        packed[(tp * 8 + phase) * 8..(tp * 8 + phase + 1) * 8]
                            .copy_from_slice(&weights[j * 8..(j + 1) * 8]);
                    }
                }
            }
            Kernel::Scalar8 {
                tp_count,
                packed,
                bias: bias_vec[0],
            }
        } else if key.dilation == 1 && input == output && key.groups == input {
            Kernel::Depthwise {
                weights: weights.to_vec(),
                bias: bias_vec,
            }
        } else {
            let channels = input / key.groups;
            let per_group = output / key.groups;
            let mut phases = Vec::with_capacity(key.stride);
            let mut projections = Vec::with_capacity(key.stride);
            for phase in 0..key.stride {
                let taps: Vec<(usize, usize)> = (0..k)
                    .filter(|&j| (j * key.dilation) % key.stride == phase)
                    .map(|j| (j, (j * key.dilation) / key.stride))
                    .collect();
                let group_projs = if taps.is_empty() {
                    None
                } else {
                    let mut list = Vec::with_capacity(key.groups);
                    for group in 0..key.groups {
                        let mut ordered = Vec::with_capacity(per_group * taps.len() * channels);
                        for channel in group * per_group..(group + 1) * per_group {
                            for &(j, _) in &taps {
                                let first = (j * output + channel) * channels;
                                ordered.extend_from_slice(&weights[first..first + channels]);
                            }
                        }
                        list.push(Linear::new(
                            taps.len() * channels,
                            per_group,
                            &ordered,
                            &bias_vec[group * per_group..(group + 1) * per_group],
                        ));
                    }
                    Some(list)
                };
                phases.push(taps);
                projections.push(group_projs);
            }
            Kernel::General {
                phases,
                projections,
                bias: bias_vec,
            }
        };
        Ok(Self { key, kernel })
    }

    /// Evaluates full-sequence cropped transposed convolution matching `0x801`.
    pub fn run(&self, input: &Tensor, left: usize, right: usize) -> Result<Tensor> {
        let [k, _, width] = self.key.shape;
        if input.shape.len() != 3 || input.shape[2] != width || input.shape[1] == 0 {
            return fail("Instrument convolution input dimensions");
        }
        let frames = (input.shape[1] - 1) * self.key.stride + (k - 1) * self.key.dilation + 1;
        if left + right >= frames {
            return fail("Transposed convolution crop");
        }
        self.run_range(input, 0, left..frames - right)
    }

    /// Evaluates exact uncropped frame range `output_range` from an input tensor whose frame 0
    /// corresponds to global input frame `first`.
    pub fn run_range(
        &self,
        input: &Tensor,
        first: usize,
        output_range: Range<usize>,
    ) -> Result<Tensor> {
        self.run_range_slice(&input.real_slice(), &input.shape, first, output_range)
    }

    pub fn run_range_slice(
        &self,
        xd: &[f32],
        shape: &[usize],
        first: usize,
        output_range: Range<usize>,
    ) -> Result<Tensor> {
        let [k, output_channels, width] = self.key.shape;
        if shape.len() != 3 || shape[2] != width || xd.len() != shape.iter().product::<usize>() {
            return fail("Instrument convolution input dimensions");
        }
        let (batch, t_local) = (shape[0], shape[1]);
        let out_frames = output_range.len();
        if batch == 0 || out_frames == 0 {
            return Ok(Tensor::new(vec![batch, out_frames, output_channels], Vec::new()));
        }
        let data = match &self.kernel {
            Kernel::Scalar8 {
                tp_count,
                packed,
                bias,
            } => run_scalar8(
                xd,
                batch,
                t_local,
                first,
                output_range,
                *tp_count,
                packed,
                *bias,
            ),
            Kernel::Depthwise { weights, bias } => run_depthwise(
                xd,
                batch,
                t_local,
                first,
                output_range,
                k,
                self.key.stride,
                output_channels,
                weights,
                bias,
            ),
            Kernel::General {
                phases,
                projections,
                bias,
            } => run_general(
                xd,
                batch,
                t_local,
                first,
                output_range,
                width,
                output_channels,
                self.key.stride,
                self.key.groups,
                phases,
                projections,
                bias,
            ),
        };
        Ok(Tensor::new(vec![batch, out_frames, output_channels], data))
    }
}

#[allow(clippy::too_many_arguments)]
fn run_scalar8(
    xd: &[f32],
    batch: usize,
    t_local: usize,
    first: usize,
    output_range: Range<usize>,
    tp_count: usize,
    packed: &[f32],
    bias: f32,
) -> Vec<f32> {
    let out_frames = output_range.len();
    let mut out = vec![0.; batch * out_frames];
    let parallel = batch * out_frames * tp_count * 8 >= PARALLEL;
    for (b, batch_out) in out.chunks_exact_mut(out_frames).enumerate() {
        let batch_in = &xd[b * t_local * 8..(b + 1) * t_local * 8];
        if parallel && out_frames > 512 {
            batch_out
                .par_chunks_mut(512)
                .enumerate()
                .for_each(|(chunk_idx, dst)| {
                    let sub_start = output_range.start + chunk_idx * 512;
                    let sub_end = sub_start + dst.len();
                    eval_scalar8_slice(
                        sub_start..sub_end,
                        batch_in,
                        first,
                        t_local,
                        tp_count,
                        packed,
                        bias,
                        dst,
                    );
                });
        } else {
            eval_scalar8_slice(
                output_range.clone(),
                batch_in,
                first,
                t_local,
                tp_count,
                packed,
                bias,
                batch_out,
            );
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn eval_scalar8_slice(
    range: Range<usize>,
    batch_in: &[f32],
    first: usize,
    t_local: usize,
    tp_count: usize,
    packed: &[f32],
    bias: f32,
    dst: &mut [f32],
) {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("fma") {
        unsafe {
            avx::scalar8(range, batch_in, first, t_local, tp_count, packed, bias, dst);
        }
        return;
    }
    let q_start = range.start / 8;
    let q_end = (range.end - 1) / 8 + 1;
    for q in q_start..q_end {
        let block_start = q * 8;
        let p_lo = range.start.saturating_sub(block_start);
        let p_hi = (range.end - block_start).min(8);
        let tp_lo = (q as isize - first as isize - t_local as isize + 1).max(0) as usize;
        let tp_hi = ((q as isize - first as isize + 1).max(0) as usize).min(tp_count);
        for p in p_lo..p_hi {
            let mut lanes = [0f32; 8];
            for tp in tp_lo..tp_hi {
                let ti = (q - first - tp) * 8;
                let w = &packed[(tp * 8 + p) * 8..(tp * 8 + p + 1) * 8];
                for c in 0..8 {
                    lanes[c] = w[c].mul_add(batch_in[ti + c], lanes[c]);
                }
            }
            let sum = ((lanes[0] + lanes[1]) + (lanes[2] + lanes[3]))
                + ((lanes[4] + lanes[5]) + (lanes[6] + lanes[7]))
                + bias;
            dst[block_start + p - range.start] = sum;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_depthwise(
    xd: &[f32],
    batch: usize,
    t_local: usize,
    first: usize,
    output_range: Range<usize>,
    k: usize,
    stride: usize,
    channels: usize,
    weights: &[f32],
    bias: &[f32],
) -> Vec<f32> {
    let out_frames = output_range.len();
    let mut y = vec![0.; batch * out_frames * channels];
    let eval_row = |flat: usize, row: &mut [f32]| {
        let b = flat / out_frames;
        let r = output_range.start + flat % out_frames;
        row.copy_from_slice(bias);
        let q = r / stride;
        let phase = r % stride;
        if phase < k {
            let tp_count = (k - 1 - phase) / stride + 1;
            let tp_lo = (q as isize - first as isize - t_local as isize + 1).max(0) as usize;
            let tp_hi = ((q as isize - first as isize + 1).max(0) as usize).min(tp_count);
            for tp in tp_lo..tp_hi {
                let j = phase + tp * stride;
                let ti = q - first - tp;
                let x_row = &xd[(b * t_local + ti) * channels..(b * t_local + ti + 1) * channels];
                let w_row = &weights[j * channels..(j + 1) * channels];
                for ((dst, a), w) in row.iter_mut().zip(x_row).zip(w_row) {
                    *dst = w.mul_add(*a, *dst);
                }
            }
        }
    };
    let work = batch * out_frames * (k / stride).max(1) * channels;
    if work >= PARALLEL {
        y.par_chunks_mut(64 * channels)
            .enumerate()
            .for_each(|(block, part)| {
                for (i, row) in part.chunks_exact_mut(channels).enumerate() {
                    eval_row(block * 64 + i, row);
                }
            });
    } else {
        for (flat, row) in y.chunks_exact_mut(channels).enumerate() {
            eval_row(flat, row);
        }
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn run_general(
    xd: &[f32],
    batch: usize,
    t_local: usize,
    first: usize,
    output_range: Range<usize>,
    width: usize,
    output_channels: usize,
    stride: usize,
    groups: usize,
    phases: &[Vec<(usize, usize)>],
    projections: &[Option<Vec<Linear>>],
    bias: &[f32],
) -> Vec<f32> {
    let out_frames = output_range.len();
    let channels = width / groups;
    let per_group = output_channels / groups;
    if stride == 1 && groups == 1 {
        let Some(group_projs) = &projections[0] else {
            let mut result = vec![0.; batch * out_frames * output_channels];
            for row in result.chunks_exact_mut(output_channels) {
                row.copy_from_slice(bias);
            }
            return result;
        };
        let taps = &phases[0];
        let mut positions = Vec::with_capacity(batch * out_frames * taps.len());
        for b in 0..batch {
            let batch_base = b * t_local;
            for r in output_range.clone() {
                for &(_, offset_j) in taps {
                    let ti = r as isize - offset_j as isize - first as isize;
                    positions.push(if (0..t_local as isize).contains(&ti) {
                        (batch_base + ti as usize) * width
                    } else {
                        usize::MAX
                    });
                }
            }
        }
        return group_projs[0].run_patches(xd, channels, &positions);
    }

    let mut result = vec![0.; batch * out_frames * output_channels];
    let rem = output_range.start % stride;
    for phase in 0..stride {
        let first_delta = if phase >= rem {
            phase - rem
        } else {
            phase + stride - rem
        };
        if first_delta >= out_frames {
            continue;
        }
        let count_y = (out_frames - 1 - first_delta) / stride + 1;
        let Some(group_projs) = &projections[phase] else {
            for b in 0..batch {
                for local_y in (first_delta..out_frames).step_by(stride) {
                    let dst = (b * out_frames + local_y) * output_channels;
                    result[dst..dst + output_channels].copy_from_slice(bias);
                }
            }
            continue;
        };
        let taps = &phases[phase];
        let mut positions = Vec::with_capacity(batch * count_y * taps.len());
        for b in 0..batch {
            let batch_base = b * t_local;
            for local_y in (first_delta..out_frames).step_by(stride) {
                let q = (output_range.start + local_y) / stride;
                for &(_, offset_j) in taps {
                    let ti = q as isize - offset_j as isize - first as isize;
                    positions.push(if (0..t_local as isize).contains(&ti) {
                        (batch_base + ti as usize) * width
                    } else {
                        usize::MAX
                    });
                }
            }
        }
        for (group, projection) in group_projs.iter().enumerate() {
            let values = projection.run_patches(xd, channels, &positions);
            let mut row_idx = 0;
            for b in 0..batch {
                for local_y in (first_delta..out_frames).step_by(stride) {
                    let dst = (b * out_frames + local_y) * output_channels + group * per_group;
                    let src = row_idx * per_group;
                    result[dst..dst + per_group].copy_from_slice(&values[src..src + per_group]);
                    row_idx += 1;
                }
            }
            if group + 1 < groups {
                for pos in &mut positions {
                    if *pos != usize::MAX {
                        *pos += channels;
                    }
                }
            }
        }
    }
    result
}

#[cfg(target_arch = "x86_64")]
mod avx {
    use std::{arch::x86_64::*, ops::Range};

    #[target_feature(enable = "avx,fma")]
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn scalar8(
        range: Range<usize>,
        batch_in: &[f32],
        first: usize,
        t_local: usize,
        tp_count: usize,
        packed: &[f32],
        bias: f32,
        dst: &mut [f32],
    ) {
        let q_start = range.start / 8;
        let q_end = (range.end - 1) / 8 + 1;
        unsafe {
            let bias_vec = _mm256_set1_ps(bias);
            let zero = _mm256_setzero_ps();
            for q in q_start..q_end {
                let block_start = q * 8;
                let tp_lo = (q as isize - first as isize - t_local as isize + 1).max(0) as usize;
                let tp_hi = ((q as isize - first as isize + 1).max(0) as usize).min(tp_count);
                let mut acc = [zero; 8];
                for tp in tp_lo..tp_hi {
                    let ti = q - first - tp;
                    let x = _mm256_loadu_ps(batch_in.as_ptr().add(ti * 8));
                    let w_ptr = packed.as_ptr().add(tp * 64);
                    for (p, accumulator) in acc.iter_mut().enumerate() {
                        let w = _mm256_loadu_ps(w_ptr.add(p * 8));
                        (*accumulator) = _mm256_fmadd_ps(x, w, *accumulator);
                    }
                }
                let h01 = _mm256_hadd_ps(acc[0], acc[1]);
                let h23 = _mm256_hadd_ps(acc[2], acc[3]);
                let h45 = _mm256_hadd_ps(acc[4], acc[5]);
                let h67 = _mm256_hadd_ps(acc[6], acc[7]);
                let s0123 = _mm256_hadd_ps(h01, h23);
                let s4567 = _mm256_hadd_ps(h45, h67);
                let lo = _mm256_permute2f128_ps(s0123, s4567, 0x20);
                let hi = _mm256_permute2f128_ps(s0123, s4567, 0x31);
                let sum = _mm256_add_ps(_mm256_add_ps(lo, hi), bias_vec);
                let p_lo = range.start.saturating_sub(block_start);
                let p_hi = (range.end - block_start).min(8);
                if p_lo == 0 && p_hi == 8 {
                    _mm256_storeu_ps(dst.as_mut_ptr().add(block_start - range.start), sum);
                } else {
                    let mut tmp = [0f32; 8];
                    _mm256_storeu_ps(tmp.as_mut_ptr(), sum);
                    dst[block_start + p_lo - range.start..block_start + p_hi - range.start]
                        .copy_from_slice(&tmp[p_lo..p_hi]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{program::Node, tensor::Tensor};
    use super::{Key, Transpose};
    use std::collections::HashMap;

    fn naive_transpose(
        x: &Tensor,
        w: &[f32],
        bias: Option<&[f32]>,
        shape: [usize; 3],
        stride: usize,
        dilation: usize,
        groups: usize,
        left: usize,
        right: usize,
    ) -> Vec<f32> {
        let [k, o, input] = shape;
        let (c, per, batch, t) = (input / groups, o / groups, x.shape[0], x.shape[1]);
        let frames = (t - 1) * stride + (k - 1) * dilation + 1;
        let xd = x.real_slice();
        let mut y = vec![0.; batch * frames * o];
        for b in 0..batch {
            for ti in 0..t {
                for j in 0..k {
                    let yt = j * dilation + ti * stride;
                    for g in 0..groups {
                        for ch in 0..per {
                            let mut acc = 0.;
                            for ic in 0..c {
                                acc += xd[(b * t + ti) * input + g * c + ic]
                                    * w[((j * o + g * per + ch) * c) + ic];
                            }
                            y[(b * frames + yt) * o + g * per + ch] += acc;
                        }
                    }
                }
            }
        }
        if let Some(bias) = bias {
            for row in y.chunks_exact_mut(o) {
                for (dst, b) in row.iter_mut().zip(bias) {
                    *dst += b;
                }
            }
        }
        let mut crop = Vec::with_capacity(batch * (frames - left - right) * o);
        for b in 0..batch {
            crop.extend_from_slice(&y[(b * frames + left) * o..(b * frames + frames - right) * o]);
        }
        crop
    }

    fn make_key(shape: [usize; 3], stride: usize, dilation: usize, groups: usize) -> Key {
        let mut params = [0u8; 64];
        params[0..4].copy_from_slice(&(stride as u32).to_le_bytes());
        params[4..8].copy_from_slice(&(dilation as u32).to_le_bytes());
        params[8..12].copy_from_slice(&(groups as u32).to_le_bytes());
        let mut resources = HashMap::new();
        resources.insert(1, [1; 16]);
        resources.insert(2, [2; 16]);
        let node = Node {
            kind: 2,
            opcode: 0,
            dtype: 2,
            shape: shape.to_vec(),
            strides: Vec::new(),
            offset: 0,
            flags: 0,
            ports: [65535; 16],
            params,
            resources,
            tag: 0,
        };
        Key::read(&node).unwrap()
    }

    fn check_case(
        shape: [usize; 3],
        stride: usize,
        dilation: usize,
        groups: usize,
        batch: usize,
        frames: usize,
        left: usize,
        right: usize,
        chunk: usize,
    ) {
        let [k, o, input] = shape;
        let x_data: Vec<f32> = (0..batch * frames * input)
            .map(|i| ((i as f32) * 0.137).sin() * 0.7)
            .collect();
        let w_data: Vec<f32> = (0..k * o * (input / groups))
            .map(|i| ((i as f32) * 0.271).cos() * 0.5)
            .collect();
        let b_data: Vec<f32> = (0..o).map(|i| (i as f32 - 0.5) * 0.11).collect();
        let x = Tensor::new(vec![batch, frames, input], x_data);
        let op = Transpose::new(make_key(shape, stride, dilation, groups), &w_data, Some(&b_data)).unwrap();
        let full = op.run(&x, left, right).unwrap();
        let ref_out = naive_transpose(&x, &w_data, Some(&b_data), shape, stride, dilation, groups, left, right);
        assert_eq!(full.real_slice().len(), ref_out.len());
        let max_err = full
            .real_slice()
            .iter()
            .zip(&ref_out)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        assert!(max_err < 1e-5, "shape {shape:?} s={stride} d={dilation} g={groups} max_err={max_err}");

        if batch == 1 {
            let kept = full.shape[1];
            let reach = (k - 1) * dilation;
            let mut cursor = 0;
            while cursor < kept {
                let end = (cursor + chunk).min(kept);
                let in_start = (cursor + left).saturating_sub(reach).div_ceil(stride).min(frames - 1);
                let in_end = ((end - 1 + left) / stride + 1).min(frames).max(in_start + 1);
                let sub = Tensor::new(
                    vec![1, in_end - in_start, input],
                    x.real_slice()[in_start * input..in_end * input].to_vec(),
                );
                let part = op.run_range(&sub, in_start, cursor + left..end + left).unwrap();
                let expected = &full.real_slice()[cursor * o..end * o];
                let got = part.real_slice();
                assert_eq!(got.len(), expected.len());
                for (i, (&a, &b)) in got.iter().zip(expected).enumerate() {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "stream mismatch shape={shape:?} chunk={cursor}..{end} idx={i}: {a} vs {b}"
                    );
                }
                cursor = end;
            }
        }
    }

    #[test]
    fn transpose_convolution_matches_reference_and_stream_bit_exact() {
        check_case([65, 1, 8], 8, 1, 1, 1, 25, 28, 29, 19);
        check_case([65, 1, 8], 8, 1, 1, 2, 12, 3, 5, 7);
        check_case([9, 12, 12], 3, 1, 12, 1, 17, 4, 6, 11);
        check_case([4, 32, 24], 2, 1, 1, 1, 15, 1, 1, 5);
        check_case([5, 18, 12], 3, 2, 3, 1, 14, 2, 3, 7);
        check_case([7, 16, 16], 1, 2, 2, 2, 9, 0, 2, 5);
    }
}
