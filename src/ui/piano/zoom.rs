mod control;
mod interaction;

pub(super) use control::show as control;
pub(super) use interaction::show as input;

use crate::{app::App, ui::state::ViewState};
use eframe::egui::*;

pub(crate) const MIN_ROW_HEIGHT: f32 = 18.0;
pub(crate) const MAX_ROW_HEIGHT: f32 = 116.0;
pub(crate) const DEFAULT_ROW_HEIGHT: f32 = MIN_ROW_HEIGHT;

#[derive(Clone, Copy)]
struct ZoomDrag {
    level: f32,
    pointer_y: f32,
}

fn level(height: f32) -> f32 {
    ((height - 16.0) * 0.5).clamp(1.0, 50.0)
}

fn enabled(app: &App, ui: &Ui) -> bool {
    ui.is_enabled()
        && !app.piano_collapsed
        && app.gesture.is_none()
        && app.group_gesture.is_none()
        && !app.view_pan.is_active()
}

fn request(ui: &Ui, selected: f32) {
    ui.ctx()
        .data_mut(|data| data.insert_temp(Id::new("piano-zoom-request"), selected));
    ui.ctx().request_repaint();
}

fn set_level(view: &mut ViewState, selected: f32, canvas: Rect, focus_y: f32) {
    let pitch = view.top_pitch - (focus_y - canvas.top()) / view.row_height;
    // FL's levels 1..50 map to 16 + 2 * level logical pixels per semitone.
    view.row_height = 16.0 + 2.0 * selected.round().clamp(1.0, 50.0);
    view.top_pitch = pitch + (focus_y - canvas.top()) / view.row_height;
    clamp_view(view, canvas.height());
}

fn wheel_level(ui: &Ui, current: f32, height: f32) -> Option<f32> {
    let wheel = crate::ui::timeline::wheel_delta(ui, height).y / 24.0;
    if wheel == 0.0 {
        return None;
    }
    let id = Id::new("piano-zoom-wheel-remainder");
    let accumulated = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(id))
        .unwrap_or(0.0)
        + wheel;
    let steps = accumulated.trunc();
    ui.ctx()
        .data_mut(|data| data.insert_temp(id, accumulated - steps));
    Some(current + steps)
}

pub(super) fn minimum_top(height: f32, row_height: f32) -> f32 {
    (height / row_height - 1.0).clamp(0.0, 127.0)
}

pub(super) fn clamp_view(view: &mut ViewState, height: f32) {
    view.top_pitch = view
        .top_pitch
        .clamp(minimum_top(height, view.row_height), 127.0);
}
