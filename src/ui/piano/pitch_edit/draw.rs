use crate::{
    app::App,
    model::{PitchControl, beats, ticks},
    ui::{
        group_geometry::clip_rect,
        piano::scene::SceneGroup,
        timeline::{beat_at, x_at},
        track_color::TrackColors,
    },
};
use eframe::egui::*;

pub(in crate::ui::piano) fn draw(app: &App, ui: &Ui, canvas: Rect, groups: &[SceneGroup]) {
    if !app.show_pitch {
        return;
    }
    let colors = TrackColors::new(app.editor.current_track());
    for group in groups {
        let reference = &group.reference;
        let Some(model) = app.editor.project.group(&reference.group_id) else {
            continue;
        };
        let clip = clip_rect(reference, canvas, &app.view.piano).intersect(ui.clip_rect());
        if !clip.is_positive() {
            continue;
        }
        let painter = ui.painter().with_clip_rect(clip);
        let left = ticks(beat_at(canvas, &app.view.piano, clip.left()))
            .saturating_sub(reference.blick_offset);
        let right = ticks(beat_at(canvas, &app.view.piano, clip.right()))
            .saturating_sub(reference.blick_offset);
        let point = |time: i64, pitch: f64| {
            pos2(
                x_at(
                    canvas,
                    &app.view.piano,
                    beats(time.saturating_add(reference.blick_offset)),
                ),
                canvas.top()
                    + (app.view.top_pitch + 0.5 - (pitch + reference.pitch_offset as f64) as f32)
                        * app.view.row_height,
            )
        };
        let active = app.editor.reference == Some(reference.id);
        let stroke = Stroke::new(
            1.5,
            if active {
                colors.accent
            } else {
                colors.accent.gamma_multiply(0.5)
            },
        );
        for control in &model.pitch_controls {
            let PitchControl::Curve(curve) = control else {
                continue;
            };
            let Some((start, end)) = curve.range() else {
                continue;
            };
            let start = start.max(left);
            let end = end.min(right);
            if start >= end {
                continue;
            }
            let mut points = Vec::new();
            if let Some(pitch) = curve.sample(start as f64) {
                points.push(point(start, pitch));
            }
            points.extend(
                curve
                    .absolute_points()
                    .filter(|(time, _)| *time > start && *time < end)
                    .map(|(time, pitch)| point(time, pitch)),
            );
            if let Some(pitch) = curve.sample(end as f64) {
                points.push(point(end, pitch));
            }
            if points.len() >= 2 {
                if points.len() > 256 {
                    points = decimate_by_pixel_column(&points);
                }
                painter.add(Shape::line(points, stroke));
            }
        }
    }
}

/// Collapse dense sub-pixel runs while keeping min/max excursions per pixel column.
fn decimate_by_pixel_column(points: &[Pos2]) -> Vec<Pos2> {
    let mut out = Vec::with_capacity(points.len().min(512));
    let mut col_x = points[0].x.floor();
    let mut min_y = points[0];
    let mut max_y = points[0];
    let mut last = points[0];
    out.push(points[0]);
    for &p in &points[1..] {
        let bucket = p.x.floor();
        if bucket != col_x {
            if min_y != out.last().copied().unwrap_or(min_y) && min_y != last {
                out.push(min_y);
            }
            if max_y != min_y && max_y != last {
                out.push(max_y);
            }
            out.push(last);
            col_x = bucket;
            min_y = p;
            max_y = p;
        } else {
            if p.y < min_y.y {
                min_y = p;
            }
            if p.y > max_y.y {
                max_y = p;
            }
        }
        last = p;
    }
    if out.last().copied() != Some(last) {
        out.push(last);
    }
    out
}
