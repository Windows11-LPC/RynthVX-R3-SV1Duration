//! Live preview impact estimation during interactive editing gestures.

use crate::model::{
    Automation, Group, Note, Project, QUARTER, Track,
    pitch::PitchControl,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::Hasher,
    io::{self, Write},
};
use xxhash_rust::xxh3::Xxh3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditImpact {
    pub affected_notes: usize,
    pub span_ticks: i64,
}

impl EditImpact {
    pub fn within_limits(self, max_notes: usize, max_quarters: usize) -> bool {
        let max_ticks = (max_quarters as i64).saturating_mul(QUARTER);
        self.affected_notes <= max_notes && self.span_ticks <= max_ticks
    }
}

#[derive(Default)]
pub(super) struct LivePreviewTracker {
    last_hash: Option<u64>,
    counter: u64,
}

impl LivePreviewTracker {
    pub fn reset(&mut self) {
        self.last_hash = None;
    }

    /// Returns a synthetic revision (top bit set) when `project` has changed since the previous
    /// live-preview poll so continuous drags trigger synthesis updates seamlessly.
    pub fn revision_for(&mut self, project: &Project) -> u64 {
        let hash = project_synthesis_hash(project);
        if self.last_hash != Some(hash) {
            self.last_hash = Some(hash);
            self.counter = self.counter.wrapping_add(1);
        }
        (1_u64 << 63) | (self.counter & !(1_u64 << 63))
    }
}

struct HashWriter(Xxh3);

