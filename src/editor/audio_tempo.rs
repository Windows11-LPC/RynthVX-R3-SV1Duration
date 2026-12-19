use super::Editor;
use crate::model::EntityId;
use rynthvx::audio_analysis::TempoAnalysis;

impl Editor {
    pub fn apply_audio_tempo(
        &mut self,
        values: &[(EntityId, TempoAnalysis)],
    ) -> Result<(), String> {
        if self.is_editing() {
            return Err("The editor has unfinished edits".into());
        }
        for (id, value) in values {
            let track = self
                .project
                .tracks
                .iter()
                .find(|t| t.id == *id)
                .ok_or("Audio track no longer exists")?;
            let clip = track.audio_clip().ok_or("Audio clip no longer exists")?;
            if !value.bpm.is_finite()
                || value.bpm <= 0.
                || value
                    .alternative_bpms
                    .iter()
                    .any(|v| !v.is_finite() || *v <= 0.)
                || value
                    .beat_locations
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0. || *v > clip.duration_seconds)
                || value.beat_locations.windows(2).any(|v| v[0] >= v[1])
            {
                return Err("Invalid detected audio tempo".into());
            }
        }
        if values.is_empty() {
            return Ok(());
        }
        self.begin("Detect Tempo");
        for (id, value) in values {
            let track = self
                .project
                .tracks
                .iter_mut()
                .find(|t| t.id == *id)
                .unwrap();
            let clip = track
                .instrumental
                .as_mut()
                .and_then(|track| track.clip.as_mut())
                .unwrap();
            clip.bpm = value.bpm;
            clip.alternative_bpms = value.alternative_bpms.clone();
            clip.beat_locations = value.beat_locations.clone();
        }
        self.finish();
        Ok(())
    }
}
