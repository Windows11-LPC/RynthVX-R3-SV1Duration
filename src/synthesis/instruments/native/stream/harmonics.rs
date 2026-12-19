use super::super::{Result, tensor::Tensor};
use rayon::prelude::*;

#[derive(Default)]
pub(super) struct Harmonics {
    frame: usize,
    phase: f64,
    previous: f64,
    tail: Vec<f32>,
}

impl Harmonics {
    pub fn advance(
        &mut self,
        pitch: &Tensor,
        first: usize,
        last: usize,
        total: usize,
        rate: usize,
        hop: usize,
    ) -> Result<Tensor> {
        if pitch.shape[0] != 1 || pitch.shape[2] != 1 || first > self.frame || last > total {
            return Err("Invalid instrument harmonic stream clock".into());
        }
        let tau = std::f64::consts::TAU;
        let size = hop * 2;
        let window: Vec<_> = (0..size)
            .map(|j| ((1. - (j as f64 * tau / size as f64).cos()) * 0.5) as f32)
            .collect();
        let mut phases = Vec::new();
        for frame in self.frame..=last {
            let frequency = pitch.get(frame.min(total - 1) - first);
            let current = frequency as f64;
            if self.previous <= 0. {
                self.phase = (tau / rate as f64 - tau * hop as f64 / rate as f64) * current;
                self.previous = current;
            }
            self.phase +=
                (self.previous + current) * (std::f64::consts::PI * hop as f64 / rate as f64);
            self.previous = current;
            let denominator = ((rate as f64 * 0.5
                / frequency.max((rate as f64 * 0.5 / (size - 1) as f64) as f32) as f64)
                as f32)
                .min((size - 1) as f32);
            phases.push((self.phase, tau * current / rate as f64, denominator));
        }
        let rows: Vec<Vec<f32>> = phases
            .par_iter()
            .map(|&(phase, omega, denominator)| {
                let scale = 1. / denominator;
                let mut row = vec![0f32; size];
                for harmonic in 1..=denominator as usize {
                    for (j, sample) in row.iter_mut().enumerate() {
                        *sample += ((harmonic as f64
                            * (phase - omega * hop as f64 + omega * j as f64))
                            .cos() as f32)
                            * scale;
                    }
                }
                row
            })
            .collect();
        let mut output = Vec::with_capacity(rows.len() * hop);
        for row in rows {
            if !self.tail.is_empty() {
                for j in 0..hop {
                    output.push(self.tail[j] + row[j] * window[j]);
                }
            }
            self.tail = (hop..size).map(|j| row[j] * window[j]).collect();
        }
        self.frame = last + 1;
        Ok(Tensor::new(vec![1, output.len(), 1], output))
    }
}
