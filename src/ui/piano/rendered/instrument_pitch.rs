use super::pitch;
use crate::{
    app::App,
    model::{beats, ticks},
    ui::{
        group_geometry::{clip_rect, visible_note_rect},
        piano::scene::SceneGroup,
    },
};
use eframe::egui::*;

pub(super) fn draw(app: &App, ui: &Ui, canvas: Rect, groups: &[SceneGroup], foreground: bool) {
    let editing_pitch = app.piano_tool.is_pitch();
    if !foreground && editing_pitch {
        return;
    }
    let fade = ((app.view.piano.beat_width - 20.0) / 20.0).clamp(0.0, 1.0);
    if fade == 0.0 {
        return;
    }
    for group in groups {
        let Some(output) = app
            .synthesis
            .instruments
            .outputs
            .get(&group.reference.id)
            .filter(|output| output.track == app.editor.track)
        else {
            continue;
        };
        let active = app.editor.reference == Some(group.reference.id);
        let clip = clip_rect(&group.reference, canvas, &app.view.piano).intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(clip);
        if !clip.is_positive() {
            continue;
        }
        let players = crate::synthesis::instruments::players(&group.reference).unwrap_or(1);
        for voice in 0..output.pitch_notes.len() / players {
            if foreground && !editing_pitch {
                if !active {
                    continue;
                }
                let color = Color32::BLACK;
                for note in group
                    .notes
                    .iter()
                    .filter(|note| !note.muted() && app.editor.selected.contains(&note.id))
                {
                    let Some(rect) = visible_note_rect(
                        note,
                        &group.reference,
                        canvas,
                        &app.view.piano,
                        app.view.top_pitch,
                        app.view.row_height,
                    ) else {
                        continue;
                    };
                    let clipped = painter.with_clip_rect(rect.intersect(clip));
                    curve(
                        app,
                        &clipped,
                        canvas,
                        output,
                        players,
                        voice,
                        Stroke::new(1.0, pitch::with_alpha(color, 153.0 * fade)),
                        0.0,
                    );
                }
            } else {
                let alpha = 178.0;
                let color = pitch::with_alpha(
                    pitch::curve_ink(),
                    alpha * fade * if active { 1.0 } else { 0.52 },
                );
                curve(
                    app,
                    &painter,
                    canvas,
                    output,
                    players,
                    voice,
                    Stroke::new(1.0, color),
                    fade * if active { 1.0 } else { 0.52 },
                );
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Explicit pitch publication clock and drawing bounds"
)]
fn curve(
    app: &App,
    painter: &Painter,
    canvas: Rect,
    output: &crate::synthesis::instruments::Output,
    players: usize,
    voice: usize,
    stroke: Stroke,
    band_opacity: f32,
) {
    let clip = painter.clip_rect();
    if !clip.is_positive() || output.member_pitch.is_empty() {
        return;
    }
    let x_at_seconds = |seconds| {
        crate::ui::timeline::x_at(
            canvas,
            &app.view.piano,
            beats(app.editor.project.time.position_at(seconds)),
        )
    };
    let frames = output.member_pitch.iter().map(Vec::len).max().unwrap_or(0);
    let left = clip.left().max(x_at_seconds(output.origin));
    let right = clip.right().min(x_at_seconds(
        output.origin + frames.saturating_sub(1) as f64 / 200.0,
    ));
    let scale = painter.ctx().pixels_per_point();
    let first = (left * scale).floor() as i64;
    let last = (right * scale).ceil() as i64;
    let mut points = Vec::new();
    let mut previous_band = None;
    let mut lower_edge = Vec::new();
    let mut upper_edge = Vec::new();
    let mut band = Mesh::default();
    for pixel in first..=last {
        let x = pixel as f32 / scale;
        let seconds = app
            .editor
            .project
            .time
            .seconds_at(ticks(crate::ui::timeline::beat_at(
                canvas,
                &app.view.piano,
                x,
            )));
        let sample = crate::synthesis::instruments::pitch::sample(
            &output.pitch_notes,
            &output.member_pitch,
            players,
            voice,
            (seconds - output.origin) * 200.0,
        );
        if let Some(sample) = sample {
            points.push(pos2(x, super::pitch_y(app, canvas, sample.center)));
            if band_opacity > 0.0 && players > 1 && sample.lower != sample.upper {
                let vertex = band.vertices.len() as u32;
                let color = pitch::with_alpha(stroke.color, 13.0 * band_opacity);
                let lower = pos2(x, super::pitch_y(app, canvas, sample.lower));
                let upper = pos2(x, super::pitch_y(app, canvas, sample.upper));
                band.colored_vertex(lower, color);
                band.colored_vertex(upper, color);
                lower_edge.push(lower);
                upper_edge.push(upper);
                if let Some(previous) = previous_band {
                    band.add_triangle(previous, previous + 1, vertex);
                    band.add_triangle(previous + 1, vertex + 1, vertex);
                }
                previous_band = Some(vertex);
            } else {
                previous_band = None;
                flush(
                    painter,
                    &mut lower_edge,
                    Stroke::new(1.0, pitch::with_alpha(stroke.color, 51.0 * band_opacity)),
                );
                flush(
                    painter,
                    &mut upper_edge,
                    Stroke::new(1.0, pitch::with_alpha(stroke.color, 51.0 * band_opacity)),
                );
            }
        } else {
            flush(painter, &mut points, stroke);
            previous_band = None;
            flush(
                painter,
                &mut lower_edge,
                Stroke::new(1.0, pitch::with_alpha(stroke.color, 51.0 * band_opacity)),
            );
            flush(
                painter,
                &mut upper_edge,
                Stroke::new(1.0, pitch::with_alpha(stroke.color, 51.0 * band_opacity)),
            );
        }
    }
    flush(
        painter,
        &mut lower_edge,
        Stroke::new(1.0, pitch::with_alpha(stroke.color, 51.0 * band_opacity)),
    );
    flush(
        painter,
        &mut upper_edge,
        Stroke::new(1.0, pitch::with_alpha(stroke.color, 51.0 * band_opacity)),
    );
    if !band.indices.is_empty() {
        painter.add(Shape::mesh(band));
    }
    flush(painter, &mut points, stroke);
}

fn flush(painter: &Painter, points: &mut Vec<Pos2>, stroke: Stroke) {
    if points.len() > 1 {
        painter.add(Shape::line(std::mem::take(points), stroke));
    } else {
        points.clear();
    }
}
