use super::{Result, fail};
use std::sync::Arc;
use rayon::prelude::*;
#[derive(Clone)]
pub struct Tensor {
    pub shape: Vec<usize>,
    pub strides: Vec<isize>,
    pub offset: isize,
    pub data: Arc<Vec<f32>>,
    pub imag: Option<Arc<Vec<f32>>>,
    contiguous: bool,
}
impl Tensor {
    pub fn new(shape: Vec<usize>, data: Vec<f32>) -> Self {
        assert_eq!(shape.iter().product::<usize>(), data.len());
        let mut strides = vec![1; shape.len()];
        for i in (0..shape.len().saturating_sub(1)).rev() {
            strides[i] = strides[i + 1] * shape[i + 1] as isize;
        }
        Self {
            shape,
            strides,
            offset: 0,
            data: Arc::new(data),
            imag: None,
            contiguous: true,
        }
    }
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }
    pub(super) fn is_full_contiguous(&self) -> bool {
        self.contiguous && self.offset == 0 && self.len() == self.data.len()
    }
    pub fn at(&self, coords: &[usize]) -> usize {
        (self.offset
            + coords
                .iter()
                .zip(&self.strides)
                .map(|(i, s)| *i as isize * s)
                .sum::<isize>()) as usize
    }
    pub fn index(&self, mut flat: usize) -> usize {
        if self.contiguous { return self.offset as usize+flat; }
        let mut a = self.offset;
        for i in (0..self.shape.len()).rev() {
            a += (flat % self.shape[i]) as isize * self.strides[i];
            flat /= self.shape[i];
        }
        a as usize
    }
    pub fn get(&self, flat: usize) -> f32 {
        self.data[self.index(flat)]
    }
    pub fn dense(&self) -> Vec<f32> {
        if self.contiguous {return self.data[self.offset as usize..self.offset as usize+self.len()].to_vec();}
        let mut out = Vec::with_capacity(self.len());
        walk(&self.shape, [&self.strides], [self.offset], |[i]| out.push(self.data[i]));
        out
    }
    /// Storage strides of this tensor broadcast to `shape`: zero along broadcast or missing
    /// leading axes, matching [`Self::broadcast`].
    fn broadcast_strides(&self, shape: &[usize]) -> Vec<isize> {
        let off = shape.len() - self.shape.len();
        (0..shape.len())
            .map(|i| if i < off || self.shape[i - off] == 1 { 0 } else { self.strides[i - off] })
            .collect()
    }
    pub fn real_slice(&self) -> std::borrow::Cow<'_, [f32]> {
        if self.contiguous {
            std::borrow::Cow::Borrowed(&self.data[self.offset as usize..self.offset as usize+self.len()])
        } else {
            std::borrow::Cow::Owned(self.dense())
        }
    }
    pub fn imag_slice(&self)->Option<std::borrow::Cow<'_,[f32]>> {
        self.imag.as_ref().map(|data| {
            if self.contiguous {
                std::borrow::Cow::Borrowed(&data[self.offset as usize..self.offset as usize+self.len()])
            } else {
                let mut out = Vec::with_capacity(self.len());
                walk(&self.shape, [&self.strides], [self.offset], |[i]| out.push(data[i]));
                std::borrow::Cow::Owned(out)
            }
        })
    }
    pub fn finite(&self) -> bool {
        let slice_finite = |s: &[f32]| -> bool {
            let check_chunk = |chunk: &[f32]| -> bool {
                let mut bad = 0u32;
                for &v in chunk {
                    bad |= u32::from((v.to_bits() & 0x7f80_0000) == 0x7f80_0000);
                }
                bad == 0
            };
            if s.len() >= PARALLEL {
                s.par_chunks(4096).all(check_chunk)
            } else {
                check_chunk(s)
            }
        };
        if self.contiguous {
            let range = self.offset as usize..self.offset as usize + self.len();
            slice_finite(&self.data[range.clone()])
                && self.imag.as_ref().is_none_or(|im| slice_finite(&im[range]))
        } else {
            let mut finite = true;
            walk(&self.shape, [&self.strides], [self.offset], |[i]| {
                finite &= self.data[i].is_finite()
                    && self.imag.as_ref().is_none_or(|im| im[i].is_finite());
            });
            finite
        }
    }
    pub fn view(&self, shape: Vec<usize>, strides: Vec<isize>, offset: usize) -> Result<Self> {
        let a = self.offset + offset as isize;
        let lo = a + shape
            .iter()
            .zip(&strides)
            .map(|(n, s)| ((*n as isize - 1) * s).min(0))
            .sum::<isize>();
        let hi = a + shape
            .iter()
            .zip(&strides)
            .map(|(n, s)| ((*n as isize - 1) * s).max(0))
            .sum::<isize>();
        if shape.contains(&0) || lo < 0 || hi >= self.data.len() as isize {
            return fail("Instrument tensor view exceeds storage");
        }
        let mut expected=1;let mut contiguous=true;
        for(i,n)in shape.iter().enumerate().rev(){if *n>1&&strides[i]!=expected{contiguous=false;}expected*=*n as isize;}
        Ok(Self {
            shape,
            strides,
            offset: a,
            data: self.data.clone(),
            imag: self.imag.clone(),
            contiguous,
        })
    }
    pub fn map(&self, f: impl Fn(f32) -> f32 + Sync + Send) -> Self {
        let values = self.real_slice();
        let data = if values.len() >= PARALLEL {
            values.par_iter().map(|v| f(*v)).collect()
        } else {
            values.iter().map(|v| f(*v)).collect()
        };
        Self::new(self.shape.clone(), data)
    }
    pub fn broadcast(&self, c: &[usize]) -> f32 {
        let off = c.len() - self.shape.len();
        let mut a = self.offset;
        for i in 0..self.shape.len() {
            if self.shape[i] != 1 {
                a += c[off + i] as isize * self.strides[i];
            }
        }
        self.data[a as usize]
    }
    pub fn complex_binary(a: &Self, b: &Self, op: u16) -> Result<Self> {
        let shape = Self::broadcast_shape(&[a, b])?;
        let len: usize = shape.iter().product();
        if len > 0 && !(0x300..=0x303).contains(&op) {
            return fail("Unsupported complex instrument operation");
        }
        if a.shape == b.shape && a.contiguous && b.contiguous && len >= PARALLEL {
            // Element-wise and independent: compute blocks in parallel, same values.
            let (ar, br) = (a.real_slice(), b.real_slice());
            let (ai, bi) = (a.imag_slice(), b.imag_slice());
            let mut re = vec![0.; len];
            let mut im = vec![0.; len];
            re.par_chunks_mut(4096).zip(im.par_chunks_mut(4096)).enumerate().for_each(|(block, (re, im))| {
                let start = block * 4096;
                for (k, (r, j)) in re.iter_mut().zip(im.iter_mut()).enumerate() {
                    let i = start + k;
                    let (ar, ai) = (ar[i], ai.as_ref().map_or(0., |v| v[i]));
                    let (br, bi) = (br[i], bi.as_ref().map_or(0., |v| v[i]));
                    (*r, *j) = complex_op(op, ar, ai, br, bi);
                }
            });
            let mut out = Self::new(shape, re);
            out.imag = Some(Arc::new(im));
            return Ok(out);
        }
        let mut re = Vec::with_capacity(len);
        let mut im = Vec::with_capacity(len);
        let (a_imag, b_imag) = (a.imag.as_deref(), b.imag.as_deref());
        walk(
            &shape,
            [&a.broadcast_strides(&shape), &b.broadcast_strides(&shape)],
            [a.offset, b.offset],
            |[i, j]| {
                let (ar, ai) = (a.data[i], a_imag.map_or(0., |v| v[i]));
                let (br, bi) = (b.data[j], b_imag.map_or(0., |v| v[j]));
                let (r, j) = complex_op(op, ar, ai, br, bi);
                re.push(r);
                im.push(j);
            },
        );
        let mut out = Self::new(shape, re);
        out.imag = Some(Arc::new(im));
        Ok(out)
    }
    pub fn broadcast_shape(xs: &[&Self]) -> Result<Vec<usize>> {
        let rank = xs.iter().map(|x| x.shape.len()).max().unwrap_or(0);
        let mut shape = vec![1; rank];
        for x in xs {
            let off = rank - x.shape.len();
            for (i, n) in x.shape.iter().enumerate() {
                let s = &mut shape[off + i];
                if *s != 1 && *n != 1 && *s != *n {
                    return fail("Instrument tensor broadcasting");
                }
                *s = (*s).max(*n);
            }
        }
        Ok(shape)
    }
    pub fn binary(a: &Self, b: &Self, f: impl Fn(f32, f32) -> f32 + Sync + Send) -> Result<Self> {
        let shape = Self::broadcast_shape(&[a, b])?;
        if a.shape==b.shape {
            let (x, y) = (a.real_slice(), b.real_slice());
            let data = if x.len() >= PARALLEL {
                x.par_iter().zip(y.par_iter()).map(|(x, y)| f(*x, *y)).collect()
            } else {
                x.iter().zip(y.iter()).map(|(x, y)| f(*x, *y)).collect()
            };
            return Ok(Self::new(shape, data));
        }
        if a.len()==1&&shape==b.shape {let s=a.get(0);return Ok(b.map(|v|f(s,v)));}
        if b.len()==1&&shape==a.shape {let s=b.get(0);return Ok(a.map(|v|f(v,s)));}
        let mut data = Vec::with_capacity(shape.iter().product());
        walk(
            &shape,
            [&a.broadcast_strides(&shape), &b.broadcast_strides(&shape)],
            [a.offset, b.offset],
            |[i, j]| data.push(f(a.data[i], b.data[j])),
        );
        Ok(Self::new(shape, data))
    }
    pub fn concat(xs: &[&Self], axis: usize) -> Result<Self> {
        if xs.is_empty() || axis >= xs[0].shape.len() {
            return fail("Instrument tensor concatenation axis");
        }
        let rank = xs[0].shape.len();
        if xs.iter().any(|x| x.shape.len() != rank) {
            return fail("Instrument concat rank");
        }
        let mut shape = vec![1; rank];
        for x in xs {
            for (i, dimension) in shape.iter_mut().enumerate().take(rank) {
                if i == axis {
                    continue;
                }
                if (*dimension) != 1 && x.shape[i] != 1 && (*dimension) != x.shape[i] {
                    return fail("Instrument concat broadcast");
                }
                (*dimension) = (*dimension).max(x.shape[i]);
            }
        }
        shape[axis] = xs.iter().map(|x| x.shape[axis]).sum();
        if axis+1==rank&&xs.iter().all(|x|x.contiguous&&x.imag.is_none()&&x.shape[..axis]==shape[..axis]) {
            let width = shape[axis];
            let mut data = vec![0.; shape.iter().product()];
            rows_mut(&mut data, width, |row, out| {
                let mut column = 0;
                for x in xs {
                    let part = x.shape[axis];
                    let at = x.offset as usize + row * part;
                    out[column..column + part].copy_from_slice(&x.data[at..at + part]);
                    column += part;
                }
            });
            return Ok(Self::new(shape,data));
        }
        // Each input fills its own band along `axis` of the row-major output.
        let mut out_strides = vec![1isize; rank];
        for i in (0..rank.saturating_sub(1)).rev() {
            out_strides[i] = out_strides[i + 1] * shape[i + 1] as isize;
        }
        let mut data = vec![0.; shape.iter().product()];
        let mut imaginary = xs.iter().any(|x| x.imag.is_some()).then(|| vec![0.; data.len()]);
        let mut start = 0;
        for x in xs {
            let mut band = shape.clone();
            band[axis] = x.shape[axis];
            walk(
                &band,
                [&x.broadcast_strides(&band), &out_strides],
                [x.offset, start as isize * out_strides[axis]],
                |[i, o]| data[o] = x.data[i],
            );
            if let (Some(destination), Some(source)) = (&mut imaginary, &x.imag) {
                walk(&band, [&x.broadcast_strides(&band), &out_strides],
                    [x.offset, start as isize * out_strides[axis]], |[i, o]| destination[o] = source[i]);
            }
            start += x.shape[axis];
        }
        let mut result = Self::new(shape, data);
        result.imag = imaginary.map(Arc::new);
        Ok(result)
    }
}

