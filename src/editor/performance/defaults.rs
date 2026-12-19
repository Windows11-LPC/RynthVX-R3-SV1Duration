use super::Editor;
use crate::model::NoteMode;

impl Editor {
    pub fn default_note_mode(&self) -> Option<NoteMode> {
        self.group()?.default_note_mode()
    }

    pub fn set_default_note_mode(&mut self, mode: NoteMode) -> bool {
        if self.is_editing()
            || self.current_track().is_instrumental()
            || self.current_track().is_instrument()
            || self.group().is_none()
            || self.default_note_mode() == Some(mode)
        {
            return false;
        }
        self.begin("Change Default Note Mode");
        self.group_mut().unwrap().set_default_note_mode(mode);
        self.finish();
        true
    }
}
