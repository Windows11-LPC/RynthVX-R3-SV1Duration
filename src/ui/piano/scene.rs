use crate::editor::GroupEdit;
use crate::{
    app::App,
    model::*,
    ui::{
        group_edit,
        group_geometry::*,
        theme::*,
        timeline::x_at,
        track_color::{TrackColors, foreground},
    },
};
use eframe::egui::*;
use std::{collections::BTreeMap, sync::Arc};

pub struct SceneGroup {
    pub reference: GroupRef,
    pub notes: Vec<Note>,
    issues: BTreeMap<u64, String>,
    label_end: i64,
}

#[derive(Clone)]
struct CachedScene {
    revision: u64,
    track: u64,
    reference: Option<u64>,
    groups: Arc<Vec<SceneGroup>>,
}

pub fn snapshot(app: &App, ctx: &Context) -> Arc<Vec<SceneGroup>> {
    let id = Id::new("piano-scene-snapshot");
    if !app.editor.is_editing()
        && let Some(cached) = ctx.data(|data| data.get_temp::<CachedScene>(id))
        && cached.revision == app.editor.revision
        && cached.track == app.editor.track
        && cached.reference == app.editor.reference
    {
        return cached.groups;
    }
    let mut groups: Vec<_> = app
        .editor
        .current_track()
        .visible_references()
        .filter_map(|r| {
            app.editor.project.group(&r.group_id).map(|g| SceneGroup {
                reference: r.clone(),
                notes: g.notes.clone(),
                issues: crate::synthesis::plan::note_issues::timeline(
                    g.notes.iter().map(|note| {
                        (
                            note.id,
                            note.onset,
                            note.duration,
                            note.pitch.saturating_add(r.pitch_offset),
                            note.muted(),
                        )
                    }),
                    app.editor.current_track().is_instrument(),
                ),
                label_end: r.blick_absolute_end,
            })
        })
        .collect();
    let mut starts: Vec<_> = groups
        .iter()
        .map(|group| group.reference.blick_absolute_begin)
        .collect();
    starts.sort_unstable();
    starts.dedup();
    for group in &mut groups {
        if group.label_end < 0 {
            group.label_end = group
                .notes
                .iter()
                .filter_map(|note| group.reference.note_range(note).map(|(_, end)| end))
                .max()
                .unwrap_or(group.reference.blick_absolute_begin);
        }
        // Sticky labels hand over in timeline order, independently of which
        // group is selected and therefore painted last.
        let next = starts.partition_point(|&start| start <= group.reference.blick_absolute_begin);
        if let Some(&next_start) = starts.get(next) {
            group.label_end = group.label_end.min(next_start);
        }
    }
    groups.sort_by_key(|g| app.editor.reference == Some(g.reference.id));
    let groups = Arc::new(groups);
    if !app.editor.is_editing() {
        ctx.data_mut(|data| {
            data.insert_temp(
                id,
                CachedScene {
                    revision: app.editor.revision,
                    track: app.editor.track,
                    reference: app.editor.reference,
                    groups: groups.clone(),
                },
            )
        });
    }
    groups
}
pub fn hit_note(
    app: &App,
    groups: &[SceneGroup],
    canvas: Rect,
    pos: Pos2,
) -> Option<(GroupRef, Note)> {
    groups.iter().rev().find_map(|g| {
        g.notes
            .iter()
            .rev()
            .find(|n| {
                visible_note_rect(
                    n,
                    &g.reference,
                    canvas,
                    &app.view.piano,
                    app.view.top_pitch,
                    app.view.row_height,
                )
                .is_some_and(|r| r.contains(pos))
            })
            .map(|n| (g.reference.clone(), n.clone()))
    })
}
pub fn draw_notes(app: &App, ui: &Ui, canvas: Rect, groups: &[SceneGroup]) {
    let colors = TrackColors::new(app.editor.current_track());
    let drawing_pitch = app.piano_tool.is_pitch();
    let audition = super::keyboard::audition_notes(app);
    for g in groups {
        let active = app.editor.reference == Some(g.reference.id);
        let painter = ui.painter().with_clip_rect(
            clip_rect(&g.reference, canvas, &app.view.piano).intersect(ui.clip_rect()),
        );
        let instrument_marks = app
            .editor
            .current_track()
            .is_instrument()
            .then(|| super::instrument_articulations::for_group(app, &g.reference, &g.notes));
        if let Some(marks) = &instrument_marks {
            for (index, mark) in marks.iter().enumerate() {
                let Some(next) = mark.outgoing_slur else {
                    continue;
                };
                let pair = [&g.notes[index], &g.notes[next]];
                if g.issues.contains_key(&pair[0].id) || g.issues.contains_key(&pair[1].id) {
                    continue;
                }
                let left = super::canvas::note_rect(
                    pair[0],
                    g.reference.blick_offset,
                    g.reference.pitch_offset,
                    canvas,
                    app,
                );
                let right = super::canvas::note_rect(
                    pair[1],
                    g.reference.blick_offset,
                    g.reference.pitch_offset,
                    canvas,
                    app,
                );
                if left.union(right).intersects(painter.clip_rect()) {
                    let mut color = if active { colors.note } else { colors.inactive };
                    if drawing_pitch { color = color.gamma_multiply(0.45); }
                    super::instrument_articulations::connection(&painter, left, right, color);
                }
            }
        }
        for (note_index, note) in g.notes.iter().enumerate() {
            if visible_note_rect(
                note,
                &g.reference,
                canvas,
                &app.view.piano,
                app.view.top_pitch,
                app.view.row_height,
            )
            .is_none()
            {
                continue;
            }
            let r = super::canvas::note_rect(
                note,
                g.reference.blick_offset,
                g.reference.pitch_offset,
                canvas,
                app,
            );
            let selected = active && !drawing_pitch && app.editor.selected.contains(&note.id);
            let invalid = g.issues.contains_key(&note.id)
                || super::phonemes::error(app, &g.reference, note).is_some();
            let color = if note.muted() || invalid {
                MUTED().gamma_multiply(0.4)
            } else if selected {
                colors.accent
            } else if active {
                colors.note
            } else {
                colors.inactive
            };
            let color = if drawing_pitch {
                color.gamma_multiply(0.45)
            } else {
                color
            };
            let outline = Stroke::new(0.7, if selected { colors.highlight }
                else { colors.accent.gamma_multiply(if active { 0.7 } else { 0.35 }) });
            let auditioned = super::keyboard::is_auditioned(audition, note.pitch + g.reference.pitch_offset);
            if let Some(marks) = &instrument_marks {
                let paint = |fill, stroke| super::instrument_articulations::paint(
                    &painter, &marks[note_index], r, fill, stroke);
                paint(color, if drawing_pitch { Stroke::NONE } else { outline });
                if auditioned { paint(colors.highlight.gamma_multiply(0.5), Stroke::new(1.5, colors.highlight)); }
            } else {
                let radius = if note.musical_type == NoteMode::Rap.id() {
                    CornerRadius::from(r.height() / 2.0)
                } else { CornerRadius::same(2) };
                painter.rect_filled(r, radius, color);
                if auditioned {
                    painter.rect_filled(r, radius, colors.highlight.gamma_multiply(0.5));
                    painter.rect_stroke(r, radius, Stroke::new(1.5, colors.highlight), StrokeKind::Inside);
                }
                if !drawing_pitch { painter.rect_stroke(r, radius, outline, StrokeKind::Inside); }
            }
            let text_color = if drawing_pitch || (note.muted() && active) {
                TEXT()
            } else if active {
                foreground(color)
            } else {
                MUTED()
            };
            let note_clip = r.intersect(painter.clip_rect());
            if app.editor.current_track().is_instrument() {
                let symbols_start = if app.preferences.editor.show_instrument_note_names {
                    let label = crate::ui::pitch_name(note.pitch + g.reference.pitch_offset);
                    super::note_label::paint(
                        &painter.with_clip_rect(note_clip),
                        r,
                        &label,
                        FontId::proportional(11.0),
                        text_color,
                    ) + 3.0
                } else {
                    super::note_label::bounds(r).left()
                };
                crate::ui::instruments::articulation::note_symbols(
                    ui,
                    &instrument_marks.as_ref().expect("instrument note marks")[note_index].names,
                    r,
                    painter.clip_rect(),
                    symbols_start,
                    text_color,
                );
                continue;
            }
            super::note_label::paint(
                &painter.with_clip_rect(note_clip),
                r,
                &note.lyrics,
                FontId::proportional(12.0),
                text_color,
            );
        }
    }
}
/// Draws group outlines, labels and edge handles. Returns the outlines, which the scrollbars
/// repaint above their backdrops.
pub fn headers(app: &mut App, ui: &mut Ui, canvas: Rect, groups: &[SceneGroup]) -> Vec<Shape> {
    let mut outlines = Vec::new();
    let track = app.editor.track;
    let colors = TrackColors::new(app.editor.current_track());
    let drawing_pitch = app.piano_tool.is_pitch();
    for g in groups {
        let r = group_rect(&g.reference, canvas, &app.view.piano);
        let border = if app.editor.reference == Some(g.reference.id) {
            colors.accent
        } else {
            colors.accent.gamma_multiply(0.5)
        };
        let header_clip = Rect::from_min_max(pos2(canvas.left(), canvas.top() - 20.0), canvas.max)
            .intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(header_clip);
        if !r.intersects(canvas) {
            continue;
        }
        if !g.reference.mute {
            crate::ui::render_progress::paint(
                app,
                ui,
                track,
                g.reference.id,
                r,
                canvas,
                &app.view.piano,
            );
        }
        let outline = Shape::rect_stroke(r, 2, Stroke::new(1.0, border), StrokeKind::Inside);
        painter.add(outline.clone());
        outlines.push(outline);
        let name = app
            .editor
            .project
            .group(&g.reference.group_id)
            .map(|group| app.editor.current_track().group_display_name(group))
            .unwrap_or_default();
        let ink = Color32::BLACK;
        let name = name.into_owned();
        let text = painter.layout_no_wrap(name.clone(), FontId::proportional(12.0), ink);
        let label_bounds = Rect::from_min_max(
            r.min,
            pos2(
                x_at(canvas, &app.view.piano, beats(g.label_end)),
                r.bottom(),
            ),
        );
        if let Some(tag) = label_rect(label_bounds, canvas, text.size().x + 12.0) {
            painter.rect_filled(
                tag,
                CornerRadius {
                    nw: 3,
                    ne: 3,
                    sw: 0,
                    se: 0,
                },
                border,
            );
            let response = ui.interact(
                tag.intersect(header_clip),
                Id::new(("group-label", g.reference.id)),
                if drawing_pitch {
                    Sense::click()
                } else {
                    Sense::click_and_drag()
                },
            );
            if response.clicked() || response.secondary_clicked() {
                app.commit_lyric();
                if response.secondary_clicked() {
                    if app
                        .editor
                        .selected_groups
                        .contains(&(track, g.reference.id))
                    {
                        app.editor.group_focus = true;
                    } else {
                        app.editor
                            .select_group_clipboard(track, g.reference.id, false);
                    }
                } else {
                    app.editor.select_reference(track, g.reference.id);
                }
            }
            if response.double_clicked()
                && !ui.input(|input| input.modifiers.command || input.modifiers.shift)
            {
                crate::ui::rename::start_group(app, ui, g.reference.id, &name);
            }
            if !drawing_pitch
                && response.drag_started_by(PointerButton::Primary)
                && g.reference.blick_absolute_end >= 0
                && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            {
                group_edit::start(
                    app,
                    &g.reference,
                    track,
                    origin,
                    GroupEdit::Move,
                    app.view.piano.beat_width,
                    false,
                );
            }
            response
                .context_menu(|ui| group_edit::context_menu(app, ui, track, &g.reference, None));
            let edit_rect = Rect::from_min_size(
                tag.min,
                vec2(
                    label_bounds.right().min(canvas.right()) - tag.left(),
                    tag.height(),
                ),
            );
            if !crate::ui::rename::group_field(
                app,
                ui,
                edit_rect,
                g.reference.id,
                FontId::proportional(12.0),
                ink,
            ) {
                painter.with_clip_rect(tag.intersect(header_clip)).galley(
                    pos2(tag.left() + 6.0, tag.center().y - text.size().y / 2.0),
                    text,
                    ink,
                );
            }
        }
        if !drawing_pitch && g.reference.blick_absolute_end >= 0 {
            for (side, x, kind) in [
                ("left", r.left(), GroupEdit::Left),
                ("right", r.right(), GroupEdit::Right),
            ] {
                if x < canvas.left() || x > canvas.right() {
                    continue;
                }
                let edge =
                    Rect::from_min_max(pos2(x - 3.0, canvas.top()), pos2(x + 3.0, canvas.bottom()))
                        .intersect(canvas);
                let response = ui
                    .interact(
                        edge,
                        Id::new(("piano-group-edge", g.reference.id, side)),
                        Sense::drag(),
                    )
                    .on_hover_cursor(CursorIcon::ResizeHorizontal);
                if response.drag_started_by(PointerButton::Primary)
                    && let Some(origin) = ui.input(|i| i.pointer.press_origin())
                {
                    group_edit::start(
                        app,
                        &g.reference,
                        track,
                        origin,
                        kind,
                        app.view.piano.beat_width,
                        false,
                    );
                }
            }
        }
    }
    if app.group_gesture.as_ref().is_some_and(|g| !g.arrangement) {
        group_edit::update(app, ui.ctx(), None);
    }
    outlines
}
