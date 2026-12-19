mod compressor;
mod equalizer;

pub(super) use compressor::Compressor;
pub(super) use equalizer::Equalizer;

use crate::ui::theme::*;
use eframe::egui::*;

fn background(ui: &Ui, rect: Rect) -> Painter {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect(
        rect,
        4,
        CANVAS(),
        Stroke::new(0.5, BORDER()),
        StrokeKind::Inside,
    );
    painter
}

fn filled_curve(painter: &Painter, points: &[Pos2], baseline: f32, color: Color32) {
    let mut mesh = Mesh::default();
    for point in points {
        mesh.colored_vertex(pos2(point.x, baseline), color);
        mesh.colored_vertex(*point, color);
    }
    for index in 1..points.len() {
        let previous = (index as u32 - 1) * 2;
        mesh.add_triangle(previous, previous + 1, previous + 3);
        mesh.add_triangle(previous, previous + 3, previous + 2);
    }
    painter.add(Shape::mesh(mesh));
}
