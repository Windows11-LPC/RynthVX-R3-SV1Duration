//! Arrangement group commands: split, merge, unlink, mute and per-group voice.
use super::{clipboard::curves::shift_control, tracks::renew_group, Editor};
use crate::model::*;
use crate::synthesis::voice::{VoiceFamily, VoiceRevision};
use std::collections::BTreeMap;

/// Reference `extra` keys that make up a voice preset (voice parameters and style).
pub const VOICE_PRESET_KEYS: [&str; 3] = ["voice", "voicePresetName", "rynthvExperiments"];
pub type VoicePreset = serde_json::Map<String, serde_json::Value>;

impl Editor {
    fn locate_reference(&self, id: EntityId) -> Option<(usize, Option<usize>)> {
        self.project.tracks.iter().enumerate().find_map(|(t, track)| {
            if track.main_ref.id == id {
                return Some((t, None));
            }
            track.groups.iter().position(|r| r.id == id).map(|g| (t, Some(g)))
        })
    }
    pub fn reference_by_id(&self, id: EntityId) -> Option<(&Track, &GroupRef)> {
        let (t, g) = self.locate_reference(id)?;
        let track = &self.project.tracks[t];
        Some((track, g.map_or(&track.main_ref, |g| &track.groups[g])))
    }
    fn reference_mut(&mut self, id: EntityId) -> Option<&mut GroupRef> {
        let (t, g) = self.locate_reference(id)?;
        let track = &mut self.project.tracks[t];
        Some(match g {
            Some(g) => &mut track.groups[g],
            None => &mut track.main_ref,
        })
    }
    /// Note clips, including visible track-owned content, support group commands.
    pub fn is_editable_group(&self, id: EntityId) -> bool {
        self.reference_by_id(id).is_some_and(|(track, reference)| {
            !track.is_instrumental()
                && track.visible_references().any(|visible| visible.id == reference.id)
                && self.project.group(&reference.group_id).is_some()
        })
    }
    pub fn is_group_linked(&self, id: EntityId) -> bool {
        let Some((_, reference)) = self.reference_by_id(id) else {
            return false;
        };
        self.project
            .tracks
            .iter()
            .flat_map(Track::references)
            .filter(|r| r.group_id == reference.group_id)
            .count()
            > 1
    }
    /// References a group command applies to: the whole group selection when the
    /// clicked group is part of it, otherwise only the clicked group.
    pub fn group_targets(&self, track: EntityId, id: EntityId) -> Vec<EntityId> {
        if self.selected_groups.contains(&(track, id)) {
            self.selected_groups.iter().map(|(_, r)| *r).collect()
        } else {
            vec![id]
        }
    }
    fn reference_end(&self, reference: &GroupRef) -> i64 {
        if reference.blick_absolute_end >= 0 {
            return reference.blick_absolute_end;
        }
        self.project
            .group(&reference.group_id)
            .and_then(|g| g.notes.iter().filter_map(|n| reference.note_range(n).map(|r| r.1)).max())
            .unwrap_or(reference.blick_absolute_begin)
    }
    pub fn can_split_group(&self, id: EntityId, at: i64) -> bool {
        let min_edge = QUARTER / 4;
        self.is_editable_group(id)
            && self.reference_by_id(id).is_some_and(|(_, r)| {
                at >= r.blick_absolute_begin.saturating_add(min_edge)
                    && at <= self.reference_end(r).saturating_sub(min_edge)
            })
    }

    /// Splits a group at `at` into two independent groups. Notes are assigned by onset;
    /// a note crossing the split point is shortened to end there.
    pub fn split_group(&mut self, id: EntityId, at: i64) {
        if !self.can_split_group(id, at) {
            return;
        }
        let linked = self.is_group_linked(id);
        self.begin("Split Group");
        self.prepare_group_edit(id);
        let (t, Some(g)) = self.locate_reference(id).expect("checked reference") else {
            self.cancel();
            return;
        };
        let original = self.project.tracks[t].groups[g].clone();
        let end = self.reference_end(&original);
        let Some(source) = self.project.group(&original.group_id).cloned() else {
            self.cancel();
            return;
        };
        let local = at - original.blick_offset;
        let mut left = source.clone();
        if linked {
            renew_group(&mut left);
        }
        left.notes.retain(|n| n.onset < local);
        for note in &mut left.notes {
            note.duration = note.duration.min(local - note.onset);
        }
        let mut right = source;
        renew_group(&mut right);
        right.notes.retain(|n| n.onset >= local);

        let mut first = original.clone();
        first.blick_absolute_end = at;
        first.group_id = left.uuid.clone();
        first.system_pitch_delta = None;
        let mut second = original.clone();
        second.renew_identity();
        second.blick_absolute_begin = at;
        second.blick_absolute_end = end;
        second.group_id = right.uuid.clone();
        second.system_pitch_delta = None;

        if linked {
            self.project.library.push(left);
        } else if let Some(group) = self.project.group_mut(&original.group_id) {
            *group = left;
        }
        self.project.library.push(right);
        let second_id = second.id;
        let track_id = self.project.tracks[t].id;
        self.project.tracks[t].groups[g] = first;
        self.project.tracks[t].groups.insert(g + 1, second);
        self.selected_groups.clear();
        self.selected_groups.insert((track_id, id));
        self.selected_groups.insert((track_id, second_id));
        self.finish();
    }

