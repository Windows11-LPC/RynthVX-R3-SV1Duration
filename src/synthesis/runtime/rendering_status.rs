use super::Runtime;
use crate::synthesis::{
    audio::live::{LIVE_BLOCK_FRAMES, LIVE_SAMPLE_RATE},
    plan::GlobalBlick,
};
use std::ops::Range;

impl Runtime {
    pub fn rendering_ranges(&self, track: u64, reference: u64, visible: Range<f64>) -> Vec<Range<f64>> {
        let mut ranges = Vec::new();
        let mut include = |start: f64, end: f64| {
            let clamped_start = start.max(visible.start);
            let clamped_end = end.min(visible.end);
            if clamped_end - clamped_start > 1.0 / 48_000.0 {
                ranges.push(clamped_start..clamped_end);
            }
        };
        if let Some(output) = self.instruments.mixer.tracks.get(&track) {
            if !output.effect_update() && let Some(pending) = &output.pending {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            } else if !self.instruments.is_scanning()
                && let Some(pending) = self.instruments.pending.get(&reference)
            {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            }
        } else if let Some(pending) = self.instruments.pending.get(&reference) {
            if self.instruments.is_scanning() {
                include(0.0, f64::INFINITY);
            } else {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            }
        } else {
            let morph_pending = self.morph_pending_range(track);
            let morph_enabled = self.morph_enabled(track) && self.morph_error(track).is_none();
            for (owner, request) in &self.planner.plan().requests {
                if owner.0 != reference || self.binding_errors.contains_key(&owner.reference()) {
                    continue;
                }
                let rate = f64::from(request.coverage.sample_rate);
                let owner_start = request.coverage.sample_start.0 as f64 / rate;
                let owner_end = request.coverage.sample_end.0 as f64 / rate;
                let start = owner_start.max(visible.start);
                let end = owner_end.min(visible.end);
                if start >= end {
                    continue;
                }
                let voice = self.routes.get(&owner.reference()).and_then(|key| self.voices.get(key));
                if voice.is_none() && !self.pending_voices.contains(&owner.reference()) {
                    continue;
                }
                if voice.is_some_and(|voice| voice.error.is_some()
                    || voice.failures.iter().any(|(failed, _)| failed == owner))
                {
                    continue;
                }
                let owner_complete = voice
                    .is_some_and(|voice| voice.owners.iter().any(|published| published.owner == *owner));

                let live = voice.and_then(|voice| voice.live.as_ref()).and_then(|tracks| tracks.get(&track));
                // Ready audio takes precedence over delayed visual updates.
                if !owner_complete && let Some(live) = live {
                    let first = (start.max(0.0) * f64::from(LIVE_SAMPLE_RATE)) as usize / LIVE_BLOCK_FRAMES;
                    let last = ((end.max(0.0) * f64::from(LIVE_SAMPLE_RATE)).ceil() as usize)
                        .div_ceil(LIVE_BLOCK_FRAMES).min(live.block_count());
                    for block in first..last {
                        if live.block_seq(block) == Some(0) {
                            include(
                                owner_start.max((block * LIVE_BLOCK_FRAMES) as f64 / f64::from(LIVE_SAMPLE_RATE)),
                                owner_end.min(((block + 1) * LIVE_BLOCK_FRAMES) as f64 / f64::from(LIVE_SAMPLE_RATE)),
                            );
                        }
                    }
                } else if !owner_complete && let Some(visuals) = self.visuals.get(owner) {
                    let start_blick = request.input.tempo.position_at(start).0;
                    let end_blick = request.input.tempo.position_at(end).0;
                    for missing in visuals.pending_ranges(start_blick..end_blick) {
                        let s = request.input.tempo.seconds_at(GlobalBlick(missing.start));
                        let e = request.input.tempo.seconds_at(GlobalBlick(missing.end));
                        include(s.max(owner_start), e.min(owner_end));
                    }
                } else if !owner_complete {
                    include(owner_start, owner_end);
                }

                if morph_enabled && let Some(pending) = &morph_pending {
                    include(
                        (pending.start as f64 / f64::from(LIVE_SAMPLE_RATE)).max(owner_start),
                        (pending.end as f64 / f64::from(LIVE_SAMPLE_RATE)).min(owner_end),
                    );
                }
            }
        }
        ranges.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut merged: Vec<Range<f64>> = Vec::new();
        for range in ranges {
            if let Some(previous) = merged.last_mut()
                && range.start <= previous.end
            {
                previous.end = previous.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        merged
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Note, Project, QUARTER},
        synthesis::rendered::{PhonemeTrack, PitchTrack, RenderVisuals, VisualPatch, Waveform},
    };
    use std::sync::Arc;

    fn dummy_visuals() -> Arc<RenderVisuals> {
        Arc::new(RenderVisuals {
            pitch: PitchTrack {
                start_seconds: 0.0,
                frame_seconds: 0.005,
                values: Arc::from([]),
                segments: Vec::new(),
                rap_controls: Arc::from([]),
                unison_range: None,
            },
            waveform: Waveform::from_pitch_mask(48_000, 0.0, 0.01, 0.005, vec![false]),
            phonemes: PhonemeTrack::from_phones(Arc::from([])),
        })
    }

    #[test]
    fn vocal_loading_highlight_shrinks_partially_without_live_mixer() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 120.0;
        let track_id = project.tracks[0].id;
        let ref_id = project.tracks[0].main_ref.id;
        project.tracks[0].main_group.notes.push(Note::new(0, 8 * QUARTER, 60));

        let mut runtime = Runtime::new(eframe::egui::Context::default());
        runtime.sync_project(&project, 1);
        runtime.pending_voices.insert(crate::synthesis::plan::OwnerId::new(ref_id));
        runtime.sync_visuals();

        let (&owner, request) = runtime.planner.plan().requests.iter().next().unwrap();
        let owner_input = Arc::clone(&request.input);
        let start = request.coverage.sample_start.0 as f64 / f64::from(request.coverage.sample_rate);
        let end = request.coverage.sample_end.0 as f64 / f64::from(request.coverage.sample_rate);
        assert!(end - start >= 4.0);

        // Initially the whole clip is highlighted.
        assert_eq!(
            runtime.rendering_ranges(track_id, ref_id, 0.0..10.0),
            vec![start..end]
        );

        let mid_sec = (start + end) * 0.5;
        let mid_blick = owner_input.tempo.position_at(mid_sec).0;
        let end_blick = owner_input.tempo.position_at(end).0;
        let visuals = dummy_visuals();

        // Pitch-only disk cache hit does not clear the loading highlight yet.
        runtime.patch_visuals(vec![(
            owner,
            VisualPatch {
                input: Arc::clone(&owner_input),
                range: 0..mid_blick,
                data: Some(Arc::clone(&visuals)),
                highlight: false,
                audio_ready: false,
            },
        )]);
        assert_eq!(
            runtime.rendering_ranges(track_id, ref_id, 0.0..10.0),
            vec![start..end]
        );

        // First half renders into VisualTimeline while live mixer is absent.
        runtime.patch_visuals(vec![(
            owner,
            VisualPatch {
                input: Arc::clone(&owner_input),
                range: 0..mid_blick,
                data: Some(Arc::clone(&visuals)),
                highlight: true,
                audio_ready: true,
            },
        )]);

        let partial = runtime.rendering_ranges(track_id, ref_id, 0.0..10.0);
        assert_eq!(partial.len(), 1);
        assert!((partial[0].start - mid_sec).abs() < 1e-4);
        assert!((partial[0].end - end).abs() < 1e-4);

        // Remaining half finishes -> highlight disappears completely.
        runtime.patch_visuals(vec![(
            owner,
            VisualPatch {
                input: owner_input,
                range: mid_blick..end_blick,
                data: Some(visuals),
                highlight: true,
                audio_ready: true,
            },
        )]);
        assert!(runtime.rendering_ranges(track_id, ref_id, 0.0..10.0).is_empty());
        runtime.pending_voices.clear();
        runtime.sync_visuals();
        runtime.sync_effects();
        assert!(runtime.visuals.is_empty());
        assert!(runtime.phonemes.is_empty());
        assert!(!runtime.effects.busy());
        assert!(runtime.rendering_ranges(track_id, ref_id, 0.0..10.0).is_empty());
    }

