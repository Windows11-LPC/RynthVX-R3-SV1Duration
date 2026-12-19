//! Sympathetic string resonance inputs of the explicit-vibrato waveform programme.
//!
//! The model description lists resonator frequencies (open-string harmonics; zero marks an unused
//! slot) with a per-resonator cents spread. Each player detunes them once by a Gaussian draw and
//! starts every resonator at a random phase. Per frame the waveform input carries the resonator
//! phases followed by the detuned frequencies (layout fields 69 and 71).
use super::{
    Result, fail,
    archive::Archive,
    metadata::{self, Value},
    oscillators::remainder,
    random::{M, pcg},
    tensor::Tensor,
};
use std::ops::Range;

const FREQUENCIES: &str = "0092cc2fc61e60ca59d9fe86898ca0f7";
const SPREAD: &str = "c82b8554550a7cc565c96d436d94afc1";
const SPREAD_MEAN: &str = "4b277445fca24083a117a4a77177f819";
const SPREAD_DEVIATION: &str = "85cda92e99f059563accaa1333481786";
const RATE: u128 = 48000;
const HOP: u64 = 240;

pub(super) struct Resonance {
    frequencies: Vec<f32>,
    phases: Vec<f64>,
}

impl Resonance {
    pub fn read(main: &Archive, seed: u32) -> Result<Self> {
        let (root, nonce) = metadata::description(main)?;
        let Value::Map(root) = &root else { return fail("Instrument description root") };
        let (base, spread) = match (root.get(&metadata::key(FREQUENCIES, nonce)), root.get(&metadata::key(SPREAD, nonce))) {
            (None, None) => return Ok(Self { frequencies: Vec::new(), phases: Vec::new() }),
            (Some(Value::Array(base)), Some(Value::Array(spread))) if base.len() == spread.len() => (base, spread),
            _ => return fail("Invalid instrument resonance description"),
        };
        let mean = metadata::key(SPREAD_MEAN, nonce);
        let deviation = metadata::key(SPREAD_DEVIATION, nonce);
        let resonators = base.iter().zip(spread).map(|(frequency, spread)| {
            let frequency = number(frequency).filter(|v| *v >= 0.).map(|v| v as f32).filter(|v| v.is_finite())
                .ok_or("Invalid instrument resonance frequency")?;
            let Value::Map(spread) = spread else { return fail("Invalid instrument resonance spread") };
            match (spread.get(&mean).and_then(number), spread.get(&deviation).and_then(number)) {
                (Some(mean), Some(deviation)) => Ok((frequency, mean, deviation)),
                _ => fail("Invalid instrument resonance spread"),
            }
        }).collect::<Result<Vec<_>>>()?;
        let frequencies = detune(&resonators, seed)?;
        let phases = initial_phases(&frequencies, seed);
        Ok(Self { frequencies, phases })
    }

    pub fn width(&self) -> usize {
        self.frequencies.len() * 2
    }

    pub fn block(&self, range: Range<usize>) -> Tensor {
        let count = self.frequencies.len();
        let mut data = Vec::with_capacity(range.len() * count * 2);
        for frame in range.clone() {
            let sample = frame as u64 * HOP;
            data.extend(self.frequencies.iter().zip(&self.phases).map(|(&frequency, &phase)| {
                (remainder(cycles(frequency, sample) + phase, 1.) * std::f64::consts::TAU) as f32
            }));
            data.extend_from_slice(&self.frequencies);
        }
        Tensor::new(vec![1, range.len(), count * 2], data)
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Float(v) => Some(*v),
        Value::Int(v) => Some(*v as f64),
        _ => None,
    }.filter(|v| v.is_finite())
}

/// Gaussian cents detune per resonator: PCG32 pairs, Marsaglia polar method, second deviate kept as a spare.
fn detune(resonators: &[(f32, f64, f64)], seed: u32) -> Result<Vec<f32>> {
    const STEP: u64 = 0xa48aa69f;
    let mut state = u64::from(seed).wrapping_mul(M).wrapping_add(0xa4b715db881dd192);
    let mut next = || {
        let value = pcg(state);
        state = state.wrapping_mul(M).wrapping_add(STEP);
        f64::from(value)
    };
    let mut spare = None;
    resonators.iter().map(|&(frequency, mean, deviation)| {
        if frequency == 0. {
            return Ok(0.);
        }
        let normal = match spare.take() {
            Some(value) => value,
            None => {
                let (a, b, radius) = loop {
                    let (first, second, third, fourth) = (next(), next(), next(), next());
                    let a = (fourth * 4294967296. + third) * 2f64.powi(-64) * 2. - 1.;
                    let b = (second * 4294967296. + first) * 2f64.powi(-64) * 2. - 1.;
                    let radius = a * a + b * b;
                    if a != 0. && b != 0. && radius < 1. {
                        break (a, b, radius);
                    }
                };
                let scale = (-2. * radius.ln() / radius).sqrt();
                spare = Some(a * scale);
                b * scale
            }
        };
        let value = ((deviation * (normal + 0.) + mean) / 1200.).exp2() * f64::from(frequency);
        if value <= 7.006492321624085e-46 || value >= 23999.9990234375 {
            return fail("Instrument resonance frequency out of range");
        }
        Ok(value as f32)
    }).collect()
}

fn initial_phases(frequencies: &[f32], seed: u32) -> Vec<f64> {
    const STEP: u64 = 0xa4a090a7;
    let mut state = u64::from(seed).wrapping_mul(M).wrapping_add(0x582f678a01cfd702);
    frequencies.iter().map(|&frequency| {
        if frequency == 0. {
            return 0.;
        }
        let low = pcg(state);
        state = state.wrapping_mul(M).wrapping_add(STEP);
        let high = pcg(state);
        state = state.wrapping_mul(M).wrapping_add(STEP);
        (f64::from(high) * 4294967296. + f64::from(low)) * 2f64.powi(-64)
    }).collect()
}

/// Fractional cycles of `frequency` after `sample` samples at 48 kHz, reduced exactly before rounding.
fn cycles(frequency: f32, sample: u64) -> f64 {
    let bits = frequency.to_bits();
    let exponent = ((bits >> 23) & 0xff) as i32;
    let (mantissa, exponent) = if exponent == 0 {
        (bits & 0x7f_ffff, -149)
    } else {
        ((bits & 0x7f_ffff) | 0x80_0000, exponent - 150)
    };
    if !(-100..=0).contains(&exponent) {
        return (f64::from(frequency) * sample as f64 / RATE as f64).fract();
    }
    let numerator = u128::from(mantissa) * u128::from(sample);
    let denominator = RATE << -exponent;
    (numerator % denominator) as f64 / denominator as f64
}
