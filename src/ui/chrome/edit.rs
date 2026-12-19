mod paste_options;
mod paste;
pub(crate) use paste::{request_group_paste, request_note_paste_at};
pub(super) use paste::clipboard_events;

use crate::{
    app::App,
    ui::{lanes, phonemes, piano},
};
use eframe::egui::{Context, Id, ViewportCommand};

fn anchors(app: &App) -> bool {
    app.piano_tool == piano::Tool::PitchAnchor
}

pub(super) fn selected(app: &App) -> bool {
    if app.editor.track_focus{return !app.editor.selected_tracks.is_empty();}
    if app.editor.group_focus{return !app.editor.selected_groups.is_empty();}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        false
    } else if lanes::parameter_active(app) {
        lanes::parameter_has_selection(app)
    } else if anchors(app) {
        piano::anchor_has_selection(app)
    } else {
        !app.editor.selected.is_empty()
    }
}

pub(crate) fn can_paste(app: &App) -> bool {
    if !rynthvx::clipboard::can_paste(){return false;}
    if app.editor.track_focus{return false;}
    if app.editor.group_focus{return !app.editor.is_editing();}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        false
    } else if lanes::parameter_active(app) {
        lanes::parameter_can_paste(app)
    } else if anchors(app) {
        app.editor.group().is_some() && !app.editor.is_editing()
    } else {
        !app.editor.is_editing()
    }
}

pub(super) fn select_all(app: &mut App) {
    if app.editor.track_focus {app.editor.selected_tracks=app.editor.project.tracks.iter().map(|t|t.id).collect();return;}
    if app.editor.group_focus{app.editor.select_all_groups();return;}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        return;
    }
    if lanes::parameter_active(app) {
        lanes::parameter_select_all(app);
    } else if anchors(app) {
        piano::anchor_select_all(app);
    } else {
        app.editor.select_all_notes();
    }
}

pub(super) fn clear(app: &mut App) {
    if app.editor.track_focus {app.editor.selected_tracks.clear();return;}
    if app.editor.group_focus{app.editor.selected_groups.clear();return;}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        phonemes::phoneme_deactivate(app);
    } else if lanes::parameter_active(app) {
        lanes::parameter_clear(app);
    } else if anchors(app) {
        piano::anchor_clear(app);
    } else {
        app.editor.selected.clear();
    }
}

pub(crate) fn delete(app: &mut App) {
    if app.editor.track_focus {app.editor.delete_tracks();return;}
    if app.editor.group_focus{app.editor.delete_clipboard_groups();return;}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        return;
    }
    if lanes::parameter_active(app) {
        lanes::parameter_delete(app);
    } else if anchors(app) {
        piano::anchor_delete(app);
    } else {
        app.editor.delete_selected();
    }
}

fn focused_group_targets(app: &App) -> Vec<crate::model::EntityId> {
    if !app.editor.selected_groups.is_empty() {
        app.editor.selected_groups.iter().map(|(_, id)| *id).collect()
    } else {
        app.editor.reference.into_iter().collect()
    }
}

pub(super) fn notes_selected(app: &App) -> bool {
    !app.editor.track_focus
        && !app.editor.group_focus
        && !anchors(app)
        && !lanes::parameter_active(app)
        && !phonemes::phoneme_active(app)
        && !app.editor.selected.is_empty()
}

pub(super) fn vocal_notes_selected(app: &App) -> bool {
    !app.editor.current_track().is_instrument() && notes_selected(app)
}

pub(super) fn mute_label(app: &App) -> &'static str {
    if app.editor.group_focus {
        if app.editor.groups_muted(&focused_group_targets(app)) {
            "Unmute Group"
        } else {
            "Mute Group"
        }
    } else if !app.editor.selected.is_empty()
        && app
            .editor
            .notes()
            .iter()
            .filter(|n| app.editor.selected.contains(&n.id))
            .all(|n| n.muted())
    {
        "Unmute Selection"
    } else {
        "Mute Note"
    }
}

pub(super) fn can_toggle_mute(app: &App) -> bool {
    if app.editor.group_focus {
        return !focused_group_targets(app).is_empty();
    }
    app.piano_tool != piano::Tool::PitchAnchor
        && !lanes::parameter_active(app)
        && !phonemes::phoneme_active(app)
        && !app.editor.selected.is_empty()
}

pub(super) fn toggle_mute(app: &mut App) {
    if app.editor.group_focus {
        let targets = focused_group_targets(app);
        if !targets.is_empty() {
            app.commit_lyric();
            app.editor.toggle_group_mute(&targets);
        }
        return;
    }
    if can_toggle_mute(app) {
        app.editor.mute_selected();
    }
}

pub(super) fn can_unlink_groups(app: &App) -> bool {
    let targets = focused_group_targets(app);
    targets
        .into_iter()
        .any(|id| app.editor.is_editable_group(id) && app.editor.is_group_linked(id))
}

pub(super) fn unlink_groups(app: &mut App) {
    let targets = focused_group_targets(app);
    if targets
        .iter()
        .any(|id| app.editor.is_editable_group(*id) && app.editor.is_group_linked(*id))
    {
        app.commit_lyric();
        app.editor.unlink_groups(&targets);
    }
}

pub(crate) fn copy(app: &mut App, ctx: &Context) {
    if app.editor.track_focus{return;}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        return;
    }
    if app.editor.group_focus {copy_notes(app,ctx);}
    else if lanes::parameter_active(app) {
        lanes::parameter_copy(app, ctx);
    } else if anchors(app) {
        piano::anchor_copy(app,ctx);
    } else {
        copy_notes(app, ctx);
    }
}

