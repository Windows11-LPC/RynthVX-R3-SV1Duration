use super::App;
use crate::model::{EntityId, NoteMode};

impl App {
    pub(crate) fn create_editor_note(
        &mut self,
        at: i64,
        duration: i64,
        pitch: i32,
    ) -> Option<EntityId> {
        let id = self.editor.add_note(at, duration, pitch)?;
        if !self.editor.current_track().is_instrument() {
            let defaults = &self.preferences.editor;
            let mode = self.editor.default_note_mode().unwrap_or(if defaults.default_rap {
                NoteMode::Rap
            } else {
                NoteMode::Singing
            });
            let note = self
                .editor
                .group_mut()?
                .notes
                .iter_mut()
                .find(|note| note.id == id)?;
            note.lyrics.clone_from(&defaults.default_lyrics);
            note.musical_type = mode.id().into();
        }
        Some(id)
    }
}
