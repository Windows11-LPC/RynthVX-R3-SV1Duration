//! Gated activation functions with deterministic floating-point rounding.
//! Keep the reciprocal refinements and FMA order: they affect rounding.

use rayon::prelude::*;

const SIGMOID_DENOMINATOR: [f32; 5] = [
    f32::from_bits(0x492ff500),
    f32::from_bits(0x4de6f190),
    f32::from_bits(0x51c52dac),
    f32::from_bits(0x54c31fdd),
    f32::from_bits(0x564ce175),
];
const SIGMOID_NUMERATOR: [f32; 9] = [
    f32::from_bits(0x46061000),
    f32::from_bits(0x48aff500),
    f32::from_bits(0x4b24f5b0),
    f32::from_bits(0x4d66f190),
    f32::from_bits(0x4f7560a9),
    f32::from_bits(0x51452dac),
    f32::from_bits(0x52ea263d),
    f32::from_bits(0x54431fdd),
    f32::from_bits(0x554ce175),
];
const SIGMOID_CONSTANT: f32 = f32::from_bits(0x55cce175);
const TANH_DENOMINATOR: [f32; 4] = [13860., 945945., 16216200., 34459424.];

pub(super) fn gated(filter: &[f32], gate: &[f32], output: &mut [f32], normalized: bool) {
    assert_eq!(filter.len(), output.len());
    assert_eq!(gate.len(), output.len());
    let mut completed = 0;
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("fma") {
        // The function reads and writes disjoint, equally sized slices.
        completed = unsafe { avx::gated(filter, gate, output, normalized) };
    }
    for index in completed..output.len() {
        let probability = sigmoid(gate[index], normalized);
        output[index] = if normalized {
            (gate[index] * filter[index]) * probability
        } else {
            tanh(filter[index]) * probability
        };
    }
}

/// Applies the GRU gates to projected inputs.
pub(super) fn gru_step(projected: &[f32], recurrent: &[f32], hidden: &mut [f32]) {
    let width = hidden.len();
    assert_eq!(projected.len(), 3 * width);
    assert_eq!(recurrent.len(), 3 * width);
    let mut completed = 0;
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("fma") {
        completed = unsafe { avx::gru_step(projected, recurrent, hidden) };
    }
    for index in completed..width {
        let reset = sigmoid(projected[index] + recurrent[index], false);
        let update = sigmoid(projected[width + index] + recurrent[width + index], true);
        let candidate =
            tanh(recurrent[2 * width + index].mul_add(reset, projected[2 * width + index]));
        hidden[index] = (hidden[index] - candidate).mul_add(update, candidate);
    }
}

pub(super) fn apply(opcode: u16, input: &[f32], output: &mut [f32]) {
    assert_eq!(input.len(), output.len());
    let run = |(src, dst): (&[f32], &mut [f32])| {
        let mut completed = 0;
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("fma") {
            completed = unsafe { avx::apply_slice(opcode, src, dst) };
        }
        match opcode {
            0x600 => {
                for (d, &v) in dst[completed..].iter_mut().zip(&src[completed..]) {
                    *d = sigmoid(v, false);
                }
            }
            0x601 => {
                for (d, &v) in dst[completed..].iter_mut().zip(&src[completed..]) {
                    *d = tanh(v);
                }
            }
            0x602 => {
                for (d, &v) in dst[completed..].iter_mut().zip(&src[completed..]) {
                    *d = v * sigmoid(v, true);
                }
            }
            _ => unreachable!("Unsupported unary activation"),
        }
    };
    if input.len() >= super::tensor::PARALLEL {
        input
            .par_chunks(4096)
            .zip(output.par_chunks_mut(4096))
            .for_each(run);
    } else {
        run((input, output));
    }
}

#[inline]
fn maximum(first: f32, second: f32) -> f32 {
    if first > second { first } else { second }
}

#[inline]
fn minimum(first: f32, second: f32) -> f32 {
    if first < second { first } else { second }
}

#[inline]
fn reciprocal_seed(value: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
        // SSE is part of the x86-64 baseline. Use the same reciprocal seed as RCPPS.
        unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(value))) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        value.recip()
    }
}