    #[test]
    fn fx_track_highlight_tracks_synthesis_without_waiting_for_effects() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 120.0;
        let track_id = project.tracks[0].id;
        let ref_id = project.tracks[0].main_ref.id;
        project.tracks[0].mixer.insert(
            "fxParams".into(),
            serde_json::json!({ "reverb": { "enabled": true, "decay": 0.5 } }),
        );
        project.tracks[0].main_group.notes.push(Note::new(0, 8 * QUARTER, 60));

        let mut runtime = Runtime::new(eframe::egui::Context::default());
        runtime.sync_project(&project, 1);
        runtime.pending_voices.insert(crate::synthesis::plan::OwnerId::new(ref_id));
        runtime.sync_visuals();

        let (&owner, request) = runtime.planner.plan().requests.iter().next().unwrap();
        let owner_input = Arc::clone(&request.input);
        let start = request.coverage.sample_start.0 as f64 / f64::from(request.coverage.sample_rate);
        let end = request.coverage.sample_end.0 as f64 / f64::from(request.coverage.sample_rate);
        let mid_sec = (start + end) * 0.5;
        let mid_blick = owner_input.tempo.position_at(mid_sec).0;
        let end_blick = owner_input.tempo.position_at(end).0;
        let visuals = dummy_visuals();

        runtime.patch_visuals(vec![(
            owner,
            VisualPatch {
                input: Arc::clone(&owner_input),
                range: 0..mid_blick,
                data: Some(Arc::clone(&visuals)),
                highlight: true,
                audio_ready: true,
            },
        )]);

        // Finished voice audio clears its highlight even while effects are still processing.
        let partial = runtime.rendering_ranges(track_id, ref_id, 0.0..10.0);
        assert_eq!(partial.len(), 1);
        assert!((partial[0].start - mid_sec).abs() < 1e-4);
        assert!((partial[0].end - end).abs() < 1e-4);

        // Completing the voice removes the highlight without advancing effects.
        runtime.patch_visuals(vec![(
            owner,
            VisualPatch {
                input: owner_input,
                range: mid_blick..end_blick,
                data: Some(visuals),
                highlight: true,
                audio_ready: true,
            },
        )]);
        assert!(runtime.rendering_ranges(track_id, ref_id, 0.0..10.0).is_empty());
        runtime.pending_voices.clear();
        runtime.sync_visuals();
        runtime.sync_effects();
        assert!(runtime.visuals.is_empty());
        assert!(runtime.phonemes.is_empty());
        assert!(!runtime.effects.busy());
        assert!(runtime.rendering_ranges(track_id, ref_id, 0.0..10.0).is_empty());
    }
}
