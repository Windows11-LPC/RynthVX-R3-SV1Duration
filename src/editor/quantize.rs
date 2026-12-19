mod rhythm;

use super::{Editor, note_movement::NoteMovement};
use crate::model::{EntityId, QUARTER, ticks};

/// Default short-silence threshold choices measured in beats:
/// index 3 (`1/8 beat` = `88,200,000` blicks) is the default cleanup threshold.
pub const SHORT_SILENCE_THRESHOLDS: [(&str, i64); 7] = [
    ("1/1 beat", QUARTER),
    ("1/2 beat", QUARTER / 2),
    ("1/4 beat", QUARTER / 4),
    ("1/8 beat", QUARTER / 8),
    ("1/16 beat", QUARTER / 16),
    ("1/32 beat", QUARTER / 32),
    ("1/64 beat", QUARTER / 64),
];

pub const DEFAULT_SILENCE_THRESHOLD_INDEX: usize = 3;

impl Editor {
    /// Snaps selected notes (onsets and endpoints) to the given grid step in blicks.
    pub fn snap_notes_to_grid(&mut self, grid: i64, sync_parameters: bool) -> usize {
        if self.selected.is_empty() || grid <= 0 {
            return 0;
        }
        let Some(reference) = self.active_ref().cloned() else {
            return 0;
        };
        let Some(group) = self.group() else {
            return 0;
        };
        let selected = self.selected.clone();
        let snapped_notes: Vec<_> = group
            .notes
            .iter()
            .filter(|n| selected.contains(&n.id) && reference.note_range(n).is_some())
            .cloned()
            .collect();
        if snapped_notes.is_empty() {
            return 0;
        }

        let uniform_delta = if sync_parameters {
            let mut deltas = snapped_notes.iter().map(|n| {
                let global_start = reference.blick_offset + n.onset;
                let snapped_start = snap_blick(global_start, grid).max(0);
                snapped_start - global_start
            });
            let first = deltas.next().unwrap();
            deltas.all(|d| d == first).then_some(first)
        } else {
            None
        };
        let movement = uniform_delta
            .filter(|&d| d != 0)
            .map(|d| (d, NoteMovement::capture(group, &snapped_notes, false)));

        self.begin("Snap to Grid");
        let mut changed = 0;
        if let Some(group) = self.group_mut() {
            for note in &mut group.notes {
                if !selected.contains(&note.id) || reference.note_range(note).is_none() {
                    continue;
                }
                let global_start = reference.blick_offset + note.onset;
                let global_end = global_start.saturating_add(note.duration);
                let new_global_start = snap_blick(global_start, grid).max(0);
                let new_global_end = snap_blick(global_end, grid).max(new_global_start + grid);
                let new_onset = new_global_start - reference.blick_offset;
                let new_duration = new_global_end - new_global_start;
                if note.onset != new_onset || note.duration != new_duration {
                    note.onset = new_onset;
                    note.duration = new_duration;
                    changed += 1;
                }
            }
            if let Some((delta, movement)) = movement {
                movement.apply(group, delta, 0);
            }
        }
        self.finish();
        changed
    }

    pub fn smart_quantize_selected(&mut self, simplicity: f32) -> Result<usize, String> {
        if self.is_editing() || self.selected.is_empty() {
            return Ok(0);
        }
        if !simplicity.is_finite() || !(-5.0..=5.0).contains(&simplicity) {
            return Err("Invalid rhythmic simplification".into());
        }
        let offset = self
            .active_ref()
            .ok_or("No active note group")?
            .blick_offset;
        let mut notes = self
            .notes()
            .iter()
            .filter(|n| self.selected.contains(&n.id))
            .map(|n| {
                (
                    n.id,
                    n.onset.saturating_add(offset),
                    n.onset.saturating_add(n.duration).saturating_add(offset),
                )
            })
            .collect::<Vec<_>>();
        notes.sort_by_key(|n| (n.1, n.2));
        let Some(first) = notes.first() else {
            return Ok(0);
        };
        if notes.iter().any(|(_, begin, end)| end <= begin)
            || notes.windows(2).any(|pair| pair[0].2 > pair[1].1)
        {
            return Err(
                "Smart Quantization requires nonoverlapping notes with positive duration".into(),
            );
        }
        let last_end = notes.last().unwrap().2;
        let mut intervals = vec![(first.1.saturating_sub(QUARTER), first.1)];
        let mut owners: Vec<Option<EntityId>> = vec![None];
        for (id, begin, end) in notes {
            let prior = intervals.last_mut().unwrap();
            let prior_end = prior.1;
            if begin > prior_end {
                intervals.push((prior_end, begin));
                owners.push(None);
            } else if begin > prior.0 && begin < prior.1 {
                prior.1 = begin;
            }
            intervals.push((begin, end));
            owners.push(Some(id));
        }
        let end = last_end;
        intervals.push((end, end.saturating_add(QUARTER)));
        owners.push(None);
        rhythm::optimize(
            &mut intervals,
            10f64.powf(f64::from(simplicity / 5.0)) as f32,
        )?;
        let updates = owners
            .into_iter()
            .zip(intervals)
            .filter_map(|(id, (a, b))| id.map(|id| (id, (a - offset, b - a))))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut changed = 0;
        self.begin("Smart Quantization");
        if let Some(group) = self.group_mut() {
            for note in &mut group.notes {
                if let Some(&(onset, duration)) = updates.get(&note.id) {
                    if note.onset != onset || note.duration != duration {
                        changed += 1;
                    }
                    note.onset = onset;
                    note.duration = duration;
                }
            }
            group.notes.sort_by_key(|n| n.onset);
        }
        self.finish();
        Ok(changed)
    }

