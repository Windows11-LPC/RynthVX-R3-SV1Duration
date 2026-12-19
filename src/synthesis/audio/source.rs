use super::{LiveAudio, OutputGains, RenderedAudio, TrackGains, metronome::Metronome};
use std::{
    collections::BTreeMap,
    ops::Range,
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
};

#[derive(Clone)]
pub struct AudioLayer {
    pub track_id: u64,
    pub audio: Arc<RenderedAudio>,

    pub start_frame: i64,
    pub source_start: usize,
    pub frames: usize,
    pub gains: [f32; 2],
    pub(crate) mic_gains: Option<Arc<OutputGains>>,
}

impl AudioLayer {
    pub fn end_frame(&self) -> usize {
        (i128::from(self.start_frame) + self.frames as i128).clamp(0, usize::MAX as i128) as usize
    }

    pub(crate) fn pan_layout(&self) -> super::ChannelLayout {
        if self.mic_gains.is_some() {
            super::ChannelLayout::Stereo
        } else {
            self.audio.layout()
        }
    }

    pub(crate) fn export_gains(&self) -> [f32; 2] {
        let mic = self.mic_gains.as_ref().map_or([1.0; 2], |g| g.get());
        [self.gains[0] * mic[0], self.gains[1] * mic[1]]
    }

    pub(crate) fn sample_with_gains(&self, position: f64, gains: [f32; 2]) -> [f32; 2] {
        if position < self.start_frame as f64 || position >= self.end_frame() as f64 {
            return [0.0; 2];
        }
        let local = position - self.start_frame as f64;
        let a = self.source_start + local.floor() as usize;
        let b = (a + 1).min(self.source_start + self.frames - 1);
        let channels = self.audio.layout().channels();
        let fraction = local.fract() as f32;
        std::array::from_fn(|c| {
            let channel = c.min(channels - 1);
            let first = self.audio.samples()[a * channels + channel];
            let last = self.audio.samples()[b * channels + channel];
            (first + (last - first) * fraction) * gains[c]
        })
    }

    pub(crate) fn sample_components_with_gains(
        &self,
        position: f64,
        gains: [f32; 2],
    ) -> ([f32; 2], [f32; 2]) {
        if self.audio.components_parts().is_none() || self.mic_gains.is_some() {
            return (self.sample_with_gains(position, gains), [0.0; 2]);
        }
        if position < self.start_frame as f64 || position >= self.end_frame() as f64 {
            return ([0.0; 2], [0.0; 2]);
        }
        let local = position - self.start_frame as f64;
        let a = self.source_start + local.floor() as usize;
        let b = (a + 1).min(self.source_start + self.frames - 1);
        let fraction = local.fract() as f32;
        let [pa, aa] = self.audio.voice_sample(a);
        let [pb, ab] = self.audio.voice_sample(b);
        let primary = std::array::from_fn(|c| (pa[c] + (pb[c] - pa[c]) * fraction) * gains[c]);
        let aspiration = std::array::from_fn(|c| (aa[c] + (ab[c] - aa[c]) * fraction) * gains[c]);
        (primary, aspiration)
    }
}

#[derive(Clone, Default)]
pub(crate) struct MorphLayer {
    state: Arc<MorphState>,
    pub(crate) track_id: u64,
    live_gains: Option<Arc<TrackGains>>,
}

#[derive(Default)]
struct MorphState {
    seq: AtomicU64,
    audio: Mutex<Arc<MorphAudio>>,
}

#[derive(Clone, Default)]
pub(crate) struct MorphAudio {
    pending: Range<usize>,
    parts: Vec<AudioLayer>,
}

impl MorphAudio {
    pub(crate) fn sample(&self, position: f64, live_gains: Option<&TrackGains>) -> Option<([f32; 2], [f32; 2])> {
        let frame = position.floor() as i64;
        if self.pending.contains(&(frame as usize)) {
            return None;
        }
        let index = self.parts.partition_point(|part| part.end_frame() as i64 <= frame);
        let Some(part) = self.parts.get(index).filter(|part| part.start_frame <= frame) else {
            return Some(([0.0; 2], [1.0; 2]));
        };
        let gains = live_gains.map_or(part.gains, |gains| gains.get(super::ChannelLayout::Mono));
        let fraction = position.fract() as f32;
        if fraction > 0.0 && frame + 1 == part.end_frame() as i64 {
            if self.pending.contains(&((frame + 1) as usize)) {
                return None;
            }
            if let Some(next) = self.parts.get(index + 1).filter(|next| next.start_frame == frame + 1) {
                let channels = part.audio.layout().channels();
                let next_channels = next.audio.layout().channels();
                return Some((
                    std::array::from_fn(|c| {
                        let a = part.audio.samples()[(part.source_start + part.frames - 1) * channels + c.min(channels - 1)];
                        let b = next.audio.samples()[next.source_start * next_channels + c.min(next_channels - 1)];
                        a + (b - a) * fraction
                    }),
                    gains,
                ));
            }
        }
        Some((part.sample_with_gains(position, [1.0; 2]), gains))
    }
}

