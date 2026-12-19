use super::{ZoomDrag, enabled, level, set_level, wheel_level};
use crate::app::App;
use eframe::egui::*;

#[derive(Clone, Copy)]
struct MiddleZoom {
    origin: ZoomDrag,
    focus_y: f32,
}

fn middle_drag(app: &App, ui: &Ui, canvas: Rect, all: Rect) -> Option<(f32, f32)> {
    let id = Id::new("piano-zoom-middle-drag");
    let (pressed, held, released, focused, modifiers, pointer, other_button) = ui.input(|input| {
        (
            input.pointer.button_pressed(PointerButton::Middle),
            input.pointer.button_down(PointerButton::Middle),
            input.pointer.button_released(PointerButton::Middle),
            input.focused,
            input.modifiers,
            input.pointer.interact_pos(),
            input.pointer.primary_down() || input.pointer.secondary_down(),
        )
    });
    let mut capture = ui.ctx().data(|data| data.get_temp::<MiddleZoom>(id));
    if capture.is_none()
        && pressed
        && held
        && focused
        && modifiers.ctrl
        && !other_button
        && enabled(app, ui)
        && ui.rect_contains_pointer(all)
        && let Some(pointer) = pointer
    {
        let captured = MiddleZoom {
            origin: ZoomDrag {
                level: level(app.view.row_height),
                pointer_y: pointer.y,
            },
            focus_y: pointer.y.clamp(canvas.top(), canvas.bottom()),
        };
        ui.ctx().data_mut(|data| data.insert_temp(id, captured));
        capture = Some(captured);
    }
    let capture = capture?;
    let active = focused && enabled(app, ui) && !other_button && (held || released);
    let selected = if active {
        pointer.map(|pointer| {
            let fine = if modifiers.shift { 4.0 } else { 1.0 };
            (
                capture.origin.level + (capture.origin.pointer_y - pointer.y) / (4.0 * fine),
                capture.focus_y,
            )
        })
    } else {
        None
    };
    if !active || !held {
        ui.ctx().data_mut(|data| data.remove::<MiddleZoom>(id));
        if ui.ctx().dragged_id() == Some(id) {
            ui.ctx().stop_dragging();
        }
    } else {
        ui.ctx().set_dragged_id(id);
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        ui.ctx().request_repaint();
    }
    selected
}

/// Claims vertical zoom input so middle dragging cannot also pan the roll.
pub(in crate::ui::piano) fn show(app: &mut App, ui: &mut Ui, canvas: Rect, all: Rect) -> bool {
    let id = Id::new("piano-zoom-request");
    let pending = ui.ctx().data_mut(|data| {
        let selected = data.get_temp::<f32>(id);
        data.remove::<f32>(id);
        selected
    });
    let current = level(app.view.row_height);
    let mut selected = pending.unwrap_or(current);
    let mut focus_y = canvas.center().y;
    let mut claimed = pending.is_some();
    if let Some((middle, anchor)) = middle_drag(app, ui, canvas, all) {
        selected = middle;
        focus_y = anchor;
        claimed = true;
    } else if enabled(app, ui)
        && ui.input(|input| input.modifiers.alt)
        && ui.rect_contains_pointer(all)
        && let Some(wheel) = wheel_level(ui, current, canvas.height())
    {
        selected = wheel;
        focus_y = ui
            .input(|input| input.pointer.hover_pos())
            .map_or(focus_y, |pointer| {
                pointer.y.clamp(canvas.top(), canvas.bottom())
            });
        claimed = true;
    }
    if selected.round().clamp(1.0, 50.0) != current.round() {
        set_level(&mut app.view, selected, canvas, focus_y);
        let level = level(app.view.row_height) as u32;
        app.status = crate::lformat!("Zoom level {level}");
        ui.ctx().request_repaint();
    }
    claimed
}
