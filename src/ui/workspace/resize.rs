use crate::ui::state::Column;
use eframe::egui::*;

#[derive(Clone)]
struct ColumnDrag {
    columns: Vec<Column>,
}

pub(super) fn captured_columns(ui: &Ui) -> Option<Vec<Column>> {
    let id = Id::new("workspace-column-resize");
    if !ui.input(|input| {
        input.pointer.primary_down() || input.pointer.button_released(PointerButton::Primary)
    }) {
        ui.ctx().data_mut(|data| data.remove::<ColumnDrag>(id));
        return None;
    }
    ui.ctx()
        .data(|data| data.get_temp::<ColumnDrag>(id))
        .map(|drag| drag.columns)
}

/// Keep the originally grabbed point on the divider beneath the pointer.
pub(super) fn coordinate(ui: &Ui, response: &Response, axis: usize, boundary: f32) -> Option<f32> {
    let id = response.id.with("pointer-offset");
    if response.drag_started()
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, origin[axis] - boundary));
    }
    let target = if response.dragged() || response.drag_stopped() {
        response
            .interact_pointer_pos()
            .zip(ui.ctx().data(|data| data.get_temp::<f32>(id)))
            .map(|(pointer, offset)| pointer[axis] - offset)
    } else {
        None
    };
    if response.drag_stopped() {
        ui.ctx().data_mut(|data| data.remove::<f32>(id));
    }
    target
}

pub(super) fn column_width(
    ui: &Ui,
    response: &Response,
    columns: &[Column],
    index: usize,
    current_width: f32,
    available_width: f32,
) -> Option<f32> {
    let id = Id::new("workspace-column-resize");
    if response.drag_started() {
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                id,
                ColumnDrag {
                    columns: columns.to_vec(),
                },
            )
        });
    }
    let target = coordinate(ui, response, 0, response.rect.center().x)?;
    let editor = columns
        .iter()
        .position(|column| *column == Column::Editor)?;
    // A shared width moves every panel on this side of the editor. Account
    // for all of them, including dividers to the right of non-editor panels.
    let coefficient = if index < editor {
        (index + 1) as f32
    } else {
        -((columns.len() - index - 1) as f32)
    };
    let maximum =
        ((available_width - 330.0) / (columns.len() - 1) as f32 - 5.0).clamp(140.0, 420.0);
    Some((current_width + (target - response.rect.center().x) / coefficient).clamp(140.0, maximum))
}

pub(super) fn lane_height(target_remaining: f32, available: f32, above: f32, below: f32) -> f32 {
    let remaining = if above + target_remaining <= available {
        target_remaining
    } else if target_remaining < available {
        target_remaining * above / (available - target_remaining)
    } else {
        f32::INFINITY
    };
    (remaining - below - 5.0).clamp(64.0, 500.0)
}
