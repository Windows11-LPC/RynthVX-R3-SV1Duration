use super::{Group, Note, NoteMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sv1NoteMode {
    Manual,
    Singing,
    Rap,
}

impl Sv1NoteMode {
    pub fn from_note(note: &Note) -> Self {
        if note.musical_type == "rap" {
            Self::Rap
        } else if note
            .extra
            .get("instantMode")
            .and_then(serde_json::Value::as_bool)
            == Some(false)
        {
            Self::Manual
        } else {
            Self::Singing
        }
    }

    pub fn musical_mode(self) -> NoteMode {
        match self {
            Self::Manual | Self::Singing => NoteMode::Singing,
            Self::Rap => NoteMode::Rap,
        }
    }

    pub fn apply(self, note: &mut Note) {
        note.musical_type = self.musical_mode().id().into();
        note.extra
            .insert("instantMode".into(), (self != Self::Manual).into());
    }
}

impl Group {
    pub fn default_note_mode(&self) -> Option<NoteMode> {
        self.default_sv1_note_mode().map(Sv1NoteMode::musical_mode)
    }

    pub fn default_sv1_note_mode(&self) -> Option<Sv1NoteMode> {
        self.extra
            .get("rynthvDefaultNoteMode")
            .and_then(serde_json::Value::as_str)
            .and_then(|value| match value {
                "manual" => Some(Sv1NoteMode::Manual),
                "singing" => Some(Sv1NoteMode::Singing),
                "rap" => Some(Sv1NoteMode::Rap),
                _ => None,
            })
    }

    pub fn set_default_note_mode(&mut self, mode: NoteMode) {
        self.extra
            .insert("rynthvDefaultNoteMode".into(), mode.id().into());
    }

    pub fn set_default_sv1_note_mode(&mut self, mode: Sv1NoteMode) {
        let id = if mode == Sv1NoteMode::Manual {
            "manual"
        } else {
            mode.musical_mode().id()
        };
        self.extra.insert("rynthvDefaultNoteMode".into(), id.into());
    }
}
