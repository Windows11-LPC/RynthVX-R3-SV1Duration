use super::{VisualFlash, VisualPatch, VisualPiece, VisualSnapshot, intersection, matching_input};
use crate::synthesis::{plan::OwnerInput, rendered::RenderVisuals};
use std::{ops::Range, sync::Arc, time::Instant};

#[derive(Clone, Debug, Default)]
pub struct VisualTimeline {
    input: Option<Arc<OwnerInput>>,
    bounds: Range<i64>,
    pieces: Vec<VisualPiece>,
    flashes: Vec<VisualFlash>,
    ready_ranges: Vec<Range<i64>>,
    completed: Option<Arc<RenderVisuals>>,
}

impl VisualTimeline {
    pub fn begin(&mut self, input: Arc<OwnerInput>) {
        if self
            .input
            .as_ref()
            .is_some_and(|old| matching_input(old, &input))
        {
            return;
        }
        let bounds = input.publication_range();
        self.pieces.retain_mut(|piece| {
            if let Some(range) = intersection(&piece.range, &bounds) {
                piece.range = range;
                true
            } else {
                false
            }
        });
        self.flashes.clear();
        self.ready_ranges.clear();
        self.completed = None;
        self.bounds = bounds;
        self.input = Some(input);
    }

    pub fn apply(&mut self, patch: VisualPatch, now: Instant) {
        if !self.accepts(&patch.input) {
            return;
        }
        let Some(range) = intersection(&patch.range, &self.bounds) else {
            return;
        };
        let audio_ready = patch.audio_ready;
        self.completed = None;
        let first = self.pieces.partition_point(|piece| piece.range.end <= range.start);
        let end = self.pieces.partition_point(|piece| piece.range.start < range.end);
        let covered = &self.pieces[first..end];
        let left = covered.first().filter(|piece| piece.range.start < range.start).map(|piece| VisualPiece {
            range: piece.range.start..range.start,
            snapshot: piece.snapshot.clone(),
        });
        let right = covered.last().filter(|piece| range.end < piece.range.end).map(|piece| VisualPiece {
            range: range.end..piece.range.end,
            snapshot: piece.snapshot.clone(),
        });
        let has_data = patch.data.is_some();
        let middle = patch.data.map(|data| VisualPiece {
            range: range.clone(),
            snapshot: VisualSnapshot { data, input: patch.input },
        });
        let replacement = [left, middle, right];
        let neighbors = first + replacement.iter().flatten().count();
        self.pieces.splice(first..end, replacement.into_iter().flatten());
        let mut index = first.saturating_sub(1);
        let mut limit = neighbors.min(self.pieces.len().saturating_sub(1));
        while index < limit {
            let previous = &self.pieces[index];
            let next = &self.pieces[index + 1];
            if previous.range.end == next.range.start
                && Arc::ptr_eq(&previous.snapshot.data, &next.snapshot.data)
                && matching_input(&previous.snapshot.input, &next.snapshot.input)
            {
                let end = next.range.end;
                self.pieces[index].range.end = end;
                self.pieces.remove(index + 1);
                limit -= 1;
            } else {
                index += 1;
            }
        }
        if audio_ready {
            self.mark_ready(range.clone());
        }
        if patch.highlight || !has_data {
            self.replace_flashes(&range, now);
        } else {

            self.flashes.retain(|flash| flash.intensity(now) > 0.0);
        }
        if patch.highlight && has_data {
            self.flashes.push(VisualFlash {
                range,
                started: now,
            });
        }
    }

    pub fn complete(&mut self, snapshot: VisualSnapshot) {
        if !self.accepts(&snapshot.input)
            || self
                .completed
                .as_ref()
                .is_some_and(|data| Arc::ptr_eq(data, &snapshot.data))
        {
            return;
        }
        self.completed = Some(snapshot.data.clone());
        self.pieces.clear();
        let range = self.bounds.clone();
        if range.start < range.end {
            self.mark_ready(range.clone());
            self.pieces.push(VisualPiece { range, snapshot });
        }
    }

    pub fn is_complete(&self) -> bool {
        self.completed.is_some()
    }

    /// Returns the sub-ranges of `range` that have not yet reported ready audio.
    pub fn pending_ranges(&self, range: Range<i64>) -> Vec<Range<i64>> {
        if range.start >= range.end {
            return Vec::new();
        }
        let mut missing = Vec::new();
        let mut cursor = range.start;
        for ready in &self.ready_ranges {
            if ready.end <= cursor {
                continue;
            }
            if ready.start >= range.end {
                break;
            }
            if cursor < ready.start {
                missing.push(cursor..ready.start);
            }
            cursor = cursor.max(ready.end);
            if cursor >= range.end {
                break;
            }
        }
        if cursor < range.end {
            missing.push(cursor..range.end);
        }
        missing
    }

