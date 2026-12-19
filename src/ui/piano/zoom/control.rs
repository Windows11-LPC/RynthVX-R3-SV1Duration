use super::{ZoomDrag, enabled, level, request, wheel_level};
use crate::{app::App, ui::theme::*};
use eframe::egui::*;

pub(in crate::ui::piano) fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let enabled = enabled(app, ui);
    let response = ui.interact(
        rect,
        Id::new("piano-vertical-zoom"),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let drag_id = response.id.with("origin");
    let current = level(app.view.row_height);
    let mut selected = current;
    if response.drag_started_by(PointerButton::Primary)
        && let Some(pointer) = ui.input(|input| input.pointer.press_origin())
    {
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                drag_id,
                ZoomDrag {
                    level: current,
                    pointer_y: pointer.y,
                },
            )
        });
    }
    if (response.dragged_by(PointerButton::Primary)
        || response.drag_stopped_by(PointerButton::Primary))
        && let Some(origin) = ui.ctx().data(|data| data.get_temp::<ZoomDrag>(drag_id))
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let fine = ui.input(|input| if input.modifiers.shift { 4.0 } else { 1.0 });
        selected = origin.level + (origin.pointer_y - pointer.y) / (4.0 * fine);
    }
    if response.drag_stopped() {
        ui.ctx().data_mut(|data| data.remove::<ZoomDrag>(drag_id));
    }
    if response.double_clicked() {
        selected = 1.0;
    }
    if enabled
        && response.contains_pointer()
        && let Some(wheel) = wheel_level(ui, current, rect.height())
    {
        selected = wheel;
    }
    if selected.round().clamp(1.0, 50.0) != current.round() {
        request(ui, selected);
    }
    ui.painter().rect(
        rect.shrink(1.0),
        2,
        if response.dragged() {
            BUTTON_ACTIVE()
        } else if response.hovered() {
            BUTTON_HOVER()
        } else {
            BUTTON()
        },
        Stroke::new(1.0, BORDER()),
        StrokeKind::Inside,
    );
    let color = if enabled { TEXT() } else { MUTED() };
    let icon_height = 3.0 + (level(app.view.row_height) - 1.0) / 49.0 * 10.0;
    let icon = Rect::from_center_size(rect.center(), vec2(10.0, icon_height));
    ui.painter()
        .rect_stroke(icon, 0, Stroke::new(1.0, color), StrokeKind::Inside);
    response
        .on_hover_cursor(CursorIcon::ResizeVertical)
        .on_hover_text(crate::lformat!(
            "Vertical zoom: {} (Ctrl+middle drag / Alt+wheel)",
            level(app.view.row_height) as u32
        ));
}
