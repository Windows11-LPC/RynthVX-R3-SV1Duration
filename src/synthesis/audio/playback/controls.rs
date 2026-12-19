use super::looping::{LoopControl, POSITION_BITS, POSITION_MASK};
use crate::synthesis::audio::{AudioError, live::LIVE_SAMPLE_RATE};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

pub(super) struct Controls {
    pub playing: AtomicBool,
    pub buffering: AtomicBool,
    pub gain: AtomicU32,

    pub position: AtomicU64,
    device_frames: AtomicU64,
    pub looping: LoopControl,
    sample_rate: u32,
    end_seconds_bits: AtomicU64,
}

impl Controls {
    pub fn new(
        gain: f32,
        total_frames: usize,
        sample_rate: u32,
        looping: LoopControl,
    ) -> Result<Self, AudioError> {
        let (end_seconds, device_frames) = Self::compute_length(total_frames, sample_rate)?;
        Ok(Self {
            playing: AtomicBool::new(false),
            buffering: AtomicBool::new(false),
            gain: AtomicU32::new(gain.to_bits()),
            position: AtomicU64::new(0),
            device_frames: AtomicU64::new(device_frames),
            looping,
            sample_rate,
            end_seconds_bits: AtomicU64::new(end_seconds.to_bits()),
        })
    }

    fn compute_length(total_frames: usize, sample_rate: u32) -> Result<(f64, u64), AudioError> {
        let end_seconds = total_frames as f64 / f64::from(LIVE_SAMPLE_RATE);
        let device_frames =
            (total_frames as u128 * u128::from(sample_rate)).div_ceil(u128::from(LIVE_SAMPLE_RATE));
        if device_frames > u128::from(POSITION_MASK) {
            return Err(AudioError::InvalidControl(
                "Project exceeds playback cursor capacity".into(),
            ));
        }
        Ok((end_seconds, device_frames as u64))
    }

    pub fn update_length(&self, total_frames: usize) -> Result<(), AudioError> {
        let (end_seconds, device_frames) = Self::compute_length(total_frames, self.sample_rate)?;
        self.device_frames.store(device_frames, Ordering::Release);
        self.end_seconds_bits
            .store(end_seconds.to_bits(), Ordering::Release);
        Ok(())
    }

    pub fn device_frames(&self) -> u64 {
        self.device_frames.load(Ordering::Acquire)
    }

    pub fn end_seconds(&self) -> f64 {
        f64::from_bits(self.end_seconds_bits.load(Ordering::Acquire))
    }

    pub fn seek(&self, seconds: f64) -> Result<(), AudioError> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(AudioError::InvalidControl(
                "Seek time must be finite and nonnegative".into(),
            ));
        }
        let device_frames = self.device_frames();
        let limit = self
            .looping
            .frames(self.sample_rate)
            .map_or(device_frames, |range| device_frames.max(range.end));
        let frame = (seconds * f64::from(self.sample_rate))
            .round()
            .min(limit as f64) as u64;
        let _ = self
            .position
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                Some((old.wrapping_add(1 << POSITION_BITS) & !POSITION_MASK) | frame)
            });
        self.buffering.store(false, Ordering::Release);
        Ok(())
    }

    pub fn position_seconds(&self) -> f64 {
        let frame = Self::frame(self.position.load(Ordering::Acquire));
        if let Some(range) = self.looping.frames(self.sample_rate) {
            range.wrap(frame) as f64 / f64::from(self.sample_rate)
        } else {
            (frame as f64 / f64::from(self.sample_rate)).min(self.end_seconds())
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
            && (self.looping.frames(self.sample_rate).is_some()
                || Self::frame(self.position.load(Ordering::Acquire)) < self.device_frames())
    }

    pub fn frame(position: u64) -> u64 {
        position & POSITION_MASK
    }

    pub fn advanced(position: u64, frame: u64) -> u64 {
        (position & !POSITION_MASK) | frame
    }
}

#[derive(Default)]
pub(super) struct DeviceState {
    pub failure: AtomicU8,
    pub underruns: AtomicU64,
}

impl DeviceState {
    pub fn error(&self) -> Option<AudioError> {
        let message = match self.failure.load(Ordering::Acquire) {
            0 => return None,
            1 => "Output device disconnected or unavailable; recreate the player",
            2 => "Output stream was invalidated; recreate the player",
            3 => "Output configuration is unsupported",
            4 => "Audio output resources exhausted",
            _ => "Audio backend reported a stream failure; recreate the player",
        };
        Some(AudioError::Device(message.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_length_preserves_cursor_and_playing_state() {
        let controls = Controls::new(1.0, 48_000, 48_000, LoopControl::default()).unwrap();
        controls.seek(0.5).unwrap();
        controls.playing.store(true, Ordering::Release);
        controls.update_length(96_000).unwrap();
        assert!(controls.is_playing());
        assert!((controls.position_seconds() - 0.5).abs() < 1e-6);
        assert_eq!(controls.device_frames(), 96_000);
    }
}
