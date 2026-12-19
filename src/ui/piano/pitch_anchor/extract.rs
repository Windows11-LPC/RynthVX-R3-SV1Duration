mod instrument;

use crate::{
    app::App,
    model::{GroupRef, PitchControl, PitchPoint, QUARTER},
    synthesis::{
        plan::{GlobalBlick, OwnerId},
        rendered::VisualPiece,
    },
};

const VERTICAL_TOLERANCE: f64 = 0.2;
const HORIZONTAL_TOLERANCE: i64 = QUARTER / 32;
const COMPARISON_STEP: i64 = QUARTER / 512;
const EXCLUSION_TIME: i64 = QUARTER / 16;

const SAMPLE_BATCH: usize = 8192;
const MAX_DEPTH: usize = 24;

#[derive(Clone, Copy)]
struct Sample {
    time: i64,
    pitch: f64,
}

#[derive(Clone, Copy)]
struct Bounds {
    time: (i64, i64),
    pitch: (f64, f64),
}

impl Bounds {
    fn contains(self, point: Sample) -> bool {
        point.time >= self.time.0
            && point.time <= self.time.1
            && point.pitch >= self.pitch.0
            && point.pitch <= self.pitch.1
    }
}

pub(super) fn extract(
    app: &App,
    reference: &GroupRef,
    time: (i64, i64),
    pitch: (f64, f64),
) -> Vec<PitchPoint> {
    let mut result = Vec::new();
    if time.0 > time.1 || !pitch.0.is_finite() || !pitch.1.is_finite() || pitch.0 > pitch.1 {
        return result;
    }
    if app.editor.current_track().is_instrument() {
        return instrument::extract(app, reference, Bounds { time, pitch });
    }
    let owner = OwnerId::new(reference.id);
    let Some(group) = app.editor.project.group(&reference.group_id) else {
        return result;
    };
    if app.editor.active_ref() != Some(reference) {
        return result;
    }
    let (Some(left), Some(right)) = (
        time.0.checked_add(reference.blick_offset),
        time.1.checked_add(reference.blick_offset),
    ) else {
        return result;
    };

    let read_time = (
        left.saturating_sub(QUARTER)
            .max(reference.blick_absolute_begin),
        right.saturating_add(QUARTER).min(reference.visible_end()),
    );
    let bounds = Bounds { time, pitch };
    let exclusions: Vec<_> = super::controls(app).iter().filter_map(exclusion).collect();
    for piece in app.synthesis.visuals(owner).flat_map(|v|v.pieces()) {

        if !app.synthesis.planner.plan().requests.iter().any(|(id,request)|
            id.0==owner.0 && *piece.snapshot.input==*request.input
                && request.input.matches_project(&app.editor.project,app.editor.current_track(),reference,group)) {
            continue;
        }
        let interval = (
            read_time.0.max(piece.range.start),
            read_time.1.min(piece.range.end),
        );
        if interval.0 >= interval.1 {
            continue;
        }
        collect(piece, interval, bounds, &exclusions, &mut result);
    }
    result.sort_unstable_by_key(|point| point.pos);
    result.dedup_by(|right, left| right.pos == left.pos);
    result
}

