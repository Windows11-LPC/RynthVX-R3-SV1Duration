use super::{Editor, clipboard::regions};
use crate::model::{PitchControl, pitch::erase_curves};
use std::collections::BTreeSet;

const PITCH_NOTE_ATTRIBUTES: [&str; 13] = [
    "tF0Offset",
    "tF0Left",
    "tF0Right",
    "dF0Left",
    "dF0Right",
    "tF0VbrStart",
    "tF0VbrLeft",
    "tF0VbrRight",
    "dF0Vbr",
    "pF0Vbr",
    "fF0Vbr",
    "dF0VbrMod",
    "dF0Jitter",
];

impl Editor {
    /// Shifts lyrics of selected notes one position left (`-1`) or right (`+1`),
    /// extending into the adjacent neighbor note and filling the vacated note with `"-"`.
    pub fn shift_lyrics(&mut self, direction: i32) -> usize {
        if self.current_track().is_instrumental() || self.selected.is_empty() || direction == 0 {
            return 0;
        }
        let Some(reference) = self.active_ref().cloned() else {
            return 0;
        };
        let Some(group) = self.group() else {
            return 0;
        };
        let mut ordered: Vec<(usize, i64, u64)> = group
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| reference.note_range(n).is_some())
            .map(|(i, n)| (i, n.onset, n.id))
            .collect();
        ordered.sort_by_key(|&(_, onset, id)| (onset, id));

        let mut positions: Vec<usize> = ordered
            .iter()
            .enumerate()
            .filter(|&(_, &(idx, _, _))| self.selected.contains(&group.notes[idx].id))
            .map(|(pos, _)| pos)
            .collect();
        if positions.is_empty() {
            return 0;
        }

        if direction > 0 {
            if let Some(&last_pos) = positions.last()
                && last_pos + 1 < ordered.len()
            {
                positions.push(last_pos + 1);
            }
        } else if let Some(&first_pos) = positions.first()
            && first_pos > 0
        {
            positions.insert(0, first_pos - 1);
        }

