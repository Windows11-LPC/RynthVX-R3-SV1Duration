use super::{
    theme::*,
    time_edit::{self, Target},
    timeline::*,
};
use crate::{app::App, model::*};
use eframe::egui::*;

pub const ROW_HEIGHT: f32 = 28.0;

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    for row_index in 0..2 {
        let row_band = Rect::from_min_size(
            rect.min + vec2(0.0, row_index as f32 * ROW_HEIGHT),
            vec2(rect.width(), ROW_HEIGHT),
        );
        let row = row_band.intersect(rect).intersect(ui.clip_rect());
        if !row.is_positive() {
            continue;
        }
        let response = ui
            .interact(row, Id::new(("time-track", row_index)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let painter = ui.painter().with_clip_rect(row);
        let time = &app.editor.project.time;
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|pos| row.contains(*pos));
        let hover = response
            .hover_pos()
            .or_else(|| ui.rect_contains_pointer(row).then_some(pointer).flatten())
            .filter(|_| !app.view_pan.is_active() && app.group_gesture.is_none());
        if hover.is_some() {
            painter.rect_filled(row, 0, ROW_HOVER);
        }
        let mut markers = Vec::new();
        if row_index == 0 {
            for meter in &time.meter {
                let x = x_at(
                    rect,
                    &app.view.arrangement,
                    beats(time.bar_position(meter.index)),
                );
                if let Some(hit) = marker(
                    &painter,
                    pos2(x, row_band.center().y),
                    &format!("{}/{}", meter.numerator, meter.denominator),
                    true,
                    hover,
                ) {
                    markers.push((hit, Target::Meter(meter.index)));
                }
            }
        } else {
            for tempo in &time.tempo {
                let x = x_at(rect, &app.view.arrangement, beats(tempo.position));
                if let Some(hit) = marker(
                    &painter,
                    pos2(x, row_band.center().y),
                    &format!("{:.2}", tempo.bpm),
                    false,
                    hover,
                ) {
                    markers.push((hit, Target::Tempo(tempo.position)));
                }
            }
        }
        if let Some(pointer) = hover
            && !markers.iter().any(|(hit, _)| hit.contains(pointer))
        {
            ghost(app, &painter, rect, row_index, pointer);
        }
        if response.clicked()
            && !app.view_pan.is_active()
            && let Some(pointer) = response.interact_pointer_pos()
        {

            let target = markers
                .iter()
                .rev()
                .find(|(hit, _)| hit.contains(pointer))
                .map(|(_, target)| *target)
                .unwrap_or_else(|| {
                    let beat = beat_at(rect, &app.view.arrangement, pointer.x).max(0.0);
                    if row_index == 0 {
                        Target::Meter(time.bar_at(ticks(beat)).0)
                    } else {
                        Target::Tempo(snap_arrangement_position(&app.view.arrangement, time, beat))
                    }
                });
            time_edit::open(app, target);
        }
        for (hit, target) in markers {
            let response = ui
                .interact(hit, Id::new(("time-event", target)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() && !app.view_pan.is_active() {
                time_edit::open(app, target);
            }
            response.context_menu(|ui| event_menu(app, ui, target));
        }
    }
}

const ROW_HOVER: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);
const GHOST_FILL: Color32 = Color32::from_rgba_premultiplied(33, 33, 34, 127);
const BADGE_HOVER_FILL: Color32 = Color32::from_rgba_premultiplied(54, 54, 55, 205);
const GHOST_STROKE: Color32 = Color32::from_rgba_premultiplied(51, 51, 51, 51);

fn badge_rect(anchor: Pos2, text_width: f32) -> Rect {
    let size = vec2(text_width + 10.0, 20.0);
    Rect::from_center_size(pos2(anchor.x + size.x / 2.0, anchor.y), size)
}

fn badge_bounds(body: Rect, flag: bool) -> Rect {
    Rect::from_min_max(body.min, body.max + vec2(if flag { 7.0 } else { 0.0 }, 0.0))
}

fn paint_badge(painter: &Painter, rect: Rect, flag: bool, fill: Color32, stroke: Stroke) {
    if flag {
        painter.add(Shape::convex_polygon(
            vec![
                rect.left_top(),
                rect.right_top(),
                rect.right_center() + vec2(7.0, 0.0),
                rect.right_bottom(),
                rect.left_bottom(),
            ],
            fill,
            stroke,
        ));
    } else {
        painter.rect(rect, 2, fill, stroke, StrokeKind::Inside);
    }
}

/// Preview of the event a click would create (or open) at the hovered position.
fn ghost(app: &App, painter: &Painter, rect: Rect, row_index: usize, pointer: Pos2) {
    let time = &app.editor.project.time;
    let beat = beat_at(rect, &app.view.arrangement, pointer.x).max(0.0);
    let (position, text, flag) = if row_index == 0 {
        let (bar, start) = time.bar_at(ticks(beat));
        let meter = time.meter_at(bar);
        (start, format!("{}/{}", meter.numerator, meter.denominator), true)
    } else {
        let position = snap_arrangement_position(&app.view.arrangement, time, beat);
        (position, format!("{:.2}", time.bpm_at(position)), false)
    };
    let x = x_at(rect, &app.view.arrangement, beats(position));
    let center = rect.top() + ROW_HEIGHT * (row_index as f32 + 0.5);
    painter.vline(
        x,
        Rangef::new(center - ROW_HEIGHT / 2.0, center + ROW_HEIGHT / 2.0),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 80)),
    );
    let text_color = TEXT().gamma_multiply(0.85);
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), text_color);
    let body = badge_rect(pos2(x, center), galley.size().x);
    paint_badge(painter, body, flag, GHOST_FILL, Stroke::new(1.0, GHOST_STROKE));
    let text_origin = badge_bounds(body, flag).center() - galley.mesh_bounds.center().to_vec2();
    painter.galley(text_origin, galley, text_color);
}

