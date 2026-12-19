use super::{
    child,
    control_hints::hint,
    icons::{Icon, IconButton},
    label,
    state::DragPayload,
    theme::*,
    timeline::*,
};
use crate::{app::App, model::*};
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 4, CANVAS());
    let gutter = 250.0_f32.min(rect.width() * 0.36);
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), 42.0));
    ui.painter().rect_filled(
        header,
        if app.view.arrangement_collapsed {
            CornerRadius::same(4)
        } else {
            CornerRadius {
                nw: 4,
                ne: 4,
                sw: 0,
                se: 0,
            }
        },
        PANEL(),
    );
    let mut bar = child(
        ui,
        Rect::from_min_max(
            header.min + vec2(6.0, 8.0),
            pos2(rect.left() + gutter - 6.0, header.bottom() - 8.0),
        ),
        "arrangement-header",
    );
    bar.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if ui
            .add(
                IconButton::new(
                    if app.view.arrangement_collapsed {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    },
                    crate::i18n::t("Expand / Collapse Arrangement"),
                )
                .size(vec2(12.0, 24.0))
                .icon_size(12.0),
            )
            .clicked()
        {
            app.view.arrangement_collapsed = !app.view.arrangement_collapsed;
        }
        super::section_title(ui, crate::i18n::t("Arrangement"), DragPayload::Arrangement);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let create = ui.add(
                IconButton::new(Icon::Plus, crate::i18n::t("Create Track"))
                    .control_hint(hint("Add Tracks", "Click here to add a new track."))
                    .size(vec2(23.0, 24.0))
                    .icon_size(17.0),
            );
            Popup::menu(&create).show(|ui| super::instrumental::create_menu(app, ui));
            if ui
                .add(
                    IconButton::new(Icon::TempoTracks, crate::i18n::t("Show / Hide Tempo and Time Signature Tracks"))
                        .control_hint(hint(
                            "Tempo/Signature Lanes",
                            "Click here to show/hide the tempo and time signature lanes.",
                        ))
                        .size(vec2(24.0, 24.0))
                        .icon_size(17.0)
                        .selected(app.show_time_tracks)
                        .background(PANEL()),
                )
                .clicked()
            {
                app.show_time_tracks = !app.show_time_tracks;
            }
        });
    });
    if app.view.arrangement_collapsed {
        super::card::finish(ui, rect);
        return;
    }
    let ruler = Rect::from_min_max(
        pos2(rect.left() + gutter, rect.top()),
        pos2(rect.right(), header.bottom()),
    );
    let time_height = if app.show_time_tracks {
        super::time_tracks::ROW_HEIGHT * 2.0
    } else {
        0.0
    };
    let body = Rect::from_min_max(
        pos2(ruler.left(), header.bottom()),
        rect.max,
    );
    super::scripts::set_viewport(ui.ctx(),"arrangement",body);
    let pan = app.view_pan.drag(
        ui,
        super::view_pan::Target::Arrangement,
        Rect::from_min_max(ruler.min, body.max),
        app.gesture.is_none() && app.group_gesture.is_none() && app.audio_drag.is_none(),
    );
    app.view.arrangement.start = (app.view.arrangement.start
        - pan.x as f64 / app.view.arrangement.beat_width as f64)
        .max(app.view.arrangement.min_start);
    let response = ui.interact(body, Id::new("arrangement-background"), Sense::click());
    let header_scroll = Rect::from_min_max(
        pos2(rect.left(), header.bottom() + time_height),
        pos2(body.left(), body.bottom()),
    );
    let vertical = if app.view_pan.is_active() {
        pan.y
    } else if ui.rect_contains_pointer(header_scroll) {

        wheel_delta(ui, header_scroll.height()).y
    } else {
        scroll(ui, &response, body, &mut app.view.arrangement,2.0..=100.0, &app.preferences.editor)
    };
    let scroll_id = Id::new("track-scroll");
    let viewport_height = (body.height() - time_height).max(0.0);
    let tracks_height = app.editor.project.tracks.len() as f32 * 56.0;
    let trailing_space = 56.0_f32.min(viewport_height * 0.5);
    let max_scroll = (tracks_height + trailing_space - viewport_height).max(0.0);
    let scroll = ui.ctx().data_mut(|d| {
        let value = d.get_temp::<f32>(scroll_id).unwrap_or(0.0);
        let value = (value - vertical).clamp(0.0, max_scroll);
        d.insert_temp(scroll_id, value);
        value
    });
    follow_playhead(
        ui,
        Rect::from_min_max(ruler.min, body.max),
        &mut app.view.arrangement,
        app.editor.transport.position,
        app.editor.transport.playing
            && app.preferences.follow_playhead
            && app.gesture.is_none()
            && app.group_gesture.is_none()
            && app.audio_drag.is_none()
            && !app.view_pan.is_active(),
        app.preferences.follow_playhead_continuous,
    );
    let hover_position = loop_region::show(
        ui,
        Id::new("arrangement-ruler"),
        ruler,
        &app.view.arrangement,
        &mut app.editor.transport,
        loop_region::RulerOptions {
            marker_step: app.view.snap.then_some(ARRANGEMENT_GRID),
            seek_step: app.preferences.editor.snap_playhead.then_some(ARRANGEMENT_GRID),
            enabled: !app.view_pan.is_active()
                && app.gesture.is_none()
                && app.group_gesture.is_none()
                && app.audio_drag.is_none(),
        },
    );
    draw_ruler(
        ui,
        ruler,
        &app.view.arrangement,
        &app.editor.project.time,
        ARRANGEMENT_GRID,
    );
    super::render_progress::paint_ruler(app, ui, ruler, &app.view.arrangement);
    let grid_bottom = (body.top() + time_height + tracks_height - scroll)
        .min(body.bottom())
        .max(body.top());
    grid(
        ui,
        Rect::from_min_max(body.min, pos2(body.right(), grid_bottom)),
        &app.view.arrangement,
        &app.editor.project.time,
        ARRANGEMENT_GRID,
    );
    if app.show_time_tracks {
        let time_rect = Rect::from_min_size(body.min, vec2(body.width(), time_height)).intersect(body);
        for (index, text) in [crate::i18n::t("Signature"), crate::i18n::t("Tempo")].into_iter().enumerate() {
            let y = header.bottom() + index as f32 * super::time_tracks::ROW_HEIGHT;
            let row_band = Rect::from_min_size(
                pos2(rect.left(), y),
                vec2(rect.width(), super::time_tracks::ROW_HEIGHT),
            );
            // Layer-aware, so a popup over the row (e.g. a dropdown option) does not highlight it.
            let row_hovered = ui.rect_contains_pointer(row_band)
                && !app.view_pan.is_active()
                && app.group_gesture.is_none();
            let fill = if row_hovered {
                crate::ui::theme::BORDER()
            } else {
                PANEL()
            };
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(rect.left(), y), vec2(gutter, row_band.height())),
                0,
                fill,
            );
            label(
                ui,
                pos2(rect.left() + 14.0, row_band.center().y),
                text,
                if row_hovered { TEXT() } else { MUTED() },
            );
        }
        super::time_tracks::show(app, ui, time_rect);
    }
    let tracks_rect = Rect::from_min_max(
        pos2(rect.left(), header.bottom() + time_height),
        rect.max,
    );
    if tracks_rect.is_positive() {
        super::arrangement_tracks::show(
            app,
            &mut child(ui, tracks_rect, "tracks"),
            ruler.left(),
            scroll,
        );
    }
    // Row dividers go on top of every row fill so none is half covered and they all read the same.
    let rows = if app.show_time_tracks { 2 } else { 0 };
    for row in 0..=rows {
        divider(ui.painter(), rect.x_range(), header.bottom() + row as f32 * super::time_tracks::ROW_HEIGHT);
    }
    let viewport_hovered = ui.rect_contains_pointer(rect);
    let scrollbar_area = body;
    let scrollbar_corner = scrollbar_area.max - Vec2::splat(12.0);
    super::scrollbars::horizontal(
        ui,
        "arrangement-scrollbar",
        Rect::from_min_max(
            pos2(scrollbar_area.left(), scrollbar_corner.y),
            pos2(scrollbar_corner.x, scrollbar_area.bottom()),
        ),
        &mut app.view.arrangement,
        beats(app.editor.project.end()) + 32.0,
        viewport_hovered,
        &[],
    );
    if viewport_hovered {
        // Keep the right-hand scrollbar strip visible even before it has a handle.
        super::scrollbars::backdrop(
            ui,
            Rect::from_min_max(
                pos2(scrollbar_corner.x, scrollbar_area.top()),
                scrollbar_area.max,
            ),
            &[],
        );
    }
    if let Some(position) = hover_position {
        hover_playhead(ui,Rect::from_min_max(ruler.min,body.max),ruler.bottom(),&app.view.arrangement,position);
    }
    playhead(
        ui,
        Rect::from_min_max(ruler.min, body.max),
        ruler.bottom(),
        &app.view.arrangement,
        app.editor.transport.position,
    );
    super::rendering_hint::show(ui,body,app.synthesis.is_synthesizing(),app.editor.current_track().is_instrument());
    // The scrollbar fills belong below the card/lane divider and panel outline.
    ui.painter()
        .vline(ruler.left(), rect.y_range(), Stroke::new(1.0, EDGE()));
    super::card::finish(ui, rect);
}

/// A horizontal divider between arrangement rows. Paint it after the fills on both sides of it.
pub(super) fn divider(painter: &Painter, x: Rangef, y: f32) {
    painter.hline(x, y, Stroke::new(1.0, EDGE()));
}
