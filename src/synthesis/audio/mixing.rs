use super::ChannelLayout;
use std::sync::atomic::{AtomicU64, Ordering};

/// A stereo gain pair published atomically to the audio callback.
pub(crate) struct OutputGains(AtomicU64);

impl OutputGains {
    pub fn new(gains: [f32; 2]) -> Self {
        Self(AtomicU64::new(Self::pack(gains)))
    }

    pub fn set(&self, gains: [f32; 2]) {
        self.0.store(Self::pack(gains), Ordering::Relaxed);
    }

    pub fn get(&self) -> [f32; 2] {
        let packed = self.0.load(Ordering::Relaxed);
        [
            f32::from_bits(packed as u32),
            f32::from_bits((packed >> 32) as u32),
        ]
    }

    fn pack(gains: [f32; 2]) -> u64 {
        u64::from(gains[0].to_bits()) | (u64::from(gains[1].to_bits()) << 32)
    }
}

impl std::fmt::Debug for OutputGains {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.get(), formatter)
    }
}

#[derive(Debug)]
pub(crate) struct TrackGains {
    mono: OutputGains,
    stereo: OutputGains,
}

impl TrackGains {
    pub fn new() -> Self {
        Self {
            mono: OutputGains::new([1.0; 2]),
            stereo: OutputGains::new([1.0; 2]),
        }
    }

    pub fn set(&self, mono: [f32; 2], stereo: [f32; 2]) {
        self.mono.set(mono);
        self.stereo.set(stereo);
    }

    pub fn get(&self, layout: ChannelLayout) -> [f32; 2] {
        match layout {
            ChannelLayout::Mono => self.mono.get(),
            ChannelLayout::Stereo => self.stereo.get(),
        }
    }
}
