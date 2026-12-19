#[path = "buffer/pool.rs"]
mod pool;
#[path = "buffer/ring.rs"]
mod ring;
use super::super::{Result, tensor::Tensor};
pub(crate) use pool::Pool;
use ring::Ring;
use std::{borrow::Cow, ops::Range, sync::Arc};

/// Streaming storage advances frame clocks without compacting live data.
#[derive(Default)]
pub(crate) struct Buffer {
    storage: Ring,
    shape: Vec<usize>,
    frame_elems: usize,
    pub origin: usize,
    pub end: usize,
}

impl Buffer {
    pub fn with_profile(frames: usize) -> Self {
        Self {
            storage: Ring::with_profile(frames),
            ..Self::default()
        }
    }

    pub fn append_pooled(&mut self, mut value: Tensor, pool: &mut Pool) -> Result<()> {
        if self.origin == self.end && value.is_full_contiguous() {
            let frames = value.shape.get(1).copied().unwrap_or(0);
            if frames == 0 {
                return Ok(());
            }
            let width = value
                .shape
                .get(2..)
                .map_or(1, |dims| dims.iter().product::<usize>());
            if self.shape.is_empty() {
                self.shape = value.shape.clone();
                self.frame_elems = width;
            }
            if width != self.frame_elems {
                return Err("Instrument ring shape mismatch".into());
            }
            match Arc::try_unwrap(value.data) {
                Ok(real) => {
                    let imag = value.imag.map(|values| {
                        Arc::try_unwrap(values).unwrap_or_else(|shared| shared.as_ref().clone())
                    });
                    let end = self
                        .end
                        .checked_add(frames)
                        .ok_or("Instrument ring clock overflow")?;
                    self.storage
                        .adopt(self.end, real, imag, frames, width, pool)?;
                    self.end = end;
                    return Ok(());
                }
                Err(shared) => value.data = shared,
            }
        }
        {
            let real = value.real_slice();
            let imag = value.imag_slice();
            self.append_parts(&real, imag.as_deref(), &value.shape, pool)?;
        }
        if let Ok(real) = Arc::try_unwrap(value.data) {
            pool.recycle(real);
        }
        if let Some(imag) = value.imag
            && let Ok(imag) = Arc::try_unwrap(imag)
        {
            pool.recycle(imag);
        }
        Ok(())
    }

    pub fn append_slice_pooled(
        &mut self,
        real: &[f32],
        frames: usize,
        width: usize,
        pool: &mut Pool,
    ) -> Result<()> {
        self.append_parts(real, None, &[1, frames, width], pool)
    }

    fn append_parts(
        &mut self,
        real: &[f32],
        imag: Option<&[f32]>,
        shape: &[usize],
        pool: &mut Pool,
    ) -> Result<()> {
        let frames = shape.get(1).copied().unwrap_or(0);
        if frames == 0 {
            return Ok(());
        }
        let width = shape
            .get(2..)
            .map_or(1, |dims| dims.iter().product::<usize>());
        if self.shape.is_empty() {
            self.shape = shape.to_vec();
            self.frame_elems = width;
        }
        if self.frame_elems != width
            || real.len() != frames.saturating_mul(width)
            || imag.is_some_and(|values| values.len() != real.len())
        {
            return Err("Instrument ring shape mismatch".into());
        }
        let end = self
            .end
            .checked_add(frames)
            .ok_or("Instrument ring clock overflow")?;
        self.storage
            .reserve(self.origin..self.end, frames, width, pool)?;
        self.storage.append(self.end, real, imag, width);
        self.end = end;
        Ok(())
    }

    pub fn has_imag(&self) -> bool {
        self.storage.has_imag()
    }

    fn check_range(&self, range: &Range<usize>) -> Result<()> {
        if range.is_empty() || range.end > self.end {
            return Err("Invalid instrument stream buffer range".into());
        }
        if range.start < self.origin {
            return Err("Instrument stream history was released too early".into());
        }
        Ok(())
    }

    pub fn read_slice(&self, range: Range<usize>) -> Result<Cow<'_, [f32]>> {
        self.check_range(&range)?;
        Ok(self.storage.read_real(range, self.frame_elems))
    }

    pub fn read_imag_slice(&self, range: Range<usize>) -> Option<Cow<'_, [f32]>> {
        self.check_range(&range).ok()?;
        self.storage.read_imag(range, self.frame_elems)
    }

    pub fn read(&self, range: Range<usize>) -> Result<Tensor> {
        let real = self.read_slice(range.clone())?;
        let mut shape = self.shape.clone();
        shape[1] = range.len();
        let mut tensor = Tensor::new(shape, real.into_owned());
        if let Some(imag) = self.read_imag_slice(range) {
            tensor.imag = Some(Arc::new(imag.into_owned()));
        }
        Ok(tensor)
    }

    pub fn discard_before_pooled(&mut self, frame: usize, pool: &mut Pool) {
        self.origin = self.origin.max(frame.min(self.end));
        if self.origin == self.end {
            self.storage.release(pool);
        }
    }
}

pub(crate) fn slice(value: &Tensor, range: Range<usize>) -> Result<Tensor> {
    if value.shape.len() < 2 || range.is_empty() || range.end > value.shape[1] {
        return Err("Invalid instrument stream tensor range".into());
    }
    let mut shape = value.shape.clone();
    shape[1] = range.len();
    let offset = value.strides[1]
        .checked_mul(range.start as isize)
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("Instrument stream tensor stride")?;
    value.view(shape, value.strides.clone(), offset)
}
