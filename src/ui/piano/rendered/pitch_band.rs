use super::{pitch::with_alpha, pitch_y, seconds_at_x, x_at_seconds};
use crate::{
    app::App,
    synthesis::{plan::TempoMapping, rendered::PitchTrack},
};
use eframe::egui::*;

#[expect(clippy::too_many_arguments, reason = "Renderer passes explicit zoom fade, group weight, and ink color")]
pub(super) fn draw(
    app: &App,
    painter: &Painter,
    canvas: Rect,
    pitch: &PitchTrack,
    tempo: &TempoMapping,
    fade: f32,
    group_scale: f32,
    ink: Color32,
) {
    if fade <= 0.0 {
        return;
    }
    let Some([lower, upper]) = &pitch.unison_range else {
        return;
    };
    if lower.len() != pitch.values.len() || upper.len() != pitch.values.len() {
        return;
    }
    let clip = painter.clip_rect();
    let first = ((seconds_at_x(app, tempo, canvas, clip.left()) - pitch.start_seconds)
        / pitch.frame_seconds)
        .floor()
        .max(0.0) as usize;
    let last = ((seconds_at_x(app, tempo, canvas, clip.right()) - pitch.start_seconds)
        / pitch.frame_seconds)
        .ceil()
        .max(0.0) as usize;
    let fill_color = with_alpha(ink, 13.0 * fade * group_scale);
    let edge_stroke = Stroke::new(1.0, with_alpha(ink, 51.0 * fade * group_scale));
    let mut mesh = Mesh::default();
    let mut lower_edges: Vec<Vec<Pos2>> = Vec::new();
    let mut upper_edges: Vec<Vec<Pos2>> = Vec::new();
    let mut lower_run = Vec::new();
    let mut upper_run = Vec::new();
    for segment in &pitch.segments {
        let from = first.saturating_sub(1).max(segment.start);
        let to = last.saturating_add(2).min(segment.end);
        let mut previous = None;
        for index in from..to {
            if !lower[index].is_finite() || !upper[index].is_finite() {
                previous = None;
                flush_edge(&mut lower_run, &mut lower_edges);
                flush_edge(&mut upper_run, &mut upper_edges);
                continue;
            }
            let x = x_at_seconds(
                app,
                tempo,
                canvas,
                pitch.start_seconds + index as f64 * pitch.frame_seconds,
            );
            let low = pos2(x, pitch_y(app, canvas, lower[index]));
            let high = pos2(x, pitch_y(app, canvas, upper[index]));
            lower_run.push(low);
            upper_run.push(high);
            let vertex = mesh.vertices.len() as u32;
            mesh.colored_vertex(low, fill_color);
            mesh.colored_vertex(high, fill_color);
            if let Some(old) = previous {
                mesh.add_triangle(old, old + 1, vertex);
                mesh.add_triangle(old + 1, vertex + 1, vertex);
            }
            previous = Some(vertex);
        }
        flush_edge(&mut lower_run, &mut lower_edges);
        flush_edge(&mut upper_run, &mut upper_edges);
    }
    if !mesh.indices.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
    for line in lower_edges.into_iter().chain(upper_edges) {
        painter.add(Shape::line(line, edge_stroke));
    }
}

fn flush_edge(run: &mut Vec<Pos2>, out: &mut Vec<Vec<Pos2>>) {
    if run.len() > 1 {
        out.push(std::mem::take(run));
    } else {
        run.clear();
    }
}
