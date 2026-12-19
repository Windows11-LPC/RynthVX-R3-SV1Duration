use rayon::prelude::*;

/// Native weights are packed as [output / 16, input, output % 16].
/// Each dot product starts with its bias and advances through inputs with FMA.
pub(super) struct Linear {
    input: usize,
    output: usize,
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl Linear {
    pub fn new(input: usize, output: usize, weights: &[f32], bias: &[f32]) -> Self {
        assert_eq!(weights.len(), input * output);
        assert_eq!(bias.len(), output);
        let padded_output = output.div_ceil(16) * 16;
        let mut packed = vec![0.; input * padded_output];
        for channel in 0..output {
            for index in 0..input {
                packed[channel / 16 * input * 16 + index * 16 + channel % 16] =
                    weights[channel * input + index];
            }
        }
        let mut padded_bias = vec![0.; padded_output];
        padded_bias[..output].copy_from_slice(bias);
        Self {
            input,
            output,
            weights: packed,
            bias: padded_bias,
        }
    }

    pub fn run(&self, input: &[f32], rows: usize) -> Vec<f32> {
        let mut output = Vec::new();
        self.run_into(input, rows, &mut output);
        output
    }

    pub fn run_into(&self, input: &[f32], rows: usize, output: &mut Vec<f32>) {
        assert_eq!(input.len(), rows * self.input);
        output.resize(rows * self.output, 0.);
        let compute = |(block, output): (usize, &mut [f32])| {
            let rows = output.len() / self.output;
            let start = block * 6 * self.input;
            self.compute(&input[start..start + rows * self.input], rows, output);
        };
        if rows * self.input * self.output >= super::tensor::PARALLEL {
            output
                .par_chunks_mut(6 * self.output)
                .enumerate()
                .for_each(compute);
        } else {
            output
                .chunks_mut(6 * self.output)
                .enumerate()
                .for_each(compute);
        }
    }

    /// Convolution rows refer directly to their source frames. An absent frame
    /// skips its filter tap, matching native zero-padding rather than copying zeros.
    pub fn run_patches(&self, input: &[f32], channels: usize, positions: &[usize]) -> Vec<f32> {
        let mut output = Vec::new();
        self.run_patches_into(input, channels, positions, &mut output);
        output
    }

    pub fn run_patches_into(
        &self,
        input: &[f32],
        channels: usize,
        positions: &[usize],
        output: &mut Vec<f32>,
    ) {
        let taps = self.input / channels;
        assert_eq!(self.input % channels, 0);
        assert_eq!(positions.len() % taps, 0);
        let rows = positions.len() / taps;
        output.resize(rows * self.output, 0.);
        let compute = |(block, output): (usize, &mut [f32])| {
            let rows = output.len() / self.output;
            let start = block * 6 * taps;
            let positions = &positions[start..start + rows * taps];
            self.compute_patches(input, channels, positions, rows, output);
        };
        if rows * self.input * self.output >= super::tensor::PARALLEL {
            output.par_chunks_mut(6 * self.output).enumerate().for_each(compute);
        } else {
            output.chunks_mut(6 * self.output).enumerate().for_each(compute);
        }
    }

    fn compute_patches(&self, input: &[f32], channels: usize, positions: &[usize], rows: usize, output: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("fma") {
            unsafe {
                match rows {
                    1 => avx::patch_block::<1>(self, input, channels, positions, output),
                    2 => avx::patch_block::<2>(self, input, channels, positions, output),
                    3 => avx::patch_block::<3>(self, input, channels, positions, output),
                    4 => avx::patch_block::<4>(self, input, channels, positions, output),
                    5 => avx::patch_block::<5>(self, input, channels, positions, output),
                    6 => avx::patch_block::<6>(self, input, channels, positions, output),
                    _ => unreachable!("Packed convolution row block"),
                }
            }
            return;
        }
        let taps = self.input / channels;
        for row in 0..rows {
            for channel in 0..self.output {
                let mut value = self.bias[channel];
                for tap in 0..taps {
                    let position = positions[row * taps + tap];
                    if position == usize::MAX { continue; }
                    for index in 0..channels {
                        let weight = self.weights[channel / 16 * self.input * 16 + (tap * channels + index) * 16 + channel % 16];
                        value = weight.mul_add(input[position + index], value);
                    }
                }
                output[row * self.output + channel] = value;
            }
        }
    }

    fn compute(&self, input: &[f32], rows: usize, output: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("fma") {
            // The caller supplies exactly the declared input and output rows.
            unsafe {
                match rows {
                    1 => avx::block::<1>(self, input, output),
                    2 => avx::block::<2>(self, input, output),
                    3 => avx::block::<3>(self, input, output),
                    4 => avx::block::<4>(self, input, output),
                    5 => avx::block::<5>(self, input, output),
                    6 => avx::block::<6>(self, input, output),
                    _ => unreachable!("Packed linear row block"),
                }
            }
            return;
        }
        for row in 0..rows {
            for channel in 0..self.output {
                let mut value = self.bias[channel];
                for index in 0..self.input {
                    let weight =
                        self.weights[channel / 16 * self.input * 16 + index * 16 + channel % 16];
                    value = weight.mul_add(input[row * self.input + index], value);
                }
                output[row * self.output + channel] = value;
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod avx {
    use super::Linear;
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx,fma")]
    pub(super) unsafe fn block<const ROWS: usize>(
        model: &Linear,
        input: &[f32],
        output: &mut [f32],
    ) {
        // Packed weights and biases include the final partial output tile.
        // Stores to that tile use a local array and copy only valid channels.
        unsafe {
            for channel in (0..model.output).step_by(16) {
                let bias_low = _mm256_loadu_ps(model.bias.as_ptr().add(channel));
                let bias_high = _mm256_loadu_ps(model.bias.as_ptr().add(channel + 8));
                let mut low = [bias_low; ROWS];
                let mut high = [bias_high; ROWS];
                let weights = model.weights.as_ptr().add(channel * model.input);
                for index in 0..model.input {
                    let weight_low = _mm256_loadu_ps(weights.add(index * 16));
                    let weight_high = _mm256_loadu_ps(weights.add(index * 16 + 8));
                    for row in 0..ROWS {
                        let value = _mm256_set1_ps(input[row * model.input + index]);
                        low[row] = _mm256_fmadd_ps(weight_low, value, low[row]);
                        high[row] = _mm256_fmadd_ps(weight_high, value, high[row]);
                    }
                }
                for row in 0..ROWS {
                    let destination = output.as_mut_ptr().add(row * model.output + channel);
                    if channel + 16 <= model.output {
                        _mm256_storeu_ps(destination, low[row]);
                        _mm256_storeu_ps(destination.add(8), high[row]);
                    } else {
                        let mut tail = [0.; 16];
                        _mm256_storeu_ps(tail.as_mut_ptr(), low[row]);
                        _mm256_storeu_ps(tail.as_mut_ptr().add(8), high[row]);
                        let count = model.output - channel;
                        std::ptr::copy_nonoverlapping(tail.as_ptr(), destination, count);
                    }
                }
            }
        }
    }

    #[target_feature(enable = "avx,fma")]
    pub(super) unsafe fn patch_block<const ROWS: usize>(
        model: &Linear, input: &[f32], channels: usize, positions: &[usize], output: &mut [f32],
    ) {
        let taps = model.input / channels;
        // Positions were checked by the convolution view before this call.
        // Missing source frames skip the corresponding native filter tap.
        unsafe {
            for channel in (0..model.output).step_by(16) {
                let bias_low = _mm256_loadu_ps(model.bias.as_ptr().add(channel));
                let bias_high = _mm256_loadu_ps(model.bias.as_ptr().add(channel + 8));
                let mut low = [bias_low; ROWS];
                let mut high = [bias_high; ROWS];
                let weights = model.weights.as_ptr().add(channel * model.input);
                for tap in 0..taps {
                    let pos: [usize; ROWS] = std::array::from_fn(|row| positions[row * taps + tap]);
                    let w_base = weights.add(tap * channels * 16);
                    if pos.iter().all(|&p| p != usize::MAX) {
                        let ptrs: [*const f32; ROWS] =
                            std::array::from_fn(|row| input.as_ptr().add(pos[row]));
                        for index in 0..channels {
                            let offset = index * 16;
                            let weight_low = _mm256_loadu_ps(w_base.add(offset));
                            let weight_high = _mm256_loadu_ps(w_base.add(offset + 8));
                            for row in 0..ROWS {
                                let value = _mm256_set1_ps(*ptrs[row].add(index));
                                low[row] = _mm256_fmadd_ps(weight_low, value, low[row]);
                                high[row] = _mm256_fmadd_ps(weight_high, value, high[row]);
                            }
                        }
                    } else {
                        for index in 0..channels {
                            let offset = index * 16;
                            let weight_low = _mm256_loadu_ps(w_base.add(offset));
                            let weight_high = _mm256_loadu_ps(w_base.add(offset + 8));
                            for row in 0..ROWS {
                                let position = pos[row];
                                if position == usize::MAX {
                                    continue;
                                }
                                let value = _mm256_set1_ps(input[position + index]);
                                low[row] = _mm256_fmadd_ps(weight_low, value, low[row]);
                                high[row] = _mm256_fmadd_ps(weight_high, value, high[row]);
                            }
                        }
                    }
                }
                for row in 0..ROWS {
                    let destination = output.as_mut_ptr().add(row * model.output + channel);
                    if channel + 16 <= model.output {
                        _mm256_storeu_ps(destination, low[row]);
                        _mm256_storeu_ps(destination.add(8), high[row]);
                    } else {
                        let mut tail = [0.; 16];
                        _mm256_storeu_ps(tail.as_mut_ptr(), low[row]);
                        _mm256_storeu_ps(tail.as_mut_ptr().add(8), high[row]);
                        std::ptr::copy_nonoverlapping(tail.as_ptr(), destination, model.output - channel);
                    }
                }
            }
        }
    }
}
