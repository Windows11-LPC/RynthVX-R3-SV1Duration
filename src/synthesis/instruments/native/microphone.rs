use super::{Result, archive::Archive, room_response};
use rayon::prelude::*;
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

const PART_SIZE: usize = 16384;

#[derive(Clone, PartialEq, Eq, Hash)]
struct FilterKey {
    path: PathBuf,
    length: u64,
    modified: Option<SystemTime>,
    selected: Vec<String>,
    room: Option<String>,
    pack: Option<(PathBuf, u64, Option<SystemTime>)>,
    accept_any_v4_signature: bool,
}

struct PreparedFilters {
    width: usize,
    part_size: usize,
    fft: usize,
    mic_count: usize,
    num_parts: usize,
    /// Layout: `((m * 4 + c) * num_parts + p) * fft`
    filters: Vec<Vec<Complex<f64>>>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
}

impl PreparedFilters {
    fn from_response(response: room_response::Response) -> Self {
        Self::from_response_with_part(response, PART_SIZE)
    }

    fn from_response_with_part(response: room_response::Response, part_size: usize) -> Self {
        let width = response.width;
        let fft = part_size * 2;
        let num_parts = width.max(1).div_ceil(part_size);
        let mut planner = FftPlanner::<f64>::new();
        let forward = planner.plan_fft_forward(fft);
        let inverse = planner.plan_fft_inverse(fft);
        let mic_count = response.mics.len();
        let tasks: Vec<_> = response
            .mics
            .into_iter()
            .flat_map(|dirs| {
                dirs.into_iter().flat_map(move |ir| {
                    (0..num_parts).map(move |p| {
                        let start = p * part_size;
                        let end = width.min(start + part_size);
                        if start < end && start < ir.len() {
                            ir[start..end.min(ir.len())].to_vec()
                        } else {
                            Vec::new()
                        }
                    })
                })
            })
            .collect();
        let filters: Vec<Vec<Complex<f64>>> = tasks
            .into_par_iter()
            .map(|slice| {
                let mut v = vec![Complex::new(0., 0.); fft];
                for (dst, &sample) in v.iter_mut().zip(&slice) {
                    dst.re = sample as f64;
                }
                if !slice.is_empty() {
                    forward.process(&mut v);
                }
                v
            })
            .collect();
        Self {
            width,
            part_size,
            fft,
            mic_count,
            num_parts,
            filters,
            forward,
            inverse,
        }
    }
}

pub struct Microphones {
    prepared: Arc<PreparedFilters>,
    tails: Vec<Vec<f64>>,
    fdl: Vec<Vec<Complex<f64>>>,
    fdl_head: usize,
    input: Vec<f32>,
    source_frames: usize,
    pub emitted: usize,
}

