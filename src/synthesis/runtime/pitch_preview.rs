use super::Runtime;
use crate::{model::Project, synthesis::voice::VoiceFamily};

impl Runtime {
    /// Finish the current pitch prediction before submitting the latest pointer
    /// position. Cancelling it on every mouse frame can starve visual publication.
    pub fn sync_pitch_preview(&mut self, project: &Project, revision: u64) {
        let pending = self.instruments.pitch_preview_pending() || self.last_revision.is_some()
            && self.voices.iter().any(|(key, voice)| {
                voice.pitch_preview
                    && voice.ready
                    && voice.error.is_none()
                    && self
                        .library
                        .entry(key)
                        .is_some_and(|entry| entry.family == Some(VoiceFamily::Sv2))
                    && voice.plan.requests.iter().any(|(owner, request)| {
                        voice
                            .plan
                            .changes
                            .iter()
                            .any(|change| change.owner == *owner && change.new.is_some())
                            && !voice.failures.iter().any(|(failed, _)| failed == owner)
                            && !self.visuals.get(owner).is_some_and(|visuals| {
                                visuals
                                    .pieces()
                                    .iter()
                                    .any(|piece| piece.snapshot.input == request.input)
                            })
                    })
            });
        if !pending {
            self.sync_project_inner(project, revision, true);
        }
    }
}