fn marker(painter: &Painter, pos: Pos2, text: &str, flag: bool, hover: Option<Pos2>) -> Option<Rect> {
    let text = painter.layout_no_wrap(text.into(), FontId::proportional(12.0), TEXT());
    let rect = badge_rect(pos, text.size().x);
    let bounds = badge_bounds(rect, flag);
    let hit = bounds.intersect(painter.clip_rect());
    if !hit.is_positive() {
        return None;
    }
    let hovered = hover.is_some_and(|p| hit.contains(p));
    let fill = if hovered { BADGE_HOVER_FILL } else { BUTTON() };
    let stroke = if hovered {
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 72))
    } else {
        Stroke::NONE
    };
    paint_badge(painter, rect, flag, fill, stroke);
    let text_origin = bounds.center() - text.mesh_bounds.center().to_vec2();
    painter.galley(text_origin, text, TEXT());
    Some(hit)
}

fn event_menu(app: &mut App, ui: &mut Ui, target: Target) {
    let (edit_label, delete_label, can_delete) = match target {
        Target::Meter(index) => (crate::i18n::t("Edit Time Signature..."), crate::i18n::t("Delete Time Signature Marker"), index > 0),
        Target::Tempo(position) => (crate::i18n::t("Edit Tempo..."), crate::i18n::t("Delete Tempo Marker"), position > 0),
    };
    if ui.button(edit_label).clicked() {
        time_edit::open(app, target);
        ui.close();
    }
    ui.separator();
    if ui
        .add_enabled(can_delete, Button::new(delete_label))
        .on_disabled_hover_text(crate::i18n::t("The initial time signature and tempo must be retained; edit their values instead"))
        .clicked()
    {
        super::tempo_input::finish(app);
        app.commit_lyric();
        match target {
            Target::Meter(index) => app.editor.delete_meter(index),
            Target::Tempo(position) => app.editor.delete_tempo(position),
        }
        ui.close();
    }
}
