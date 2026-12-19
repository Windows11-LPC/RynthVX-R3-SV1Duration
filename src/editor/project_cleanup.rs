use super::Editor;
use crate::model::{EntityId, Group, Note, Project, QUARTER};

/// Short-silence threshold for project import detection and cleanup (`QUARTER / 8` = 88,200,000 blicks).
pub const IMPORT_SHORT_SILENCE: i64 = QUARTER / 8;

/// Counts `(short_silences, overlaps)` across consecutive sorted note pairs in a group:
/// consecutive pairs sorted by onset where `next.onset < prev.end` count as overlaps
/// and `0 < next.onset - prev.end <= IMPORT_SHORT_SILENCE` count as short silences.
pub fn count_group_issues(notes: &[Note]) -> (usize, usize) {
    if notes.len() < 2 {
        return (0, 0);
    }
    let mut ordered: Vec<&Note> = notes.iter().collect();
    ordered.sort_by_key(|note| (note.onset, note.pitch, note.id));
    let mut short_silences = 0;
    let mut overlaps = 0;
    for pair in ordered.windows(2) {
        let Some(prev_end) = pair[0].onset.checked_add(pair[0].duration) else {
            overlaps += 1;
            continue;
        };
        if pair[1].onset < prev_end {
            overlaps += 1;
        } else {
            let gap = pair[1].onset - prev_end;
            if gap > 0 && gap <= IMPORT_SHORT_SILENCE {
                short_silences += 1;
            }
        }
    }
    (short_silences, overlaps)
}

fn vocal_group_ids(project: &Project) -> std::collections::HashSet<String> {
    let mut ids = std::collections::HashSet::new();
    for track in &project.tracks {
        if track.is_instrumental() || track.is_instrument() {
            continue;
        }
        ids.insert(track.main_group.uuid.clone());
        for reference in track.references() {
            ids.insert(reference.group_id.clone());
        }
    }
    ids
}

/// Returns `true` when any vocal group in `project` exceeds the small-gap/overlap threshold
/// (`short_silences + overlaps > notes.len() / 10`).
pub fn project_needs_cleanup(project: &Project) -> bool {
    let ids = vocal_group_ids(project);
    project
        .library
        .iter()
        .filter(|group| ids.contains(&group.uuid))
        .chain(
            project
                .tracks
                .iter()
                .filter(|track| !track.is_instrumental() && !track.is_instrument())
                .map(|track| &track.main_group),
        )
        .any(|group| {
            let (short_silences, overlaps) = count_group_issues(&group.notes);
            short_silences + overlaps > group.notes.len() / 10
        })
}

/// Automatically trims overlapping notes and stretches notes across short silences
/// (`<= IMPORT_SHORT_SILENCE`) in every vocal group of `project`.
pub fn cleanup_project(project: &mut Project) -> usize {
    let ids = vocal_group_ids(project);
    let mut changed = 0;
    for group in project
        .library
        .iter_mut()
        .filter(|group| ids.contains(&group.uuid))
        .chain(
            project
                .tracks
                .iter_mut()
                .filter(|track| !track.is_instrumental() && !track.is_instrument())
                .map(|track| &mut track.main_group),
        )
    {
        changed += cleanup_group(group, IMPORT_SHORT_SILENCE);
    }
    changed
}

fn cleanup_group(group: &mut Group, threshold_blicks: i64) -> usize {
    if group.notes.len() < 2 {
        return 0;
    }
    let mut order: Vec<(usize, i64, i32, EntityId)> = group
        .notes
        .iter()
        .enumerate()
        .map(|(index, note)| (index, note.onset, note.pitch, note.id))
        .collect();
    order.sort_by_key(|&(_, onset, pitch, id)| (onset, pitch, id));

    let mut changed = 0;
    let mut begin = 0;
    while begin < order.len() {
        let onset = order[begin].1;
        let end = begin + order[begin..].partition_point(|entry| entry.1 == onset);
        let Some(&(_, next_onset, _, _)) = order.get(end) else {
            break;
        };
        let target_duration = next_onset - onset;
        if target_duration > 0 {
            for &(idx, _, _, _) in &order[begin..end] {
                let note = &mut group.notes[idx];
                let Some(note_end) = note.onset.checked_add(note.duration) else {
                    continue;
                };
                let gap = next_onset - note_end;
                if gap < 0 || (gap > 0 && gap <= threshold_blicks) {
                    note.duration = target_duration;
                    changed += 1;
                }
            }
        }
        begin = end;
    }
    changed
}

