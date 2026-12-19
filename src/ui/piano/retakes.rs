use super::scene::SceneGroup;
use crate::{
    app::App,
    editor::RetakeSelection,
    model::TakeSet,
    ui::{
        group_geometry::visible_note_rect,
        icons::Icon,
        retakes::{self, Target},
        theme::CANVAS,
        timeline::x_at,
        track_color::TrackColors,
    },
};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui, canvas: Rect, groups: &[SceneGroup]) {
    if !app.show_retakes || app.gesture.is_some() || app.group_gesture.is_some() {
        return;
    }
    let colors = TrackColors::new(app.editor.current_track());
    let idle_color = colors.accent.lerp_to_gamma(CANVAS(), 0.30);
    for group in groups {
        for note in &group.notes {
            let Ok(takes) = TakeSet::from_extra(&note.extra) else {
                continue;
            };
            if takes.takes.len() < 2 {
                continue;
            }
            let Some(note_rect) = visible_note_rect(
                note,
                &group.reference,
                canvas,
                &app.view.piano,
                app.view.top_pitch,
                app.view.row_height,
            ) else {
                continue;
            };
            let Some((start, end)) = group.reference.note_range(note) else {
                continue;
            };
            let left = x_at(canvas, &app.view.piano, crate::model::beats(start));
            let right = x_at(canvas, &app.view.piano, crate::model::beats(end));
            let width = (right - left).max(0.0);
            // Reserve up to 24 px for the icon; show the number with 7–30 px left,
            // the full label with 31+, and no text below 7 px.
            let icon_width = width.min(24.0);
            let text_width = width - icon_width;
            let text = if takes.active_take_id == 0 || text_width < 7.0 {
                String::new()
            } else if text_width < 31.0 {
                takes.active_take_id.to_string()
            } else {
                retakes::label(takes.active_take_id)
            };
            let galley =
                ui.painter()
                    .layout_no_wrap(text, FontId::proportional(10.5), Color32::PLACEHOLDER);
            let rect = Rect::from_min_size(pos2(left, note_rect.bottom() + 4.0), vec2(width, 20.0));
            let clipped = rect.intersect(canvas).intersect(ui.clip_rect());
            if !clipped.is_positive() {
                continue;
            }
            let response = ui.interact(
                clipped,
                Id::new(("note-retake", group.reference.id, note.id)),
                Sense::click_and_drag(),
            );
            let color = if response.hovered() || response.is_pointer_button_down_on() {
                colors.accent
            } else {
                idle_color
            };
            let painter = ui.painter().with_clip_rect(clipped);
            let mut child = crate::ui::child(
                ui,
                clipped,
                ("note-retake-icon", group.reference.id, note.id),
            );
            child.set_clip_rect(clipped);
            Icon::Retake.paint(
                &child,
                Rect::from_center_size(
                    rect.left_center() + vec2(icon_width * 0.5, 1.0),
                    Vec2::splat(13.0),
                ),
                color,
            );
            let text_rect = Rect::from_min_max(pos2(left + icon_width, rect.top()), rect.max);
            painter.with_clip_rect(clipped.intersect(text_rect)).galley(
                rect.left_center() + vec2(icon_width, -galley.size().y * 0.5),
                galley,
                color,
            );
            let selection = RetakeSelection::from_set(&takes);
            Popup::menu(&response).width(220.0).show(|ui| {
                retakes::choices_at(
                    app,
                    ui,
                    &selection,
                    Target::Note {
                        reference: &group.reference,
                        id: note.id,
                    },
                );
            });
            response
                .on_hover_cursor(CursorIcon::Default)
                .on_hover_text(crate::lformat!(
                    "{} · click to select this note's take",
                    retakes::label(takes.active_take_id)
                ));
        }
    }
}