impl Write for HashWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Hasher::write(&mut self.0, buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn project_synthesis_hash(project: &Project) -> u64 {
    let mut writer = HashWriter(Xxh3::new());
    let _ = serde_json::to_writer(&mut writer, project);
    writer.0.digest()
}

/// Estimates `(affected_notes, span_ticks)` changed between `before` and `after`.
pub fn evaluate_edit_impact(before: &Project, after: &Project) -> EditImpact {
    if before.time != after.time
        || before.dictionaries != after.dictionaries
        || before.extra != after.extra
        || before.tracks.len() != after.tracks.len()
    {
        return full_project_impact(after);
    }

    let before_groups = group_map(before);
    let after_groups = group_map(after);

    let mut impact = ImpactAccum::default();

    for after_track in &after.tracks {
        let Some(before_track) = before.tracks.iter().find(|t| t.id == after_track.id) else {
            return full_project_impact(after);
        };
        if track_global_changed(before_track, after_track) {
            for r in after_track.visible_references() {
                if let Some(g) = after_groups.get(r.group_id.as_str()) {
                    impact.include_group(g);
                }
            }
            continue;
        }
        compare_track_references(before_track, after_track, &after_groups, &mut impact);
    }

    for (id, after_group) in &after_groups {
        if let Some(before_group) = before_groups.get(id) {
            if *before_group != *after_group {
                compare_groups(before_group, after_group, &mut impact);
            }
        } else {
            impact.include_group(after_group);
        }
    }
    for (id, before_group) in &before_groups {
        if !after_groups.contains_key(id) {
            impact.include_group(before_group);
        }
    }

    impact.finish()
}

fn group_map(project: &Project) -> BTreeMap<&str, &Group> {
    project
        .library
        .iter()
        .chain(project.tracks.iter().map(|t| &t.main_group))
        .map(|g| (g.uuid.as_str(), g))
        .collect()
}

fn full_project_impact(project: &Project) -> EditImpact {
    let mut impact = ImpactAccum::default();
    for g in group_map(project).into_values() {
        impact.include_group(g);
    }
    impact.finish()
}

fn track_global_changed(a: &Track, b: &Track) -> bool {
    a.instrument != b.instrument || a.extra != b.extra || a.rocoflex != b.rocoflex
}

fn compare_track_references(
    before: &Track,
    after: &Track,
    after_groups: &BTreeMap<&str, &Group>,
    impact: &mut ImpactAccum,
) {
    let mut matched_before = BTreeSet::new();
    for a_ref in after.references() {
        if let Some(b_ref) = before.references().find(|r| r.uuid == a_ref.uuid) {
            matched_before.insert(b_ref.uuid.as_str());
            let changed = a_ref.group_id != b_ref.group_id
                || a_ref.blick_absolute_begin != b_ref.blick_absolute_begin
                || a_ref.blick_absolute_end != b_ref.blick_absolute_end
                || a_ref.blick_offset != b_ref.blick_offset
                || a_ref.pitch_offset != b_ref.pitch_offset
                || a_ref.mute != b_ref.mute
                || a_ref.database != b_ref.database
                || a_ref.system_pitch_delta != b_ref.system_pitch_delta
                || a_ref.extra != b_ref.extra;
            if changed && let Some(g) = after_groups.get(a_ref.group_id.as_str()) {
                impact.include_group(g);
            }
        } else if let Some(g) = after_groups.get(a_ref.group_id.as_str()) {
            impact.include_group(g);
        }
    }
    for b_ref in before.references() {
        if !matched_before.contains(b_ref.uuid.as_str())
            && let Some(g) = after_groups.get(b_ref.group_id.as_str())
        {
            impact.include_group(g);
        }
    }
}

fn compare_groups(before: &Group, after: &Group, impact: &mut ImpactAccum) {
    if before.extra != after.extra {
        impact.include_group(after);
        return;
    }

    let mut affected_ids = BTreeSet::new();
    let before_notes: BTreeMap<u64, &Note> = before.notes.iter().map(|n| (n.id, n)).collect();
    let after_notes: BTreeMap<u64, &Note> = after.notes.iter().map(|n| (n.id, n)).collect();

    for (&id, &a_note) in &after_notes {
        if before_notes.get(&id).is_none_or(|b_note| **b_note != *a_note) {
            affected_ids.insert(id);
            impact.expand(a_note.onset, a_note.onset.saturating_add(a_note.duration));
        }
    }
    for (&id, &b_note) in &before_notes {
        if !after_notes.contains_key(&id) {
            affected_ids.insert(id);
            impact.expand(b_note.onset, b_note.onset.saturating_add(b_note.duration));
        }
    }

    let mut curve_range: Option<(i64, i64)> = None;
    for (key, a_auto) in &after.parameters {
        if before.parameters.get(key) != Some(a_auto) {
            merge_range(&mut curve_range, diff_automation(before.parameters.get(key), Some(a_auto)));
        }
    }
    for (key, b_auto) in &before.parameters {
        if !after.parameters.contains_key(key) {
            merge_range(&mut curve_range, diff_automation(Some(b_auto), None));
        }
    }
    for (key, a_auto) in &after.vocal_modes {
        if before.vocal_modes.get(key) != Some(a_auto) {
            merge_range(&mut curve_range, diff_automation(before.vocal_modes.get(key), Some(a_auto)));
        }
    }
    for (key, b_auto) in &before.vocal_modes {
        if !after.vocal_modes.contains_key(key) {
            merge_range(&mut curve_range, diff_automation(Some(b_auto), None));
        }
    }
    if before.pitch_controls != after.pitch_controls {
        merge_range(&mut curve_range, diff_pitch_controls(&before.pitch_controls, &after.pitch_controls));
    }

    if let Some((lo, hi)) = curve_range {
        impact.expand(lo, hi);
        for note in after.notes.iter().chain(before.notes.iter()) {
            let note_end = note.onset.saturating_add(note.duration);
            if note.onset <= hi && note_end >= lo {
                affected_ids.insert(note.id);
            }
        }
    }

    impact.affected_notes += affected_ids.len();
}

fn merge_range(acc: &mut Option<(i64, i64)>, next: Option<(i64, i64)>) {
    if let Some((lo, hi)) = next {
        *acc = Some(match *acc {
            Some((cur_lo, cur_hi)) => (cur_lo.min(lo), cur_hi.max(hi)),
            None => (lo, hi),
        });
    }
}

fn diff_automation(before: Option<&Automation>, after: Option<&Automation>) -> Option<(i64, i64)> {
    let a = before.map_or(&[][..], |v| v.points.as_slice());
    let b = after.map_or(&[][..], |v| v.points.as_slice());
    if a == b {
        return None;
    }
    let common_prefix = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    let max_suffix = a.len().saturating_sub(common_prefix).min(b.len().saturating_sub(common_prefix));
    let common_suffix = a[a.len() - max_suffix..]
        .iter()
        .rev()
        .zip(b[b.len() - max_suffix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let mut range: Option<(i64, i64)> = None;
    for &(t, _) in a[common_prefix..a.len() - common_suffix]
        .iter()
        .chain(b[common_prefix..b.len() - common_suffix].iter())
    {
        merge_range(&mut range, Some((t, t)));
    }
    range
}

fn pitch_control_bounds(ctrl: &PitchControl) -> Option<(i64, i64)> {
    match ctrl {
        PitchControl::Point(p) => Some((p.pos, p.pos)),
        PitchControl::Curve(c) => {
            let mut lo = c.pos;
            let mut hi = c.pos;
            for &(rel, _) in &c.points {
                let abs = c.pos.saturating_add(rel);
                lo = lo.min(abs);
                hi = hi.max(abs);
            }
            Some((lo, hi))
        }
        PitchControl::Unsupported(_) => None,
    }
}

fn diff_pitch_controls(before: &[PitchControl], after: &[PitchControl]) -> Option<(i64, i64)> {
    let common_prefix = before.iter().zip(after.iter()).take_while(|(a, b)| a == b).count();
    let max_suffix = before
        .len()
        .saturating_sub(common_prefix)
        .min(after.len().saturating_sub(common_prefix));
    let common_suffix = before[before.len() - max_suffix..]
        .iter()
        .rev()
        .zip(after[after.len() - max_suffix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut range: Option<(i64, i64)> = None;
    for ctrl in before[common_prefix..before.len() - common_suffix]
        .iter()
        .chain(after[common_prefix..after.len() - common_suffix].iter())
    {
        merge_range(&mut range, pitch_control_bounds(ctrl));
    }
    range
}

#[derive(Default)]
struct ImpactAccum {
    affected_notes: usize,
    bounds: Option<(i64, i64)>,
}

impl ImpactAccum {
    fn expand(&mut self, lo: i64, hi: i64) {
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        self.bounds = Some(match self.bounds {
            Some((a, b)) => (a.min(lo), b.max(hi)),
            None => (lo, hi),
        });
    }

    fn include_group(&mut self, group: &Group) {
        self.affected_notes += group.notes.len();
        for note in &group.notes {
            self.expand(note.onset, note.onset.saturating_add(note.duration));
        }
    }

    fn finish(self) -> EditImpact {
        EditImpact {
            affected_notes: self.affected_notes,
            span_ticks: self.bounds.map_or(0, |(lo, hi)| hi.saturating_sub(lo)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_project(note_count: usize) -> Project {
        let mut project = Project::default();
        for i in 0..note_count {
            project.tracks[0].main_group.notes.push(Note::new(
                (i as i64) * QUARTER,
                QUARTER,
                60 + (i % 12) as i32,
            ));
        }
        project
    }

    #[test]
    fn small_parameter_edit_stays_within_live_preview_limits() {
        let before = sample_project(12);
        let mut after = before.clone();
        after.tracks[0]
            .main_group
            .parameters
            .get_mut("loudness")
            .unwrap()
            .points
            .extend([(0, 1.0), (QUARTER * 2, 2.0)]);

        let impact = evaluate_edit_impact(&before, &after);
        assert_eq!(impact.affected_notes, 3);
        assert_eq!(impact.span_ticks, QUARTER * 2);
        assert!(impact.within_limits(8, 8));
        assert!(!impact.within_limits(2, 8));
        assert!(!impact.within_limits(8, 1));
    }

    #[test]
    fn wide_parameter_drag_exceeds_live_preview_limits() {
        let before = sample_project(16);
        let mut after = before.clone();
        after.tracks[0]
            .main_group
            .parameters
            .get_mut("pitchDelta")
            .unwrap()
            .points
            .extend([(0, 50.0), (QUARTER * 10, -50.0)]);

        let impact = evaluate_edit_impact(&before, &after);
        assert!(impact.affected_notes >= 10);
        assert_eq!(impact.span_ticks, QUARTER * 10);
        assert!(!impact.within_limits(8, 8));
        assert!(impact.within_limits(16, 16));
    }
}