#[inline]
fn sigmoid(value: f32, normalized: bool) -> f32 {
    let value = if normalized {
        maximum(value, -16.)
    } else {
        maximum(-16., value)
    };
    let value = minimum(value, 16.);
    let square = value * value;
    let mut denominator = 264_f32;
    for coefficient in SIGMOID_DENOMINATOR {
        denominator = denominator.mul_add(square, coefficient);
    }
    let seed = reciprocal_seed(denominator);
    let reciprocal = (-seed).mul_add(denominator, 2.) * seed;
    let negative_reciprocal = denominator.mul_add(reciprocal, -2.) * reciprocal;
    let mut numerator = value + 132.;
    for coefficient in SIGMOID_NUMERATOR {
        numerator = numerator.mul_add(value, coefficient);
    }
    let numerator = (-numerator).mul_add(value, -SIGMOID_CONSTANT);
    minimum(maximum(negative_reciprocal * numerator, 0.), 1.)
}

#[inline]
fn tanh(value: f32) -> f32 {
    let value = minimum(maximum(-7., value), 7.);
    let square = value * value;
    let mut denominator = 45_f32;
    for coefficient in TANH_DENOMINATOR {
        denominator = denominator.mul_add(square, coefficient);
    }
    let seed = reciprocal_seed(denominator);
    let reciprocal = seed * (-seed).mul_add(denominator, 2.);
    let numerator = (square + 990.).mul_add(square, 135135.);
    let numerator = numerator.mul_add(square, 4729725.);
    let numerator = (-numerator).mul_add(square, -34459424.);
    let value = ((numerator * value) * reciprocal) * denominator.mul_add(reciprocal, -2.);
    minimum(maximum(value, -1.), 1.)
}

#[cfg(target_arch = "x86_64")]
mod avx {
    use super::{SIGMOID_CONSTANT, SIGMOID_DENOMINATOR, SIGMOID_NUMERATOR, TANH_DENOMINATOR};
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx,fma")]
    unsafe fn sigmoid(value: __m256, normalized: bool) -> __m256 {
        let lower = _mm256_set1_ps(-16.);
        let value = if normalized {
            _mm256_max_ps(value, lower)
        } else {
            _mm256_max_ps(lower, value)
        };
        let value = _mm256_min_ps(value, _mm256_set1_ps(16.));
        let square = _mm256_mul_ps(value, value);
        let two = _mm256_set1_ps(2.);
        let mut denominator = _mm256_set1_ps(264.);
        for coefficient in SIGMOID_DENOMINATOR {
            denominator = _mm256_fmadd_ps(denominator, square, _mm256_set1_ps(coefficient));
        }
        let seed = _mm256_rcp_ps(denominator);
        let reciprocal = _mm256_mul_ps(_mm256_fnmadd_ps(seed, denominator, two), seed);
        let negative_reciprocal =
            _mm256_mul_ps(_mm256_fmsub_ps(denominator, reciprocal, two), reciprocal);
        let mut numerator = _mm256_add_ps(value, _mm256_set1_ps(132.));
        for coefficient in SIGMOID_NUMERATOR {
            numerator = _mm256_fmadd_ps(numerator, value, _mm256_set1_ps(coefficient));
        }
        let numerator = _mm256_fnmsub_ps(numerator, value, _mm256_set1_ps(SIGMOID_CONSTANT));
        let probability = _mm256_mul_ps(negative_reciprocal, numerator);
        _mm256_min_ps(
            _mm256_max_ps(probability, _mm256_setzero_ps()),
            _mm256_set1_ps(1.),
        )
    }

    #[target_feature(enable = "avx,fma")]
    unsafe fn tanh(value: __m256) -> __m256 {
        let value = _mm256_min_ps(
            _mm256_max_ps(_mm256_set1_ps(-7.), value),
            _mm256_set1_ps(7.),
        );
        let square = _mm256_mul_ps(value, value);
        let two = _mm256_set1_ps(2.);
        let mut denominator = _mm256_set1_ps(45.);
        for coefficient in TANH_DENOMINATOR {
            denominator = _mm256_fmadd_ps(denominator, square, _mm256_set1_ps(coefficient));
        }
        let seed = _mm256_rcp_ps(denominator);
        let reciprocal = _mm256_mul_ps(seed, _mm256_fnmadd_ps(seed, denominator, two));
        let numerator = _mm256_fmadd_ps(
            _mm256_add_ps(square, _mm256_set1_ps(990.)),
            square,
            _mm256_set1_ps(135135.),
        );
        let numerator = _mm256_fmadd_ps(numerator, square, _mm256_set1_ps(4729725.));
        let numerator = _mm256_fnmsub_ps(numerator, square, _mm256_set1_ps(34459424.));
        let value = _mm256_mul_ps(numerator, value);
        let value = _mm256_mul_ps(value, reciprocal);
        let value = _mm256_mul_ps(value, _mm256_fmsub_ps(denominator, reciprocal, two));
        _mm256_min_ps(
            _mm256_max_ps(value, _mm256_set1_ps(-1.)),
            _mm256_set1_ps(1.),
        )
    }

