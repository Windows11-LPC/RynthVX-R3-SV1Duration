type PlanCache = Mutex<HashMap<(usize, bool), Arc<RealFftPlan>>>;

use super::{Result, fail, tensor::{PARALLEL, Tensor}};
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
use rayon::prelude::*;

struct RealFftPlan {
    half_fft: Arc<dyn Fft<f32>>,
    twiddles: Vec<Complex<f32>>,
    full_fft: Option<Arc<dyn Fft<f32>>>,
}

fn cached_real_fft(width: usize, forward: bool) -> Arc<RealFftPlan> {
    static PLANS: OnceLock<PlanCache> = OnceLock::new();
    let cache = PLANS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(plan) = guard.get(&(width, forward))
    {
        return plan.clone();
    }
    let mut planner = FftPlanner::<f32>::new();
    let plan = if width.is_multiple_of(2) && width >= 2 {
        let half = width / 2;
        let half_fft = if forward {
            planner.plan_fft_forward(half)
        } else {
            planner.plan_fft_inverse(half)
        };
        let sign = if forward { -1.0f64 } else { 1.0f64 };
        let twiddles: Vec<Complex<f32>> = (0..half)
            .map(|k| {
                let angle = sign * std::f64::consts::TAU * (k as f64) / (width as f64);
                Complex::new(angle.cos() as f32, angle.sin() as f32)
            })
            .collect();
        Arc::new(RealFftPlan {
            half_fft,
            twiddles,
            full_fft: None,
        })
    } else {
        let full_fft = if forward {
            planner.plan_fft_forward(width)
        } else {
            planner.plan_fft_inverse(width)
        };
        Arc::new(RealFftPlan {
            half_fft: full_fft.clone(),
            twiddles: Vec::new(),
            full_fft: Some(full_fft),
        })
    };
    if let Ok(mut guard) = cache.lock() {
        return guard.entry((width, forward)).or_insert(plan).clone();
    }
    plan
}

pub fn forward_rows(rows: &[f32], width: usize) -> (Vec<f32>, Vec<f32>) {
    let count = rows.len() / width;
    forward_rows_with(count, width, |row, z| {
        for (dst, pair) in z.iter_mut().zip(rows[row * width..(row + 1) * width].as_chunks::<2>().0.iter()) {
            *dst = Complex::new(pair[0], pair[1]);
        }
    })
}

fn forward_rows_with(
    count: usize,
    width: usize,
    fill_half: impl Fn(usize, &mut [Complex<f32>]) + Sync + Send,
) -> (Vec<f32>, Vec<f32>) {
    let bins = width / 2 + 1;
    let mut re = vec![0.; count * bins];
    let mut im = vec![0.; count * bins];
    let plan = cached_real_fft(width, true);
    if let Some(full_fft) = &plan.full_fft {
        let scratch = || {
            (
                vec![Complex::new(0., 0.); width],
                vec![Complex::new(0., 0.); full_fft.get_inplace_scratch_len()],
            )
        };
        let half_in = width / 2;
        let process = |(b, work): &mut (Vec<Complex<f32>>, Vec<Complex<f32>>),
                       (row, (re, im)): (usize, (&mut [f32], &mut [f32]))| {
            fill_half(row, &mut b[..half_in]);
            for k in (0..half_in).rev() {
                let c = b[k];
                b[2 * k] = Complex::new(c.re, 0.);
                b[2 * k + 1] = Complex::new(c.im, 0.);
            }
            full_fft.process_with_scratch(b, work);
            for ((re, im), v) in re.iter_mut().zip(im).zip(&b[..bins]) {
                *re = v.re;
                *im = v.im;
            }
        };
        if count >= 128 {
            re.par_chunks_exact_mut(bins)
                .zip(im.par_chunks_exact_mut(bins))
                .enumerate()
                .for_each_init(scratch, process);
        } else {
            let mut state = scratch();
            for pair in re
                .chunks_exact_mut(bins)
                .zip(im.chunks_exact_mut(bins))
                .enumerate()
            {
                process(&mut state, pair);
            }
        }
        return (re, im);
    }

    let half = width / 2;
    let fft = &plan.half_fft;
    let tw = &plan.twiddles;
    let scratch = || {
        (
            vec![Complex::new(0., 0.); half],
            vec![Complex::new(0., 0.); fft.get_inplace_scratch_len()],
        )
    };
    let process = |(z, work): &mut (Vec<Complex<f32>>, Vec<Complex<f32>>),
                   (row, (re, im)): (usize, (&mut [f32], &mut [f32]))| {
        fill_half(row, z);
        fft.process_with_scratch(z, work);
        re[0] = z[0].re + z[0].im;
        im[0] = 0.;
        re[half] = z[0].re - z[0].im;
        im[half] = 0.;
        for k in 1..half {
            let a = z[k];
            let b = z[half - k].conj();
            let even_re = 0.5 * (a.re + b.re);
            let even_im = 0.5 * (a.im + b.im);
            let odd_re = 0.5 * (a.im - b.im);
            let odd_im = -0.5 * (a.re - b.re);
            let w = tw[k];
            re[k] = even_re + (w.re * odd_re - w.im * odd_im);
            im[k] = even_im + (w.re * odd_im + w.im * odd_re);
        }
    };
    if count >= 64 {
        re.par_chunks_exact_mut(bins)
            .zip(im.par_chunks_exact_mut(bins))
            .enumerate()
            .for_each_init(scratch, process);
    } else {
        let mut state = scratch();
        for pair in re
            .chunks_exact_mut(bins)
            .zip(im.chunks_exact_mut(bins))
            .enumerate()
        {
            process(&mut state, pair);
        }
    }
    (re, im)
}

