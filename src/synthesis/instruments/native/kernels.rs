use super::{
    Result, fail, fourier,
    program::Node,
    tensor::Tensor,
    linear::Linear,
    u32at,
};
use std::sync::atomic::{AtomicBool, Ordering};
pub(super) struct Gru {
    hidden: usize,
    input: usize,
    weights: Option<GruWeights>,
    input_bias: Vec<f32>,
    recurrent_bias: Vec<f32>,
}

struct GruWeights {
    input: Linear,
    recurrent: Linear,
}

impl Gru {
    pub(super) fn parse(bytes: &[u8], zero: bool) -> Result<Self> {
        if bytes.len() < 8 {
            return fail("GRU header");
        }
        let hidden = u32at(bytes, 0) as usize;
        let input = u32at(bytes, 4) as usize;
        if !(1..=32768).contains(&hidden) || input == 0 {
            return fail("Instrument GRU dimensions");
        }
        let weights = 3u64 * hidden as u64 * (input as u64 + hidden as u64);
        if bytes.len() as u64 != 8 + (weights + 6 * hidden as u64) * 4 {
            return fail("Instrument GRU dimensions");
        }
        let start = if zero { 8 + weights as usize * 4 } else { 8 };
        let values: Vec<f32> = bytes[start..].as_chunks::<4>().0.iter()
            .map(|b| f32::from_bits(u32at(b, 0))).collect();
        let (raw_weights, biases) = values.split_at(if zero { 0 } else { weights as usize });
        let (input_bias, recurrent_bias) = biases.split_at(3 * hidden);
        let packed = if zero {
            None
        } else {
            let (input_weights, recurrent_weights) = raw_weights.split_at(3 * hidden * input);
            Some(GruWeights {
                input: Linear::new(input, 3 * hidden, input_weights, input_bias),
                recurrent: Linear::new(hidden, 3 * hidden, recurrent_weights, recurrent_bias),
            })
        };
        Ok(Self {
            hidden,
            input,
            weights: packed,
            input_bias: input_bias.to_vec(),
            recurrent_bias: recurrent_bias.to_vec(),
        })
    }

    pub(super) fn run(&self, x: &Tensor, cancel: &AtomicBool) -> Result<Tensor> {
        self.advance(x, &mut Vec::new(), cancel)
    }

    pub(super) fn advance(&self, x: &Tensor, state: &mut Vec<f32>, cancel: &AtomicBool) -> Result<Tensor> {
        self.advance_slice(&x.real_slice(), &x.shape, state, cancel)
    }

