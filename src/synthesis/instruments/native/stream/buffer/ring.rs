use super::{Pool, Result};
use std::{borrow::Cow, ops::Range};

/// Power-of-two frame storage; logical clocks never change when storage wraps.
#[derive(Default)]
pub(super) struct Ring {
    real: Vec<f32>,
    imag: Option<Vec<f32>>,
    frames: usize,
    base: usize,
    minimum_frames: usize,
}

impl Ring {
    pub fn with_profile(frames: usize) -> Self {
        Self {
            minimum_frames: frames,
            ..Self::default()
        }
    }

    pub fn reserve(
        &mut self,
        live: Range<usize>,
        incoming: usize,
        width: usize,
        pool: &mut Pool,
    ) -> Result<()> {
        let needed = live
            .len()
            .checked_add(incoming)
            .ok_or("Instrument ring frame overflow")?;
        if needed <= self.frames {
            return Ok(());
        }
        let frames = needed
            .max(self.minimum_frames)
            .max(2)
            .checked_next_power_of_two()
            .ok_or("Instrument ring capacity overflow")?;
        let elements = frames
            .checked_mul(width)
            .ok_or("Instrument ring size overflow")?;
        let mut real = pool.take(elements);
        real.resize(elements, 0.0);
        if !live.is_empty() {
            let old = self.read_real(live.clone(), width);
            write(&mut real, frames, 0, &old, width);
        }
        pool.recycle(std::mem::replace(&mut self.real, real));
        if let Some(previous) = self.imag.take() {
            let mut imag = pool.take(elements);
            imag.resize(elements, 0.0);
            if !live.is_empty() {
                let old = read(
                    &previous,
                    self.frames,
                    (live.start - self.base)..(live.end - self.base),
                    width,
                );
                write(&mut imag, frames, 0, &old, width);
            }
            pool.recycle(previous);
            self.imag = Some(imag);
        }
        self.frames = frames;
        self.base = live.start;
        Ok(())
    }

    /// Transfer a completed kernel output directly into an empty ring.
    pub fn adopt(
        &mut self,
        at: usize,
        mut real: Vec<f32>,
        mut imag: Option<Vec<f32>>,
        frames: usize,
        width: usize,
        pool: &mut Pool,
    ) -> Result<()> {
        let capacity = frames
            .max(self.minimum_frames)
            .max(2)
            .checked_next_power_of_two()
            .ok_or("Instrument ring capacity overflow")?;
        let elements = capacity
            .checked_mul(width)
            .ok_or("Instrument ring size overflow")?;
        if real.capacity() < elements { real.reserve_exact(elements - real.len()); }
        real.resize(elements, 0.0);
        if let Some(values) = &mut imag {
            if values.capacity() < elements { values.reserve_exact(elements - values.len()); }
            values.resize(elements, 0.0);
        }
        self.release(pool);
        self.real = real;
        self.imag = imag;
        self.frames = capacity;
        self.base = at;
        Ok(())
    }

    pub fn append(&mut self, at: usize, real: &[f32], imag: Option<&[f32]>, width: usize) {
        write(&mut self.real, self.frames, at - self.base, real, width);
        if imag.is_some() && self.imag.is_none() {
            self.imag = Some(vec![0.0; self.real.len()]);
        }
        if let Some(storage) = &mut self.imag {
            if let Some(values) = imag {
                write(storage, self.frames, at - self.base, values, width);
            } else {
                let begin = ((at - self.base) & (self.frames - 1)) * width;
                let first = real.len().min(storage.len() - begin);
                storage[begin..begin + first].fill(0.0);
                storage[..real.len() - first].fill(0.0);
            }
        }
    }

    pub fn has_imag(&self) -> bool {
        self.imag.is_some()
    }

    pub fn release(&mut self, pool: &mut Pool) {
        pool.recycle(std::mem::take(&mut self.real));
        if let Some(imag) = self.imag.take() {
            pool.recycle(imag);
        }
        self.frames = 0;
    }

    pub fn read_real(&self, range: Range<usize>, width: usize) -> Cow<'_, [f32]> {
        read(
            &self.real,
            self.frames,
            (range.start - self.base)..(range.end - self.base),
            width,
        )
    }

    pub fn read_imag(&self, range: Range<usize>, width: usize) -> Option<Cow<'_, [f32]>> {
        self.imag.as_ref().map(|values| {
            read(
                values,
                self.frames,
                (range.start - self.base)..(range.end - self.base),
                width,
            )
        })
    }
}

fn write(storage: &mut [f32], frames: usize, at: usize, values: &[f32], width: usize) {
    let begin = (at & (frames - 1)) * width;
    let first = values.len().min(storage.len() - begin);
    storage[begin..begin + first].copy_from_slice(&values[..first]);
    storage[..values.len() - first].copy_from_slice(&values[first..]);
}

fn read(storage: &[f32], frames: usize, range: Range<usize>, width: usize) -> Cow<'_, [f32]> {
    let begin = (range.start & (frames - 1)) * width;
    let count = range.len() * width;
    let first = count.min(storage.len() - begin);
    if first == count {
        return Cow::Borrowed(&storage[begin..begin + count]);
    }
    let mut values = Vec::with_capacity(count);
    values.extend_from_slice(&storage[begin..]);
    values.extend_from_slice(&storage[..count - first]);
    Cow::Owned(values)
}
