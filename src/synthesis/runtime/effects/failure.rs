use super::{Effects, ReadySpans, VoiceProcessor};
use crate::synthesis::plan::OwnerId;

impl Effects {
    pub(super) fn fail_source(&mut self, failed: OwnerId) {
        let ids: Vec<_> = self
            .inputs
            .keys()
            .copied()
            .filter(|id| *id == failed || id.reference() == failed)
            .collect();
        for id in ids {
            let input = self.inputs.get_mut(&id).unwrap();
            if input.failed {
                continue;
            }
            input.failed = true;
            input.ready = ReadySpans::default();
            input.ready.insert_silence(input.spec.range.clone());
            input.completed = None;
            self.restart_tracks_for_source(id);
        }
    }

    pub(super) fn restart_tracks_for_source(&mut self, id: OwnerId) {
        for (&track_id, track) in &mut self.tracks {
            if !track.sources.contains_key(&id) {
                continue;
            }
            if self.job.as_ref().is_some_and(|job| job.track == track_id) {
                self.job = None;
            }
            track.processor = Some(VoiceProcessor::new(&track.configuration));
            track.cursor = track.range.start;
            track.parts.clear();
            track.analysis.clear();
            track.input_dirty = true;
        }
    }
}