impl MorphLayer {
    pub(crate) fn with_live_gains(mut self, gains: Option<Arc<TrackGains>>) -> Self {
        if let Some(id) = self.state.audio.lock().ok().and_then(|a| a.parts.first().map(|p| p.track_id)) {
            self.track_id = id;
        }
        self.live_gains = gains;
        self
    }

    pub(crate) fn live_gains_ref(&self) -> Option<&TrackGains> {
        self.live_gains.as_deref()
    }

    pub(crate) fn seq(&self) -> u64 {
        self.state.seq.load(Ordering::Acquire)
    }

    pub(crate) fn snapshot(&self) -> Option<(u64, Arc<MorphAudio>)> {
        for _ in 0..64 {
            if let Ok(guard) = self.state.audio.try_lock() {
                let seq = self.state.seq.load(Ordering::Acquire);
                return Some((seq, Arc::clone(&guard)));
            }
            std::hint::spin_loop();
        }
        None
    }

    fn update(&self, mutate: impl FnOnce(&mut MorphAudio)) {
        let Ok(mut guard) = self.state.audio.lock() else {
            return;
        };
        let mut next = (**guard).clone();
        mutate(&mut next);
        let old = std::mem::replace(&mut *guard, Arc::new(next));
        self.state.seq.fetch_add(1, Ordering::Release);
        drop(guard);
        drop(old);
    }

    pub(crate) fn reset(&self, pending: Range<usize>) {
        self.update(|data| {
            data.parts.clear();
            data.pending = pending;
        });
    }

    pub(crate) fn publish(&self, parts: impl IntoIterator<Item = AudioLayer>, ready: usize) {
        self.update(|data| {
            data.parts.extend(parts);
            data.pending.start = ready.min(data.pending.end);
        });
    }

    pub(crate) fn gains(&self, gains: [f32; 2]) {
        self.update(|data| {
            for part in &mut data.parts {
                part.gains = gains;
            }
        });
    }

    fn end_frame(&self) -> usize {
        self.state.audio.lock().ok().map_or(0, |data| {
            data.pending.end.max(data.parts.last().map_or(0, AudioLayer::end_frame))
        })
    }
}

pub struct PlaybackSource {
    pub(crate) piano: Option<Arc<super::piano::score::PianoScore>>,
    pub(crate) metronome: Option<Arc<Metronome>>,
    pub(crate) vocals: Vec<Arc<LiveAudio>>,
    pub(crate) layers: Vec<AudioLayer>,
    pub(crate) layer_gains: Vec<Option<Arc<TrackGains>>>,
    pub(crate) morphs: Vec<MorphLayer>,
    pub(crate) effects: Vec<super::effects::VoiceEffects>,
    pub(crate) pending: Vec<Range<usize>>,
    total_frames: usize,
}

impl PlaybackSource {
    pub fn new(
        vocals: Vec<Arc<LiveAudio>>,
        layers: Vec<AudioLayer>,
        pending: Vec<Range<usize>>,
        end: usize,
    ) -> Self {
        let total_frames = end
            .max(vocals.iter().map(|v| v.total_frames()).max().unwrap_or(0))
            .max(layers.iter().map(AudioLayer::end_frame).max().unwrap_or(0));
        Self {
            metronome: None,
            piano: None,
            vocals,
            layer_gains: vec![None; layers.len()],
            layers,
            morphs: Vec::new(),
            effects: Vec::new(),
            pending,
            total_frames,
        }
    }

    pub fn total_frames(&self) -> usize {
        self.total_frames
    }

    pub(crate) fn with_piano(mut self, piano: Option<Arc<super::piano::score::PianoScore>>) -> Self {
        self.total_frames = self.total_frames.max(piano.as_ref().map_or(0, |score| score.end_frame()));
        self.piano = piano;
        self
    }

    pub(crate) fn with_track_gains(mut self, gains: &BTreeMap<u64, Arc<TrackGains>>) -> Self {
        self.layer_gains = self.layers.iter().map(|layer| gains.get(&layer.track_id).cloned()).collect();
        self
    }

    pub(crate) fn with_morphs(mut self, morphs: Vec<MorphLayer>) -> Self {
        self.total_frames = self.total_frames.max(morphs.iter().map(MorphLayer::end_frame).max().unwrap_or(0));
        self.morphs = morphs;
        self
    }

    pub fn with_metronome(mut self, metronome: Arc<Metronome>) -> Self {
        self.metronome = Some(metronome);
        self
    }

    pub(crate) fn with_effects(mut self, mut effects: Vec<super::effects::VoiceEffects>, gains: &BTreeMap<u64, Arc<TrackGains>>) -> Self {
        for source in &mut effects {
            source.live_gains = gains.get(&source.track_id).cloned();
            self.total_frames = self.total_frames.max(source.end_frame());
        }
        self.effects = effects;
        self
    }
}
