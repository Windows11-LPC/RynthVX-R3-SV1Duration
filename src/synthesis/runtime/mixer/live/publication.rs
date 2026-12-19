use super::{LIVE_BLOCK_FRAMES, LIVE_CHANNELS, LiveMixer, intersection};
use std::ops::Range;

impl LiveMixer {
    pub(super) fn publish_track_blocks(
        &self,
        track: u64,
        dirty: Range<usize>,
    ) -> Result<(), String> {
        let Some(source) = self
            .sources
            .as_ref()
            .and_then(|sources| sources.get(&track))
        else {
            return Ok(());
        };
        if dirty.is_empty() {
            return Ok(());
        }
        let owners = self
            .owners_by_track
            .get(&track)
            .ok_or("Missing track mixing index")?;
        let end = dirty.end.min(source.total_frames());
        let stereo = owners.iter().any(|id| self.owners[id].ready.has_stereo());
        let dirty = if source.set_stereo(stereo) { 0..source.total_frames() } else { dirty };
        let end = end.max(dirty.end).min(source.total_frames());
        for index in dirty.start / LIVE_BLOCK_FRAMES..end.div_ceil(LIVE_BLOCK_FRAMES) {
            let start = index * LIVE_BLOCK_FRAMES;
            let frames = source
                .block_frames(index)
                .ok_or("Mix block is outside the project range")?;
            let range = start..start + frames;
            let relevant: Vec<_> = owners
                .iter()
                .filter_map(|id| {
                    let owner = &self.owners[id];
                    (!intersection(&owner.coverage, &range).is_empty()).then_some(owner)
                })
                .collect();
            if relevant.iter().any(|owner| {
                owner
                    .ready
                    .first_missing(intersection(&owner.coverage, &range))
                    .is_some()
            }) {
                continue;
            }
            if relevant
                .iter()
                .all(|owner| !owner.ready.has_audio(range.clone()))
            {
                source.silence(index).map_err(|error| error.to_string())?;
                continue;
            }
            let mut samples = vec![0.0; frames * LIVE_CHANNELS];
            for owner in relevant {
                owner.ready.mix_into(&range, &mut samples, stereo);
            }
            source
                .publish(index, samples.into())
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