pub(crate) fn cut(app: &mut App, ctx: &Context) {
    if app.editor.track_focus{return;}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        return;
    }
    if app.editor.group_focus {if copy_notes(app,ctx){app.editor.delete_clipboard_groups();}}
    else if lanes::parameter_active(app) {
        lanes::parameter_cut(app, ctx);
    } else if anchors(app) {
        piano::anchor_cut(app,ctx);
    } else if copy_notes(app, ctx) {
        if app.editor.group_focus{app.editor.delete_clipboard_groups();}else{app.editor.delete_selected();}
    }
}

pub(crate) fn paste(app: &mut App, ctx: &Context) {
    if app.editor.group_focus && can_paste(app){ctx.send_viewport_cmd(ViewportCommand::RequestPaste);return;}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        return;
    }
    if lanes::parameter_active(app) {
        lanes::parameter_paste(app, ctx);
    } else if anchors(app) || can_paste(app) {
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }
}

pub(crate) fn copy_note_menu(app: &mut App, ctx: &Context) {
    app.commit_lyric();
    app.editor.group_focus = false;
    app.editor.track_focus = false;
    copy_notes(app, ctx);
}

pub(crate) fn cut_note_menu(app: &mut App, ctx: &Context) {
    app.commit_lyric();
    app.editor.group_focus = false;
    app.editor.track_focus = false;
    if copy_notes(app, ctx) {
        app.editor.delete_selected();
    }
}

pub(crate) fn can_paste_note_menu(app: &App) -> bool {
    (rynthvx::clipboard::can_paste_notes() || rynthvx::clipboard::can_paste_groups()) && !app.editor.is_editing()
}

fn copy_notes(app: &mut App, ctx: &Context) -> bool {
    if app.editor.group_focus {
        let target = app
            .editor
            .active_ref()
            .map(|r| r.id)
            .or_else(|| app.editor.selected_groups.iter().next().map(|(_, id)| *id));
        if let Some(id) = target
            && let Some(preset) = app.editor.copy_voice_preset(id)
        {
            app.copied_voice_preset = Some(preset);
        }
    }
    match app.editor.copy(app.preferences.sync_note_parameters) {
        Ok(Some(text)) => {
            if let Ok(data) = rynthvx::clipboard::read(&text) && let Some(origin) = data.origin() {
                let start = if app.editor.group_focus { app.view.arrangement.start } else { app.view.piano.start };
                ctx.data_mut(|data| data.insert_temp(Id::new("clipboard-screen-position"), (text.clone(), crate::model::beats(origin) - start)));
            }
            ctx.copy_text(text);
            app.status = crate::i18n::t(if app.editor.group_focus { "Copy" } else { "Notes copied" }).into();
            true
        }
        Ok(None) => false,
        Err(error) => {
            app.status = error;
            false
        }
    }
}

pub(super) fn duplicate(app: &mut App) {
    if app.editor.track_focus {app.editor.duplicate_tracks(false);return;}
    if !app.editor.group_focus && phonemes::phoneme_active(app) {
        return;
    }
    if lanes::parameter_active(app) {
        lanes::parameter_duplicate(app);
        return;
    }
    let result = if app.editor.group_focus{app.editor.duplicate_clipboard_groups()}else{app.editor.duplicate_selected(app.preferences.sync_note_parameters)};
    report_paste(app, result);
}

fn report_paste(app: &mut App, result: Result<usize, String>) {
    match result {
        Ok(0) => {}
        Ok(_) => app.status = crate::i18n::t("Paste").into(),
        Err(error) => app.status = error,
    }
}

pub(super) fn transpose(app: &mut App, up: bool) {
    transpose_semitones(app, if up { 12 } else { -12 });
}

pub(super) fn transpose_semitones(app: &mut App, semitones: i32) {
    if semitones == 0 || !can_transpose(app) {
        return;
    }
    if anchors(app) {
        piano::anchor_transpose(app, f64::from(semitones));
    } else {
        app.editor.transpose(semitones);
    }
}

pub(super) fn can_transpose(app: &App) -> bool {
    !app.editor.track_focus
        && !app.editor.group_focus
        && !lanes::parameter_active(app)
        && !phonemes::phoneme_active(app)
        && selected(app)
}

pub(super) fn can_snap_to_grid(app: &App) -> bool {
    !app.editor.track_focus
        && !app.editor.group_focus
        && !lanes::parameter_active(app)
        && !phonemes::phoneme_active(app)
        && ((anchors(app) && piano::anchor_has_selection(app)) || !app.editor.selected.is_empty())
}

pub(super) fn snap_to_grid(app: &mut App) {
    if !can_snap_to_grid(app) {
        return;
    }
    let grid = crate::editor::grid_step_blicks(app.view.step());
    if anchors(app) {
        piano::anchor_snap_to_grid(app, grid);
    } else {
        app.commit_lyric();
        app.editor
            .snap_notes_to_grid(grid, app.preferences.sync_note_parameters);
    }
}

pub(super) fn create_anchor_points(app: &mut App) {
    app.commit_lyric();
    match piano::anchor_create_points(app) {
        Ok(count) => app.status = crate::lformat!("Created {} anchor points", count),
        Err(reason) => app.status = reason.into(),
    }
}

fn paste_position(app: &App, ctx: &Context, text: &str) -> i64 {
    if app.preferences.editor.paste_position == crate::ui::settings::PastePosition::ScreenPosition {
        let copied = ctx.data(|data| data.get_temp::<(String, f64)>(Id::new("clipboard-screen-position")));
        if let Some((_, offset)) = copied.filter(|(source, _)| source == text) {
            let start = if app.editor.group_focus { app.view.arrangement.start } else { app.view.piano.start };
            return crate::model::ticks((start + offset).max(0.0));
        }
    }
    app.editor.transport.position
}
