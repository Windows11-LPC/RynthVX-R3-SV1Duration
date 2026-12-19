//! Instrument block hashing/caching and pitch-synchronous time-warped crossfading.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

pub(super) const BLOCK_CONTROL_FRAMES: usize = 1000;
/// Seam fade margin (`0.02s-0.03s`; 6 control frames = 1440 samples = 30ms).
pub(super) const FADE_CONTROL_FRAMES: usize = 6;
/// Seam search + crossfade buffer window on each boundary (`12` control frames = 60ms).
pub(super) const SEAM_WINDOW_FRAMES: usize = 12;

const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;
const MAX_CACHE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(super) struct Fnv1a64(u64);

impl Fnv1a64 {
    pub(super) fn new() -> Self {
        Self(FNV_OFFSET_BASIS)
    }

    pub(super) fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(FNV_PRIME);
        }
    }

    pub(super) fn write_u32(&mut self, v: u32) {
        self.write(&v.to_le_bytes());
    }

    pub(super) fn write_u64(&mut self, v: u64) {
        self.write(&v.to_le_bytes());
    }

    pub(super) fn write_usize(&mut self, v: usize) {
        self.write(&(v as u64).to_le_bytes());
    }

    pub(super) fn write_f32(&mut self, v: f32) {
        self.write_u32(v.to_bits());
    }

    pub(super) fn write_f64(&mut self, v: f64) {
        self.write_u64(v.to_bits());
    }

    pub(super) fn write_str(&mut self, s: &str) {
        self.write_usize(s.len());
        self.write(s.as_bytes());
    }

    pub(super) fn finish(self) -> u64 {
        self.0
    }
}

#[derive(Clone)]
pub(super) struct CachedBlock {
    pub frames: usize,
    pub source: Arc<[f32]>,
    pub pitch: Vec<f32>,
    pub member_pitch: Vec<Vec<f32>>,
}

impl CachedBlock {
    fn byte_len(&self) -> usize {
        self.source.len() * std::mem::size_of::<f32>()
            + self.pitch.len() * std::mem::size_of::<f32>()
            + self.member_pitch.iter().map(|v| v.len() * std::mem::size_of::<f32>()).sum::<usize>()
    }
}

/// Bounded in-memory cache of rendered 5.0s (`1000`-frame) audio/pitch blocks keyed by
/// per-block FNV-1a 64-bit hash so unchanged blocks and undo/redo states restore instantaneously.
#[derive(Default)]
pub(super) struct BlockCache {
    map: HashMap<u64, Arc<CachedBlock>>,
    order: VecDeque<u64>,
    total_bytes: usize,
}

impl BlockCache {
    pub(super) fn get(&self, hash: u64) -> Option<Arc<CachedBlock>> {
        self.map.get(&hash).cloned()
    }

    pub(super) fn put(&mut self, hash: u64, block: Arc<CachedBlock>) {
        if let Some(prev) = self.map.insert(hash, block.clone()) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.byte_len());
        } else {
            self.order.push_back(hash);
        }
        self.total_bytes += block.byte_len();
        while self.total_bytes > MAX_CACHE_BYTES && self.order.len() > 1 {
            if let Some(old_hash) = self.order.pop_front()
                && let Some(old) = self.map.remove(&old_hash)
            {
                self.total_bytes = self.total_bytes.saturating_sub(old.byte_len());
            }
        }
    }
}

fn mono_primary(samples: &[f32], total: usize, width: usize) -> Vec<f32> {
    let players = (width / 8).max(1);
    let inv = 1.0 / (players * 4) as f32;
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let base = i * width;
        let mut sum = 0.0f32;
        for p in 0..players {
            let pb = base + p * 8;
            sum += samples[pb] + samples[pb + 1] + samples[pb + 2] + samples[pb + 3];
        }
        out.push(sum * inv);
    }
    out
}

