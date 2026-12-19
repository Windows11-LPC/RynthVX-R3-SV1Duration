pub(in crate::synthesis::runtime) mod spans;
mod publication;

use super::{Controls, native_bound};
use crate::synthesis::{
    audio::{
        LiveAudio, RenderedAudio,
        live::{LIVE_BLOCK_FRAMES, LIVE_CHANNELS, LIVE_SAMPLE_RATE},
    },
    plan::{OwnerId, RenderPlan},
};
use spans::ReadySpans;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
};

struct Owner {
    track_id: u64,
    coverage: Range<usize>,
    ready: ReadySpans,
    completed: Option<Arc<RenderedAudio>>,
}

pub(crate) struct LiveMixer {
    sources: Option<BTreeMap<u64, Arc<LiveAudio>>>,
    owners: BTreeMap<OwnerId, Owner>,
    owners_by_track: BTreeMap<u64, Vec<OwnerId>>,
    failed: BTreeSet<OwnerId>,
}

impl LiveMixer {
    pub(crate) fn new(plan: &RenderPlan, solo_tracks: &BTreeSet<u64>) -> Result<Self, String> {
        let mut owners = BTreeMap::new();
        let mut owners_by_track = BTreeMap::<u64, Vec<OwnerId>>::new();
        let mut track_gains = BTreeMap::new();
        let mut total_frames = 0;
        for (id, request) in &plan.requests {
            let coverage = request.coverage;
            if coverage.sample_rate == 0 || coverage.sample_end.0 < coverage.sample_start.0 {
                return Err(format!("Invalid audio coverage for note group {}", id.0));
            }
            let coverage = native_bound(coverage.sample_start.0, coverage.sample_rate)?
                ..native_bound(coverage.sample_end.0, coverage.sample_rate)?;
            total_frames = total_frames.max(coverage.end);
            let output = plan
                .output_controls
                .get(id)
                .ok_or_else(|| format!("Note group {} lacks mixing controls", id.0))?;
            let controls = Controls::read(&output.mixer)
                .map_err(|error| format!("Track {}: {error}", output.track_id))?;
            if controls.solo != solo_tracks.contains(&output.track_id) {
                return Err(format!(
                    "Track {} solo state differs from the project mix snapshot",
                    output.track_id
                ));
            }
            if coverage.is_empty()
                || output.rocoflex
                || super::has_effects(&output.mixer)
                || output.reference_muted
                || controls.mute
                || (!solo_tracks.is_empty() && !controls.solo)
            {
                continue;
            }
            owners.insert(
                *id,
                Owner {
                    track_id: output.track_id,
                    coverage,
                    ready: ReadySpans::default(),
                    completed: None,
                },
            );
            // Retain the previous owner order so the float summation is unchanged.
            owners_by_track.entry(output.track_id).or_default().push(*id);
            let (left, right) = controls.gains(crate::synthesis::audio::ChannelLayout::Mono);
            let (stereo_left, stereo_right) = controls.gains(crate::synthesis::audio::ChannelLayout::Stereo);
            track_gains.insert(output.track_id, ([left as f32, right as f32], [stereo_left as f32, stereo_right as f32]));
        }
        // Keep tracks separate even when they use the same bank. Faders are
        // applied by the audio callback, rather than baked into these blocks.
        let sources = (total_frames > 0).then(|| {
            track_gains
                .into_iter()
                .map(|(track_id, (mono, stereo))| {
                    let source = Arc::new(LiveAudio::new(total_frames).with_track_id(track_id));
                    source.output_gains.set(mono, stereo);
                    (track_id, source)
                })
                .collect()
        });
        let mixer = Self { sources, owners, owners_by_track, failed: BTreeSet::new() };
        for &track in mixer.owners_by_track.keys() {
            mixer.publish_track_blocks(track, 0..total_frames)?;
        }
        Ok(mixer)
    }

    pub(crate) fn sources(&self) -> Option<BTreeMap<u64, Arc<LiveAudio>>> {
        self.sources.clone()
    }

    pub(crate) fn fail(&mut self, id: OwnerId) -> Result<(), String> {
        let Some(owner) = self.owners.get_mut(&id) else {
            return Ok(());
        };
        if !self.failed.insert(id) {
            return Ok(());
        }
        let range = owner.coverage.clone();
        owner.ready = ReadySpans::default();
        owner.ready.insert_silence(range.clone());
        owner.completed = None;
        let track = owner.track_id;
        self.publish_track_blocks(track, range)
    }

