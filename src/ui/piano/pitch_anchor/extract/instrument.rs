use super::{Bounds, SAMPLE_BATCH, Sample, emit, exclusion};
use crate::{
    app::App,
    model::{GroupRef, PitchPoint, QUARTER},
};

pub(super) fn extract(app: &App, reference: &GroupRef, bounds: Bounds) -> Vec<PitchPoint> {
    if app.editor.active_ref() != Some(reference) {
        return Vec::new();
    }
    let Some(output) = app
        .synthesis
        .instruments
        .outputs
        .get(&reference.id)
        .filter(|output| output.track == app.editor.track)
    else {
        return Vec::new();
    };
    let exclusions: Vec<_> = super::super::controls(app)
        .iter()
        .filter_map(exclusion)
        .collect();
    let transpose = f64::from(reference.pitch_offset)
        + crate::synthesis::instruments::tuning_transposition(reference).unwrap_or(0.0);
    let mut result = Vec::new();
    let players = crate::synthesis::instruments::players(reference).unwrap_or(1);
    let read_begin = bounds
        .time
        .0
        .saturating_sub(QUARTER)
        .saturating_add(reference.blick_offset)
        .max(reference.blick_absolute_begin);
    let read_end = bounds
        .time
        .1
        .saturating_add(QUARTER)
        .saturating_add(reference.blick_offset)
        .min(reference.visible_end());
    for voice in 0..output.pitch_notes.len() / players {
        let mut samples = Vec::new();
        for frame in 0..output.member_pitch.iter().map(Vec::len).max().unwrap_or(0) {
            let seconds = output.origin + frame as f64 / 200.0;
            let position = app.editor.project.time.position_at(seconds);
            if position < read_begin || position >= read_end {
                continue;
            }
            let sample = crate::synthesis::instruments::pitch::frame(
                &output.pitch_notes,
                &output.member_pitch,
                players,
                voice,
                frame,
            );
            let Some(sample) = sample else {
                emit(&mut samples, bounds, &exclusions, &mut result);
                continue;
            };
            let sample = Sample {
                time: position - reference.blick_offset,
                pitch: f64::from(sample.center) - transpose,
            };
            if samples
                .last()
                .is_some_and(|last: &Sample| last.time >= sample.time)
            {
                continue;
            }
            samples.push(sample);
            if samples.len() == SAMPLE_BATCH {
                emit(&mut samples, bounds, &exclusions, &mut result);
                samples.push(sample);
            }
        }
        emit(&mut samples, bounds, &exclusions, &mut result);
    }
    result.sort_by(|left, right| {
        left.pos
            .cmp(&right.pos)
            .then(left.pitch.total_cmp(&right.pitch))
    });
    result.dedup_by(|right, left| right.pos == left.pos && right.pitch == left.pitch);
    result
}
