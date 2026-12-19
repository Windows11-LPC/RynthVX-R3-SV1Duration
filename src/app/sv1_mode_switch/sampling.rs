use crate::{
    app::App,
    synthesis::plan::{GlobalBlick, OwnerId},
};
use std::{collections::BTreeMap, sync::Arc};

pub(super) struct Sample {
    pub position: i64,
    pub midi: f64,
    seconds: f64,
    region: usize,
}

pub(super) struct PitchSamples {
    values: Vec<Sample>,
}

impl PitchSamples {
    pub(super) fn at(&self, position: i64) -> Option<f64> {
        let right = self
            .values
            .partition_point(|sample| sample.position < position);
        if let Some(sample) = self
            .values
            .get(right)
            .filter(|sample| sample.position == position)
        {
            return Some(sample.midi);
        }
        let left = self.values.get(right.checked_sub(1)?)?;
        let right = self.values.get(right)?;
        if right.region != left.region || right.seconds - left.seconds > 0.03 {
            return None;
        }
        let fraction = (i128::from(position) - i128::from(left.position)) as f64
            / (i128::from(right.position) - i128::from(left.position)) as f64;
        Some(left.midi + (right.midi - left.midi) * fraction)
    }

    pub(super) fn segments(&self) -> impl Iterator<Item = &[Sample]> {
        self.values.chunk_by(|left, right| {
            left.region == right.region && right.seconds - left.seconds <= 0.03
        })
    }
}

/// Consume only current pitch snapshots. Stale visuals deliberately stay
/// visible in the editor during synthesis, but must never be baked into a song.
pub(super) fn capture(app: &App, ranges: &[(i64, i64)]) -> Result<Option<PitchSamples>, String> {
    let reference = app
        .editor
        .active_ref()
        .ok_or("No active group for pitch conversion")?;
    let group = app
        .editor
        .group()
        .ok_or("No active group for pitch conversion")?;
    let owner = OwnerId::new(reference.id);
    let Some(selection) = app.voice_selection() else {
        return if app.synthesis.library.is_scanning() {
            Ok(None)
        } else {
            Err("No voice for pitch conversion".into())
        };
    };
    if let Some(error) = app.synthesis.voice_error(&selection) {
        return Err(error.into());
    }
    if app.synthesis.needs_context_import(&selection) {
        return Err("Import this voice's model context before preserving pitch".into());
    }
    if let Some((_, error)) = app
        .synthesis
        .failures
        .iter()
        .find(|(id, _)| id.0 == owner.0)
    {
        return Err(error.clone());
    }
    let requests: Vec<_> = app
        .synthesis
        .planner
        .plan()
        .requests
        .iter()
        .filter(|(id, _)| id.0 == owner.0)
        .collect();
    if requests.is_empty() {
        return Ok(None);
    }
    let timelines: Vec<_> = app.synthesis.visuals(owner).collect();
    let pieces: Vec<_> = timelines
        .iter()
        .flat_map(|timeline| timeline.pieces())
        .collect();
    for (_, request) in &requests {
        if !request.input.matches_project(
            &app.editor.project,
            app.editor.current_track(),
            reference,
            group,
        ) {
            return Ok(None);
        }
        let bounds = request.input.publication_range();
        for &(left, right) in ranges {
            let mut cursor = left
                .saturating_add(reference.blick_offset)
                .max(bounds.start);
            let end = right.saturating_add(reference.blick_offset).min(bounds.end);
            for piece in pieces.iter().filter(|piece| {
                Arc::ptr_eq(&piece.snapshot.input, &request.input)
                    || *piece.snapshot.input == *request.input
            }) {
                if piece.range.end <= cursor {
                    continue;
                }
                if piece.range.start > cursor {
                    break;
                }
                cursor = cursor.max(piece.range.end);
                if cursor >= end {
                    break;
                }
            }
            if cursor < end {
                return Ok(None);
            }
        }
    }
    let mut samples = BTreeMap::new();
    for piece in pieces {
        let input = &piece.snapshot.input;
        if !requests
            .iter()
            .any(|(_, request)| Arc::ptr_eq(&request.input, input) || *request.input == **input)
        {
            continue;
        }
        let track = &piece.snapshot.data.pitch;
        if !track.start_seconds.is_finite()
            || !track.frame_seconds.is_finite()
            || track.frame_seconds <= 0.0
        {
            return Err("Invalid pitch clock during note mode conversion".into());
        }
        // Streamed pieces share a full phrase pitch track. Sample only this
        // piece's clock interval, rather than rescanning the song per PCM block.
        let frame_at = |position| {
            ((input.tempo.seconds_at(GlobalBlick(position)) - track.start_seconds)
                / track.frame_seconds)
                .ceil()
                .clamp(0.0, track.values.len() as f64) as usize
        };
        let first = frame_at(piece.range.start);
        let end = frame_at(piece.range.end);
        for segment in &track.segments {
            for index in first.max(segment.start)..end.min(segment.end) {
                let Some(&midi) = track.values.get(index) else {
                    return Err("Invalid pitch range during note mode conversion".into());
                };
                let seconds = track.start_seconds + index as f64 * track.frame_seconds;
                let global = input.tempo.position_at(seconds).0;
                let Some(position) = global.checked_sub(reference.blick_offset) else {
                    continue;
                };
                if midi.is_finite()
                    && piece.range.contains(&global)
                    && let Some(region) = ranges
                        .iter()
                        .position(|&(left, right)| position >= left && position <= right)
                {
                    samples.insert(
                        position,
                        Sample {
                            position,
                            seconds,
                            region,
                            midi: f64::from(midi),
                        },
                    );
                }
            }
        }
        if piece.snapshot.data.phonemes.0.iter().any(|phone| {
            phone.error.is_some()
                && ranges.iter().any(|&(left, right)| {
                    let start = input
                        .tempo
                        .seconds_at(GlobalBlick(left.saturating_add(reference.blick_offset)));
                    let end = input
                        .tempo
                        .seconds_at(GlobalBlick(right.saturating_add(reference.blick_offset)));
                    phone.start_seconds < end && phone.end_seconds > start
                })
        }) {
            return Err("Cannot preserve pitch for a note that failed synthesis".into());
        }
    }
    Ok(Some(PitchSamples {
        values: samples.into_values().collect(),
    }))
}
