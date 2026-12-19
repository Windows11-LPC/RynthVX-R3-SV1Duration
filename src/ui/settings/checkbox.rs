use eframe::egui::*;

/// Geometry and checkmark coordinates from the R3 settings stylesheet.
pub(super) fn show(ui: &mut Ui, checked: &mut bool) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let opacity = if ui.is_enabled() { 1.0 } else { 0.5 };
        let border = Color32::from_white_alpha(18).gamma_multiply(opacity);
        ui.painter().rect(
            rect,
            4,
            border,
            Stroke::new(0.5, border),
            StrokeKind::Inside,
        );
        let transition = ui.ctx().animate_bool_with_time(response.id.with("checked"), *checked, 0.12);
        if transition > 0.0 {
            let origin = rect.center() - Vec2::splat(8.0);
            ui.painter().add(Shape::line(
                vec![
                    origin + vec2(13.5, 4.5),
                    origin + vec2(6.25, 11.75),
                    origin + vec2(2.5, 8.0),
                ],
                Stroke::new(
                    1.0,
                    Color32::from_rgb(237, 237, 242).gamma_multiply(opacity * transition),
                ),
            ));
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                4,
                ui.visuals().selection.stroke,
                StrokeKind::Outside,
            );
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}
