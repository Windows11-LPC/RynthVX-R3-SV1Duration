use crate::ui::theme::*;
use eframe::egui::*;

const RADIUS: f32 = 9.5;

#[expect(clippy::too_many_arguments, reason = "Immediate-mode widget contract keeps identity, geometry, value and presentation explicit")]
pub(super) fn show(
    ui: &mut Ui,
    id: (u64, &str),
    center: Pos2,
    value: f64,
    min: f64,
    max: f64,
    baseline: f64,
    label: &str,
) -> (f64, Response) {
    let rect = Rect::from_center_size(center, vec2(21.0, 25.0));
    let response = ui.interact(rect, Id::new(id), Sense::click_and_drag());
    let next = if response.double_clicked() {
        baseline
    } else if response.dragged() {
        let fine = ui.input(|input| input.modifiers.shift);
        let sensitivity = (max - min) / 160.0;
        (value - f64::from(response.drag_delta().y) * sensitivity * if fine { 0.1 } else { 1.0 })
            .clamp(min, max)
    } else {
        value
    };
    let painter = ui.painter();
    painter.add(
        Shadow { offset: [0, 1], blur: 4, spread: 0, color: Color32::from_black_alpha(110) }
            .as_shape(Rect::from_center_size(center, Vec2::splat(RADIUS * 2.0)), 10),
    );
    painter.circle_filled(
        center,
        RADIUS,
        if response.hovered() || response.dragged() {
            BUTTON_HOVER()
        } else {
            crate::ui::theme::BUTTON().lerp_to_gamma(crate::ui::theme::BUTTON_HOVER(), 0.9)
        },
    );
    let normalized = if next <= baseline {
        ((next - baseline) / (baseline - min).max(1e-6)) * 0.5 + 0.5
    } else {
        ((next - baseline) / (max - baseline).max(1e-6)) * 0.5 + 0.5
    };
    let angle = (-225.0 + normalized as f32 * 270.0).to_radians();
    painter.line_segment(
        [center, center + vec2(angle.cos(), angle.sin()) * RADIUS],
        Stroke::new(1.0, MUTED()),
    );
    if response.hovered() || response.dragged() {
        readout(ui, &response, label, id.1, next);
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, ui.is_enabled(), label));
    (next, response)
}

fn readout(ui: &Ui, response: &Response, label: &str, field: &str, value: f64) {
    let text = if field == "pan" {
        format!("{label}  {:+.1}%", value * 100.0)
    } else {
        format!("{label}  {value:+.1} dB")
    };
    // Foreground painting avoids the track header's clipping and remains visible
    // while the pointer is dragged outside the control.
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Tooltip, response.id.with("readout")));
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), TEXT());
    let size = galley.size() + vec2(14.0, 10.0);
    let screen = ui.ctx().content_rect();
    let left = (response.rect.left() - size.x - 8.0).max(screen.left() + 4.0);
    let top = (response.rect.center().y - size.y * 0.5)
        .clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
    let rect = Rect::from_min_size(pos2(left, top), size);
    painter.rect_filled(rect, 4, PANEL());
    painter.rect_stroke(rect, 4, Stroke::new(1.0, BORDER()), StrokeKind::Inside);
    painter.galley(rect.min + vec2(7.0, 5.0), galley, TEXT());
}