    #[target_feature(enable = "avx,fma")]
    pub(super) unsafe fn gated(
        filter: &[f32],
        gate: &[f32],
        output: &mut [f32],
        normalized: bool,
    ) -> usize {
        let completed = output.len() / 8 * 8;
        // Each iteration stays inside the slices and owns its output lanes.
        unsafe {
            for index in (0..completed).step_by(8) {
                let filter = _mm256_loadu_ps(filter.as_ptr().add(index));
                let gate = _mm256_loadu_ps(gate.as_ptr().add(index));
                let probability = sigmoid(gate, normalized);
                let value = if normalized {
                    _mm256_mul_ps(_mm256_mul_ps(gate, filter), probability)
                } else {
                    _mm256_mul_ps(tanh(filter), probability)
                };
                _mm256_storeu_ps(output.as_mut_ptr().add(index), value);
            }
        }
        completed
    }

    #[target_feature(enable = "avx,fma")]
    pub(super) unsafe fn gru_step(
        projected: &[f32],
        recurrent: &[f32],
        hidden: &mut [f32],
    ) -> usize {
        let width = hidden.len();
        let completed = width / 8 * 8;
        // Each channel depends only on its previous value and its three gates.
        unsafe {
            for index in (0..completed).step_by(8) {
                let projected_reset = _mm256_loadu_ps(projected.as_ptr().add(index));
                let recurrent_reset = _mm256_loadu_ps(recurrent.as_ptr().add(index));
                let reset = sigmoid(_mm256_add_ps(projected_reset, recurrent_reset), false);
                let projected_update = _mm256_loadu_ps(projected.as_ptr().add(width + index));
                let recurrent_update = _mm256_loadu_ps(recurrent.as_ptr().add(width + index));
                let update = sigmoid(_mm256_add_ps(projected_update, recurrent_update), true);
                let projected_candidate =
                    _mm256_loadu_ps(projected.as_ptr().add(2 * width + index));
                let recurrent_candidate =
                    _mm256_loadu_ps(recurrent.as_ptr().add(2 * width + index));
                let candidate = tanh(_mm256_fmadd_ps(
                    recurrent_candidate,
                    reset,
                    projected_candidate,
                ));
                let previous = _mm256_loadu_ps(hidden.as_ptr().add(index));
                let next = _mm256_fmadd_ps(_mm256_sub_ps(previous, candidate), update, candidate);
                _mm256_storeu_ps(hidden.as_mut_ptr().add(index), next);
            }
        }
        completed
    }

    #[target_feature(enable = "avx,fma")]
    pub(super) unsafe fn apply_slice(opcode: u16, src: &[f32], dst: &mut [f32]) -> usize {
        let completed = dst.len() / 8 * 8;
        unsafe {
            match opcode {
                0x600 => {
                    for index in (0..completed).step_by(8) {
                        let v = _mm256_loadu_ps(src.as_ptr().add(index));
                        _mm256_storeu_ps(dst.as_mut_ptr().add(index), sigmoid(v, false));
                    }
                }
                0x601 => {
                    for index in (0..completed).step_by(8) {
                        let v = _mm256_loadu_ps(src.as_ptr().add(index));
                        _mm256_storeu_ps(dst.as_mut_ptr().add(index), tanh(v));
                    }
                }
                0x602 => {
                    for index in (0..completed).step_by(8) {
                        let v = _mm256_loadu_ps(src.as_ptr().add(index));
                        let out = _mm256_mul_ps(v, sigmoid(v, true));
                        _mm256_storeu_ps(dst.as_mut_ptr().add(index), out);
                    }
                }
                _ => unreachable!("Unsupported AVX activation"),
            }
        }
        completed
    }
}