pub fn inverse_rows(re: &[f32], im: &[f32], width: usize) -> Vec<f32> {
    let bins = width / 2 + 1;
    let count = re.len() / bins;
    let mut out = vec![0.; count * width];
    let plan = cached_real_fft(width, false);
    if let Some(full_fft) = &plan.full_fft {
        let scratch = || {
            (
                vec![Complex::new(0., 0.); width],
                vec![Complex::new(0., 0.); full_fft.get_inplace_scratch_len()],
            )
        };
        let inv_w = 1.0f32 / width as f32;
        let process = |(b, work): &mut (Vec<Complex<f32>>, Vec<Complex<f32>>),
                       (out, (r, i)): (&mut [f32], (&[f32], &[f32]))| {
            for j in 0..bins {
                b[j] = Complex::new(r[j], i[j]);
            }
            for j in 1..width.div_ceil(2) {
                b[width - j] = b[j].conj();
            }
            full_fft.process_with_scratch(b, work);
            for (v, z) in out.iter_mut().zip(b) {
                *v = z.re * inv_w;
            }
        };
        if count >= 128 {
            out.par_chunks_exact_mut(width)
                .zip(re.par_chunks_exact(bins).zip(im.par_chunks_exact(bins)))
                .for_each_init(scratch, process);
        } else {
            let mut state = scratch();
            for pair in out
                .chunks_exact_mut(width)
                .zip(re.chunks_exact(bins).zip(im.chunks_exact(bins)))
            {
                process(&mut state, pair);
            }
        }
        return out;
    }

    let half = width / 2;
    let fft = &plan.half_fft;
    let tw = &plan.twiddles;
    let inv_half = 1.0f32 / half as f32;
    let scratch = || {
        (
            vec![Complex::new(0., 0.); half],
            vec![Complex::new(0., 0.); fft.get_inplace_scratch_len()],
        )
    };
    let process = |(z, work): &mut (Vec<Complex<f32>>, Vec<Complex<f32>>),
                   (out, (r, i)): (&mut [f32], (&[f32], &[f32]))| {
        z[0] = Complex::new(0.5 * (r[0] + r[half]), 0.5 * (r[0] - r[half]));
        for k in 1..half {
            let b_k = half - k;
            let a_re = r[k];
            let a_im = i[k];
            let b_re = r[b_k];
            let b_im = -i[b_k];
            let e_re = 0.5 * (a_re + b_re);
            let e_im = 0.5 * (a_im + b_im);
            let d_re = 0.5 * (a_re - b_re);
            let d_im = 0.5 * (a_im - b_im);
            let w = tw[k];
            let o_re = w.re * d_re - w.im * d_im;
            let o_im = w.re * d_im + w.im * d_re;
            z[k] = Complex::new(e_re - o_im, e_im + o_re);
        }
        fft.process_with_scratch(z, work);
        for (dst, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(z.iter()) {
            dst[0] = v.re * inv_half;
            dst[1] = v.im * inv_half;
        }
    };
    if count >= 64 {
        out.par_chunks_exact_mut(width)
            .zip(re.par_chunks_exact(bins).zip(im.par_chunks_exact(bins)))
            .for_each_init(scratch, process);
    } else {
        let mut state = scratch();
        for pair in out
            .chunks_exact_mut(width)
            .zip(re.chunks_exact(bins).zip(im.chunks_exact(bins)))
        {
            process(&mut state, pair);
        }
    }
    out
}

pub fn rfft(x: &Tensor, exp: bool) -> Result<Tensor> {
    let width = *x.shape.last().ok_or("RFFT rank")?;
    let mut shape = x.shape.clone();
    *shape.last_mut().unwrap() = width / 2 + 1;
    let (mut re, mut im) = forward_rows(&x.real_slice(), width);
    if exp {
        let polar = |(r, i): (&mut f32, &mut f32)| {
            let e = r.exp();
            let (s, c) = (*i).sin_cos();
            *r = e * c;
            *i = e * s;
        };
        if re.len() >= PARALLEL {
            re.par_iter_mut().zip(im.par_iter_mut()).for_each(polar);
        } else {
            re.iter_mut().zip(&mut im).for_each(polar);
        }
    }
    let mut t = Tensor::new(shape, re);
    t.imag = Some(Arc::new(im));
    Ok(t)
}

pub fn stft(x: &Tensor, w: &Tensor, bins: usize, hop: usize) -> Result<Tensor> {
    let size = 2 * (bins - 1);
    let w = w.dense();
    if x.shape.len() != 3 || x.shape[2] != 1 || w.len() > size || hop == 0 || x.shape[1] < size {
        return fail("Instrument STFT layout");
    }
    let frames = (x.shape[1] - size) / hop + 1;
    let total_rows = x.shape[0] * frames;
    let pad = (size - w.len()) / 2;
    let wlen = w.len();
    let x_frames = x.shape[1];
    let x_re = x.real_slice();
    let (re, im) = if pad == 0 && wlen == size && size.is_multiple_of(2) {
        forward_rows_with(total_rows, size, |row, z| {
            let (b, t) = (row / frames, row % frames);
            let src_base = b * x_frames + t * hop;
            let src = &x_re[src_base..src_base + size];
            for ((dst, pair), wpair) in z
                .iter_mut()
                .zip(src.as_chunks::<2>().0.iter())
                .zip(w.as_chunks::<2>().0.iter())
            {
                *dst = Complex::new(pair[0] * wpair[0], pair[1] * wpair[1]);
            }
        })
    } else if size.is_multiple_of(2) {
        let half = size / 2;
        forward_rows_with(total_rows, size, |row, z| {
            let (b, t) = (row / frames, row % frames);
            let src_base = b * x_frames + t * hop;
            z.fill(Complex::new(0., 0.));
            let end_j = pad + wlen;
            for (idx, complex_value) in z.iter_mut().enumerate().take(half) {
                let i0 = 2 * idx;
                let i1 = i0 + 1;
                let r0 = if i0 >= pad && i0 < end_j {
                    x_re[src_base + i0] * w[i0 - pad]
                } else {
                    0.
                };
                let r1 = if i1 >= pad && i1 < end_j {
                    x_re[src_base + i1] * w[i1 - pad]
                } else {
                    0.
                };
                (*complex_value) = Complex::new(r0, r1);
            }
        })
    } else {
        let mut rows = vec![0.; total_rows * size];
        for (row, out) in rows.chunks_exact_mut(size).enumerate() {
            let (b, t) = (row / frames, row % frames);
            let src_base = b * x_frames + t * hop + pad;
            let src = &x_re[src_base..src_base + wlen];
            for ((dst, &val), &win) in out[pad..pad + wlen].iter_mut().zip(src).zip(&w) {
                *dst = val * win;
            }
        }
        forward_rows(&rows, size)
    };
    let mut out = Tensor::new(vec![x.shape[0], frames, bins], re);
    out.imag = Some(Arc::new(im));
    Ok(out)
}

pub fn istft(x: &Tensor, w: &Tensor, hop: usize) -> Result<Tensor> {
    if x.shape.len() != 3 || hop == 0 {
        return fail("Instrument ISTFT rank");
    }
    let kept = (x.shape[1] - 1) * hop;
    istft_range(x, w, hop, 0..kept)
}

pub fn istft_range(x: &Tensor, w: &Tensor, hop: usize, range: std::ops::Range<usize>) -> Result<Tensor> {
    if x.shape.len() != 3 || hop == 0 {
        return fail("Instrument ISTFT rank");
    }
    let size = 2 * (x.shape[2] - 1);
    let w = w.dense();
    if w.len() != size {
        return fail("Instrument ISTFT window");
    }
    let frames = x.shape[1];
    let kept = (frames - 1) * hop;
    if range.end > kept {
        return fail("Instrument ISTFT range");
    }
    let count = range.len();
    if count == 0 {
        return Ok(Tensor::new(vec![x.shape[0], 0, 1], Vec::new()));
    }
    let re = x.real_slice();
    let im = x
        .imag_slice()
        .unwrap_or_else(|| std::borrow::Cow::Owned(vec![0.; x.len()]));
    let rows = inverse_rows(&re, &im, size);
    let mut out = vec![0.; x.shape[0] * count];
    let origin = range.start + size / 2;
    let out_end = origin + count;
    let first_t = (origin + 1).saturating_sub(size).div_ceil(hop);
    let last_t = ((out_end - 1) / hop).min(frames - 1);
    for (b, batch_out) in out.chunks_exact_mut(count).enumerate() {
        for t in first_t..=last_t {
            let f_start = t * hop;
            let s0 = origin.max(f_start);
            let s1 = out_end.min(f_start + size);
            if s0 >= s1 {
                continue;
            }
            let j0 = s0 - f_start;
            let len = s1 - s0;
            let row = &rows[(b * frames + t) * size + j0..(b * frames + t) * size + j0 + len];
            let win = &w[j0..j0 + len];
            let dst = &mut batch_out[s0 - origin..s0 - origin + len];
            for ((d, &r), &wv) in dst.iter_mut().zip(row).zip(win) {
                *d += r * wv;
            }
        }
    }
    Ok(Tensor::new(vec![x.shape[0], count, 1], out))
}

pub fn harmonics(x: &Tensor, rate: usize, hop: usize) -> Result<Tensor> {
    if x.shape.len() != 3 || x.shape[2] != 1 || rate == 0 || hop == 0 {
        return fail("Instrument harmonic source shape");
    }
    let n = 2 * hop;
    let frames = x.shape[1];
    let tau = std::f64::consts::TAU;
    let window: Vec<f32> = (0..n)
        .map(|j| ((1. - (j as f64 * tau / n as f64).cos()) * 0.5) as f32)
        .collect();
    let mut out = Vec::new();
    for b in 0..x.shape[0] {
        let mut y = vec![0.; frames * hop + n];
        let (mut phase, mut previous) = (0., 0.);
        let mut phases = Vec::with_capacity(frames + 1);
        for t in 0..=frames {
            let frequency = x.get(b * frames + t.min(frames - 1));
            let current = frequency as f64;
            if previous <= 0. {
                phase = (tau / rate as f64 - tau * hop as f64 / rate as f64) * current;
                previous = current;
            }
            phase += (previous + current) * (std::f64::consts::PI * hop as f64 / rate as f64);
            previous = current;
            let denominator = ((rate as f64 * 0.5
                / (frequency.max((rate as f64 * 0.5 / (n - 1) as f64) as f32) as f64))
                as f32)
                .min((n - 1) as f32);
            let count = denominator as usize;
            let omega = tau * current / rate as f64;
            phases.push((phase, omega, denominator, count));
        }
        for (batch, phases) in phases.chunks(128).enumerate() {
            let rows: Vec<_> = phases
                .par_iter()
                .map(|&(phase, omega, denominator, count)| {
                    let scale = 1. / denominator;
                    let mut row = vec![0f32; n];
                    for k in 1..=count {
                        for (j, row_value) in row.iter_mut().enumerate().take(n) {
                            (*row_value) +=
                                ((k as f64 * (phase - omega * hop as f64 + omega * j as f64)).cos()
                                    as f32)
                                    * scale;
                        }
                    }
                    row
                })
                .collect();
            for (i, row) in rows.iter().enumerate() {
                for j in 0..n {
                    y[(batch * 128 + i) * hop + j] += row[j] * window[j];
                }
            }
        }
        out.extend(&y[hop..hop + frames * hop]);
    }
    Ok(Tensor::new(vec![x.shape[0], frames * hop, 1], out))
}

#[cfg(test)]
mod tests {
    use super::super::tensor::Tensor;
    use super::{forward_rows, inverse_rows, istft, istft_range, stft};

    #[test]
    fn half_size_fft_and_istft_range_match_reference() {
        let width = 64usize;
        let rows = 130usize;
        let data: Vec<f32> = (0..rows * width)
            .map(|i| ((i as f32) * 0.173).sin() * 0.8 + ((i as f32) * 0.031).cos() * 0.2)
            .collect();
        let (re, im) = forward_rows(&data, width);
        let rec = inverse_rows(&re, &im, width);
        let max_err = data
            .iter()
            .zip(&rec)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        assert!(max_err < 1e-5, "FFT/IFFT roundtrip max_err={max_err}");

        let hop = 16usize;
        let frames = 200usize;
        let signal: Vec<f32> = (0..frames).map(|i| (i as f32 * 0.09).sin()).collect();
        let window: Vec<f32> = (0..width)
            .map(|i| 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / width as f32).cos()))
            .collect();
        let sig_t = Tensor::new(vec![1, frames, 1], signal);
        let win_t = Tensor::new(vec![width], window);
        let spec = stft(&sig_t, &win_t, width / 2 + 1, hop).unwrap();
        let full = istft(&spec, &win_t, hop).unwrap();
        let full_slice = full.real_slice();
        let sub = istft_range(&spec, &win_t, hop, 17..91).unwrap();
        let sub_slice = sub.real_slice();
        assert_eq!(sub_slice.len(), 74);
        for (i, (&a, &b)) in sub_slice.iter().zip(&full_slice[17..91]).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "istft_range mismatch at {i}");
        }
    }
}