/// Samples rendered pitch deviation in cents (`(rendered_midi - note_base_midi) * 100.0`)
/// over each selected note in the active group for `Trace Pitch into Control Points`.
pub fn sample_pitch_deviation_segments(
    app: &App,
    reference: &GroupRef,
) -> Vec<Vec<(i64, f64)>> {
    let Some(group) = app.editor.project.group(&reference.group_id) else {
        return Vec::new();
    };
    if app.editor.active_ref() != Some(reference) || app.editor.selected.is_empty() {
        return Vec::new();
    }
    let owner = OwnerId::new(reference.id);
    let mut selected_notes: Vec<_> = group
        .notes
        .iter()
        .filter(|n| !n.muted() && app.editor.selected.contains(&n.id) && reference.note_range(n).is_some())
        .collect();
    selected_notes.sort_by_key(|n| (n.onset, n.id));
    if selected_notes.is_empty() {
        return Vec::new();
    }
    if app.editor.current_track().is_instrument() {
        let Some(output) = app
            .synthesis
            .instruments
            .outputs
            .get(&reference.id)
            .filter(|output| output.track == app.editor.track)
        else {
            return Vec::new();
        };
        let players = crate::synthesis::instruments::players(reference).unwrap_or(1);
        let tuning = crate::synthesis::instruments::tuning_transposition(reference).unwrap_or(0.0);
        return sample_instrument_pitch_deviation_segments(
            output,
            reference,
            &app.editor.project.time,
            &selected_notes,
            players,
            tuning,
        );
    }

    let pieces: Vec<_> = app
        .synthesis
        .visuals(owner)
        .flat_map(|v| v.pieces())
        .filter(|piece| {
            app.synthesis.planner.plan().requests.iter().any(|(id, request)| {
                id.0 == owner.0
                    && *piece.snapshot.input == *request.input
                    && request.input.matches_project(
                        &app.editor.project,
                        app.editor.current_track(),
                        reference,
                        group,
                    )
            })
        })
        .collect();
    if pieces.is_empty() {
        return Vec::new();
    }

    let mut segments = Vec::new();
    for note in selected_notes {
        let local_start = note.onset;
        let local_end = note.onset.saturating_add(note.duration);
        let global_start = reference.blick_offset.saturating_add(local_start);
        let global_end = reference.blick_offset.saturating_add(local_end);
        let detune = note.extra.get("detune").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let base_midi = f64::from(note.pitch + reference.pitch_offset) + detune / 100.0;
        let mut pts = Vec::new();

        for piece in &pieces {
            let interval = (
                global_start.max(piece.range.start),
                global_end.min(piece.range.end),
            );
            if interval.0 >= interval.1 {
                continue;
            }
            let input = &piece.snapshot.input;
            let track = &piece.snapshot.data.pitch;
            if !track.start_seconds.is_finite()
                || !track.frame_seconds.is_finite()
                || track.frame_seconds <= 0.0
            {
                continue;
            }
            let frame_at = |position| {
                ((input.tempo.seconds_at(GlobalBlick(position)) - track.start_seconds)
                    / track.frame_seconds)
                    .ceil()
                    .max(0.0) as usize
            };
            let from = frame_at(interval.0).saturating_sub(1);
            let to = frame_at(interval.1).saturating_add(1).min(track.values.len());
            for segment in &track.segments {
                for index in from.max(segment.start)..to.min(segment.end) {
                    let seconds = track.start_seconds + index as f64 * track.frame_seconds;
                    let position = input.tempo.position_at(seconds).0;
                    if position < interval.0 || position > interval.1 {
                        continue;
                    }
                    let midi = f64::from(track.values[index]);
                    if !midi.is_finite() {
                        continue;
                    }
                    let Some(local_time) = position.checked_sub(reference.blick_offset) else {
                        continue;
                    };
                    if pts.last().is_some_and(|&(t, _)| t >= local_time) {
                        continue;
                    }
                    pts.push((local_time, (midi - base_midi) * 100.0));
                }
            }
        }
        if pts.len() >= 2 {
            segments.push(pts);
        }
    }
    segments
}

fn exclusion(control: &PitchControl) -> Option<Bounds> {
    let (time, pitch) = match control {
        PitchControl::Point(point) if point.valid() => {
            ((point.pos, point.pos), (point.pitch, point.pitch))
        }
        PitchControl::Curve(curve) if curve.valid() => {
            let range = curve.range()?;
            let pitches = curve.absolute_points().fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(low, high), (_, pitch)| (low.min(pitch), high.max(pitch)),
            );
            (range, pitches)
        }
        _ => return None,
    };
    Some(Bounds {
        time: (
            time.0.saturating_sub(EXCLUSION_TIME),
            time.1.saturating_add(EXCLUSION_TIME),
        ),
        pitch: (pitch.0 - 0.25, pitch.1 + 0.25),
    })
}