fn complex_op(op: u16, ar: f32, ai: f32, br: f32, bi: f32) -> (f32, f32) {
    match op {
        0x300 => (ar + br, ai + bi),
        0x301 => (ar - br, ai - bi),
        0x302 => (ar * br - ai * bi, ar * bi + ai * br),
        _ => {
            let d = br * br + bi * bi;
            ((ar * br + ai * bi) / d, (ai * br - ar * bi) / d)
        }
    }
}

/// Row-major walk over `shape` for `N` strided operands, calling `visit` with each operand's
/// storage index. Equivalent to per-element coordinate arithmetic without allocating.
pub(super) fn walk<const N: usize>(
    shape: &[usize],
    strides: [&[isize]; N],
    bases: [isize; N],
    mut visit: impl FnMut([usize; N]),
) {
    if shape.contains(&0) {
        return;
    }
    let Some(last) = shape.len().checked_sub(1) else {
        visit(bases.map(|b| b as usize));
        return;
    };
    let step: [isize; N] = std::array::from_fn(|k| strides[k][last]);
    let mut counter = vec![0usize; last];
    let mut row = bases;
    loop {
        let mut at = row;
        for _ in 0..shape[last] {
            visit(at.map(|i| i as usize));
            for k in 0..N {
                at[k] += step[k];
            }
        }
        let mut axis = last;
        loop {
            if axis == 0 {
                return;
            }
            axis -= 1;
            counter[axis] += 1;
            for k in 0..N {
                row[k] += strides[k][axis];
            }
            if counter[axis] < shape[axis] {
                break;
            }
            for k in 0..N {
                row[k] -= strides[k][axis] * shape[axis] as isize;
            }
            counter[axis] = 0;
        }
    }
}
pub fn affine(
    x: &[f32],
    rows: usize,
    input: usize,
    w: &[f32],
    output: usize,
    bias: Option<&[f32]>,
) -> Vec<f32> {
    let mut y = Vec::new();
    affine_into(x, rows, input, w, output, bias, &mut y);
    y
}

