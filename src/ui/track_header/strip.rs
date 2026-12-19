use crate::{
    app::App,
    model::{EntityId, Track},
    ui::track_color::TrackColors,
};
use eframe::egui::*;
use std::collections::BTreeSet;

// Full-height 10 px drag target with 8 px painted color strip.
pub(super) const HIT_WIDTH: f32 = 10.0;
const COLOR_INSET: f32 = 2.0;

#[derive(Clone)]
struct Drag {
    track: EntityId,
    original_order: Vec<EntityId>,
    selection: BTreeSet<EntityId>,
}

fn drag_id() -> Id {
    Id::new("arrangement-track-strip-drag")
}

pub(super) fn show(app: &mut App, ui: &mut Ui, header: Rect, track: &Track) {
    let hit = Rect::from_min_size(header.min, vec2(HIT_WIDTH, header.height()));
    let response = ui
        .interact(hit, Id::new(("track-strip", track.id)), Sense::drag())
        .on_hover_cursor(CursorIcon::Grabbing);
    let color_rect = Rect::from_min_max(hit.min + vec2(COLOR_INSET, 0.0), hit.max);
    ui.painter()
        .rect_filled(color_rect, 0, TrackColors::new(track).accent);

    // Paint two columns of three 1 px grip dots spaced 4 px apart vertically.
    if ui.rect_contains_pointer(header) || response.dragged_by(PointerButton::Primary) {
        let center = color_rect.center();
        for x in [-1.5, 1.5] {
            for y in [-4.0, 0.0, 4.0] {
                ui.painter().rect_filled(
                    Rect::from_center_size(center + vec2(x, y + 0.5), Vec2::splat(1.0)),
                    0,
                    Color32::from_rgb(42, 43, 43),
                );
            }
        }
    }
    if response.drag_started_by(PointerButton::Primary) {
        begin_drag(app, ui.ctx(), track.id);
    }
}

pub(super) fn begin_drag(app: &mut App, ctx: &Context, track: EntityId) {
    app.commit_lyric();
    app.editor.select_track_header(track, false, false);
    let drag = Drag {
        track,
        selection: app.editor.track_edit_targets(track),
        original_order: app
            .editor
            .project
            .tracks
            .iter()
            .map(|track| track.id)
            .collect(),
    };
    ctx.data_mut(|data| data.insert_temp(drag_id(), drag));
}

pub(in crate::ui) fn finish_drag(app: &mut App, ui: &Ui, rows: &[(EntityId, Rect)]) {
    let Some(drag) = ui.ctx().data(|data| data.get_temp::<Drag>(drag_id())) else {
        return;
    };
    let (focused, escape, held, released, pointer) = ui.input(|input| {
        (
            input.focused,
            input.key_pressed(Key::Escape),
            input.pointer.button_down(PointerButton::Primary),
            input.pointer.button_released(PointerButton::Primary),
            input.pointer.interact_pos(),
        )
    });
    let same_order = app
        .editor
        .project
        .tracks
        .iter()
        .map(|track| track.id)
        .eq(drag.original_order.iter().copied());
    let cancelled = !focused
        || escape
        || !same_order
        || drag.selection != app.editor.selected_tracks
        || (!held && !released);
    let source = rows.iter().position(|(id, _)| *id == drag.track);
    // Resolve drop slot from the captured pointer's vertical position only.
    let target = pointer
        .filter(|pointer| ui.clip_rect().y_range().contains(pointer.y))
        .and_then(|pointer| {
            rows.iter()
                .position(|(_, row)| row.top() <= pointer.y && pointer.y < row.bottom())
        });

    if !cancelled {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let (Some(source), Some(target)) = (source, target)
            && !drag.selection.contains(&rows[target].0)
        {
            let boundary = if target < source {
                rows[target].1.top()
            } else {
                rows[target].1.bottom()
            };
            // 1 px target boundary expanded by 1 px on each side (3 px total).
            let top = (boundary - f32::from(target > source) - 1.0).clamp(
                ui.clip_rect().top(),
                (ui.clip_rect().bottom() - 3.0).max(ui.clip_rect().top()),
            );
            let marker = Rect::from_min_size(
                pos2(ui.max_rect().left(), top),
                vec2(ui.max_rect().width(), 3.0),
            );
            // Translucent blue insertion highlight.
            ui.painter().rect_filled(
                marker,
                0,
                Color32::from_rgba_unmultiplied(66, 162, 200, 128),
            );
            if released {
                app.editor.move_tracks_to(drag.track, target);
            }
        }
    }
    if cancelled || released {
        ui.ctx().data_mut(|data| data.remove::<Drag>(drag_id()));
        ui.ctx().stop_dragging();
    }
}
