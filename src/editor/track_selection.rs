use super::Editor;
use crate::model::EntityId;
use std::collections::BTreeSet;

impl Editor {
    /// Editing a selected track edits the selection; an unrelated target stays local.
    pub fn track_edit_targets(&self, anchor: EntityId) -> BTreeSet<EntityId> {
        self.project
            .tracks
            .iter()
            .filter(|track| {
                if self.selected_tracks.contains(&anchor) {
                    self.selected_tracks.contains(&track.id)
                } else {
                    track.id == anchor
                }
            })
            .map(|track| track.id)
            .collect()
    }

    pub fn rename_tracks(&mut self, tracks: &BTreeSet<EntityId>, name: &str) {
        if !self
            .project
            .tracks
            .iter()
            .any(|track| tracks.contains(&track.id) && track.name != name)
        {
            return;
        }
        self.begin("Rename Tracks");
        for track in &mut self.project.tracks {
            if tracks.contains(&track.id) {
                track.name = name.to_owned();
            }
        }
        self.finish();
    }

    /// Mixer gestures own their transaction so an entire drag has one undo entry.
    pub fn update_track_mixer(&mut self, anchor: EntityId, field: &str, value: serde_json::Value) {
        let targets = self.track_edit_targets(anchor);
        for track in &mut self.project.tracks {
            if targets.contains(&track.id) {
                track.mixer.insert(field.into(), value.clone());
            }
        }
    }

    pub fn can_move_tracks(&self, anchor: EntityId, direction: isize) -> bool {
        self.track_move_target(anchor, direction).is_some()
    }

    pub fn move_tracks(&mut self, anchor: EntityId, direction: isize) {
        if let Some(target) = self.track_move_target(anchor, direction) {
            self.move_tracks_to(anchor, target);
        }
    }

    fn track_move_target(&self, anchor: EntityId, direction: isize) -> Option<usize> {
        let targets = self.track_edit_targets(anchor);
        if direction < 0 {
            self.project
                .tracks
                .iter()
                .position(|track| targets.contains(&track.id))?
                .checked_sub(1)
        } else if direction > 0 {
            let last = self
                .project
                .tracks
                .iter()
                .rposition(|track| targets.contains(&track.id))?;
            (last + 1 < self.project.tracks.len()).then_some(last + 1)
        } else {
            None
        }
    }

    /// Remove the selected rows together and insert them in their original order.
    pub fn move_tracks_to(&mut self, anchor: EntityId, target: usize) {
        let targets = self.track_edit_targets(anchor);
        let Some(source) = self
            .project
            .tracks
            .iter()
            .position(|track| track.id == anchor)
        else {
            return;
        };
        let Some(destination) = self.project.tracks.get(target) else {
            return;
        };
        if targets.contains(&destination.id) {
            return;
        }
        let boundary = target + usize::from(target > source);
        let insertion = self.project.tracks[..boundary]
            .iter()
            .filter(|track| !targets.contains(&track.id))
            .count();
        self.begin("Reorder Tracks");
        let mut moving = Vec::new();
        let mut remaining = Vec::new();
        for track in std::mem::take(&mut self.project.tracks) {
            if targets.contains(&track.id) {
                moving.push(track);
            } else {
                remaining.push(track);
            }
        }
        remaining.splice(insertion..insertion, moving);
        self.project.tracks = remaining;
        self.update_track_order();
        self.finish();
    }
}