/// [`affine`] written into `y`, reusing its allocation.
pub(super) fn affine_into(
    x: &[f32],
    rows: usize,
    input: usize,
    w: &[f32],
    output: usize,
    bias: Option<&[f32]>,
    y: &mut Vec<f32>,
) {
    // With beta = 0 the product overwrites every element without reading it, so a reused
    // buffer of the right size needs no clearing.
    if y.len() != rows * output {
        *y = vec![0.; rows * output];
    }
    sgemm_rows(x, rows, input, w, output, 0., y);
    if let Some(b) = bias {
        assert_eq!(b.len(), output);
        rows_mut(y, output, |_, row| {
            for (v, b) in row.iter_mut().zip(b) {
                *v += b;
            }
        });
    }
}

/// Buffers at least this long are processed on several threads.
pub(super) const PARALLEL: usize = 131072;

/// Applies `f` to each `width`-long row with its index. Rows are independent, so running them
/// in parallel gives the same result as running them in order.
pub(super) fn rows_mut(data: &mut [f32], width: usize, f: impl Fn(usize, &mut [f32]) + Sync + Send) {
    if data.len() >= PARALLEL {
        data.par_chunks_mut(width).enumerate().for_each(|(i, row)| f(i, row));
    } else {
        data.chunks_mut(width).enumerate().for_each(|(i, row)| f(i, row));
    }
}

