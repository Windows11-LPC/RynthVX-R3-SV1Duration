use crate::synthesis::effects::analysis::CompressorMeter;
use std::sync::{
    atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering, fence},
};

// Advance the 256-point compressor meter display every 562 audio frames.
const HOP: usize = 562;
const CAPACITY: usize = 258;

struct Sample {
    frame: AtomicU64,
    input: AtomicU32,
    gain: AtomicU32,
}

/// One audio-thread writer, atomic snapshots for the editor. No audio-thread allocations.
pub(super) struct History {
    revision: AtomicU64,
    written: AtomicUsize,
    last_frame: AtomicUsize,
    samples: Box<[Sample]>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            revision: AtomicU64::new(0),
            written: AtomicUsize::new(0),
            last_frame: AtomicUsize::new(usize::MAX),
            samples: (0..CAPACITY).map(|_| Sample {
                frame: AtomicU64::new(0),
                input: AtomicU32::new((-100.0_f32).to_bits()),
                gain: AtomicU32::new(0),
            }).collect(),
        }
    }
}

impl History {
    pub fn reset(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.written.store(0, Ordering::Relaxed);
        self.last_frame.store(usize::MAX, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn push(&self, frame: usize, meter: CompressorMeter) {
        let previous = self.last_frame.load(Ordering::Relaxed);
        if previous != usize::MAX && previous / HOP == frame / HOP {
            return;
        }
        self.revision.fetch_add(1, Ordering::AcqRel);
        let written = self.written.load(Ordering::Relaxed);
        let sample = &self.samples[written % CAPACITY];
        sample.frame.store(frame as u64, Ordering::Relaxed);
        sample.input.store(meter.input_db.to_bits(), Ordering::Relaxed);
        sample.gain.store(meter.gain_db.to_bits(), Ordering::Relaxed);
        self.last_frame.store(frame, Ordering::Relaxed);
        self.written.store(written.wrapping_add(1), Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn range(&self, start: i64, end: i64) -> Option<Vec<(f64, CompressorMeter)>> {
        for _ in 0..3 {
            let revision = self.revision.load(Ordering::Acquire);
            if revision & 1 != 0 { continue; }
            let written = self.written.load(Ordering::Relaxed);
            let mut points = Vec::with_capacity(written.min(CAPACITY));
            for index in written.saturating_sub(CAPACITY)..written {
                let sample = &self.samples[index % CAPACITY];
                points.push((sample.frame.load(Ordering::Relaxed) as i64, CompressorMeter {
                    input_db: f32::from_bits(sample.input.load(Ordering::Relaxed)),
                    gain_db: f32::from_bits(sample.gain.load(Ordering::Relaxed)),
                }));
            }
            fence(Ordering::Acquire);
            if revision != self.revision.load(Ordering::Relaxed) { continue; }
            let first = points.partition_point(|(frame, _)| *frame < start).saturating_sub(1);
            let last = (points.partition_point(|(frame, _)| *frame <= end) + 1).min(points.len());
            return Some(points[first..last].iter().map(|(frame, meter)| (*frame as f64 / 48000.0, *meter)).collect());
        }
        None
    }
}
