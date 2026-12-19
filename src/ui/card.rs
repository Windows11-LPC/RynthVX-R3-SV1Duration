use super::theme::{BACKGROUND, BORDER};
use eframe::egui::*;

const RADIUS: f32 = 4.0;

/// Finish a card after its contents. Egui's rectangular scissor cannot clip rounded corners,
/// so cover only the four exterior wedges, then paint the border above scrolling content.
pub(super) fn finish(ui: &Ui, rect: Rect) {
    let radius = RADIUS.min(rect.width() * 0.5).min(rect.height() * 0.5);
    if radius <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    let background = BACKGROUND();
    for (corner, direction) in [
        (rect.left_top(), vec2(1.0, 1.0)),
        (rect.right_top(), vec2(-1.0, 1.0)),
        (rect.right_bottom(), vec2(-1.0, -1.0)),
        (rect.left_bottom(), vec2(1.0, -1.0)),
    ] {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(corner, background);
        for step in 0..=12 {
            let angle = step as f32 * std::f32::consts::FRAC_PI_2 / 12.0;
            let offset = vec2(radius * (1.0 - angle.sin()), radius * (1.0 - angle.cos()));
            mesh.colored_vertex(corner + direction * offset, background);
            if step > 0 {
                mesh.add_triangle(base, base + step, base + step + 1);
            }
        }
    }
    ui.painter().add(mesh);
    ui.painter().rect_stroke(
        rect,
        RADIUS as u8,
        Stroke::new(1.0, BORDER()),
        StrokeKind::Inside,
    );
}
