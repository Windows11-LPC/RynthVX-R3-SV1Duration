use super::state::Viewport;
use crate::model::{TimeAxis, beats, ticks};
use eframe::egui::*;

mod drawing;
mod follow;
pub mod loop_region;
pub use drawing::{draw_ruler, grid, playhead, playhead_line, hover_playhead};
pub use follow::follow_playhead;

/// Keyboard and lane-icon column width (50 px).
pub const GUTTER: f32 = 50.0;
pub const ARRANGEMENT_GRID: f64 = 1.0;

fn grid_step(view: &Viewport, step: f64) -> f64 {
    step.max(5.0 / view.beat_width as f64)
}

pub fn snap_arrangement_position(view: &Viewport, time: &TimeAxis, beat: f64) -> i64 {
    let beat = beat.max(0.0);
    let step = grid_step(view, ARRANGEMENT_GRID);
    let position = ticks(beat);
    let (bar, start) = time.bar_at(position);

    [
        ticks((beat / step).round() * step),
        start,
        time.bar_position(bar.saturating_add(1)),
    ]
    .into_iter()
    .min_by_key(|candidate| candidate.abs_diff(position))
    .unwrap()
}
pub fn x_at(rect: Rect, view: &Viewport, beat: f64) -> f32 {
    rect.left() + ((beat - view.start) * view.beat_width as f64) as f32
}
pub fn beat_at(rect: Rect, view: &Viewport, x: f32) -> f64 {
    view.start + (x - rect.left()) as f64 / view.beat_width as f64
}

pub fn reveal(view:&mut Viewport,width:f32,position:i64) {
    let visible=f64::from(width.max(1.0))/f64::from(view.beat_width);
    let beat=beats(position).max(view.min_start);

    if beat<view.start {view.start=beat;}
    else if beat>view.start+visible {view.start=(beat-visible).max(view.min_start);}
}

pub fn scroll(ui: &Ui, response: &Response, rect: Rect, view: &mut Viewport, zoom: std::ops::RangeInclusive<f32>, settings: &super::settings::EditorPreferences) -> f32 {
    if !response.contains_pointer() { return 0.0; }
    let delta = wheel_delta(ui, rect.height());
    let (modifiers, pointer) = ui.input(|input| (input.modifiers, input.pointer.hover_pos()));
    if settings.horizontal_zoom.matches(modifiers) && delta.y != 0.0 {
        let x = pointer.map_or(rect.center().x, |pointer| pointer.x);
        let anchor = beat_at(rect, view, x);
        let direction = if settings.horizontal_zoom_reversed { -1.0 } else { 1.0 };
        view.beat_width = (view.beat_width * (delta.y * direction * 0.002).exp()).clamp(*zoom.start(), *zoom.end());
        view.start = (anchor - f64::from(x - rect.left()) / f64::from(view.beat_width)).max(view.min_start);
    } else if settings.two_dimensional_scroll && modifiers.is_none() {
        let horizontal = if settings.horizontal_navigation_reversed { -delta.x } else { delta.x };
        view.start = (view.start - f64::from(horizontal * settings.horizontal_scroll_speed) / f64::from(view.beat_width)).max(view.min_start);
        return if settings.vertical_navigation_reversed { -delta.y } else { delta.y };
    } else if settings.horizontal_navigation.matches(modifiers) || (delta.x != 0.0 && modifiers.is_none()) {
        let direction = if settings.horizontal_navigation_reversed { -1.0 } else { 1.0 };
        view.start = (view.start - f64::from((delta.x + delta.y) * direction * settings.horizontal_scroll_speed) / f64::from(view.beat_width)).max(view.min_start);
    } else if settings.vertical_navigation.matches(modifiers) {
        return if settings.vertical_navigation_reversed { -delta.y } else { delta.y };
    }
    0.0
}

pub fn wheel_delta(ui: &Ui, page_height: f32) -> Vec2 {
    ui.input(|i| i
            .raw
            .events
            .iter()
            .fold(Vec2::ZERO, |sum, event| match event {
                Event::MouseWheel { unit, delta, .. } => {
                    sum + *delta
                        * match unit {
                            MouseWheelUnit::Point => 1.0,
                            MouseWheelUnit::Line => 24.0,
                            MouseWheelUnit::Page => page_height,
                        }
                }
                _ => sum,
            }))
}