fn mean_l1(a: &[f32], b: &[f32], start_a: usize, start_b: isize, len: usize) -> f32 {
    if len == 0 || start_b < 0 {
        return f32::MAX;
    }
    let sb = start_b as usize;
    if start_a + len > a.len() || sb + len > b.len() {
        return f32::MAX;
    }
    let sa = &a[start_a..start_a + len];
    let sb_slice = &b[sb..sb + len];
    let sum: f32 = sa.iter().zip(sb_slice).map(|(x, y)| (x - y).abs()).sum();
    sum / len as f32
}

fn find_best_lag(
    a: &[f32],
    b: &[f32],
    anchor: usize,
    cmp_len: usize,
    lag_range: std::ops::RangeInclusive<isize>,
    prior_weight: f32,
) -> isize {
    let mut best_d = 0isize;
    let mut best_cost = f32::INFINITY;
    for d in lag_range {
        let diff = mean_l1(a, b, anchor, anchor as isize + d, cmp_len);
        if diff >= f32::MAX * 0.5 {
            continue;
        }
        let cost = diff - prior_weight * (-1e-5 * (d * d) as f32).exp();
        if cost < best_cost {
            best_cost = cost;
            best_d = d;
        }
    }
    best_d
}

fn sample_cubic(buf: &[f32], total: usize, width: usize, ch: usize, pos: f32) -> f32 {
    let p = pos.clamp(0.0, (total - 1) as f32);
    let i1 = (p.floor() as usize).min(total - 1);
    let t = p - i1 as f32;
    let i0 = i1.saturating_sub(1);
    let i2 = (i1 + 1).min(total - 1);
    let i3 = (i1 + 2).min(total - 1);
    let y0 = buf[i0 * width + ch];
    let y1 = buf[i1 * width + ch];
    let y2 = buf[i2 * width + ch];
    let y3 = buf[i3 * width + ch];
    // Catmull-Rom 4-point cubic interpolation.
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

/// Stitches `prev` into `next` across a `fade_samples` window chosen inside `0..total`
/// using lag search, optimal cut search, fine lag warp, and linear crossfade.
/// Preserves exact sample count (`min(prev.len(), next.len())`).
pub(super) fn stitch_seam(
    prev: &[f32],
    next: &[f32],
    width: usize,
    fade_samples: usize,
    pitch_hz: Option<f32>,
) -> Vec<f32> {
    let total = (prev.len().min(next.len())) / width.max(1);
    if total == 0 || width == 0 {
        return Vec::new();
    }
    let fade = fade_samples.min(total);
    if fade < 4 || total <= fade + 8 {
        let mut out = Vec::with_capacity(total * width);
        for k in 0..total {
            let w = (k as f32 + 0.5) / total as f32;
            for c in 0..width {
                let idx = k * width + c;
                out.push(prev[idx] * (1.0 - w) + next[idx] * w);
            }
        }
        return out;
    }

    let a_mono = mono_primary(prev, total, width);
    let b_mono = mono_primary(next, total, width);
    let period = pitch_hz
        .filter(|&f| f > 30.0 && f < 4000.0)
        .map(|f| (48000.0 / f).round() as usize)
        .unwrap_or(240);
    let slack = (total - fade) / 2;
    let half = period.clamp(48, 480).min(slack).max(1);
    let search_lo = half;
    let search_hi = total - fade - half;

    let energy_a = a_mono.iter().fold(0.0f32, |acc, &x| acc.max(x.abs()));
    let energy_b = b_mono.iter().fold(0.0f32, |acc, &x| acc.max(x.abs()));

    let (u_star, d_start, d_end) = if energy_a < 1e-5 && energy_b < 1e-5 {
        ((search_lo + search_hi) / 2, 0isize, 0isize)
    } else {
        let mid = (search_lo + search_hi) / 2;
        let cmp_len = fade.min(480);
        let hi = half as isize;
        let best_d = find_best_lag(&a_mono, &b_mono, mid, cmp_len, -hi..=hi, 0.1);

        let step = (period / 10).max(4);
        let span = (search_hi.saturating_sub(search_lo)).max(1) as f32;
        let mut best_u = mid;
        let mut best_cut_cost = f32::INFINITY;
        let mut u = search_lo;
        while u <= search_hi {
            let diff = mean_l1(&a_mono, &b_mono, u, u as isize + best_d, fade);
            let cost = diff - ((u - search_lo) as f32 / span) * 1e-5;
            if cost < best_cut_cost {
                best_cut_cost = cost;
                best_u = u;
            }
            u += step;
        }

        let refine_lo = (best_d - 24).max(-hi);
        let refine_hi = (best_d + 24).min(hi);
        let d_start = find_best_lag(&a_mono, &b_mono, best_u, cmp_len, refine_lo..=refine_hi, 0.025);
        let end_anchor = best_u + fade - cmp_len;
        let d_end = find_best_lag(&a_mono, &b_mono, end_anchor, cmp_len, refine_lo..=refine_hi, 0.025);
        (best_u, d_start, d_end)
    };

    let mut out = Vec::with_capacity(total * width);
    out.extend_from_slice(&prev[..u_star * width]);
    for k in 0..fade {
        let t = (k as f32 + 0.5) / fade as f32;
        let d_k = (1.0 - t) * (d_start as f32) + t * (d_end as f32);
        let base_pos = (u_star + k) as f32;
        let pos_a = base_pos - d_k * t;
        let pos_b = base_pos + d_k * (1.0 - t);
        let raw_idx = (u_star + k) * width;
        for c in 0..width {
            if c % 8 < 4 {
                let va = sample_cubic(prev, total, width, c, pos_a);
                let vb = sample_cubic(next, total, width, c, pos_b);
                out.push(va * (1.0 - t) + vb * t);
            } else {
                out.push(prev[raw_idx + c] * (1.0 - t) + next[raw_idx + c] * t);
            }
        }
    }
    out.extend_from_slice(&next[(u_star + fade) * width..total * width]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_64_matches_standard_basis_and_prime() {
        let mut h = Fnv1a64::new();
        assert_eq!(h.finish(), 0xcbf29ce484222325);
        h.write(b"foobar");
        assert_eq!(h.finish(), 0x85944171f73967e8);
    }

    #[test]
    fn stitch_seam_aligns_phase_inverted_sine_without_dip() {
        let total = 2880usize;
        let fade = 1440usize;
        let width = 8usize;
        let freq = 220.0f32;
        let mut prev = vec![0.0f32; total * width];
        let mut next = vec![0.0f32; total * width];
        for i in 0..total {
            let v = (2.0 * std::f32::consts::PI * freq * i as f32 / 48000.0).sin();
            prev[i * width] = v;
            next[i * width] = -v;
        }
        let out = stitch_seam(&prev, &next, width, fade, Some(freq));
        assert_eq!(out.len(), total * width);
        let period = (48000.0 / freq).round() as usize;
        for start in (0..total - period).step_by(period / 2) {
            let peak = (start..start + period)
                .map(|i| out[i * width].abs())
                .fold(0.0f32, f32::max);
            assert!(peak > 0.75, "phase cancellation dip at sample {start}: peak={peak}");
        }
        let max_step = (1..total)
            .map(|i| (out[i * width] - out[(i - 1) * width]).abs())
            .fold(0.0f32, f32::max);
        assert!(max_step < 0.08, "discontinuity across stitched seam: max_step={max_step}");
    }

    #[test]
    fn stitch_seam_preserves_identical_signal_and_length() {
        let total = 2880usize;
        let width = 8usize;
        let sig: Vec<f32> = (0..total * width)
            .map(|i| ((i / width) as f32 * 0.03).sin() * ((i % width + 1) as f32 * 0.1))
            .collect();
        let out = stitch_seam(&sig, &sig, width, 1440, Some(229.0));
        assert_eq!(out.len(), sig.len());
        let max_err = out
            .iter()
            .zip(&sig)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_err < 1e-5, "identical signal modified: max_err={max_err}");
    }
}
