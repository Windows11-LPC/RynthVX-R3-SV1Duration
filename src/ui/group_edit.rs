use crate::{app::App, editor::GroupEdit, model::*};
use eframe::egui::*;

pub struct GroupGesture {
    pub original: GroupRef,
    pub source_track: EntityId,
    pub origin: Pos2,
    pub kind: GroupEdit,
    pub beat_width: f32,
    pub arrangement: bool,
    end: i64,
    baselines: Vec<(EntityId, GroupRef, Vec<GroupRef>)>,
}
pub fn start(
    app: &mut App,
    original: &GroupRef,
    track: EntityId,
    origin: Pos2,
    kind: GroupEdit,
    beat_width: f32,
    arrangement: bool,
) {
    app.commit_lyric();
    app.editor.select_reference(track, original.id);
    app.editor.begin(match kind {
        GroupEdit::Move => crate::i18n::t("Move the group"),
        _ => crate::i18n::t("Adjust Note Group Range"),
    });
    let Some(original) = app.editor.prepare_group_edit(original.id) else {
        app.editor.cancel();
        return;
    };
    let end = if original.blick_absolute_end >= 0 {
        original.blick_absolute_end
    } else {
        app.editor
            .project
            .group(&original.group_id)
            .into_iter()
            .flat_map(|group| &group.notes)
            .filter_map(|note| original.note_range(note).map(|(_, end)| end))
            .max()
            .unwrap_or(original.blick_absolute_begin)
    };
    app.group_gesture = Some(GroupGesture {
        original: original.clone(),
        source_track: track,
        origin,
        kind,
        beat_width,
        arrangement,
        end,
        baselines: app.editor.project.tracks.iter()
            .map(|track| (track.id, track.main_ref.clone(), track.groups.clone()))
            .collect(),
    });
}
pub fn update(app: &mut App, ctx: &Context, target_track: Option<EntityId>) {
    let Some(drag) = &app.group_gesture else {
        return;
    };
    let Some(pointer) = ctx.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    let raw = ticks((pointer.x - drag.origin.x) as f64 / drag.beat_width as f64);
    let anchor = match drag.kind {
        GroupEdit::Right => drag.end,
        _ => drag.original.blick_absolute_begin,
    };
    let delta = if app.view.snap && !ctx.input(|i| i.modifiers.alt) {
        ticks(app.view.snap_beat(beats(anchor.saturating_add(raw)))) - anchor
    } else {
        raw
    };
    let target = if matches!(drag.kind, GroupEdit::Move) {
        target_track.unwrap_or(app.editor.track)
    } else {
        drag.source_track
    };
    let minimum = if app.view.snap {
        ticks(app.view.step())
    } else {
        ticks(0.01)
    };
    for (id, main, baseline) in &drag.baselines {
        if let Some(track) = app.editor.project.tracks.iter_mut().find(|track| track.id == *id) {
            track.groups.clone_from(baseline);
            track.main_ref.clone_from(main);
        }
    }
    let prevent_overlap = match drag.kind {
        GroupEdit::Move => app.preferences.editor.prevent_group_overlap_drag,
        _ => app.preferences.editor.prevent_group_overlap_resize,
    };
    app.editor
        .edit_group(&drag.original, target, drag.kind, delta, minimum);
    if prevent_overlap && let Some(track) = app.editor.project.tracks.iter_mut().find(|track| track.id == target) {
        crate::editor::group_overlap::resolve(track, drag.original.id, minimum);
    }
}
pub fn finish(app: &mut App) {
    app.editor.finish();
    app.group_gesture = None;
}
pub fn context_menu(
    app: &mut App,
    ui: &mut Ui,
    track_id: EntityId,
    reference: &GroupRef,
    split_at: Option<i64>,
) {
    let menu_item = super::chrome::item;
    let targets = app.editor.group_targets(track_id, reference.id);
    let editable = targets.iter().all(|id| app.editor.is_editable_group(*id));
    let can_split =
        targets.len() == 1 && split_at.is_some_and(|at| app.editor.can_split_group(reference.id, at));
    let can_merge = app.editor.can_merge_groups();
    let can_unlink = targets
        .iter()
        .any(|id| app.editor.is_editable_group(*id) && app.editor.is_group_linked(*id));
    let all_muted = app.editor.groups_muted(&targets);

    if menu_item(ui, crate::i18n::t("Split Group"), "", can_split)
        && let Some(at) = split_at
    {
        app.commit_lyric();
        app.editor.split_group(reference.id, at);
    }
    if menu_item(ui, crate::i18n::t("Merge Groups"), "", can_merge) {
        app.commit_lyric();
        app.editor.merge_selected_groups();
    }
    if menu_item(ui, crate::i18n::t("Unlink Group"), "", can_unlink) {
        app.commit_lyric();
        app.editor.unlink_groups(&targets);
    }
    let mute_label = if all_muted { "Unmute Group" } else { "Mute Group" };
    if menu_item(ui, crate::i18n::t(mute_label), "Ctrl+M", !targets.is_empty()) {
        app.commit_lyric();
        app.editor.toggle_group_mute(&targets);
    }

    ui.separator();
    let ctx = ui.ctx().clone();
    if menu_item(ui, crate::i18n::t("Copy"), "Ctrl+C", !targets.is_empty()) {
        app.editor.group_focus = true;
        super::chrome::edit::copy(app, &ctx);
    }
    if menu_item(ui, crate::i18n::t("Cut"), "Ctrl+X", editable) {
        app.editor.group_focus = true;
        super::chrome::edit::cut(app, &ctx);
    }
    if menu_item(ui, crate::i18n::t("Paste"), "Ctrl+V", super::chrome::edit::can_paste_note_menu(app)) {
        super::chrome::edit::request_note_paste_at(app, &ctx, track_id,
            split_at.unwrap_or(app.editor.transport.position),
            crate::editor::NotePasteTarget::Group(reference.id));
    }
    if menu_item(ui, crate::i18n::t("Delete Selection"), "Delete", editable) {
        app.editor.group_focus = true;
        super::chrome::edit::delete(app);
    }

    ui.separator();
    let can_paste_preset = app.copied_voice_preset.is_some() && !targets.is_empty();
    if menu_item(ui, crate::i18n::t("Paste Voice Preset"), "", can_paste_preset)
        && let Some(preset) = app.copied_voice_preset.clone()
    {
        app.commit_lyric();
        app.editor.paste_voice_preset(&targets, &preset);
    }

    ui.menu_button(crate::i18n::t("Set Voice"), |ui| {
        let inherits_all = targets.iter().all(|id| {
            app.editor.reference_by_id(*id).is_some_and(|(_, r)| {
                r.database.as_object().is_none_or(serde_json::Map::is_empty)
            })
        });
        let inherit_label = if inherits_all {
            format!("✓ {}", crate::i18n::t("(inherit track defaults)"))
        } else {
            crate::i18n::t("(inherit track defaults)").to_owned()
        };
        if ui.button(inherit_label).clicked() {
            app.commit_lyric();
            app.editor.set_group_voice(&targets, None);
            app.request_language_detection();
            ui.close();
        }
        ui.separator();
        let entries: Vec<_> = {
            let catalog = app.synthesis.library.catalog();
            super::voice_library::selector::representative_entries(catalog, None, true)
                .into_iter()
                .filter_map(|entry| {
                    let family = entry.family?;
                    Some((
                        entry.database_id.clone(),
                        entry.display_name.clone(),
                        entry.localized_display_name().to_owned(),
                        entry.revision,
                        family,
                    ))
                })
                .collect()
        };
        if app.synthesis.library.is_scanning() && entries.is_empty() {
            ui.add_enabled(false, Button::new(crate::i18n::t("Loading voice...")));
        } else if entries.is_empty() {
            ui.add_enabled(false, Button::new(crate::i18n::t("No available voice was found")));
        } else {
            let active_id = (!inherits_all && targets.len() == 1)
                .then(|| {
                    app.editor.reference_by_id(reference.id).and_then(|(_, r)| {
                        r.database
                            .get("databaseId")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    })
                })
                .flatten();
            for (database_id, display_name, localized_name, revision, family) in entries {
                let is_selected = active_id.as_deref() == Some(database_id.as_str());
                let text = if is_selected {
                    format!("✓ {localized_name}")
                } else {
                    localized_name
                };
                if ui.button(text).clicked() {
                    app.commit_lyric();
                    app.editor.set_group_voice(
                        &targets,
                        Some((&database_id, &display_name, revision, family)),
                    );
                    app.request_language_detection();
                    ui.close();
                }
            }
        }
    });

}