        let target_indices: Vec<usize> = positions.iter().map(|&p| ordered[p].0).collect();
        let source_lyrics: Vec<String> = target_indices
            .iter()
            .map(|&idx| group.notes[idx].lyrics.clone())
            .collect();
        let next_lyrics: Vec<String> = if direction > 0 {
            std::iter::once("-".to_owned())
                .chain(source_lyrics.iter().take(source_lyrics.len() - 1).cloned())
                .collect()
        } else {
            source_lyrics
                .iter()
                .skip(1)
                .cloned()
                .chain(std::iter::once("-".to_owned()))
                .collect()
        };
        let new_selection: BTreeSet<_> = target_indices.iter().map(|&i| group.notes[i].id).collect();
        let label = if direction > 0 {
            "Shift Lyrics to the Right"
        } else {
            "Shift Lyrics to the Left"
        };
        self.begin(label);
        let mut changed = 0;
        if let Some(group) = self.group_mut() {
            for (&idx, lyric) in target_indices.iter().zip(next_lyrics) {
                let note = &mut group.notes[idx];
                if note.lyrics != lyric {
                    note.lyrics = lyric;
                    note.phonemes.clear();
                    note.attributes.remove("phonemes");
                    note.extra.remove("rynthvLegacyPhonemes");
                    changed += 1;
                }
            }
        }
        self.selected = new_selection;
        self.finish();
        changed
    }

    /// Clears custom phonemes and phoneme overrides on selected notes.
    pub fn reset_phonemes(&mut self) -> usize {
        if self.selected.is_empty() {
            return 0;
        }
        let selected = self.selected.clone();
        self.begin("Reset Phonemes");
        let mut changed = 0;
        if let Some(group) = self.group_mut() {
            for note in &mut group.notes {
                if selected.contains(&note.id)
                    && (!note.phonemes.is_empty()
                        || note.attributes.contains_key("phonemes")
                        || note.extra.contains_key("rynthvLegacyPhonemes"))
                {
                    note.phonemes.clear();
                    note.attributes.remove("phonemes");
                    note.extra.remove("rynthvLegacyPhonemes");
                    changed += 1;
                }
            }
        }
        self.finish();
        changed
    }

    /// Resets per-note pitch settings, pitch deviation automation, and pitch controls over selected notes.
    pub fn reset_pitch(&mut self) -> usize {
        if self.selected.is_empty() {
            return 0;
        }
        let Some(reference) = self.active_ref().cloned() else {
            return 0;
        };
        let Some(group) = self.group() else {
            return 0;
        };
        let selected = self.selected.clone();
        let notes: Vec<_> = group
            .notes
            .iter()
            .filter(|n| reference.note_range(n).is_some())
            .map(|n| (n.clone(), selected.contains(&n.id)))
            .collect();
        if !notes.iter().any(|(_, chosen)| *chosen) {
            return 0;
        }
        let ranges = regions::selected(notes);

        self.begin("Reset Pitch");
        let mut changed = 0;
        if let Some(group) = self.group_mut() {
            for note in &mut group.notes {
                if selected.contains(&note.id) {
                    let mut note_changed = false;
                    for key in PITCH_NOTE_ATTRIBUTES {
                        if note.attributes.remove(key).is_some() {
                            note_changed = true;
                        }
                    }
                    if let Some(generated) = note.extra.get_mut("systemAttributes")
                        .and_then(serde_json::Value::as_object_mut)
                    {
                        for key in PITCH_NOTE_ATTRIBUTES {
                            note_changed |= generated.remove(key).is_some();
                        }
                    }
                    if note_changed {
                        changed += 1;
                    }
                }
            }
            if let Some(curve) = group.parameters.get_mut("pitchDelta") {
                let mut next = curve.points.clone();
                let before_len = next.len();
                for &(left, end) in &ranges {
                    let right = end.saturating_sub(1).max(left);
                    let had_inside = next.iter().any(|&(t, _)| t >= left && t <= right);
                    if had_inside {
                        next.retain(|&(t, _)| t < left || t > right);
                        let has_outside = !next.is_empty();
                        if has_outside {
                            if next.iter().any(|&(t, v)| t < left && v.abs() > 1e-6) {
                                next.push((left, 0.0));
                            }
                            if next.iter().any(|&(t, v)| t > right && v.abs() > 1e-6) {
                                next.push((right, 0.0));
                            }
                        }
                    }
                }
                next.sort_by_key(|&(t, _)| t);
                next.dedup_by_key(|p| p.0);
                if next.len() != before_len || next != curve.points {
                    curve.points = next;
                    changed += 1;
                }
            }
            let before_controls = group.pitch_controls.len();
            for &(left, end) in &ranges {
                if erase_curves(&mut group.pitch_controls, left, end) {
                    changed += 1;
                }
                group.pitch_controls.retain(|control| match control {
                    PitchControl::Point(point) => point.pos < left || point.pos > end,
                    _ => true,
                });
            }
            if group.pitch_controls.len() != before_controls {
                changed += 1;
            }
        }
        self.finish();
        changed
    }

    /// Resets syllable timing, note offsets, and per-phoneme timing/strength overrides on selected notes.
    pub fn reset_timing_and_phonemes(&mut self) -> usize {
        if self.selected.is_empty() {
            return 0;
        }
        let selected = self.selected.clone();
        self.begin("Reset Timing and Phonemes");
        let mut changed = 0;
        if let Some(group) = self.group_mut() {
            for note in &mut group.notes {
                if selected.contains(&note.id) {
                    let mut updated = false;
                    if note.attributes.get("evenSyllableDuration").and_then(|v| v.as_bool()) != Some(true) {
                        note.attributes
                            .insert("evenSyllableDuration".into(), true.into());
                        updated = true;
                    }
                    if note.attributes.remove("tNoteOffset").is_some() {
                        updated = true;
                    }
                    if note.attributes.remove("phonemes").is_some() {
                        updated = true;
                    }
                    if updated {
                        changed += 1;
                    }
                }
            }
        }
        self.finish();
        changed
    }

    /// Resets per-note microtonal detune offsets to 0 cents on selected notes.
    pub fn reset_detuned_notes(&mut self) -> usize {
        if self.selected.is_empty() {
            return 0;
        }
        let selected = self.selected.clone();
        self.begin("Reset Detuned Notes");
        let mut changed = 0;
        if let Some(group) = self.group_mut() {
            for note in &mut group.notes {
                if selected.contains(&note.id) {
                    let detune = note
                        .extra
                        .get("detune")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    if detune != 0.0 {
                        note.extra.insert("detune".into(), 0.into());
                        changed += 1;
                    }
                }
            }
        }
        self.finish();
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, PitchPoint, Project, QUARTER};

    #[test]
    fn shift_lyrics_and_reset_commands_mutate_selected_notes() {
        let mut project = Project::default();
        let mut n1 = Note::new(0, QUARTER, 60);
        n1.lyrics = "do".into();
        n1.phonemes = "d o".into();
        n1.attributes.insert("tF0Offset".into(), 0.05.into());
        n1.attributes.insert("evenSyllableDuration".into(), false.into());
        n1.attributes.insert("tNoteOffset".into(), 0.02.into());
        n1.extra.insert("detune".into(), 25.into());

        let mut n2 = Note::new(QUARTER, QUARTER, 62);
        n2.lyrics = "re".into();

        let id1 = n1.id;
        let id2 = n2.id;
        let group = &mut project.tracks[0].main_group;
        group.notes = vec![n1, n2];
        group
            .parameters
            .get_mut("pitchDelta")
            .unwrap()
            .points = vec![(0, 50.0), (QUARTER / 2, 80.0)];
        group
            .pitch_controls
            .push(PitchControl::Point(PitchPoint::new(QUARTER / 2, 60.5)));

        let mut editor = Editor::new(project);
        editor.selected = BTreeSet::from([id1]);
        assert_eq!(editor.shift_lyrics(1), 2);
        assert_eq!(editor.notes()[0].lyrics, "-");
        assert_eq!(editor.notes()[1].lyrics, "do");
        assert!(editor.selected.contains(&id1) && editor.selected.contains(&id2));

        assert_eq!(editor.shift_lyrics(-1), 2);
        assert_eq!(editor.notes()[0].lyrics, "do");
        assert_eq!(editor.notes()[1].lyrics, "-");
        assert!(editor.selected.contains(&id1));

        editor.project.tracks[0].main_group.notes[0].phonemes = "d o".into();
        assert_eq!(editor.reset_phonemes(), 1);
        assert!(editor.notes()[0].phonemes.is_empty());

        assert_eq!(editor.reset_timing_and_phonemes(), 1);
        assert_eq!(
            editor.notes()[0].attributes.get("evenSyllableDuration").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert!(!editor.notes()[0].attributes.contains_key("tNoteOffset"));

        assert_eq!(editor.reset_detuned_notes(), 1);
        assert_eq!(editor.notes()[0].extra["detune"].as_i64(), Some(0));

        assert!(editor.reset_pitch() >= 1);
        assert!(!editor.notes()[0].attributes.contains_key("tF0Offset"));
        assert!(editor.group().unwrap().pitch_controls.is_empty());
        assert!(editor.group().unwrap().parameters["pitchDelta"].points.is_empty());
    }
}
