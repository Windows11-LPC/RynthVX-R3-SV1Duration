use crate::{app::App, ui::group_geometry::visible_note_rect};
use eframe::egui::{Id, Rect, Ui};

/// Keep the selected group discoverable when a short piano panel opens or resizes.
pub(super) fn reveal_after_layout_change(app: &mut App, ui: &Ui, canvas: Rect) {
    let key = (app.editor.track, app.editor.reference, canvas.height());
    let id = Id::new("piano-note-reveal-layout");
    let previous = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<(u64, Option<u64>, f32)>(id);
        data.insert_temp(id, key);
        previous
    });
    if previous == Some(key) || app.gesture.is_some() || app.group_gesture.is_some()
        || app.view_pan.is_active()
    {
        return;
    }
    let Some(reference) = app.editor.active_ref() else { return; };
    let visible_notes: Vec<_> = app.editor.notes().iter().filter_map(|note| {
        let (begin, end) = reference.note_range(note)?;
        let left = crate::model::beats(begin);
        let right = crate::model::beats(end);
        let view_end = app.view.piano.start + f64::from(canvas.width() / app.view.piano.beat_width);
        (right > app.view.piano.start && left < view_end).then_some(note)
    }).collect();
    if visible_notes.iter().any(|note| visible_note_rect(note, reference, canvas,
        &app.view.piano, app.view.top_pitch, app.view.row_height).is_some())
    {
        return;
    }
    if let Some(note) = visible_notes.first() {
        let rows = canvas.height() / app.view.row_height;
        let padding = ((rows - 1.0) * 0.5).clamp(0.0, 9.0);
        app.view.top_pitch = (note.pitch as f32 + reference.pitch_offset as f32 + padding).clamp(12.0, 127.0);
    }
}
