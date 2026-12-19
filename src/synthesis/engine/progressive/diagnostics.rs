use super::{Cursor, PreparedRender, SingleRender};
use serde_json::{Value, json};

impl PreparedRender {
    pub fn diagnostics(&self, cursor: Option<&Cursor<'_, '_>>, seconds: f64) -> Value {
        match self {
            Self::Single(render) => {
                let cursor = match cursor {
                    Some(Cursor::Single(cursor)) => Some(cursor.as_ref()),
                    _ => None,
                };
                json!({"kind": "single", "member": render.diagnostics(cursor, seconds)})
            }
            Self::Ensemble(render) => {
                let cursors = match cursor {
                    Some(Cursor::Ensemble(cursor)) => Some(cursor.members.as_slice()),
                    _ => None,
                };
                let members: Vec<_> = render
                    .members
                    .iter()
                    .enumerate()
                    .map(|(index, member)| {
                        let cursor = cursors
                            .and_then(|cursors| cursors.get(index))
                            .and_then(Option::as_ref);
                        json!({
                            "index": index, "speaker": member.speaker, "gain": member.gain,
                            "render": member.render.diagnostics(cursor, seconds),
                        })
                    })
                    .collect();
                json!({"kind": "unison", "mix": render.pcm.diagnostics(seconds), "members": members})
            }
        }
    }
}

impl SingleRender {
    fn diagnostics(&self, cursor: Option<&super::SingleCursor<'_, '_>>, seconds: f64) -> Value {
        json!({
            "pcm": self.pcm.diagnostics(seconds),
            "note_count": self.acoustic.prepared.phrase.notes.len(),
            "pitch_frames": self.acoustic.pitch.pitch.len(),
            "stage_timings_ms": self.acoustic.timings,
            "cursor": cursor.map(|cursor| cursor.diagnostics()),
        })
    }
}