impl Microphones {
    pub fn from_room(
        path: &Path,
        selected: &[String],
        room: Option<&str>,
        pack: Option<&Path>,
        accept_any_v4_signature: bool,
    ) -> Result<Self> {
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;
        let meta = std::fs::metadata(&canonical).map_err(|e| e.to_string())?;
        let mut sorted = selected.to_vec();
        sorted.sort();
        let pack_key = pack
            .map(|p| -> Result<_> {
                let cp = p.canonicalize().map_err(|e| e.to_string())?;
                let pm = std::fs::metadata(&cp).map_err(|e| e.to_string())?;
                Ok((cp, pm.len(), pm.modified().ok()))
            })
            .transpose()?;
        let key = FilterKey {
            path: canonical.clone(),
            length: meta.len(),
            modified: meta.modified().ok(),
            selected: sorted,
            room: room.filter(|s| !s.is_empty()).map(str::to_owned),
            pack: pack_key,
            accept_any_v4_signature,
        };
        static CACHE: OnceLock<Mutex<HashMap<FilterKey, Arc<PreparedFilters>>>> = OnceLock::new();
        let cache = CACHE.get_or_init(Default::default);
        if let Some(prepared) = cache
            .lock()
            .map_err(|_| "Instrument microphone cache unavailable")?
            .get(&key)
            .cloned()
        {
            return Ok(Self::from_prepared(prepared));
        }
        let archive = Archive::open(&canonical, accept_any_v4_signature)?;
        let response = room_response::prepare(&archive, selected, room, pack)?;
        let pool = crate::synthesis::inference::compute_pool()?;
        let prepared = Arc::new(pool.install(|| PreparedFilters::from_response(response)));
        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= 32 {
                guard.clear();
            }
            guard.insert(key, prepared.clone());
        }
        Ok(Self::from_prepared(prepared))
    }

    fn from_prepared(prepared: Arc<PreparedFilters>) -> Self {
        let tails = vec![vec![0.; prepared.part_size]; prepared.mic_count];
        let fdl = vec![Vec::new(); prepared.num_parts * 4];
        Self {
            prepared,
            tails,
            fdl,
            fdl_head: 0,
            input: Vec::new(),
            source_frames: 0,
            emitted: 0,
        }
    }

    pub fn feed_mixed(
        &mut self,
        input: &[[f32; 4]],
        final_block: bool,
        cancel: &AtomicBool,
        emit: &mut impl FnMut(usize, Vec<Vec<f32>>) -> Result<()>,
    ) -> Result<()> {
        let part = self.prepared.part_size;
        self.input.extend(input.iter().flatten().copied());
        self.source_frames += input.len();
        while self.input.len() >= part * 4 {
            self.step(part, part, cancel, emit)?;
        }
        if final_block {
            let total = self.source_frames + self.prepared.width.saturating_sub(1);
            while self.emitted < total {
                let consume = (self.input.len() / 4).min(part);
                let emit_count = (total - self.emitted).min(part);
                self.step(consume, emit_count, cancel, emit)?;
            }
        }
        Ok(())
    }

    fn step(
        &mut self,
        consume: usize,
        emit_count: usize,
        cancel: &AtomicBool,
        emit: &mut impl FnMut(usize, Vec<Vec<f32>>) -> Result<()>,
    ) -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(String::from("Instrument render cancelled"));
        }
        let part = self.prepared.part_size;
        let fft = self.prepared.fft;
        let num_parts = self.prepared.num_parts;
        if self.prepared.mic_count == 0 {
            emit(self.emitted, Vec::new())?;
            self.emitted += emit_count;
            if consume > 0 {
                self.input.drain(..consume * 4);
            }
            return Ok(());
        }
        self.fdl_head = (self.fdl_head + num_parts - 1) % num_parts;
        let pool = crate::synthesis::inference::compute_pool()?;
        if consume > 0 {
            let input = &self.input;
            let forward = &self.prepared.forward;
            let spectra: Vec<Vec<Complex<f64>>> = pool.install(|| {
                (0..4)
                    .into_par_iter()
                    .map(|c| {
                        let mut source = vec![Complex::new(0., 0.); fft];
                        for j in 0..consume {
                            source[j].re = input[j * 4 + c] as f64;
                        }
                        forward.process(&mut source);
                        source
                    })
                    .collect()
            });
            for (c, spec) in spectra.into_iter().enumerate() {
                self.fdl[self.fdl_head * 4 + c] = spec;
            }
            self.input.drain(..consume * 4);
        } else {
            for c in 0..4 {
                self.fdl[self.fdl_head * 4 + c].clear();
            }
        }
        let filters = &self.prepared.filters;
        let inverse = &self.prepared.inverse;
        let fdl = &self.fdl;
        let fdl_head = self.fdl_head;
        let scale = 1.0 / fft as f64;
        let stems = pool.install(|| {
            self.tails
                .par_iter_mut()
                .enumerate()
                .map(|(m, tail)| {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(String::from("Instrument render cancelled"));
                    }
                    let mut spectrum = vec![Complex::new(0., 0.); fft];
                    for p in 0..num_parts {
                        let slot = (fdl_head + p) % num_parts;
                        for c in 0..4 {
                            let src = &fdl[slot * 4 + c];
                            if src.is_empty() {
                                continue;
                            }
                            let filter = &filters[((m * 4 + c) * num_parts) + p];
                            for ((dst, &x), &h) in spectrum.iter_mut().zip(src).zip(filter) {
                                *dst += x * h;
                            }
                        }
                    }
                    inverse.process(&mut spectrum);
                    let mut mono = Vec::with_capacity(emit_count);
                    for i in 0..emit_count {
                        let sample =
                            (spectrum[i].re * scale + if i < part { tail[i] } else { 0.0 }) as f32;
                        if !sample.is_finite() {
                            return Err("Nonfinite instrument PCM".into());
                        }
                        mono.push(sample);
                    }
                    for (t, &s) in tail.iter_mut().zip(&spectrum[part..fft]) {
                        *t = s.re * scale;
                    }
                    Ok(mono)
                })
                .collect::<Result<Vec<_>>>()
        })?;
        emit(self.emitted, stems)?;
        self.emitted += emit_count;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partitioned_overlap_add_matches_direct_convolution() {
        let width = 300usize;
        let mics = (0..2)
            .map(|m| {
                std::array::from_fn(|c| {
                    (0..width)
                        .map(|k| (((m * 31 + c * 17 + k) % 29) as f32 - 14.0) * 0.01)
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        let total_frames = 420usize;
        let input: Vec<[f32; 4]> = (0..total_frames)
            .map(|t| std::array::from_fn(|c| (((t * 13 + c * 7) % 19) as f32 - 9.0) * 0.05))
            .collect();
        let part_size = 64usize;
        let prepared = Arc::new(PreparedFilters::from_response_with_part(
            room_response::Response {
                width,
                mics: mics.clone(),
            },
            part_size,
        ));
        let mut proc = Microphones::from_prepared(prepared);
        let cancel = AtomicBool::new(false);
        let mut out = vec![Vec::new(); 2];
        let mut emit = |at: usize, stems: Vec<Vec<f32>>| -> Result<()> {
            assert_eq!(at, out[0].len());
            for (dst, src) in out.iter_mut().zip(stems) {
                dst.extend(src);
            }
            Ok(())
        };
        let split1 = 37;
        let split2 = 211;
        proc.feed_mixed(&input[..split1], false, &cancel, &mut emit)
            .unwrap();
        proc.feed_mixed(&input[split1..split2], false, &cancel, &mut emit)
            .unwrap();
        proc.feed_mixed(&input[split2..], true, &cancel, &mut emit)
            .unwrap();
        assert_eq!(out[0].len(), total_frames + width - 1);
        for m in 0..2 {
            for t in 0..out[m].len() {
                let mut exact = 0.0f64;
                for c in 0..4 {
                    for k in 0..width {
                        if t >= k && t - k < total_frames {
                            exact += input[t - k][c] as f64 * mics[m][c][k] as f64;
                        }
                    }
                }
                let diff = (out[m][t] as f64 - exact).abs();
                assert!(diff < 1e-4, "mic {m} frame {t}: diff {diff}");
            }
        }
    }
}