    fn mark_ready(&mut self, mut range: Range<i64>) {
        if range.start >= range.end {
            return;
        }
        let first = self.ready_ranges.partition_point(|r| r.end < range.start);
        let end = self.ready_ranges.partition_point(|r| r.start <= range.end);
        if first < end {
            range.start = range.start.min(self.ready_ranges[first].start);
            range.end = range.end.max(self.ready_ranges[end - 1].end);
        }
        self.ready_ranges.splice(first..end, [range]);
    }

    pub fn pieces(&self) -> &[VisualPiece] {
        &self.pieces
    }

    pub fn intensity(&self, position: i64, now: Instant) -> f32 {
        self.flashes
            .iter()
            .filter(|flash| flash.range.contains(&position))
            .map(|flash| flash.intensity(now))
            .fold(0.0, f32::max)
    }

    pub fn animating(&self, now: Instant) -> bool {
        self.flashes.iter().any(|flash| flash.intensity(now) > 0.0)
    }

    pub fn animating_in(&self, range: Range<i64>, now: Instant) -> bool {
        self.flashes
            .iter()
            .any(|flash| intersection(&flash.range, &range).is_some() && flash.intensity(now) > 0.0)
    }

    fn accepts(&mut self, input: &Arc<OwnerInput>) -> bool {
        if self.input.is_none() {
            self.begin(input.clone());
        }
        self.input
            .as_ref()
            .is_some_and(|current| matching_input(current, input))
    }

    fn replace_flashes(&mut self, range: &Range<i64>, now: Instant) {
        let mut flashes = Vec::with_capacity(self.flashes.len() + 1);
        for flash in self.flashes.drain(..) {
            if flash.intensity(now) == 0.0 {
                continue;
            }
            if intersection(&flash.range, range).is_none() {
                flashes.push(flash);
                continue;
            }
            if flash.range.start < range.start {
                flashes.push(VisualFlash {
                    range: flash.range.start..range.start,
                    started: flash.started,
                });
            }
            if range.end < flash.range.end {
                flashes.push(VisualFlash {
                    range: range.end..flash.range.end,
                    started: flash.started,
                });
            }
        }
        self.flashes = flashes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Note, Project, QUARTER},
        synthesis::rendered::{PhonemeTrack, PitchTrack, RenderVisuals, Waveform},
    };

    fn test_input(lyrics: &str) -> Arc<OwnerInput> {
        let mut project = Project::default();
        let track = &mut project.tracks[0];
        let mut note = Note::new(0, 4 * QUARTER, 60);
        note.lyrics = lyrics.into();
        track.main_group.notes.push(note);
        let mut planner = crate::synthesis::plan::Planner::default();
        let plan = planner.update(&project, 1, |_| None);
        Arc::clone(&plan.requests.values().next().unwrap().input)
    }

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
    fn pending_ranges_tracks_partial_audio_and_ignores_pitch_only_patches() {
        let input = test_input("la");
        let now = Instant::now();
        let mut timeline = VisualTimeline::default();
        timeline.begin(Arc::clone(&input));

        // Pitch-only disk cache hit must not clear the pending range.
        timeline.apply(
            VisualPatch {
                input: Arc::clone(&input),
                range: 0..4 * QUARTER,
                data: Some(dummy_visuals()),
                highlight: false,
                audio_ready: false,
            },
            now,
        );
        assert_eq!(timeline.pending_ranges(0..4 * QUARTER), vec![0..4 * QUARTER]);

        // Streamed audio chunk in the middle/prefix clears only rendered portion.
        timeline.apply(
            VisualPatch {
                input: Arc::clone(&input),
                range: 0..QUARTER,
                data: Some(dummy_visuals()),
                highlight: true,
                audio_ready: true,
            },
            now,
        );
        assert_eq!(timeline.pending_ranges(0..4 * QUARTER), vec![QUARTER..4 * QUARTER]);

        // Out-of-order demand chunk near playhead splits remaining pending spans.
        timeline.apply(
            VisualPatch {
                input: Arc::clone(&input),
                range: 2 * QUARTER..3 * QUARTER,
                data: Some(dummy_visuals()),
                highlight: true,
                audio_ready: true,
            },
            now,
        );
        assert_eq!(
            timeline.pending_ranges(0..4 * QUARTER),
            vec![QUARTER..2 * QUARTER, 3 * QUARTER..4 * QUARTER]
        );

        // Completion clears everything, and editing resets ready ranges.
        timeline.complete(VisualSnapshot {
            data: dummy_visuals(),
            input: Arc::clone(&input),
        });
        assert!(timeline.is_complete());
        assert!(timeline.pending_ranges(0..4 * QUARTER).is_empty());

        let edited = test_input("ba");
        timeline.begin(edited);
        assert!(!timeline.is_complete());
        assert_eq!(timeline.pending_ranges(0..4 * QUARTER), vec![0..4 * QUARTER]);
    }
}
