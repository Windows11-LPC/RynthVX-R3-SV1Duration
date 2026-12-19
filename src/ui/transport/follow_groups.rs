use crate::app::App;

pub(crate) fn follow_note_groups(app: &mut App) {
    if !app.editor.transport.playing
        || !app.preferences.follow_playhead
        || !app.preferences.follow_note_groups
        || app.editor.is_editing()
        || app.gesture.is_some()
        || app.group_gesture.is_some()
        || app.lyric.is_some()
        || app.rename.is_some()
        || app.recording.active()
    {
        return;
    }

    let track = app.editor.current_track();
    if track.is_instrumental() {
        return;
    }
    let position = app.editor.transport.position;
    let reference = track
        .visible_references()
        .filter(|reference| {
            let end = if reference.blick_absolute_end >= 0 {
                reference.blick_absolute_end
            } else {
                app.editor
                    .project
                    .group(&reference.group_id)
                    .into_iter()
                    .flat_map(|group| &group.notes)
                    .filter_map(|note| reference.note_range(note).map(|(_, end)| end))
                    .max()
                    .unwrap_or(reference.blick_absolute_begin)
            };
            position >= reference.blick_absolute_begin && position < end
        })
        .max_by_key(|reference| {
            (
                reference.blick_absolute_begin,
                reference.id != track.main_ref.id,
                app.editor.reference == Some(reference.id),
            )
        })
        .map(|reference| reference.id);

    if let Some(reference) = reference
        && app.editor.reference != Some(reference)
    {
        app.editor.select_reference(app.editor.track, reference);
    }
}
