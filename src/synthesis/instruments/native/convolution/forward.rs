use super::super::{Result, linear::Linear, program::Node, tensor::Tensor};

#[derive(Clone, Hash, PartialEq, Eq)]
pub(crate) struct Key {
    pub weights: [u8; 16],
    pub bias: Option<[u8; 16]>,
    pub dtype: u8,
    pub(super) shape: [usize; 3],
    pub(super) stride: usize,
    pub(super) dilation: usize,
    pub(super) groups: usize,
}

impl Key {
    pub fn read(module: &Node) -> Result<Self> {
        let shape: [usize; 3] = module
            .shape
            .as_slice()
            .try_into()
            .map_err(|_| "Instrument convolution dimensions")?;
        let key = Self {
            weights: *module.resources.get(&1).ok_or("Convolution weights")?,
            bias: module.resources.get(&2).copied(),
            dtype: module.dtype,
            shape,
            stride: module.p(0),
            dilation: module.p(1),
            groups: module.p(2),
        };
        if shape.contains(&0)
            || key.stride == 0
            || key.dilation == 0
            || key.groups == 0
            || !shape[1].is_multiple_of(key.groups)
            || !shape[2].is_multiple_of(key.groups)
        {
            return Err("Instrument convolution channels or clock".into());
        }
        Ok(key)
    }

    pub(super) fn validate(&self, weights: &[f32], bias: Option<&[f32]>) -> Result<()> {
        let [taps, output, input] = self.shape;
        let channels = input / self.groups;
        if weights.len() != taps * output * channels
            || bias.is_some_and(|values| values.len() != output)
        {
            return Err("Instrument convolution weights or bias dimensions".into());
        }
        Ok(())
    }
}

/// Float convolution leaf starting at the bias and visiting taps and input channels in order.
pub(crate) struct Forward {
    key: Key,
    projections: Vec<Linear>,
}

impl Forward {
    pub fn new(key: Key, weights: &[f32], bias: Option<&[f32]>) -> Result<Self> {
        key.validate(weights, bias)?;
        let [taps, output, input] = key.shape;
        let channels = input / key.groups;
        let per_group = output / key.groups;
        let mut projections = Vec::with_capacity(key.groups);
        for group in 0..key.groups {
            let mut ordered = Vec::with_capacity(per_group * taps * channels);
            for channel in group * per_group..(group + 1) * per_group {
                for tap in 0..taps {
                    let first = (tap * output + channel) * channels;
                    ordered.extend_from_slice(&weights[first..first + channels]);
                }
            }
            let bias = bias.map_or_else(
                || vec![0.; per_group],
                |values| values[group * per_group..(group + 1) * per_group].to_vec(),
            );
            projections.push(Linear::new(taps * channels, per_group, &ordered, &bias));
        }
        Ok(Self { key, projections })
    }

    pub fn run(&self, input: &Tensor) -> Result<Tensor> {
        self.run_slice(&input.real_slice(), &input.shape)
    }

    pub fn run_slice(&self, values: &[f32], shape: &[usize]) -> Result<Tensor> {
        let [taps, output, width] = self.key.shape;
        if shape.len() != 3 || shape[2] != width || values.len() != shape.iter().product::<usize>() {
            return Err("Instrument convolution input dimensions".into());
        }
        let (batch, source_frames) = (shape[0], shape[1]);
        let kernel_frames = (taps - 1) * self.key.dilation + 1;
        if source_frames < kernel_frames {
            return Err("Instrument convolution source is shorter than its kernel".into());
        }
        let frames = (source_frames - kernel_frames) / self.key.stride + 1;
        let rows = batch * frames;
        let channels = width / self.key.groups;
        let per_group = output / self.key.groups;
        let mut positions = Vec::with_capacity(rows * taps);
        for batch_index in 0..batch {
            for frame in 0..frames {
                for tap in 0..taps {
                    positions.push(
                        (batch_index * source_frames
                            + frame * self.key.stride
                            + tap * self.key.dilation)
                            * width,
                    );
                }
            }
        }
        let out_shape = vec![batch, frames, output];
        if self.key.groups == 1 {
            return Ok(Tensor::new(
                out_shape,
                self.projections[0].run_patches(values, channels, &positions),
            ));
        }
        let mut result = vec![0.; rows * output];
        for (group, projection) in self.projections.iter().enumerate() {
            let group_values = projection.run_patches(values, channels, &positions);
            for (row, chunk) in group_values.chunks_exact(per_group).enumerate() {
                let first = row * output + group * per_group;
                result[first..first + per_group].copy_from_slice(chunk);
            }
            for position in &mut positions {
                *position += channels;
            }
        }
        Ok(Tensor::new(out_shape, result))
    }
}