    /// Selected note clips that share one track, sorted by start.
    fn merge_candidates(&self) -> Option<(usize, Vec<GroupRef>)> {
        let mut tracks = self.selected_groups.iter().map(|(t, _)| *t);
        let track_id = tracks.next()?;
        if tracks.any(|t| t != track_id) {
            return None;
        }
        let t = self.project.tracks.iter().position(|t| t.id == track_id)?;
        if self.project.tracks[t].is_instrumental() {
            return None;
        }
        let mut refs: Vec<GroupRef> = self.project.tracks[t]
            .visible_references()
            .filter(|r| self.selected_groups.contains(&(track_id, r.id)))
            .cloned()
            .collect();
        if refs.len() < 2 || refs.len() != self.selected_groups.len() {
            return None;
        }
        refs.sort_by_key(|r| r.blick_absolute_begin);
        Some((t, refs))
    }
    pub fn can_merge_groups(&self) -> bool {
        self.merge_candidates().is_some()
    }

    /// Merges the selected groups of one track into a single new group spanning them.
    /// Notes keep their absolute position and sounding pitch; parameters and pitch
    /// controls inside each group's visible range are carried over.
    pub fn merge_selected_groups(&mut self) {
        let Some((t, refs)) = self.merge_candidates() else {
            return;
        };
        let begin = refs.iter().map(|r| r.blick_absolute_begin).min().unwrap();
        let end = refs.iter().map(|r| self.reference_end(r)).max().unwrap();
        let first_group = self.project.group(&refs[0].group_id).cloned();
        let Some(first_group) = first_group else {
            return;
        };
        let mut merged = Group::new(&first_group.name);
        if let Some(mode) = first_group.default_sv1_note_mode() {
            merged.set_default_sv1_note_mode(mode);
        }
        for automation in merged.parameters.values_mut().chain(merged.vocal_modes.values_mut()) {
            automation.points.clear();
        }
        let mut curves: BTreeMap<String, Automation> = BTreeMap::new();
        let mut modes: BTreeMap<String, Automation> = BTreeMap::new();
        for reference in &refs {
            let Some(group) = self.project.group(&reference.group_id) else {
                continue;
            };
            let delta = reference.blick_offset - begin;
            let visible = reference.blick_absolute_begin..self.reference_end(reference);
            for note in &group.notes {
                let Some((start, stop)) = reference.note_range(note) else {
                    continue;
                };
                let mut copy = note.clone();
                copy.renew_identity();
                copy.onset = start - begin;
                copy.duration = stop - start;
                copy.pitch = (note.pitch + reference.pitch_offset).clamp(0, 127);
                merged.notes.push(copy);
            }
            let inside = |position: i64| visible.contains(&(position + reference.blick_offset));
            for (target, source) in [(&mut curves, &group.parameters), (&mut modes, &group.vocal_modes)] {
                for (key, automation) in source {
                    let entry = target.entry(key.clone()).or_insert_with(|| Automation {
                        points: Vec::new(),
                        ..automation.clone()
                    });
                    entry.points.extend(
                        automation
                            .points
                            .iter()
                            .filter(|(p, _)| inside(*p))
                            .map(|(p, v)| (p + delta, *v)),
                    );
                }
            }
            for control in &group.pitch_controls {
                let position = match control {
                    PitchControl::Point(p) => p.pos,
                    PitchControl::Curve(c) => c.pos,
                    PitchControl::Unsupported(_) => continue,
                };
                if !inside(position) {
                    continue;
                }
                let mut control = control.clone();
                if shift_control(&mut control, delta, reference.pitch_offset, true).is_ok() {
                    merged.pitch_controls.push(control);
                }
            }
        }
        for automation in curves.values_mut().chain(modes.values_mut()) {
            automation.points.sort_by_key(|(p, _)| *p);
            automation.points.dedup_by_key(|(p, _)| *p);
        }
        merged.parameters.extend(curves);
        merged.vocal_modes.extend(modes);
        merged.notes.sort_by_key(|n| (n.onset, n.pitch));

        self.begin("Merge Groups");
        for reference in &refs {
            self.prepare_group_edit(reference.id);
        }
        let mut reference = refs[0].clone();
        reference.renew_identity();
        reference.group_id = merged.uuid.clone();
        reference.blick_absolute_begin = begin;
        reference.blick_absolute_end = end;
        reference.blick_offset = begin;
        reference.pitch_offset = 0;
        reference.system_pitch_delta = None;
        let removed: Vec<_> = refs.iter().map(|r| r.group_id.clone()).collect();
        let track = &mut self.project.tracks[t];
        track.groups.retain(|r| !refs.iter().any(|o| o.id == r.id));
        let (track_id, reference_id) = (track.id, reference.id);
        track.groups.push(reference);
        self.project.library.push(merged);
        self.remove_unreferenced_groups(&removed);
        self.selected_groups.clear();
        self.selected_groups.insert((track_id, reference_id));
        self.reference = Some(reference_id);
        self.selected.clear();
        self.finish();
    }