pub(super) fn accumulate(a: &mut [f32], b: &[f32]) {
    if a.len() >= PARALLEL {
        a.par_iter_mut().zip(b.par_iter()).for_each(|(a, b)| *a += b);
    } else {
        for (a, b) in a.iter_mut().zip(b) {
            *a += b;
        }
    }
}

fn sgemm_rows(x: &[f32], rows: usize, input: usize, w: &[f32], output: usize, beta: f32, y: &mut [f32]) {
    assert_eq!(x.len(), rows * input);
    assert_eq!(w.len(), output * input);
    assert_eq!(y.len(), rows * output);
    // A few row blocks per thread: every sgemm call re-packs the whole weight matrix, so tiny
    // blocks spend their time packing. Blocks stay multiples of 64 rows so the same final rows
    // take sgemm's partial-tile path as with 64-row blocks; per-element sums do not depend on
    // how rows are split.
    let threads = rayon::current_num_threads().max(1);
    let block_rows = rows.div_ceil(threads * 4).div_ceil(64).max(1) * 64;
    let run=|(block,part):(usize,&mut [f32])| unsafe {
        matrixmultiply::sgemm(
            part.len()/output,
            input,
            output,
            1.,
            x[block*block_rows*input..].as_ptr(),
            input as isize,
            1,
            w.as_ptr(),
            1,
            input as isize,
            beta,
            part.as_mut_ptr(),
            output as isize,
            1,
        );
    };
    if rows>=128 && rows.saturating_mul(input).saturating_mul(output)>=1_000_000 {
        y.par_chunks_mut(block_rows*output).enumerate().for_each(run);
    } else {
        run((0,y));
    }
}