    pub(crate) fn publish_for(
        &mut self,
        ids: &[OwnerId],
        audio: Arc<RenderedAudio>,
    ) -> Result<(), String> {
        let mut dirty = BTreeMap::<u64, Range<usize>>::new();
        for id in ids {
            let Some(owner) = self.owners.get_mut(id) else {
                continue;
            };
            let range = owner
                .ready
                .insert_audio(Arc::clone(&audio), &owner.coverage)?;
            if !range.is_empty() {
                owner.completed = None;
                dirty.entry(owner.track_id).and_modify(|previous| {
                    previous.start = previous.start.min(range.start);
                    previous.end = previous.end.max(range.end);
                }).or_insert(range);
            }
        }
        for (track, range) in dirty {
            self.publish_track_blocks(track, range)?;
        }
        Ok(())
    }

    pub(crate) fn complete(
        &mut self,
        id: OwnerId,
        audio: Arc<RenderedAudio>,
    ) -> Result<(), String> {
        let Some(owner) = self.owners.get_mut(&id) else {
            return Ok(());
        };
        if owner
            .completed
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, &audio))
        {
            return Ok(());
        }
        let range = owner.coverage.clone();
        let mut ready = ReadySpans::default();
        ready.insert_silence(range.clone());
        ready.insert_audio(Arc::clone(&audio), &range)?;
        owner.ready = ready;
        owner.completed = None;
        let track = owner.track_id;
        self.publish_track_blocks(track, range)?;
        if let Some(owner) = self.owners.get_mut(&id) {
            owner.completed = Some(audio);
        }
        Ok(())
    }

    pub(crate) fn prepared(&mut self, id: OwnerId, model: Range<i64>) -> Result<(), String> {
        let Some(owner) = self.owners.get_mut(&id) else {
            return Ok(());
        };
        if model.end < model.start {
            return Err(format!("Invalid model sample range for note group {}", id.0));
        }
        let start = usize::try_from(model.start.max(0)).map_err(|_| "Model start position exceeds the address range")?;
        let end = usize::try_from(model.end.max(0)).map_err(|_| "Model end position exceeds the address range")?;
        let before = owner.coverage.start..owner.coverage.end.min(start);
        let after = owner.coverage.start.max(end)..owner.coverage.end;

        if !before.is_empty() || !after.is_empty() {
            owner.completed = None;
        }
        owner.ready.insert_silence(before.clone());
        owner.ready.insert_silence(after.clone());
        let track = owner.track_id;
        self.publish_track_blocks(track, before)?;
        self.publish_track_blocks(track, after)
    }

    pub(crate) fn needs(&self, id: OwnerId, seconds: f64) -> bool {
        let Some(owner) = self.owners.get(&id) else {
            return false;
        };
        let frame = frame_at(seconds);
        let start = frame / LIVE_BLOCK_FRAMES * LIVE_BLOCK_FRAMES;
        let range = intersection(
            &(start..start.saturating_add(LIVE_BLOCK_FRAMES)),
            &owner.coverage,
        );
        !range.is_empty() && owner.ready.first_missing(range).is_some()
    }

    pub(crate) fn next_needed(&self, id: OwnerId, seconds: f64) -> Option<f64> {
        let owner = self.owners.get(&id)?;
        let frame = frame_at(seconds);
        let start = (frame / LIVE_BLOCK_FRAMES * LIVE_BLOCK_FRAMES)
            .clamp(owner.coverage.start, owner.coverage.end);
        owner
            .ready
            .first_missing(start..owner.coverage.end)
            .or_else(|| owner.ready.first_missing(owner.coverage.start..start))
            .map(|frame| frame as f64 / f64::from(LIVE_SAMPLE_RATE))
    }

}

fn intersection(left: &Range<usize>, right: &Range<usize>) -> Range<usize> {
    left.start.max(right.start)..left.end.min(right.end)
}

fn frame_at(seconds: f64) -> usize {
    if seconds.is_finite() {
        (seconds.max(0.0) * f64::from(LIVE_SAMPLE_RATE)).floor() as usize
    } else {
        0
    }
}
