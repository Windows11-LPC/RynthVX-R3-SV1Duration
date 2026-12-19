use super::Viewport;
use crate::model::beats;
use eframe::egui::*;

pub fn follow_playhead(
    ui: &Ui,
    rect: Rect,
    view: &mut Viewport,
    position: i64,
    playing: bool,
    continuous: bool,
) {
    let interacting = editor_interaction(ui, rect);
    if playing && rect.width() > 12.0 {
        update(
            ui,
            rect,
            view,
            beats(position).max(0.0),
            continuous,
            interacting,
        );
    }

    // Text, rectangles and note strokes are independently rounded by epaint.
    // Move the entire timeline by whole physical pixels so their relative
    // positions stay fixed during playback and mouse-wheel navigation.
    let pixels_per_beat = f64::from(view.beat_width) * f64::from(ui.ctx().pixels_per_point());
    view.start = (view.start * pixels_per_beat).round() / pixels_per_beat;
}

fn editor_interaction(ui: &Ui, rect: Rect) -> bool {
    let hovered = ui.is_enabled() && ui.rect_contains_pointer(rect);
    let (held, pressed, wheel) = ui.input(|input| {
        (
            input.pointer.any_down(),
            input.pointer.any_pressed(),
            input
                .raw
                .events
                .iter()
                .any(|event| matches!(event, Event::MouseWheel { .. })),
        )
    });
    let capture_id = ui.make_persistent_id("follow-playhead-pointer");
    let captured = ui.ctx().data_mut(|data| {
        let captured = if !held {
            false
        } else if pressed {
            hovered
        } else {
            data.get_temp::<bool>(capture_id).unwrap_or(false)
        };
        data.insert_temp(capture_id, captured);
        captured
    });
    captured || (hovered && wheel)
}

fn update(
    ui: &Ui,
    rect: Rect,
    view: &mut Viewport,
    position: f64,
    continuous: bool,
    interacting: bool,
) {
    if continuous {
        let anchor_id = ui.make_persistent_id("continuous-follow-anchor");
        if interacting {
            let anchor = (position - view.start) * f64::from(view.beat_width);
            if ui.rect_contains_pointer(rect) && (0.0..=f64::from(rect.width())).contains(&anchor) {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(anchor_id, anchor));
            }
            return;
        }
        // Default auto-follow scrolls at one third of the editor width.
        let anchor = ui
            .ctx()
            .data(|data| data.get_temp::<f64>(anchor_id))
            .unwrap_or(f64::from(rect.width()) / 3.0)
            .clamp(0.0, f64::from(rect.width()));
        view.start = (position - anchor / f64::from(view.beat_width)).max(view.min_start);
    } else if !interacting {
        let visible = f64::from(rect.width() - 8.0) / f64::from(view.beat_width);
        let relative = position - view.start;
        if relative < 0.0 || relative >= visible {
            view.start = (view.start + (relative / visible).floor() * visible).max(view.min_start);
        }
    }
}
