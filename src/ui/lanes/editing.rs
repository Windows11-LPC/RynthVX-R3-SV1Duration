use crate::{app::App, model::Parameter};

pub(super) fn snap_zero(app: &App, value: f64, low: f64, high: f64, height: f32) -> f64 {
    if app.preferences.editor.snap_points_to_zero
        && low <= 0.0
        && high >= 0.0
        && value.abs() <= (high - low) * 5.0 / f64::from(height.max(1.0))
    {
        0.0
    } else {
        value
    }
}

pub(super) fn insert_point(app: &mut App, parameter: &Parameter, time: i64, value: f64) {
    let anchors = if app.preferences.editor.auto_insert_anchor_points {
        app.editor
            .notes()
            .iter()
            .find(|note| note.onset <= time && time <= note.onset.saturating_add(note.duration))
            .map(|note| (note.onset, note.onset.saturating_add(note.duration)))
    } else {
        None
    };
    let Some(group) = app.editor.group_mut() else {
        return;
    };
    let curve = group.automation_mut(parameter);
    if let Some((left, right)) = anchors {
        for boundary in [left, right] {
            if boundary != time && !curve.points.iter().any(|point| point.0 == boundary) {
                curve.insert(
                    boundary,
                    f64::from(curve.sample(boundary, parameter.default_value() as f32)),
                );
            }
        }
    }
    curve.insert(time, value);
}
