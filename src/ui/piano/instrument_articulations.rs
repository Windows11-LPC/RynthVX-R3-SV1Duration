use crate::{
    app::App,
    model::{GroupRef, Note},
};
use eframe::egui::{Color32, Painter, Rect, Stroke, pos2, vec2};

pub(super) struct Marks {
    pub names: Vec<String>,
    incoming_slur: Option<std::cmp::Ordering>,
    pub outgoing_slur: Option<usize>,
    outgoing_direction: Option<std::cmp::Ordering>,
}

pub(super) fn for_group(app: &App, reference: &GroupRef, notes: &[Note]) -> Vec<Marks> {
    let mut marks: Vec<_> = notes
        .iter()
        .map(|note| Marks {
            names: crate::ui::instruments::effective_articulations(app, reference.id, note),
            incoming_slur: None,
            outgoing_slur: None,
            outgoing_direction: None,
        })
        .collect();
    let eligible: Vec<_> = notes
        .iter()
        .enumerate()
        .filter(|(_, note)| {
            !note.muted() && note.duration > 0 && note.onset.checked_add(note.duration).is_some()
        })
        .map(|(index, _)| index)
        .collect();
    let rows: Vec<_> = eligible
        .iter()
        .map(|&index| {
            let note = &notes[index];
            crate::synthesis::instruments::VoiceNote {
                start: app.editor.project.time.seconds_at(note.onset + reference.blick_offset),
                end: app.editor.project.time.seconds_at(note.onset + note.duration + reference.blick_offset),
                pitch: f64::from(note.pitch + reference.pitch_offset)
                    + note.extra.get("detune").and_then(serde_json::Value::as_f64).unwrap_or(0.0) / 100.0
                    + crate::synthesis::instruments::tuning_transposition(reference).unwrap_or(0.0),
            }
        })
        .collect();
    for (left, right) in crate::synthesis::instruments::connected_pairs(&rows) {
        let left = eligible[left];
        let right = eligible[right];
        if marks[left].names.iter().any(|name| name == "Slur") {
            marks[left].outgoing_slur = Some(right);
            let direction = notes[right].pitch.cmp(&notes[left].pitch);
            marks[left].outgoing_direction = Some(direction);
            marks[right].incoming_slur = Some(direction);
        }
    }
    marks
}

/// Slur/tie-aware note painter using separate corner radii and quadratic arcs.
pub(super) fn paint(painter: &Painter, marks: &Marks, rect: Rect, fill: Color32, stroke: Stroke) {
    use eframe::egui::epaint::{CornerRadius, StrokeKind};
    use std::cmp::Ordering::{Equal, Greater, Less};
    let round = (rect.height() * 0.5).floor();
    let clamp = |radius: f32| radius.min(rect.width() * 0.5).min(rect.height() * 0.5).round() as u8;
    let radius = CornerRadius {
        nw: clamp(match marks.incoming_slur {
            Some(Greater) => round,
            Some(Less) => 0.0,
            Some(Equal) | None => 2.0,
        }),
        ne: clamp(match marks.outgoing_direction {
            Some(Less) => round,
            Some(Greater) => 0.0,
            Some(Equal) | None => 2.0,
        }),
        se: clamp(match marks.outgoing_direction {
            Some(Greater) => round,
            Some(Less) => 0.0,
            Some(Equal) | None => 2.0,
        }),
        sw: clamp(match marks.incoming_slur {
            Some(Less) => round,
            Some(Greater) => 0.0,
            Some(Equal) | None => 2.0,
        }),
    };
    painter.rect(rect, radius, fill, stroke, StrokeKind::Inside);
}

/// 10e1970 connects the bottom edge of the higher note to the top edge of the
/// lower note with a one-device-pixel rectangle at the source note's right edge.
pub(super) fn connection(painter: &Painter, left: Rect, right: Rect, color: Color32) {
    if left.top() == right.top() {
        return;
    }
    let (top, bottom) = if left.top() < right.top() {
        (left.bottom(), right.top())
    } else {
        (right.bottom(), left.top())
    };
    if bottom <= top {
        return;
    }
    let scale = painter.ctx().pixels_per_point();
    let edge = (left.right() * scale).round() / scale;
    let top = (top * scale).round() / scale;
    let bottom = (bottom * scale).round() / scale;
    painter.rect_filled(
        Rect::from_min_size(pos2(edge, top), vec2(1.0 / scale, bottom - top)),
        0.0,
        color,
    );
}
