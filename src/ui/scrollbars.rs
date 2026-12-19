use crate::ui::{state::Viewport, theme::*};
use eframe::egui::*;

pub fn horizontal(
    ui: &mut Ui,
    id: &'static str,
    rect: Rect,
    view: &mut Viewport,
    project_end: f64,
    viewport_hovered: bool,
    overlay: &[Shape],
) {
    if rect.width() <= 6.0 || rect.height() <= 6.0 {
        return;
    }
    let visible = rect.width() as f64 / view.beat_width as f64;
    let total = project_end.max(128.0).max(view.start + visible) - view.min_start;
    let width = handle_length(rect.width() * (visible / total) as f32, 16.0, rect.width());
    let span = (rect.width() - width).max(1.0);
    let max_start = (total - visible).max(0.0);
    let x = rect.left()
        + if max_start > 0.0 {
            ((view.start - view.min_start) / max_start) as f32 * span
        } else {
            0.0
        };
    let handle = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height())).shrink(3.0);
    let response = ui
        .interact(rect, Id::new(id), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    paint_backdrop(ui, rect, viewport_hovered, &response, overlay);
    ui.painter().rect_filled(
        handle,
        2,
        if response.hovered() || response.dragged_by(PointerButton::Primary) {
            TEXT()
        } else {
            MUTED()
        },
    );
    if response.dragged_by(PointerButton::Primary) {
        view.start = (view.start + response.drag_delta().x as f64 / span as f64 * max_start)
            .clamp(view.min_start, view.min_start + max_start);
    } else if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        view.start = (view.min_start + (p.x - rect.left() - width / 2.0) as f64 / span as f64 * max_start)
            .clamp(view.min_start, view.min_start + max_start);
    }
}

pub fn vertical(
    ui: &mut Ui,
    rect: Rect,
    top_pitch: &mut f32,
    row_height: f32,
    viewport_hovered: bool,
    overlay: &[Shape],
) {
    if rect.width() <= 6.0 || rect.height() <= 6.0 {
        return;
    }
    let visible = rect.height() / row_height;
    let minimum_top = (visible - 1.0).clamp(0.0, 127.0);
    let pitch_span = 127.0 - minimum_top;
    let height = handle_length(rect.height() * visible / 128.0, 18.0, rect.height());
    let span = (rect.height() - height).max(1.0);
    let y = rect.top() + (127.0 - *top_pitch) / pitch_span.max(1.0) * span;
    let handle = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), height)).shrink(3.0);
    let response = ui
        .interact(rect, Id::new("pitch-scrollbar"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeVertical);
    paint_backdrop(ui, rect, viewport_hovered, &response, overlay);
    ui.painter().rect_filled(
        handle,
        2,
        if response.hovered() || response.dragged_by(PointerButton::Primary) {
            TEXT()
        } else {
            MUTED()
        },
    );
    if response.dragged_by(PointerButton::Primary) {
        *top_pitch = (*top_pitch - response.drag_delta().y / span * pitch_span).clamp(minimum_top, 127.0);
    } else if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        *top_pitch = (127.0 - (p.y - rect.top() - height / 2.0) / span * pitch_span).clamp(minimum_top, 127.0);
    }
}

/// Paints the backdrop, then `overlay` clipped to the bar so it stays visible above the backdrop
/// and below the handle.
fn paint_backdrop(ui: &Ui, rect: Rect, viewport_hovered: bool, response: &Response, overlay: &[Shape]) {
    if viewport_hovered || response.hovered() || response.dragged_by(PointerButton::Primary) {
        backdrop(ui, rect, overlay);
    }
}

pub(crate) fn backdrop(ui: &Ui, rect: Rect, overlay: &[Shape]) {
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .rect_filled(rect, 0, backdrop_color());
    paint_overlay(ui, rect, overlay);
}

fn paint_overlay(ui: &Ui, rect: Rect, overlay: &[Shape]) {
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).extend(overlay.iter().cloned());
}

fn backdrop_color() -> Color32 {
    // Translucent panel backdrop (`alpha = 0xb2`).
    let panel = PANEL();
    Color32::from_rgba_unmultiplied(panel.r(), panel.g(), panel.b(), 0xb2)
}

/// Scrollbar handle length. `f32::clamp` panics when the bar is shorter than
/// the minimum handle (piano roll dragged almost shut), so the minimum gives way.
fn handle_length(length: f32, minimum: f32, available: f32) -> f32 {
    let available = available.max(0.0);
    length.clamp(minimum.min(available), available)
}
