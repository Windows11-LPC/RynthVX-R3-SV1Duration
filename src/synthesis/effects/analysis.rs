use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) const FFT_SIZE: usize = 4096;
pub const SPECTRUM_BINS: usize = 256;

#[derive(Clone, Copy, Debug)]
pub struct CompressorMeter {
    pub input_db: f32,
    /// Applied gain in dB: zero is unity, negative values are gain reduction.
    pub gain_db: f32,
}

/// Measured at the EQ input and from the compressor's detector/applied gain.
#[derive(Clone)]
pub struct Analysis {
    pub spectrum: Arc<[f32; SPECTRUM_BINS]>,
    pub input_db: f32,
    pub gain_db: f32,
}

impl Analysis {
    pub(crate) fn combine(values: &[(Self, f32)]) -> Self {
        let sum = |value: &dyn Fn(&Self) -> f32| {
            let power = values
                .iter()
                .map(|(analysis, gain)| 10.0_f32.powf(value(analysis) / 10.0) * gain * gain)
                .sum::<f32>();
            (10.0 * power.max(1e-12).log10()).clamp(-120.0, 24.0)
        };
        let input_db = sum(&|analysis| analysis.input_db);
        let output_db = sum(&|analysis| analysis.input_db + analysis.gain_db);
        Self {
            spectrum: Arc::new(std::array::from_fn(|bin| {
                sum(&|analysis| analysis.spectrum[bin])
            })),
            input_db,
            gain_db: (output_db - input_db).min(0.0),
        }
    }
}

pub(crate) struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    buffer: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Default for Analyzer {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        Self {
            scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
            fft,
            buffer: vec![Complex32::default(); FFT_SIZE],
        }
    }
}

impl Analyzer {
    pub fn spectrum(&mut self, frames: &[[f32; 4]]) -> Arc<[f32; SPECTRUM_BINS]> {
        let count = frames.len().min(FFT_SIZE);
        self.buffer.fill(Complex32::default());
        for (index, frame) in frames[frames.len() - count..].iter().enumerate() {
            let window = 0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / FFT_SIZE as f32).cos();
            self.buffer[index].re = frame[0] * window;
        }
        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        let magnitude = |bin: usize| {
            let amplitude = self.buffer[bin.min(FFT_SIZE / 2)].norm() * (4.0 / FFT_SIZE as f32);
            (20.0 * amplitude.max(1e-6).log10()).clamp(-120.0, 24.0)
        };
        Arc::new(std::array::from_fn(|index| {
            let frequency = 19.0 * (24000.0_f32 / 19.0).powf(index as f32 / SPECTRUM_BINS as f32);
            let bin = frequency * FFT_SIZE as f32 / 48000.0;
            let next = 19.0
                * (24000.0_f32 / 19.0).powf((index + 1) as f32 / SPECTRUM_BINS as f32)
                * FFT_SIZE as f32
                / 48000.0;
            if next - bin >= 1.0 {
                (bin.floor() as usize..=(next.ceil() as usize).min(FFT_SIZE / 2))
                    .map(magnitude)
                    .fold(-120.0_f32, f32::max)
            } else {
                // Use a cubic B-spline between neighboring FFT bins.
                let center = bin.floor() as usize;
                let t = bin.fract();
                let t2 = t * t;
                let t3 = t2 * t;
                magnitude(center.saturating_sub(1)) * (1.0 - 3.0 * t + 3.0 * t2 - t3) / 6.0
                    + magnitude(center) * (4.0 - 6.0 * t2 + 3.0 * t3) / 6.0
                    + magnitude(center + 1) * (1.0 + 3.0 * t + 3.0 * t2 - 3.0 * t3) / 6.0
                    + magnitude(center + 2) * t3 / 6.0
            }
        }))
    }
}

pub(crate) fn level(frames: &[[f32; 4]]) -> f32 {
    let energy = frames
        .iter()
        .map(|frame| frame.iter().map(|x| x * x).fold(0.0_f32, f32::max))
        .sum::<f32>()
        / frames.len().max(1) as f32;
    (10.0 * energy.max(1e-10).log10()).clamp(-100.0, 24.0)
}

/// Indexed by audio time, so graphs follow playback rather than background render speed.
#[derive(Default)]
pub(crate) struct Timeline(BTreeMap<i64, Analysis>);

impl Timeline {
    pub fn insert(&mut self, frame: i64, analysis: Analysis) {
        self.0.insert(frame, analysis);
    }

    pub fn range(&self, start: i64, end: i64) -> Vec<(f64, Analysis)> {
        if start > end {
            return Vec::new();
        }
        // Include the neighboring samples so scrolling graphs can interpolate
        // through each edge instead of dropping a complete segment per update.
        let first = self.0.range(..start).next_back().map_or(start, |(&frame, _)| frame);
        let last = self.0.range((std::ops::Bound::Excluded(end), std::ops::Bound::Unbounded))
            .next().map_or(end, |(&frame, _)| frame);
        self.0
            .range(first..=last)
            .map(|(frame, value)| (*frame as f64 / 48000.0, value.clone()))
            .collect()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn invalidate(&mut self, start: i64, end: i64) {
        self.0.retain(|frame, _| *frame < start || *frame >= end);
    }
}
