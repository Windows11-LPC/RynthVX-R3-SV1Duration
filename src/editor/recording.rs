use super::Editor;
use crate::model::{EntityId, Note};

impl Editor {
    pub fn quantize_recording(
        &mut self,
        mode: crate::midi::recording::Quantization,
        grid: i64,
        simplicity: f32,
    ) -> Result<(), String> {
        use crate::midi::recording::Quantization;
        let revision = self.revision;
        let result = match mode {
            Quantization::Grid => Ok(self.snap_notes_to_grid(grid, false)),
            Quantization::Smart => self.smart_quantize_selected(simplicity),
            _ => Ok(0),
        };
        if self.revision != revision {
            self.history.coalesce_previous();
        }
        let offset = self
            .active_ref()
            .map_or(0, |reference| reference.blick_offset);
        let bounds = self
            .notes()
            .iter()
            .filter(|note| self.selected.contains(&note.id))
            .map(|note| (note.onset + offset, note.onset + offset + note.duration))
            .fold(None, |bounds, (first, last)| {
                Some(match bounds {
                    Some((begin, end)) => (i64::min(begin, first), i64::max(end, last)),
                    None => (first, last),
                })
            });
        if let Some((first, last)) = bounds {
            let revision = self.revision;
            self.begin("Record MIDI");
            self.extend_recording_group(first, last);
            self.finish();
            if self.revision != revision {
                self.history.coalesce_previous();
            }
        }
        result.map(|_| ())
    }

    pub fn insert_recording(
        &mut self,
        track: EntityId,
        reference: Option<EntityId>,
        start: i64,
        end: i64,
        mut notes: Vec<Note>,
        overwrite: bool,
    ) -> Result<(), String> {
        if notes.is_empty() {
            return Ok(());
        }
        if self
            .project
            .tracks
            .iter()
            .find(|item| item.id == track)
            .is_none_or(|item| item.is_instrumental())
        {
            return Err("The MIDI recording track is no longer available.".into());
        }
        self.finish();
        self.begin("Record MIDI");
        self.track = track;
        self.reference = reference.filter(|id| {
            self.current_track()
                .visible_references()
                .any(|item| item.id == *id)
        });
        let first = notes
            .iter()
            .map(|note| note.onset)
            .min()
            .unwrap()
            .min(start);
        let last = notes
            .iter()
            .map(|note| note.onset.saturating_add(note.duration))
            .max()
            .unwrap()
            .max(end);
        if self.reference.is_none() {
            let begin = self.project.time.bar_at(first).1;
            self.insert_group(track, begin, last.saturating_sub(begin).max(1));
        }
        let instrument = self.current_track().is_instrument();
        let default_mode = self.default_note_mode();
        let default_sv1_mode = self.group().and_then(|group| group.default_sv1_note_mode());
        let reference = self.active_ref().unwrap().clone();
        for note in &mut notes {
            note.onset -= reference.blick_offset;
            note.pitch = (note.pitch - reference.pitch_offset).clamp(0, 127);
            if instrument {
                note.lyrics.clear();
                note.attributes
                    .insert("articulationsFixed".into(), false.into());
            } else if let Some(mode) = default_mode {
                note.musical_type = mode.id().into();
                if default_sv1_mode == Some(crate::model::Sv1NoteMode::Manual) {
                    crate::model::Sv1NoteMode::Manual.apply(note);
                }
            }
        }
        let selected = notes.iter().map(|note| note.id).collect();
        let group = self.group_mut().unwrap();
        if overwrite {
            let begin = first - reference.blick_offset;
            let end = last - reference.blick_offset;
            let mut tails = Vec::new();
            group.notes.retain_mut(|note| {
                let note_end = note.onset.saturating_add(note.duration);
                if note_end <= begin || note.onset >= end {
                    return true;
                }
                if note_end > end {
                    let mut tail = note.clone();
                    tail.renew_identity();
                    tail.onset = end;
                    tail.duration = note_end - end;
                    tails.push(tail);
                }
                if note.onset < begin {
                    note.duration = begin - note.onset;
                    true
                } else {
                    false
                }
            });
            group.notes.extend(tails);
        }
        group.notes.extend(notes);
        group.notes.sort_by_key(|note| note.onset);
        self.group_focus = false;
        self.track_focus = false;
        self.selected_groups.clear();
        self.selected_tracks.clear();
        self.selected = selected;
        self.extend_recording_group(first, last);
        self.finish();
        Ok(())
    }

    pub fn extend_recording_group(&mut self, first: i64, last: i64) {
        let Some(id) = self.reference else { return };
        let track = self
            .project
            .tracks
            .iter_mut()
            .find(|track| track.id == self.track)
            .unwrap();
        if let Some(reference) = track.groups.iter_mut().find(|reference| reference.id == id) {
            reference.blick_absolute_begin = reference.blick_absolute_begin.min(first);
            if reference.blick_absolute_end >= 0 {
                reference.blick_absolute_end = reference.blick_absolute_end.max(last);
            }
        }
    }
}
