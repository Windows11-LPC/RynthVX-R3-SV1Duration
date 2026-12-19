mod conversion;

use super::AudioError;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}};

pub const LIVE_SAMPLE_RATE: u32 = 48_000;
pub const LIVE_BLOCK_FRAMES: usize = 24_000;
pub const LIVE_CHANNELS: usize = 2;

#[derive(Debug)]
pub(crate) enum LiveBlock {
    Pending,
    Silence,
    Pcm(Arc<[f32]>),
}

#[derive(Debug)]
struct BlockSlot {
    seq: AtomicU64,
    data: Mutex<Arc<LiveBlock>>,
}

#[derive(Debug)]
pub struct LiveAudio {
    pub track_id: u64,
    total_frames: usize,
    blocks: Vec<BlockSlot>,
    pub(crate) output_gains: super::TrackGains,
    stereo: AtomicBool,
}

impl LiveAudio {
    pub fn new(total_frames: usize) -> Self {
        let count = total_frames.div_ceil(LIVE_BLOCK_FRAMES);
        Self {
            track_id: 0,
            total_frames,
            output_gains: super::TrackGains::new(),
            stereo: AtomicBool::new(false),
            blocks: (0..count)
                .map(|_| BlockSlot {
                    seq: AtomicU64::new(0),
                    data: Mutex::new(Arc::new(LiveBlock::Pending)),
                })
                .collect(),
        }
    }

    pub fn with_track_id(mut self, track_id: u64) -> Self {
        self.track_id = track_id;
        self
    }

    pub fn total_frames(&self) -> usize {
        self.total_frames
    }

    pub(crate) fn set_stereo(&self, stereo: bool) -> bool {
        self.stereo.swap(stereo, Ordering::Relaxed) != stereo
    }

    pub(crate) fn gains(&self) -> [f32; 2] {
        let layout = if self.stereo.load(Ordering::Relaxed) { super::ChannelLayout::Stereo } else { super::ChannelLayout::Mono };
        self.output_gains.get(layout)
    }

    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn block_frames(&self, index: usize) -> Option<usize> {
        self.blocks.get(index).map(|_| {
            self.total_frames
                .saturating_sub(index * LIVE_BLOCK_FRAMES)
                .min(LIVE_BLOCK_FRAMES)
        })
    }

    pub fn publish(&self, index: usize, samples: Arc<[f32]>) -> Result<(), AudioError> {
        let frames = self.block_frames(index).ok_or_else(|| {
            AudioError::InvalidPcm(format!("Live PCM block {index} is outside the timeline"))
        })?;
        if samples.len() != frames * LIVE_CHANNELS {
            return Err(AudioError::InvalidPcm(format!(
                "Live PCM block {index} requires {} stereo samples, got {}",
                frames * LIVE_CHANNELS,
                samples.len()
            )));
        }
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err(AudioError::InvalidPcm(format!(
                "Live PCM block {index} contains a nonfinite sample"
            )));
        }
        self.set(index, LiveBlock::Pcm(samples))
    }

    pub fn silence(&self, index: usize) -> Result<(), AudioError> {
        self.set(index, LiveBlock::Silence)
    }

    pub(crate) fn block_seq(&self, index: usize) -> Option<u64> {
        Some(self.blocks.get(index)?.seq.load(Ordering::Acquire))
    }

    pub(crate) fn block_snapshot(&self, index: usize) -> Option<(u64, Arc<LiveBlock>)> {
        let slot = self.blocks.get(index)?;
        for _ in 0..64 {
            if let Ok(guard) = slot.data.try_lock() {
                let seq = slot.seq.load(Ordering::Acquire);
                return Some((seq, Arc::clone(&guard)));
            }
            std::hint::spin_loop();
        }
        None
    }

    fn set(&self, index: usize, block: LiveBlock) -> Result<(), AudioError> {
        let slot = self.blocks.get(index).ok_or_else(|| {
            AudioError::InvalidPcm(format!("Live PCM block {index} is outside the timeline"))
        })?;
        let next = Arc::new(block);
        let previous = {
            let mut guard = slot.data.lock().map_err(|_| {
                AudioError::InvalidPcm(format!(
                    "Live PCM block {index} publication lock is poisoned"
                ))
            })?;
            let old = std::mem::replace(&mut *guard, next);
            slot.seq.fetch_add(1, Ordering::Release);
            old
        };

        drop(previous);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_tracks_updates_without_contending() {
        let audio = LiveAudio::new(100);
        let (seq0, b0) = audio.block_snapshot(0).unwrap();
        assert!(matches!(*b0, LiveBlock::Pending));
        audio.publish(0, vec![0.25_f32; 100 * LIVE_CHANNELS].into()).unwrap();
        let (seq1, b1) = audio.block_snapshot(0).unwrap();
        assert!(seq1 > seq0);
        assert!(matches!(*b1, LiveBlock::Pcm(_)));
    }
}
