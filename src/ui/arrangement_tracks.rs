use super::{group_edit, theme::*, timeline::*, track_color::TrackColors};
use crate::{app::App, editor::GroupEdit, model::*};
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui, timeline_left: f32, scroll: f32) {
    let rect = ui.max_rect();
    // Light per-track copies: group notes are read from the project, so the copies skip them.
    let count = app.editor.project.tracks.len();
    let mut track_rects = Vec::new();
    for index in 0..count {
        let Some(track) = app.editor.project.tracks.get(index).map(Track::header_copy) else {
            break;
        };
        let track = &track;
        let y = rect.top() + index as f32 * 56.0 - scroll;
        let head = Rect::from_min_size(
            pos2(rect.left(), y),
            vec2(timeline_left - rect.left(), 56.0),
        );
        let body = Rect::from_min_max(pos2(timeline_left, y), pos2(rect.right(), y + 56.0));
        track_rects.push((track.id, body));
        if !head.intersects(rect) {
            continue;
        }
        ui.painter().rect_filled(
            head,
            0,
            if app.editor.selected_tracks.contains(&track.id) {
                crate::ui::theme::BORDER()
            } else {
                PANEL()
            },
        );
        super::track_header::show(app, ui, head, track);
        if track.is_instrumental() {
            super::instrumental::show(app, ui, body, track);
            continue;
        }
        let response = ui.interact(body, Id::new(("track-body", track.id)), Sense::click());
        let pointer = response.interact_pointer_pos();
        let at = pointer.map(|p| {
            ticks(
                app.view
                    .snap_beat(beat_at(body, &app.view.arrangement, p.x)),
            )
            .max(0)
        });

        let context_id = Id::new(("insert-group-position", track.id));
        if response.secondary_clicked()
            && let Some(at) = at
        {
            ui.ctx().data_mut(|d| d.insert_temp(context_id, at));
        }
        if response.double_clicked()
            && let Some(at) = at
        {
            app.commit_lyric();
            app.editor.add_group_at(track.id, at);
        } else if response.clicked() {
            app.commit_lyric();
            app.editor.select_track(track.id);
            app.editor.group_focus=true;
            app.editor.selected_groups.clear();
        }
        response.context_menu(|ui| {
            if ui.button(crate::i18n::t("Insert New Group")).clicked() {
                let at = ui
                    .ctx()
                    .data(|d| d.get_temp::<i64>(context_id))
                    .unwrap_or(0);
                app.commit_lyric();
                app.editor.add_group_at(track.id, at);
                ui.close();
            }
            ui.separator();
            let enabled=(rynthvx::clipboard::can_paste_notes() || rynthvx::clipboard::can_paste_groups()) && !app.editor.is_editing();
            for (label,linked) in [("Paste",false),("Paste as Linked Groups",true)] {
                if ui.add_enabled(enabled && (!linked || rynthvx::clipboard::can_paste_groups()),Button::new(crate::i18n::t(label))).clicked(){
                    let at=ui.ctx().data(|d|d.get_temp::<i64>(context_id)).unwrap_or(0);
                    if linked {
                        super::chrome::edit::request_group_paste(app,ui.ctx(),track.id,at,true);
                    } else {
                        super::chrome::edit::request_note_paste_at(app,ui.ctx(),track.id,at,crate::editor::NotePasteTarget::NewGroup);
                    }
                    ui.close();
                }
            }
        });
        // The header or context menu above may have deleted or moved this track this frame.
        let Some(has_main_notes) = app.editor.project.tracks.iter()
            .find(|t| t.id == track.id)
            .map(|t| !t.main_group.notes.is_empty())
        else {
            continue;
        };
        let mut references: Vec<_> = std::iter::once(&track.main_ref)
            .filter(|_| has_main_notes)
            .chain(&track.groups)
            .collect();
        references.sort_by_key(|r| app.editor.reference == Some(r.id));
        for reference in references {
            group(app, ui, body, track, reference);
        }
    }
    for index in 1..=count {
        let y = rect.top() + index as f32 * 56.0 - scroll;
        if (rect.top()..=rect.bottom()).contains(&y) {
            super::arrangement::divider(ui.painter(), rect.x_range(), y);
        }
    }
    let empty = Rect::from_min_max(
        pos2(rect.left(), (rect.top() + count as f32 * 56.0 - scroll).max(rect.top())),
        rect.max,
    );
    if empty.is_positive() {
        let track = app.editor.current_track().header_copy();
        ui.interact(empty, Id::new("empty-track-area"), Sense::click())
            .context_menu(|ui| super::track_header::context_menu(app, ui, &track));
    }
    if app.group_gesture.as_ref().is_some_and(|g| g.arrangement) {
        let target = ui.input(|i| i.pointer.interact_pos()).and_then(|p| {
            track_rects
                .iter()
                .find(|(_, r)| r.contains(p))
                .map(|(id, _)| *id)
        });
        group_edit::update(app, ui.ctx(), target);
    }
    super::track_header::finish_drag(app, ui, &track_rects);
}
fn group(app: &mut App, ui: &mut Ui, body: Rect, track: &Track, reference: &GroupRef) {
    let colors = TrackColors::new(track);
    let Some(group) = app.editor.project.group(&reference.group_id) else {
        return;
    };
    let end = if reference.blick_absolute_end < 0 {
        group
            .notes
            .iter()
            .filter_map(|n| reference.note_range(n).map(|r| r.1))
            .max()
            .unwrap_or(0)
    } else {
        reference.blick_absolute_end
    };
    let region = Rect::from_min_max(
        pos2(
            x_at(
                body,
                &app.view.arrangement,
                beats(reference.blick_absolute_begin),
            ),
            body.top() + 1.0,
        ),
        pos2(
            x_at(body, &app.view.arrangement, beats(end)),
            body.bottom() - 1.0,
        ),
    );
    let clip = region.intersect(body).intersect(ui.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let selected = if app.editor.group_focus {app.editor.selected_groups.contains(&(track.id,reference.id))}else{app.editor.reference==Some(reference.id)};
    let missing=app.synthesis.voice_not_installed(track,reference);
    let painter = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    let fill = if selected {
        colors.accent.lerp_to_gamma(CANVAS(), 0.15)
    } else {
        colors.note
    };
    let fill = if reference.mute {
        fill.lerp_to_gamma(CANVAS(), 0.65)
    } else {
        fill
    };
    let note_stroke = if reference.mute {
        colors.highlight.lerp_to_gamma(CANVAS(), 0.65)
    } else {
        colors.highlight
    };
    let title_color = if reference.mute {
        TEXT().gamma_multiply(0.55)
    } else {
        Color32::WHITE
    };
    painter.rect_filled(region, 3, fill);
    let content = painter.with_clip_rect(clip);
    let name = track.group_display_name(group).into_owned();
    let name_position = pos2(region.left() + 6.0, region.top() + 5.0);
    let name_galley = content.layout_no_wrap(name.clone(), FontId::proportional(11.0), title_color);
    let name_rect = Rect::from_min_size(name_position, name_galley.size() + vec2(4.0, 3.0)).intersect(clip);
    for note in &group.notes {
        if let Some((start, end)) = reference.note_range(note) {
            let y = (body.top() + if missing {29.0}else{40.0} - (note.pitch + reference.pitch_offset - 60) as f32 * 0.6)
                .clamp(body.top() + 22.0, (body.bottom() - if missing {20.0}else{5.0}).max(body.top() + 22.0));
            content.line_segment(
                [
                    pos2(x_at(body, &app.view.arrangement, beats(start)), y),
                    pos2(x_at(body, &app.view.arrangement, beats(end)), y),
                ],
                Stroke::new(1.5, note_stroke),
            );
        }
    }
    if missing {
        let center=pos2(clip.left()+11.0,body.bottom()-10.0);
        super::icons::Icon::Warning.paint(ui,Rect::from_center_size(center,Vec2::splat(13.0)),TEXT());
        let db=crate::model::effective_singer_database(&track.main_ref.database,&reference.database);
        let name=db.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
        content.text(center+vec2(9.0,0.0),Align2::LEFT_CENTER,name,FontId::proportional(11.0),TEXT());
    }
    if !missing && !reference.mute {
        super::render_progress::paint(app, ui, track.id, reference.id, region, body, &app.view.arrangement);
    }
    let response = ui.interact(
        clip,
        Id::new(("arrangement-group", reference.id)),
        Sense::click_and_drag(),
    );
    if missing {response.clone().on_hover_text(crate::i18n::t("NOT INSTALLED"));}
    let split_context_id = Id::new(("group-split-position", reference.id));
    if response.clicked() || response.secondary_clicked() {
        app.commit_lyric();
        let multiple=response.clicked() && ui.input(|i|i.modifiers.command);
        if response.secondary_clicked() && app.editor.selected_groups.contains(&(track.id,reference.id)) {
            app.editor.group_focus=true;
        }else{
            app.editor.select_group_clipboard(track.id,reference.id,multiple);
        }
        if response.secondary_clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let beat = beat_at(body, &app.view.arrangement, pointer.x);
            let split_at = if !ui.input(|i| i.modifiers.alt) {
                ticks(app.view.snap_beat(beat))
            } else {
                ticks(beat)
            };
            ui.ctx().data_mut(|d| d.insert_temp(split_context_id, split_at));
        }
    }
    if response.double_clicked() && !ui.input(|input| input.modifiers.command || input.modifiers.shift)
        && response.interact_pointer_pos().is_some_and(|pointer| name_rect.contains(pointer)) {
        super::rename::start_group(app, ui, reference.id, &name);
    }
    let kind_at = |p: Pos2| {
        if (p.x - region.left()).abs() < 6.0 {
            GroupEdit::Left
        } else if (p.x - region.right()).abs() < 6.0 {
            GroupEdit::Right
        } else {
            GroupEdit::Move
        }
    };
    if let Some(p) = ui.input(|i| i.pointer.hover_pos())
        && clip.contains(p)
    {
        response.clone().on_hover_cursor(match kind_at(p) {
            GroupEdit::Move => CursorIcon::Grab,
            _ => CursorIcon::ResizeHorizontal,
        });
    }
    if response.drag_started_by(PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        group_edit::start(
            app,
            reference,
            track.id,
            origin,
            kind_at(origin),
            app.view.arrangement.beat_width,
            true,
        );
    }
    let split_at = ui.ctx().data(|d| d.get_temp::<i64>(split_context_id));
    response.context_menu(|ui| group_edit::context_menu(app, ui, track.id, reference, split_at));
    let edit_rect = Rect::from_min_size(name_position - vec2(3.0, 2.0),
        vec2((clip.right() - name_position.x + 3.0).max(0.0), 20.0)).intersect(clip);
    if !super::rename::group_field(app, ui, edit_rect, reference.id, FontId::proportional(11.0), title_color) {
        content.galley(name_position, name_galley, title_color);
    }

}