fn collect(
    piece: &VisualPiece,
    interval: (i64, i64),
    bounds: Bounds,
    exclusions: &[Bounds],
    output: &mut Vec<PitchPoint>,
) {
    let input = &piece.snapshot.input;
    let track = &piece.snapshot.data.pitch;
    if !track.start_seconds.is_finite()
        || !track.frame_seconds.is_finite()
        || track.frame_seconds <= 0.0
    {
        return;
    }
    let frame_at = |position| {
        ((input.tempo.seconds_at(GlobalBlick(position)) - track.start_seconds)
            / track.frame_seconds)
            .ceil()
            .max(0.0) as usize
    };
    let from = frame_at(interval.0).saturating_sub(1);
    let to = frame_at(interval.1)
        .saturating_add(1)
        .min(track.values.len());
    let mut samples = Vec::with_capacity(SAMPLE_BATCH.min(to.saturating_sub(from)));
    for segment in &track.segments {

        for index in from.max(segment.start)..to.min(segment.end) {
            let seconds = track.start_seconds + index as f64 * track.frame_seconds;
            let position = input.tempo.position_at(seconds).0;
            if position < interval.0 || position >= interval.1 {
                continue;
            }
            let pitch = f64::from(track.values[index]) - f64::from(input.pitch_offset);
            let Some(time) = position.checked_sub(input.content_offset.0) else {
                emit(&mut samples, bounds, exclusions, output);
                continue;
            };
            if !pitch.is_finite() {
                emit(&mut samples, bounds, exclusions, output);
                continue;
            }
            if samples.last().is_some_and(|last| time <= last.time) {
                continue;
            }
            samples.push(Sample { time, pitch });
            if samples.len() == SAMPLE_BATCH {
                let last = *samples.last().expect("nonempty sample batch");
                emit(&mut samples, bounds, exclusions, output);
                samples.push(last);
            }
        }
        emit(&mut samples, bounds, exclusions, output);
    }
}

fn emit(
    samples: &mut Vec<Sample>,
    bounds: Bounds,
    exclusions: &[Bounds],
    output: &mut Vec<PitchPoint>,
) {
    if samples.is_empty() {
        return;
    }
    let mut keep = vec![false; samples.len()];
    keep[0] = true;
    keep[samples.len() - 1] = true;
    let mut pending = vec![(0, samples.len() - 1, 0)];
    while let Some((first, last, depth)) = pending.pop() {
        if first + 1 >= last {
            continue;
        }
        let mut worst = None;
        let mut error = VERTICAL_TOLERANCE;
        for index in first + 1..last {
            let residual = residual(samples[first], samples[last], samples[index]);
            if residual > error {
                worst = Some(index);
                error = residual;
            }
        }
        if let Some(index) = worst {
            if depth == MAX_DEPTH {

                keep[first + 1..last].fill(true);
            } else {
                keep[index] = true;
                pending.push((index, last, depth + 1));
                pending.push((first, index, depth + 1));
            }
        }
    }
    for (sample, keep) in samples.iter().zip(keep) {
        if keep
            && bounds.contains(*sample)
            && !exclusions.iter().any(|excluded| excluded.contains(*sample))
        {
            output.push(PitchPoint::new(sample.time, sample.pitch));
        }
    }
    samples.clear();
}

fn residual(left: Sample, right: Sample, point: Sample) -> f64 {
    let span = (i128::from(right.time) - i128::from(left.time)) as f64;
    let point_time = (i128::from(point.time) - i128::from(left.time)) as f64;
    let slope = (right.pitch - left.pitch) / span;
    let at_point = left.pitch + slope * point_time;
    if slope.abs() < f64::EPSILON {
        return (at_point - point.pitch).abs();
    }
    let step_pitch = slope * COMPARISON_STEP as f64;
    let limit = (HORIZONTAL_TOLERANCE / COMPARISON_STEP) as f64;
    let offset = ((point.pitch - at_point) / step_pitch)
        .round()
        .clamp(-limit, limit);

    let time = (point_time + offset * COMPARISON_STEP as f64).clamp(0.0, span);
    (left.pitch + slope * time - point.pitch).abs()
}

