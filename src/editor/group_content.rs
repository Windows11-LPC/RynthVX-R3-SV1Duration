use super::Editor;
use crate::model::{EntityId, Group, GroupRef, TakeSet};

impl Editor {
    /// Makes track-owned note content an ordinary clip within the current edit.
    /// Reference and note identities stay intact, including links from other tracks.
    pub fn prepare_group_edit(&mut self, id: EntityId) -> Option<GroupRef> {
        if !self.is_editing() || !self.is_editable_group(id) {
            return None;
        }
        let index = self
            .project
            .tracks
            .iter()
            .position(|track| track.references().any(|reference| reference.id == id))?;
        let track = &mut self.project.tracks[index];
        if track.main_ref.id != id {
            return track
                .groups
                .iter()
                .find(|reference| reference.id == id)
                .cloned();
        }

        let mut reference = track.main_ref.clone();
        if reference.blick_absolute_end < 0 {
            reference.blick_absolute_end = track
                .main_group
                .notes
                .iter()
                .filter_map(|note| reference.note_range(note).map(|(_, end)| end))
                .max()
                .unwrap_or(reference.blick_absolute_begin.saturating_add(1));
        }
        let name = track.group_display_name(&track.main_group).into_owned();
        let mut group = std::mem::replace(&mut track.main_group, Group::new("main"));
        group.name = name;
        track.main_ref.renew_identity();
        track.main_ref.group_id = track.main_group.uuid.clone();
        track.main_ref.blick_absolute_begin = 0;
        track.main_ref.blick_absolute_end = -1;
        track.main_ref.blick_offset = 0;
        track.main_ref.pitch_offset = 0;
        track.main_ref.mute = false;
        track.main_ref.system_pitch_delta = None;
        track
            .main_ref
            .extra
            .insert("takes".into(), TakeSet::default().to_value());
        track.groups.push(reference.clone());
        self.project.library.push(group);
        Some(reference)
    }
}