impl Editor {
    /// Undoably stretches `prev_note_id` in the group referenced by `reference_id`
    /// so it meets `next_onset` with zero gap.
    pub fn close_silence_gap(
        &mut self,
        reference_id: EntityId,
        prev_note_id: EntityId,
        next_onset: i64,
    ) -> bool {
        let Some(group_id) = self
            .project
            .tracks
            .iter()
            .flat_map(|track| track.references())
            .find(|reference| reference.id == reference_id)
            .map(|reference| reference.group_id.clone())
        else {
            return false;
        };
        let Some(note) = self
            .project
            .group(&group_id)
            .and_then(|group| group.notes.iter().find(|note| note.id == prev_note_id))
        else {
            return false;
        };
        let Some(end) = note.onset.checked_add(note.duration) else {
            return false;
        };
        if next_onset <= end {
            return false;
        }
        let target_duration = next_onset - note.onset;
        self.begin(crate::i18n::t("Remove Pause Between Notes"));
        let mut updated = false;
        if let Some(group) = self.project.group_mut(&group_id)
            && let Some(note) = group.notes.iter_mut().find(|note| note.id == prev_note_id)
        {
            note.duration = target_duration;
            updated = true;
        }
        self.finish();
        updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_short_silences_and_overlaps_above_ten_percent() {
        let mut project = Project::default();
        let group = &mut project.tracks[0].main_group;
        let step = QUARTER;
        let gap = QUARTER / 16;
        for i in 0..10 {
            let duration = if i < 2 { step - gap } else { step };
            group.notes.push(Note::new(i as i64 * step, duration, 60));
        }
        assert!(project_needs_cleanup(&project));

        let changed = cleanup_project(&mut project);
        assert_eq!(changed, 2);
        assert!(!project_needs_cleanup(&project));
        assert_eq!(project.tracks[0].main_group.notes[0].duration, step);
        assert_eq!(project.tracks[0].main_group.notes[1].duration, step);
    }

    #[test]
    fn closes_single_silence_gap_with_undo() {
        let mut project = Project::default();
        let ref_id = project.tracks[0].main_ref.id;
        let first = Note::new(0, QUARTER - QUARTER / 8, 60);
        let first_id = first.id;
        let second = Note::new(QUARTER, QUARTER, 62);
        project.tracks[0].main_group.notes = vec![first, second];
        let mut editor = Editor::new(project);

        assert!(editor.close_silence_gap(ref_id, first_id, QUARTER));
        assert_eq!(editor.notes()[0].duration, QUARTER);
        editor.undo();
        assert_eq!(editor.notes()[0].duration, QUARTER - QUARTER / 8);
    }

    #[test]
    fn skips_polyphonic_instrument_tracks_and_keeps_vocal_library_groups() {
        let mut project = Project::default();
        project.tracks[0].instrument = Some(crate::model::InstrumentTrack::default());
        for i in 0..4 {
            project.tracks[0]
                .main_group
                .notes
                .push(Note::new(0, QUARTER, 60 + i));
        }
        assert!(!project_needs_cleanup(&project));

        let mut vocal_group = Group::new("vocal");
        let step = QUARTER;
        let gap = QUARTER / 16;
        for i in 0..4 {
            vocal_group
                .notes
                .push(Note::new(i as i64 * step, step - gap, 64));
        }
        let mut vocal_track = crate::model::Track::new(1);
        let group_ref = crate::model::GroupRef::new(&vocal_group, -1);
        vocal_track.groups.push(group_ref);
        project.library.push(vocal_group);
        project.tracks.push(vocal_track);

        assert!(project_needs_cleanup(&project));
        assert_eq!(cleanup_project(&mut project), 3);
        assert!(!project_needs_cleanup(&project));
    }
}
