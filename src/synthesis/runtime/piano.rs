use super::Runtime;
use crate::{
    model::Project,
    synthesis::audio::piano::score::{PianoNote, PianoScore},
};
use std::sync::Arc;

impl Runtime {
    pub(super) fn prepare_piano(&mut self, project: &Project) -> Result<(), String> {
        self.sync_mixer(project);
        let mut notes = Vec::new();
        for track in &project.tracks {
            if track.is_instrumental()
                || track
                    .instrument
                    .as_ref()
                    .is_some_and(|instrument| instrument.selection.is_some())
            {
                continue;
            }
            let Some(gains) = self.track_gains.get(&track.id) else {
                continue;
            };
            for reference in track
                .visible_references()
                .filter(|reference| !reference.mute)
            {
                let database =
                    crate::model::singer_database(&track.main_ref.database, &reference.database);
                if ["id", "name"].iter().any(|key| {
                    database
                        .get(key)
                        .is_some_and(|value| value.as_str().is_none_or(|text| !text.is_empty()))
                }) {
                    continue;
                }
                let Some(group) = project.group(&reference.group_id) else {
                    continue;
                };
                for note in group.notes.iter().filter(|note| !note.muted()) {
                    let Some((begin, end)) = reference.note_range(note) else {
                        continue;
                    };
                    let Some(pitch) = note
                        .pitch
                        .checked_add(reference.pitch_offset)
                        .filter(|pitch| (0..=127).contains(pitch))
                    else {
                        continue;
                    };
                    let frame = |ticks| {
                        (project.time.seconds_at(ticks).max(0.0) * 48_000.0).round() as usize
                    };
                    let (start, end) = (frame(begin), frame(end));
                    if end > start {
                        notes.push(PianoNote {
                            pitch: pitch as u8,
                            start,
                            end,
                            gains: Arc::clone(gains),
                        });
                    }
                }
            }
        }
        self.piano = None;
        if !notes.is_empty() {
            self.piano = Some(Arc::new(PianoScore::new(notes)?));
        }
        Ok(())
    }
}