fn sample_instrument_pitch_deviation_segments(
    output: &crate::synthesis::instruments::Output,
    reference: &GroupRef,
    time_axis: &crate::model::TimeAxis,
    selected_notes: &[&crate::model::Note],
    players: usize,
    tuning: f64,
) -> Vec<Vec<(i64, f64)>> {
    let voices = output.pitch_notes.len() / players.max(1);
    if voices == 0 {
        return Vec::new();
    }
    let total_frames = output.member_pitch.iter().map(Vec::len).max().unwrap_or(0);
    let mut segments = Vec::new();
    for note in selected_notes {
        let global_start = reference.blick_offset.saturating_add(note.onset);
        let global_end = global_start.saturating_add(note.duration);
        let detune = note.extra.get("detune").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let base_midi = f64::from(note.pitch + reference.pitch_offset) + detune / 100.0;
        let first = ((time_axis.seconds_at(global_start) - output.origin) * 200.0)
            .floor()
            .max(0.0) as usize;
        let end = (((time_axis.seconds_at(global_end) - output.origin) * 200.0)
            .ceil()
            .max(0.0) as usize)
            .min(total_frames);
        if first >= end {
            continue;
        }
        let voice = (0..voices)
            .filter_map(|voice| {
                output
                    .pitch_notes
                    .get(voice * players)
                    .and_then(|notes| {
                        notes
                            .iter()
                            .filter_map(|dn| {
                                let dn_end = dn.start.saturating_add(dn.length);
                                let overlap = end.min(dn_end).saturating_sub(first.max(dn.start));
                                (overlap > 0).then(|| {
                                    (
                                        overlap,
                                        (f64::from(dn.compiled) - (base_midi + tuning)).abs(),
                                    )
                                })
                            })
                            .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)))
                    })
                    .map(|score| (voice, score))
            })
            .max_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| b.1.1.total_cmp(&a.1.1)))
            .map(|(voice, _)| voice)
            .unwrap_or(0);
        let mut pts = Vec::new();
        for frame in first..end {
            let Some(sample) = crate::synthesis::instruments::pitch::frame(
                &output.pitch_notes,
                &output.member_pitch,
                players,
                voice,
                frame,
            ) else {
                continue;
            };
            let seconds = output.origin + frame as f64 / 200.0;
            let position = time_axis.position_at(seconds);
            if position < global_start || position > global_end {
                continue;
            }
            let Some(local_time) = position.checked_sub(reference.blick_offset) else {
                continue;
            };
            if pts.last().is_some_and(|&(t, _)| t >= local_time) {
                continue;
            }
            pts.push((
                local_time,
                (f64::from(sample.center) - tuning - base_midi) * 100.0,
            ));
        }
        if pts.len() >= 2 {
            segments.push(pts);
        }
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Group, Note, QUARTER, TimeAxis},
        synthesis::instruments::{Output, pitch::DisplayNote},
    };

    #[test]
    fn instrument_trace_samples_matching_polyphonic_voice_and_subtracts_tuning() {
        let group = Group::new("g");
        let mut reference = GroupRef::new(&group, QUARTER * 4);
        reference.blick_offset = QUARTER;
        let time_axis = TimeAxis::default(); // 120 BPM => 0.5 s per QUARTER
        let note_low = Note::new(0, QUARTER, 60);
        let note_high = Note::new(0, QUARTER, 72);
        // Both notes start at 0.5 s = frame 100 for length 100 frames (0.5 s)
        let output = Output {
            track: 1,
            origin: 0.0,
            pitch: Vec::new(),
            member_pitch: vec![vec![61.0; 250], vec![73.5; 250]],
            pitch_notes: vec![
                vec![DisplayNote {
                    start: 100,
                    length: 100,
                    compiled: 61.0,
                    restored: 61.0,
                }],
                vec![DisplayNote {
                    start: 100,
                    length: 100,
                    compiled: 73.0,
                    restored: 73.0,
                }],
            ],
            controls: Default::default(),
            source: Default::default(),
        };
        let segments = sample_instrument_pitch_deviation_segments(
            &output,
            &reference,
            &time_axis,
            &[&note_high],
            1,
            1.0, // +1 semitone tuning transposition
        );
        assert_eq!(segments.len(), 1);
        assert!(segments[0].len() > 10);
        // 73.5 MIDI - 1.0 tuning - 72.0 base = +0.5 semitone = +50 cents (within pitch::frame weight eps)
        assert!((segments[0][0].1 - 50.0).abs() < 0.2);
        let _ = note_low;
    }
}
