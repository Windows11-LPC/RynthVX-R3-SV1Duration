use super::{
    Gesture,
    gestures::{pitch_at, start_gesture, update_gesture},
    lyrics::lyric,
    scene,
};
use crate::{
    app::App,
    model::*,
    ui::{theme::*, timeline::*},
};
use eframe::egui::*;
use std::collections::BTreeSet;

pub fn note_rect(note: &Note, offset: i64, pitch_offset: i32, rect: Rect, app: &App) -> Rect {
    let x = x_at(rect, &app.view.piano, beats(note.onset + offset));
    let y = rect.top()
        + (app.view.top_pitch - (note.pitch + pitch_offset) as f32) * app.view.row_height;
    Rect::from_min_size(
        pos2(x, y + 1.0),
        vec2(
            (beats(note.duration) * app.view.piano.beat_width as f64) as f32,
            app.view.row_height - 2.0,
        ),
    )
}
/// Piano ruler height.
const RULER_HEIGHT: f32 = 32.0;
pub fn show(app: &mut App, ui: &mut Ui) {
    let all = ui.max_rect();
    if ui.is_enabled() && ui.rect_contains_pointer(all) && ui.input(|i| i.pointer.any_pressed()) {
        app.editor.group_focus=false;
        app.editor.track_focus=false;
    }
    ui.painter().rect_filled(all, 0, PANEL());
    let ruler = Rect::from_min_max(
        pos2(all.left() + GUTTER, all.top()),
        pos2(all.right(), all.top() + RULER_HEIGHT),
    );
    let canvas = Rect::from_min_max(
        pos2(ruler.left(), ruler.bottom() + 20.0),
        all.max,
    );
    crate::ui::scripts::set_viewport(ui.ctx(),"piano",canvas);
    if canvas.height() < 8.0 {
        return;
    }
    super::navigation::reveal_after_layout_change(app, ui, canvas);
    let vertical_zoom = super::zoom::input(app, ui, canvas, all);
    let pan = app.view_pan.drag(
        ui,
        crate::ui::view_pan::Target::Piano,
        Rect::from_min_max(all.min, canvas.max - vec2(6.0, 0.0)),
        app.gesture.is_none() && app.group_gesture.is_none() && !vertical_zoom,
    );
    app.view.piano.start =
        (app.view.piano.start - pan.x as f64 / app.view.piano.beat_width as f64).max(app.view.piano.min_start);
    let response = ui.interact(canvas, Id::new("piano-canvas"), Sense::click_and_drag());
    if response.clicked() || response.drag_started() {
        app.editor.track_focus=false;
        crate::ui::lanes::parameter_deactivate(app);
        crate::ui::phonemes::phoneme_deactivate(app);
    }
    let vertical = if vertical_zoom || matches!(app.gesture, Some(Gesture::Pitch(_) | Gesture::Anchor(_))) {
        0.0
    } else if app.view_pan.is_active() {
        pan.y
    } else if ui.is_enabled()
        && ui.rect_contains_pointer(Rect::from_min_max(
            pos2(all.left(), canvas.top()),
            pos2(canvas.left(), canvas.bottom()),
        ))
    {
        wheel_delta(ui, canvas.height()).y
    } else {
        scroll(ui, &response, canvas, &mut app.view.piano,10.0..=500.0, &app.preferences.editor)
    };
    app.view.top_pitch += vertical / app.view.row_height;
    super::zoom::clamp_view(&mut app.view, canvas.height());
    if response.dragged_by(PointerButton::Primary) {
        super::gestures::edge_scroll_active(app, ui, canvas);
    }
    follow_playhead(
        ui,
        Rect::from_min_max(ruler.min, canvas.max),
        &mut app.view.piano,
        app.editor.transport.position,
        app.editor.transport.playing
            && app.preferences.follow_playhead
            && app.gesture.is_none()
            && app.group_gesture.is_none()
            && app.audio_drag.is_none()
            && !app.view_pan.is_active(),
        app.preferences.follow_playhead_continuous,
    );
    super::background::draw(app, ui, canvas);
    super::keyboard::show(app, ui, all, canvas);
    super::scale_guide::draw_tonic_lines(app, ui, canvas);
    grid(
        ui,
        Rect::from_min_max(pos2(ruler.left(), ruler.bottom()), canvas.max),
        &app.view.piano,
        &app.editor.project.time,
        app.view.step(),
    );
    super::portrait::paint(app, ui, canvas);
    let hover_position = loop_region::show(
        ui,
        Id::new("piano-ruler"),
        ruler,
        &app.view.piano,
        &mut app.editor.transport,
        loop_region::RulerOptions {
            marker_step: app.view.snap.then_some(app.view.step()),
            seek_step: app.preferences.editor.snap_playhead.then_some(app.view.step()),
            enabled: !app.view_pan.is_active()
                && app.gesture.is_none()
                && app.group_gesture.is_none()
                && app.audio_drag.is_none(),
        },
    );
    draw_ruler(
        ui,
        ruler,
        &app.view.piano,
        &app.editor.project.time,
        app.view.step(),
    );
    crate::ui::render_progress::paint_ruler(app, ui, ruler, &app.view.piano);
    let mut groups = scene::snapshot(app, ui.ctx());
    let scene_key = (app.editor.revision, app.editor.track, app.editor.reference);
    if !app.editor.current_track().is_instrumental()
        && app.group_gesture.is_none()
        && !app.view_pan.is_active()
    {
        super::context_menu::prepare(app, ui, &response, canvas, &groups);
        if app.piano_tool.is_pitch()
            && super::context_menu::is_empty(ui)
            && (response.secondary_clicked() || response.context_menu_opened())
        {
            response.context_menu(|ui| super::context_menu::show(app, ui));
        } else if app.piano_tool == super::Tool::PitchDraw {
            super::pitch_edit::interaction(app, ui, &response, canvas);
        } else if app.piano_tool == super::Tool::PitchAnchor {
            super::pitch_anchor::interaction(app, ui, &response, canvas);
        } else {
            interaction(app, ui, &response, canvas, &groups);
        }
        if app.piano_tool.is_pitch() && app.preferences.graph_coordinate_entry {
            super::pitch_anchor::coordinates::show(app, ui, canvas);
        }
    }
    // Rebuild only if interaction may have changed the notes or which ones are shown.
    if app.editor.is_editing()
        || app.gesture.is_some()
        || scene_key != (app.editor.revision, app.editor.track, app.editor.reference)
    {
        groups = scene::snapshot(app, ui.ctx());
    }
    super::background_notes::draw(app, ui, canvas);
    super::rendered::waveforms(app, ui, canvas, &groups);
    let silence_gaps = super::silence_indicators::collect(app, canvas, &groups);
    let hovered_gap = if app.gesture.is_none()
        && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
        && canvas.contains(pos)
        && scene::hit_note(app, &groups, canvas, pos).is_none()
    {
        super::silence_indicators::hit(&silence_gaps, pos)
            .map(|gap| (gap.reference_id, gap.prev_note_id))
    } else {
        None
    };
    super::silence_indicators::draw(app, ui, canvas, &groups, &silence_gaps, hovered_gap);
    super::rendered::pitch_underlay(app, ui, canvas, &groups);
    scene::draw_notes(app, ui, canvas, &groups);
    crate::ui::recording::preview(app, ui, canvas);
    if !app.editor.current_track().is_instrument(){super::phonemes::draw(app,ui,canvas,&groups);}
    super::rendered::pitch(app, ui, canvas, &groups);
    super::pitch_edit::draw(app, ui, canvas, &groups);
    super::pitch_anchor::draw(app, ui, canvas);
    super::retakes::show(app, ui, canvas, &groups);
    let group_outlines = scene::headers(app, ui, canvas, &groups);
    if app.editor.current_track().is_instrument(){crate::ui::instruments::articulation_toolbar(app,ui,canvas);}
    if let Some(origin) = super::gestures::selection_origin(&app.gesture, app, canvas)
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
    {
        let r = Rect::from_two_pos(origin, p).intersect(canvas);
        ui.painter().rect_filled(r, 0, crate::ui::theme::accent(ui).gamma_multiply(0.12));
        ui.painter()
            .rect_stroke(r, 0, Stroke::new(1.0, crate::ui::theme::accent(ui)), StrokeKind::Inside);
    }
    if !app.editor.current_track().is_instrument() && !app.piano_tool.is_pitch()
        && let Some(reference) = app.editor.active_ref().cloned()
    {
        lyric(app, ui, canvas, &reference);
    }
    let viewport_hovered = ui.rect_contains_pointer(all);
    crate::ui::scrollbars::horizontal(
        ui,
        "piano-scrollbar",
        Rect::from_min_max(
            pos2(canvas.left(), canvas.bottom() - 12.0),
            canvas.max - vec2(12.0, 0.0),
        ),
        &mut app.view.piano,
        beats(app.editor.project.end()) + 32.0,
        viewport_hovered,
        &group_outlines,
    );
    crate::ui::scrollbars::vertical(
        ui,
        Rect::from_min_max(pos2(canvas.right() - 12.0, canvas.top()), canvas.max - vec2(0.0, 12.0)),
        &mut app.view.top_pitch,
        app.view.row_height,
        viewport_hovered,
        &group_outlines,
    );
    if viewport_hovered {
        let corner = Rect::from_min_max(canvas.max - Vec2::splat(12.0), canvas.max);
        crate::ui::scrollbars::backdrop(ui, corner, &group_outlines);
    }
    if let Some(position) = hover_position {
        hover_playhead(ui,Rect::from_min_max(ruler.min,canvas.max),ruler.bottom(),&app.view.piano,position);
    }
    playhead(
        ui,
        Rect::from_min_max(ruler.min, canvas.max),
        ruler.bottom(),
        &app.view.piano,
        app.editor.transport.position,
    );
    // Paint the keyboard divider after scrollbar backdrops, just as in arrangement.
    ui.painter()
        .vline(canvas.left(), all.y_range(), Stroke::new(1.0, EDGE()));
}
fn interaction(
    app: &mut App,
    ui: &mut Ui,
    response: &Response,
    canvas: Rect,
    groups: &[scene::SceneGroup],
) {
    let hit = response
        .interact_pointer_pos()
        .and_then(|p| scene::hit_note(app, groups, canvas, p));
    if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
        if let Some((r, n)) = scene::hit_note(app, groups, canvas, p) {
            let rect = note_rect(&n, r.blick_offset, r.pitch_offset, canvas, app);
            if (p.x - rect.left()).abs() < 6.0 || (p.x - rect.right()).abs() < 6.0 {
                response
                    .clone()
                    .on_hover_cursor(CursorIcon::ResizeHorizontal);
            }
        } else if app.gesture.is_none()
            && canvas.contains(p)
            && super::silence_indicators::hit(
                &super::silence_indicators::collect(app, canvas, groups),
                p,
            )
            .is_some()
        {
            response
                .clone()
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(300.0);
                    ui.strong(crate::i18n::t("Pause Between Notes"));
                    ui.label(crate::i18n::t(
                        "Small gaps between notes are treated as pauses. If this is not desired, click the highlighted area to fill up the gap.\n\nYou can disable this indicator in Settings.",
                    ));
                });
        }
    }
    if response.double_clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        app.commit_lyric();
        if !app.editor.current_track().is_instrument() && let Some((reference,note))=super::phonemes::hit(app,groups,canvas,p) {
            let text=super::phonemes::text(app,ui.ctx(),&reference,&note);
            app.editor.select_reference(app.editor.track,reference.id);
            app.editor.selected=BTreeSet::from([note.id]);
            app.lyric=Some(super::LyricEdit {id:note.id,original:text.clone(),text,focus:true,phonemes:true});
        } else if let Some((reference, note)) = hit {
            app.editor.select_reference(app.editor.track, reference.id);
            app.editor.selected = BTreeSet::from([note.id]);
            if !app.editor.current_track().is_instrument() {
                app.edit_lyric();
            }
        } else {
            app.editor.begin(crate::i18n::t("Create Notes"));
            let at = ticks(app.view.snap_beat(beat_at(canvas, &app.view.piano, p.x))).max(0);
            if app.create_editor_note(at, QUARTER, pitch_at(app, canvas, p.y))
                .is_none()
            {
                app.status = crate::i18n::t("Create notes within the note group, or insert a new note group in the arrangement").into();
            }
            app.editor.finish();
        }
    } else if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        app.commit_lyric();
        if let Some((reference, note)) = hit {
            app.editor.select_reference(app.editor.track, reference.id);
            if ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
                if !app.editor.selected.remove(&note.id) {
                    app.editor.selected.insert(note.id);
                }
            } else {
                app.editor.selected = BTreeSet::from([note.id]);
            }
        } else if !ui.input(|i| i.modifiers.ctrl || i.modifiers.shift)
            && let Some(gap) = super::silence_indicators::hit(
                &super::silence_indicators::collect(app, canvas, groups),
                p,
            )
        {
            app.editor.select_reference(app.editor.track, gap.reference_id);
            app.editor
                .close_silence_gap(gap.reference_id, gap.prev_note_id, gap.next_onset);
            return;
        } else {
            let at = ticks(beat_at(canvas, &app.view.piano, p.x));
            if let Some(id) = app.editor.group_at(at) {
                app.editor.select_reference(app.editor.track, id);
            } else {
                app.editor.select_track(app.editor.track);
            }
            app.editor.selected.clear();
        }
    }
    response.context_menu(|ui| super::context_menu::show(app, ui));
    if response.drag_started_by(PointerButton::Primary) {
        start_gesture(app, ui, canvas, groups);
    }
    if response.dragged_by(PointerButton::Primary) {
        update_gesture(app, ui, canvas);
    }
    if response.drag_stopped_by(PointerButton::Primary) {
        app.editor.finish();
        app.gesture = None;
    }
}