    pub(super) fn advance_slice(
        &self,
        values: &[f32],
        shape: &[usize],
        state: &mut Vec<f32>,
        cancel: &AtomicBool,
    ) -> Result<Tensor> {
        let (h, input) = (self.hidden, self.input);
        if shape.len() != 3 || shape[2] != input || values.len() != shape.iter().product::<usize>() {
            return fail("Instrument GRU input dimensions");
        }
        let projected = self.weights.as_ref().map(|weights| {
            weights.input.run(values, shape[0] * shape[1])
        });
        let mut recurrent_values = Vec::with_capacity(3 * h);
        let mut out = vec![0.; shape[0] * shape[1] * h];
        if state.is_empty() { state.resize(shape[0] * h, 0.); }
        if state.len() != shape[0] * h { return fail("Instrument GRU state dimensions"); }
        for batch in 0..shape[0] {
            let hidden = &mut state[batch * h..(batch + 1) * h];
            for t in 0..shape[1] {
                if t % 64 == 0 && cancel.load(Ordering::Relaxed) {
                    return fail("Instrument render cancelled");
                }
                let off = (batch * shape[1] + t) * 3 * h;
                let q = projected.as_ref().map_or(self.input_bias.as_slice(), |v| &v[off..off + 3 * h]);
                let r = if let Some(weights) = &self.weights {
                    weights.recurrent.run_into(hidden, 1, &mut recurrent_values);
                    recurrent_values.as_slice()
                } else {
                    &self.recurrent_bias
                };
                super::activation::gru_step(q, r, hidden);
                out[(batch * shape[1] + t) * h..(batch * shape[1] + t + 1) * h]
                    .copy_from_slice(hidden);
            }
        }
        Ok(Tensor::new(vec![shape[0], shape[1], h], out))
    }
}
pub fn execute(n: &Node, a: &[Tensor]) -> Result<Tensor> {
    let x = a.first().ok_or_else(|| format!("Instrument operation {:04x} has no tensor input", n.opcode))?;
    if (0x300..=0x303).contains(&n.opcode) && a.iter().any(|x| x.imag.is_some()) {
        return Tensor::complex_binary(x, &a[1], n.opcode);
    }
    let binary = |f: fn(f32, f32) -> f32| Tensor::binary(x, &a[1], f);
    Ok(match n.opcode {
        0x200 => super::padding::apply(n,x,a.get(1))?,
        0x300 => binary(|a, b| a + b)?,
        0x301 => binary(|a, b| a - b)?,
        0x302 => binary(|a, b| a * b)?,
        0x303 => binary(|a, b| a / b)?,
        0x304 => binary(f32::powf)?,
        0x401 => x.map(f32::sqrt),
        0x402 => x.map(f32::exp),
        0x403 => x.map(f32::ln),
        0x404 => x.map(f32::log2),
        0x405 => x.map(f32::log10),
        0x406 => x.map(f32::sin),
        0x407 => x.map(f32::cos),
        0x409 => x.map(f32::floor),
        0x500 => {
            let (less, equal, greater) = (n.f(0), n.f(1), n.f(2));
            Tensor::binary(x, &a[1], |v, b| {
                if v < b {
                    less
                } else if v == b {
                    equal
                } else {
                    greater
                }
            })?
        }
        0x501 => binary(f32::min)?,
        0x502 => binary(f32::max)?,
        0x503 => Tensor::binary(&Tensor::binary(x, &a[1], f32::max)?, &a[2], f32::min)?,
        0x600..=0x602 => {
            let src = x.real_slice();
            let mut data = vec![0.; src.len()];
            super::activation::apply(n.opcode, &src, &mut data);
            Tensor::new(x.shape.clone(), data)
        }
        0x701 => {
            let axis = n.p(0);
            if axis >= x.shape.len() {
                return fail("Instrument reduction axis");
            }
            let mut shape = x.shape.clone();
            let count = shape[axis];
            shape[axis] = 1;
            let step = x.strides[axis];
            let mut data = Vec::with_capacity(shape.iter().product());
            super::tensor::walk(&shape, [&x.strides], [x.offset], |[base]| {
                let mut sum = 0.;
                for j in 0..count {
                    sum += x.data[(base as isize + j as isize * step) as usize];
                }
                data.push(sum / count as f32);
            });
            Tensor::new(shape, data)
        }
        0x900 => fourier::rfft(x, n.p(0) != 0)?,
        0x902 => fourier::stft(x, &a[1], *n.shape.last().unwrap(), n.p(0))?,
        0x903 => fourier::istft(x, &a[1], n.p(0))?,
        0xb00 => if let Some(phase) = a.get(1) {
            super::oscillators::harmonics(x, phase, n.p(0), n.p(1))?
        } else { fourier::harmonics(x, n.p(0), n.p(1))? },
        // Ports: amplitude, phase, frequency (waveform resonance fields 69 and 71 feed phase and frequency).
        0xb02 => super::oscillators::bank(&a[2], x, &a[1], n.p(0), n.p(1), n.p(2) != 0)?,
        0xa00 => {
            if x.shape.len() != 4 || x.shape[3] % 2 != 0 {
                return fail("Rotary position shape");
            }
            let width = x.shape[3];
            let half = width / 2;
            let mut y = x.dense();
            for b in 0..x.shape[0] {
                for t in 0..x.shape[1] {
                    for h in 0..x.shape[2] {
                        for c in 0..half {
                            let frequency = n.f(0).powf(-(c as f32) * 2. / width as f32);
                            let angle = t as f32 * frequency;
                            let off = ((b * x.shape[1] + t) * x.shape[2] + h) * width;
                            let l = x.get(off + c);
                            let r = x.get(off + half + c);
                            y[off + c] = l * angle.cos() - r * angle.sin();
                            y[off + half + c] = l * angle.sin() + r * angle.cos();
                        }
                    }
                }
            }
            Tensor::new(x.shape.clone(), y)
        }
        0xa01 => super::attention::run(x, &a[1], &a[2], n.p(0), n.f(2))?,
        0xa02 => {
            if ![0, 2].contains(&n.p(0)) {
                return fail("Instrument recurrence initialization");
            }
            let shape = Tensor::broadcast_shape(&[x, &a[1]])?;
            if shape.len() != 3 {
                return fail("Instrument recurrence rank");
            }
            let mut out = vec![0.; shape.iter().product()];
            for b in 0..shape[0] {
                for c in 0..shape[2] {
                    let mut state = if n.p(0) == 2 {
                        x.broadcast(&[b, 0, c]) as f64
                    } else {
                        0.
                    };
                    for t in 0..shape[1] {
                        state = state * a[1].broadcast(&[b, t, c]) as f64
                            + x.broadcast(&[b, t, c]) as f64;
                        out[(b * shape[1] + t) * shape[2] + c] = state as f32;
                    }
                }
            }
            Tensor::new(shape, out)
        }
        _ => {
            return Err(format!(
                "Unsupported instrument model operation {:04x}",
                n.opcode
            ));
        }
    })
}
