use super::{Gesture, NoteDrag, canvas::note_rect};
use crate::{app::App, model::*, ui::timeline::*};
use eframe::egui::*;
use std::collections::BTreeSet;
pub(super) fn world_origin(rect: Rect, view: &crate::ui::state::ViewState, pos: Pos2) -> (f64, f32) {
    (
        beat_at(rect, &view.piano, pos.x),
        view.top_pitch - (pos.y - rect.top()) / view.row_height,
    )
}

pub(super) fn screen_origin(
    rect: Rect,
    view: &crate::ui::state::ViewState,
    beat: f64,
    pitch: f32,
) -> Pos2 {
    pos2(
        x_at(rect, &view.piano, beat),
        rect.top() + (view.top_pitch - pitch) * view.row_height,
    )
}

pub(super) fn selection_origin(gesture: &Option<Gesture>, app: &App, rect: Rect) -> Option<Pos2> {
    let Some(Gesture::Select {
        origin_beat,
        origin_pitch,
        ..
    }) = gesture
    else {
        return None;
    };
    Some(screen_origin(rect, &app.view, *origin_beat, *origin_pitch))
}

fn edge_axis_speed(pos: f32, min: f32, max: f32, margin: f32) -> f32 {
    if margin <= 0.0 || max - min <= margin * 2.0 {
        return if pos < min {
            -((min - pos) / 16.0).clamp(0.25, 3.0) * 320.0
        } else if pos > max {
            ((pos - max) / 16.0).clamp(0.25, 3.0) * 320.0
        } else {
            0.0
        };
    }
    if pos < min + margin {
        let depth = ((min + margin - pos) / margin).clamp(0.0, 3.0);
        -(depth * 320.0)
    } else if pos > max - margin {
        let depth = ((pos - (max - margin)) / margin).clamp(0.0, 3.0);
        depth * 320.0
    } else {
        0.0
    }
}

pub(super) fn edge_scroll_view(
    view: &mut crate::ui::state::ViewState,
    rect: Rect,
    pos: Pos2,
    dt: f32,
) -> bool {
    const MARGIN: f32 = 24.0;
    let dx = edge_axis_speed(pos.x, rect.left(), rect.right(), MARGIN) * dt;
    let dy = edge_axis_speed(pos.y, rect.top(), rect.bottom(), MARGIN) * dt;
    let old_start = view.piano.start;
    let old_top = view.top_pitch;
    if dx != 0.0 {
        view.piano.start = (view.piano.start + dx as f64 / view.piano.beat_width as f64).max(view.piano.min_start);
    }
    if dy != 0.0 {
        view.top_pitch = (view.top_pitch - dy / view.row_height).clamp(12.0, 127.0);
    }
    (view.piano.start - old_start).abs() > 1e-9 || (view.top_pitch - old_top).abs() > 1e-6
}

pub(super) fn edge_scroll_active(app: &mut App, ui: &Ui, rect: Rect) {
    if !matches!(
        app.gesture,
        Some(
            Gesture::Select { .. }
                | Gesture::Notes { .. }
                | Gesture::Create { .. }
                | Gesture::Anchor(_)
        )
    ) {
        return;
    }
    let (Some(pos), dt) = ui.input(|i| (i.pointer.interact_pos(), i.predicted_dt)) else {
        return;
    };
    let dt = dt.clamp(1.0 / 240.0, 0.05);
    if edge_scroll_view(&mut app.view, rect, pos, dt) {
        ui.ctx().request_repaint();
    }
}

