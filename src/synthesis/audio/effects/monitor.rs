use crate::synthesis::effects::analysis::{Analyzer, FFT_SIZE, SPECTRUM_BINS};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering, fence},
};

struct Display {
    revision: u64,
    analyzer: Analyzer,
    spectrum: Option<Arc<[f32; SPECTRUM_BINS]>>,
}

/// Audio writes only atomics; FFT work runs on the UI thread without holding the audio DSP lock.
pub(super) struct Monitor {
    revision: AtomicU64,
    cursor: AtomicUsize,
    count: AtomicUsize,
    samples: Box<[AtomicU32]>,
    display: Mutex<Display>,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            revision: AtomicU64::new(0),
            cursor: AtomicUsize::new(0),
            count: AtomicUsize::new(0),
            samples: (0..FFT_SIZE).map(|_| AtomicU32::new(0)).collect(),
            display: Mutex::new(Display {
                revision: 0,
                analyzer: Analyzer::default(),
                spectrum: None,
            }),
        }
    }
}

impl Monitor {
    pub fn reset(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.count.store(0, Ordering::Relaxed);
        self.cursor.store(0, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Release);
    }
    pub fn push(&self, frames: &[[f32; 4]]) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        let mut cursor = self.cursor.load(Ordering::Relaxed);
        for frame in frames {
            self.samples[cursor].store(frame[0].to_bits(), Ordering::Relaxed);
            cursor = (cursor + 1) % FFT_SIZE;
        }
        self.cursor.store(cursor, Ordering::Relaxed);
        self.count.store(
            (self.count.load(Ordering::Relaxed) + frames.len()).min(FFT_SIZE),
            Ordering::Relaxed,
        );
        self.revision.fetch_add(1, Ordering::Release);
    }
    pub fn spectrum(&self) -> Option<Arc<[f32; SPECTRUM_BINS]>> {
        let mut display = self.display.lock().ok()?;
        for _ in 0..3 {
            let revision = self.revision.load(Ordering::Acquire);
            if revision & 1 != 0 {
                continue;
            }
            if revision == display.revision {
                return display.spectrum.clone();
            }
            let cursor = self.cursor.load(Ordering::Relaxed);
            let count = self.count.load(Ordering::Relaxed);
            let mut frames = [[0.0; 4]; FFT_SIZE];
            for index in 0..count {
                frames[FFT_SIZE - count + index][0] = f32::from_bits(
                    self.samples[(cursor + FFT_SIZE - count + index) % FFT_SIZE]
                        .load(Ordering::Relaxed),
                );
            }
            fence(Ordering::Acquire);
            if revision != self.revision.load(Ordering::Relaxed) {
                continue;
            }
            display.revision = revision;
            display.spectrum = (count > 0).then(|| display.analyzer.spectrum(&frames));
            return display.spectrum.clone();
        }
        display.spectrum.clone()
    }
}