    /// Gives each linked reference in `ids` its own copy of the group.
    pub fn unlink_groups(&mut self, ids: &[EntityId]) {
        let ids: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| self.is_editable_group(*id) && self.is_group_linked(*id))
            .collect();
        if ids.is_empty() {
            return;
        }
        self.begin("Unlink Group");
        for id in ids {
            self.prepare_group_edit(id);
            if !self.is_group_linked(id) {
                continue;
            }
            let group_id = self.reference_by_id(id).unwrap().1.group_id.clone();
            let Some(mut group) = self.project.group(&group_id).cloned() else {
                continue;
            };
            let old_ids: Vec<_> = group.notes.iter().map(|note| note.id).collect();
            renew_group(&mut group);
            if self.reference == Some(id) {
                self.selected = old_ids.iter().zip(&group.notes)
                    .filter(|(old_id, _)| self.selected.contains(old_id))
                    .map(|(_, note)| note.id).collect();
            }
            let uuid = group.uuid.clone();
            self.project.library.push(group);
            let reference = self.reference_mut(id).unwrap();
            reference.group_id = uuid;
            reference.system_pitch_delta = None;
        }
        self.finish();
    }

    /// Mutes the references, or unmutes them when all of them are already muted.
    pub fn toggle_group_mute(&mut self, ids: &[EntityId]) {
        let refs: Vec<_> = ids.iter().filter_map(|id| self.reference_by_id(*id)).map(|(_, r)| r.mute).collect();
        if refs.is_empty() {
            return;
        }
        let mute = !refs.iter().all(|m| *m);
        self.begin(if mute { "Mute Group" } else { "Unmute Group" });
        for id in ids {
            self.prepare_group_edit(*id);
            if let Some(reference) = self.reference_mut(*id) {
                reference.mute = mute;
            }
        }
        self.finish();
    }
    pub fn groups_muted(&self, ids: &[EntityId]) -> bool {
        !ids.is_empty()
            && ids
                .iter()
                .all(|id| self.reference_by_id(*id).is_some_and(|(_, r)| r.mute))
    }

    /// Overrides the voice of individual groups; `None` returns them to the track voice.
    pub fn set_group_voice(
        &mut self,
        ids: &[EntityId],
        singer: Option<(&str, &str, VoiceRevision, VoiceFamily)>,
    ) {
        self.begin("Set Voice");
        for id in ids {
            self.prepare_group_edit(*id);
            let Some(reference) = self.reference_mut(*id) else {
                continue;
            };
            match singer {
                Some(_) => super::voice::write_singer(&mut reference.database, singer),
                None => reference.database = serde_json::json!({}),
            }
        }
        self.finish();
    }

    pub fn copy_voice_preset(&self, id: EntityId) -> Option<VoicePreset> {
        let (_, reference) = self.reference_by_id(id)?;
        Some(
            VOICE_PRESET_KEYS
                .iter()
                .filter_map(|k| reference.extra.get(*k).map(|v| ((*k).to_owned(), v.clone())))
                .collect(),
        )
    }
    pub fn paste_voice_preset(&mut self, ids: &[EntityId], preset: &VoicePreset) {
        self.begin("Paste Voice Preset");
        for id in ids {
            self.prepare_group_edit(*id);
            if let Some(reference) = self.reference_mut(*id) {
                for key in VOICE_PRESET_KEYS {
                    match preset.get(key) {
                        Some(value) => reference.extra.insert(key.into(), value.clone()),
                        None => reference.extra.remove(key),
                    };
                }
            }
        }
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_empty_linked_group_does_not_crash() {
        let mut project = Project::default();
        let empty = Group::new("empty");
        let mut first = GroupRef::new(&empty, 0);
        first.blick_absolute_begin = 0;
        first.blick_absolute_end = QUARTER * 4;
        first.extra.insert(
            "voice".into(),
            serde_json::json!({ "choirNumStems": 6 }),
        );
        let first_id = first.id;

        let mut second = GroupRef::new(&empty, 0);
        second.blick_absolute_begin = QUARTER * 8;
        second.blick_absolute_end = QUARTER * 12;

        project.tracks[0].groups = vec![first, second];
        project.library.push(empty);
        let mut editor = Editor::new(project);

        editor.split_group(first_id, QUARTER * 2);
        assert_eq!(editor.project.tracks[0].groups.len(), 3);
        let left_ref = &editor.project.tracks[0].groups[0];
        let right_ref = &editor.project.tracks[0].groups[1];
        assert_ne!(left_ref.group_id, right_ref.group_id);
        assert_eq!(
            left_ref.extra.get("voice").and_then(|v| v.get("choirNumStems")).and_then(serde_json::Value::as_i64),
            Some(6)
        );
        assert_eq!(
            right_ref.extra.get("voice").and_then(|v| v.get("choirNumStems")).and_then(serde_json::Value::as_i64),
            Some(6)
        );
    }
}