    /// Counts how many selected notes precede a silence gap `0 < gap <= threshold_blicks`.
    pub fn count_short_silences(&self, threshold_blicks: i64) -> usize {
        self.short_silence_extensions(threshold_blicks).len()
    }

    /// Extends selected notes rightward across short silence gaps up to `threshold_blicks`.
    pub fn remove_short_silences(&mut self, threshold_blicks: i64) -> usize {
        let extensions = self.short_silence_extensions(threshold_blicks);
        if extensions.is_empty() {
            return 0;
        }
        self.begin("Remove Short Silences");
        let mut changed = 0;
        if let Some(group) = self.group_mut() {
            for (idx, next_onset) in extensions {
                let note = &mut group.notes[idx];
                let new_dur = next_onset - note.onset;
                if new_dur > note.duration {
                    note.duration = new_dur;
                    changed += 1;
                }
            }
        }
        self.finish();
        changed
    }

    fn short_silence_extensions(&self, threshold_blicks: i64) -> Vec<(usize, i64)> {
        if self.selected.is_empty() || threshold_blicks <= 0 {
            return Vec::new();
        }
        let Some(reference) = self.active_ref() else {
            return Vec::new();
        };
        let Some(group) = self.group() else {
            return Vec::new();
        };
        let mut ordered: Vec<(usize, i64, i64, i32)> = group
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| reference.note_range(n).is_some())
            .map(|(idx, n)| (idx, n.onset, n.duration, n.pitch))
            .collect();
        ordered.sort_by_key(|&(_, onset, _, pitch)| (onset, pitch));

        let mut extensions = Vec::new();
        let mut begin = 0;
        while begin < ordered.len() {
            let start = ordered[begin].1;
            let end = begin + ordered[begin..].partition_point(|n| n.1 == start);
            let Some(&(_, next_onset, _, _)) = ordered.get(end) else {
                break;
            };
            for &(idx, onset, duration, _) in &ordered[begin..end] {
                let note_id = group.notes[idx].id;
                if !self.selected.contains(&note_id) {
                    continue;
                }
                let gap = next_onset - onset.saturating_add(duration);
                if gap > 0 && gap <= threshold_blicks {
                    extensions.push((idx, next_onset));
                }
            }
            begin = end;
        }
        extensions
    }
}

pub fn grid_step_blicks(step_beats: f64) -> i64 {
    ticks(step_beats).max(1)
}

fn snap_blick(value: i64, step: i64) -> i64 {
    if step <= 1 {
        return value;
    }
    let half = step / 2;
    if value >= 0 {
        ((value + half) / step) * step
    } else {
        ((value - half + 1) / step) * step
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, Project};
    use std::collections::BTreeSet;

    #[test]
    fn snap_and_remove_short_silences_work_cleanly() {
        let mut project = Project::default();
        let n1 = Note::new(100, QUARTER - 12_000_000, 60);
        let n2 = Note::new(QUARTER + 50, QUARTER / 2, 62);
        let ids = BTreeSet::from([n1.id, n2.id]);
        project.tracks[0].main_group.notes = vec![n1, n2];

        let mut editor = Editor::new(project);
        editor.selected = ids;
        assert!(editor.remove_short_silences(QUARTER / 8) >= 1);
        assert_eq!(editor.notes()[0].duration, QUARTER + 50 - 100);
        assert!(editor.snap_notes_to_grid(QUARTER / 4, false) >= 1);
        assert_eq!(editor.notes()[0].onset, 0);
        assert_eq!(editor.notes()[1].onset, QUARTER);
        assert_eq!(editor.smart_quantize_selected(5.0).unwrap(), 0);
    }

    #[test]
    fn smart_quantize_snaps_off_grid_notes() {
        let mut project = Project::default();
        let n1 = Note::new(QUARTER / 2 + 12_000_000, QUARTER - 8_000_000, 60);
        let id = n1.id;
        project.tracks[0].main_group.notes = vec![n1];

        let mut editor = Editor::new(project);
        editor.selected = BTreeSet::from([id]);
        assert!(editor.smart_quantize_selected(0.0).unwrap() >= 1);
        assert_eq!(editor.notes()[0].onset, QUARTER / 2);
        assert_eq!(editor.notes()[0].duration, QUARTER);
    }
}