pub(super) fn pitch_at(app: &App, rect: Rect, y: f32) -> i32 {
    (app.view.top_pitch - (y - rect.top()) / app.view.row_height).ceil() as i32
}
pub(super) fn start_gesture(
    app: &mut App,
    ui: &Ui,
    rect: Rect,
    groups: &[super::scene::SceneGroup],
) {
    let Some(origin) = ui.input(|i| i.pointer.press_origin()) else {
        return;
    };
    let modifiers = ui.input(|i| i.modifiers);
    app.commit_lyric();
    app.editor.track_focus=false;
    if let Some((reference, note)) = super::scene::hit_note(app, groups, rect, origin) {
        app.editor.select_reference(app.editor.track, reference.id);
        let r = note_rect(
            &note,
            reference.blick_offset,
            reference.pitch_offset,
            rect,
            app,
        );
        if !app.editor.selected.contains(&note.id) {
            app.editor.selected = BTreeSet::from([note.id]);
        }
        let kind = if origin.x > r.right() - 6.0 {
            NoteDrag::Right
        } else if origin.x < r.left() + 6.0 {
            NoteDrag::Left
        } else {
            NoteDrag::Move
        };
        app.editor.begin(crate::i18n::t("Move Notes"));
        let mut selected: Vec<_> = app
            .editor
            .notes()
            .iter()
            .filter(|n| app.editor.selected.contains(&n.id))
            .cloned()
            .collect();
        let duplicating = modifiers.alt && !modifiers.ctrl && matches!(kind, NoteDrag::Move);
        let baseline_neighbors: Vec<_> = app
            .editor
            .notes()
            .iter()
            .filter(|n| duplicating || !app.editor.selected.contains(&n.id))
            .cloned()
            .collect();
        let movement=if app.preferences.sync_note_parameters && matches!(kind,NoteDrag::Move) {
            app.editor.group().map(|group|Box::new(crate::editor::note_movement::NoteMovement::capture(group,&selected,duplicating)))
        }else{None};
        if duplicating {
            for n in &mut selected {
                n.renew_identity();
            }
            app.editor.selected = selected.iter().map(|n| n.id).collect();
            app.editor
                .group_mut()
                .unwrap()
                .notes
                .extend(selected.clone());
        }
        let (origin_beat, origin_pitch) = world_origin(rect, &app.view, origin);
        app.gesture = Some(Gesture::Notes {
            origin_beat,
            origin_pitch,
            notes: selected,
            baseline_neighbors,
            kind,
            anchor: match kind {
                NoteDrag::Right => note.onset + note.duration,
                _ => note.onset,
            },
            movement,
        });
    } else if app.piano_tool == super::Tool::NoteDraw || modifiers.ctrl {
        app.editor.begin(crate::i18n::t("Create Notes"));
        let beat = beat_at(rect, &app.view.piano, origin.x);
        let at = ticks(if app.view.snap && !(modifiers.ctrl && modifiers.alt) {
            app.view.snap_beat(beat)
        } else {
            beat
        })
        .max(0);
        let baseline_neighbors = app.editor.notes().to_vec();
        let default_dur = ticks(app.view.step());
        if let Some(id) =
            app.create_editor_note(at, default_dur, pitch_at(app, rect, origin.y))
        {
            if app.preferences.prevent_note_overlap_drag {
                let polyphonic = app.editor.current_track().is_instrument();
                let min_len = ticks(if app.view.snap && !(modifiers.ctrl && modifiers.alt) {
                    app.view.step()
                } else {
                    0.01
                });
                crate::editor::note_overlap::resolve_create(
                    &mut app.editor.group_mut().unwrap().notes,
                    &baseline_neighbors,
                    id,
                    min_len,
                    polyphonic,
                );
            }
            let onset = at - app.editor.active_ref().unwrap().blick_offset;
            let (origin_beat, _) = world_origin(rect, &app.view, origin);
            app.gesture = Some(Gesture::Create {
                origin_beat,
                id,
                onset,
                baseline_neighbors,
            });
        } else {
            app.editor.finish();
        }
    } else {
        let at = ticks(beat_at(rect, &app.view.piano, origin.x));
        if let Some(id) = app.editor.group_at(at) {
            app.editor.select_reference(app.editor.track, id);
        }
        let initial = if modifiers.shift {
            app.editor.selected.clone()
        } else {
            BTreeSet::new()
        };
        let (origin_beat, origin_pitch) = world_origin(rect, &app.view, origin);
        app.gesture = Some(Gesture::Select {
            origin_beat,
            origin_pitch,
            initial,
        });
    }
}
pub(super) fn update_gesture(app: &mut App, ui: &Ui, rect: Rect) {
    let Some(p) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    let Some(gesture) = app.gesture.take() else {
        return;
    };
    let modifiers = ui.input(|i| i.modifiers);
    let snapping = app.view.snap && !(modifiers.ctrl && modifiers.alt);
    let minimum = ticks(if snapping { app.view.step() } else { 0.01 });
    let Some(reference) = app.editor.active_ref().cloned() else {
        app.gesture = Some(gesture);
        return;
    };
    match &gesture {
        Gesture::Notes {
            origin_beat,
            origin_pitch,
            notes,
            baseline_neighbors,
            kind,
            anchor,
            movement,
        } => {
            let origin = screen_origin(rect, &app.view, *origin_beat, *origin_pitch);
            let raw = ticks((p.x - origin.x) as f64 / app.view.piano.beat_width as f64);
            let mut delta = if snapping {
                ticks(
                    app.view
                        .snap_beat(beats(anchor + reference.blick_offset + raw)),
                ) - reference.blick_offset
                    - anchor
            } else {
                raw
            };
            let mut pitch = ((origin.y - p.y) / app.view.row_height).round() as i32;
            if modifiers.ctrl && !modifiers.alt {
                if modifiers.shift {
                    delta = 0;
                } else {
                    pitch = 0;
                }
            }
            let min_pitch = notes.iter().map(|n| n.pitch).min().unwrap_or(0);
            let max_pitch = notes.iter().map(|n| n.pitch).max().unwrap_or(127);
            pitch = pitch.clamp(-min_pitch, 127 - max_pitch);
            let min_onset = notes.iter().map(|n| n.onset).min().unwrap_or(0);

            let shortest = notes.iter().map(|n| n.duration).min().unwrap_or(minimum);
            let max_shrink = (shortest - minimum).max(0);
            delta = match kind {
                NoteDrag::Move => delta.max(-min_onset - reference.blick_offset),
                NoteDrag::Left => {
                    delta.clamp((-min_onset - reference.blick_offset).min(0), max_shrink)
                }
                NoteDrag::Right => delta.max(-max_shrink),
            };
            let polyphonic = app.editor.current_track().is_instrument();
            let prevent_drag = app.preferences.prevent_note_overlap_drag;
            let prevent_resize = app.preferences.prevent_note_overlap_resize;
            {
                let group = app.editor.group_mut().unwrap();
                for n in &mut group.notes {
                    if let Some(old) = notes.iter().find(|old| old.id == n.id) {
                        match kind {
                            NoteDrag::Move => {
                                n.onset = old.onset + delta;
                                n.pitch = old.pitch + pitch;
                            }
                            NoteDrag::Left => {
                                n.onset = old.onset + delta;
                                n.duration = old.duration - delta;
                            }
                            NoteDrag::Right => n.duration = old.duration + delta,
                        }
                    }
                }
                if let Some(movement) = movement {
                    movement.apply(group, delta, pitch);
                }
                match kind {
                    NoteDrag::Move if prevent_drag => {
                        crate::editor::note_overlap::resolve_move(
                            &mut group.notes,
                            baseline_neighbors,
                            notes,
                            delta,
                            polyphonic,
                        );
                    }
                    NoteDrag::Left | NoteDrag::Right if prevent_resize => {
                        crate::editor::note_overlap::resolve_resize(
                            &mut group.notes,
                            baseline_neighbors,
                            notes,
                            matches!(kind, NoteDrag::Left),
                            minimum,
                            polyphonic,
                        );
                    }
                    _ => {}
                }
            }
            if app.preferences.editor.play_note_tone && matches!(kind, NoteDrag::Move)
                && let Some(first) = notes.first() {
                super::keyboard::set_note(app, Some((first.pitch + pitch + reference.pitch_offset).clamp(0, 127) as u8));
            }
        }
        Gesture::Create {
            origin_beat,
            id,
            onset,
            baseline_neighbors,
        } => {
            let origin_x = x_at(rect, &app.view.piano, *origin_beat);
            let beat = beat_at(rect, &app.view.piano, p.x);
            let end = ticks(if snapping {
                app.view.snap_beat(beat)
            } else {
                beat
            })
            .clamp(reference.blick_absolute_begin, reference.visible_end())
                - reference.blick_offset;
            let polyphonic = app.editor.current_track().is_instrument();
            let prevent_drag = app.preferences.prevent_note_overlap_drag;
            let group_notes = &mut app.editor.group_mut().unwrap().notes;
            if let Some(n) = group_notes.iter_mut().find(|n| n.id == *id) {
                n.onset = (*onset).min(end);
                n.duration = (end - onset).abs().max(minimum);
                if (p.x - origin_x).abs() < 2.0 {
                    n.onset = *onset;
                }
            }
            if prevent_drag {
                crate::editor::note_overlap::resolve_create(
                    group_notes,
                    baseline_neighbors,
                    *id,
                    minimum,
                    polyphonic,
                );
            }
        }
        Gesture::Select {
            origin_beat,
            origin_pitch,
            initial,
        } => {
            let origin = screen_origin(rect, &app.view, *origin_beat, *origin_pitch);
            let r = Rect::from_two_pos(origin, p);
            let mut selected = initial.clone();
            for n in app.editor.notes() {
                if let Some((start, end)) = reference.note_range(n) {
                    let y = rect.top()
                        + (app.view.top_pitch - (n.pitch + reference.pitch_offset) as f32)
                            * app.view.row_height;
                    let note = Rect::from_min_max(
                        pos2(x_at(rect, &app.view.piano, beats(start)), y + 1.0),
                        pos2(
                            x_at(rect, &app.view.piano, beats(end)),
                            y + app.view.row_height - 1.0,
                        ),
                    );
                    if note.intersects(r) {
                        selected.insert(n.id);
                    }
                }
            }
            app.editor.selected = selected;
        }
        Gesture::Parameter { .. } | Gesture::Phoneme(_) | Gesture::Curve(_) | Gesture::Pitch(_) | Gesture::Anchor(_) | Gesture::Rap(_) => {}
    }
    app.gesture = Some(gesture);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::state::ViewState;

    fn test_canvas() -> Rect {
        Rect::from_min_max(pos2(100.0, 50.0), pos2(500.0, 350.0))
    }

    #[test]
    fn edge_scroll_only_moves_near_or_past_edges() {
        let mut view = ViewState::default();
        view.piano.start = 4.0;
        view.top_pitch = 72.0;
        let canvas = test_canvas();

        assert!(!edge_scroll_view(&mut view, canvas, pos2(300.0, 200.0), 0.016));
        assert_eq!(view.piano.start, 4.0);
        assert_eq!(view.top_pitch, 72.0);

        assert!(edge_scroll_view(&mut view, canvas, pos2(520.0, 40.0), 0.1));
        assert!(view.piano.start > 4.0);
        assert!(view.top_pitch > 72.0);

        let after_right_top = (view.piano.start, view.top_pitch);
        assert!(edge_scroll_view(&mut view, canvas, pos2(90.0, 360.0), 0.1));
        assert!(view.piano.start < after_right_top.0);
        assert!(view.top_pitch < after_right_top.1);
    }

    #[test]
    fn edge_scroll_clamps_bounds_and_keeps_world_origin_anchored() {
        let mut view = ViewState::default();
        view.piano.start = 0.0;
        view.top_pitch = 12.0;
        let canvas = test_canvas();
        assert!(!edge_scroll_view(&mut view, canvas, pos2(50.0, 400.0), 0.1));

        view.piano.start = 2.0;
        view.top_pitch = 72.0;
        let start_pos = pos2(180.0, 170.0);
        let (origin_beat, origin_pitch) = world_origin(canvas, &view, start_pos);

        assert!(edge_scroll_view(&mut view, canvas, pos2(540.0, 380.0), 0.25));
        let anchored = screen_origin(canvas, &view, origin_beat, origin_pitch);
        assert!(anchored.x < start_pos.x);
        assert!(anchored.y < start_pos.y);

        let note = Note::new(ticks(origin_beat), QUARTER, origin_pitch.floor() as i32);
        let mut selected = BTreeSet::new();
        let selection_rect = Rect::from_two_pos(anchored, pos2(540.0, 380.0));
        let y = canvas.top() + (view.top_pitch - note.pitch as f32) * view.row_height;
        let note_box = Rect::from_min_max(
            pos2(x_at(canvas, &view.piano, beats(note.onset)), y + 1.0),
            pos2(
                x_at(canvas, &view.piano, beats(note.onset + note.duration)),
                y + view.row_height - 1.0,
            ),
        );
        if note_box.intersects(selection_rect) {
            selected.insert(note.id);
        }
        assert!(selected.contains(&note.id));
    }
}
