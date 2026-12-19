use super::{Editor, clipboard::regions};
use crate::model::{Parameter, PitchControl, PitchPoint, QUARTER};
use std::collections::BTreeMap;

impl Editor {
    /// Simplifies control points within an explicit parameter range or the active note selection.
    pub fn simplify_parameters(
        &mut self,
        active_lane: Option<&Parameter>,
        lane_range: Option<(i64, i64)>,
    ) -> usize {
        let Some(reference) = self.active_ref().cloned() else {
            return 0;
        };
        let Some(group) = self.group() else {
            return 0;
        };
        let bounds_begin = reference
            .blick_absolute_begin
            .saturating_sub(reference.blick_offset);
        let bounds_end = reference
            .visible_end()
            .saturating_sub(reference.blick_offset);

        let ranges = if let Some((left, right)) = lane_range {
            vec![(left.min(right), left.max(right))]
        } else if !self.selected.is_empty() {
            let notes: Vec<_> = group
                .notes
                .iter()
                .filter(|n| reference.note_range(n).is_some())
                .map(|n| (n.clone(), self.selected.contains(&n.id)))
                .collect();
            regions::selected(notes)
        } else if active_lane.is_some() {
            vec![(bounds_begin, bounds_end)]
        } else {
            return 0;
        };
        if ranges.is_empty() {
            return 0;
        }

        let targets: Vec<Parameter> = if let Some(lane) = active_lane {
            vec![lane.clone()]
        } else {
            group
                .parameters
                .keys()
                .filter_map(|k| Parameter::ALL.iter().find(|p| p.key() == k).cloned())
                .chain(group.vocal_modes.keys().cloned().map(Parameter::VocalMode))
                .collect()
        };

        let mut updates: Vec<(Parameter, Vec<(i64, f64)>)> = Vec::new();
        for target in targets {
            let Some(curve) = group.automation(&target) else {
                continue;
            };
            if curve.points.len() < 3 {
                continue;
            }
            let (low, high) = target.range();
            let tolerance = ((high - low).abs() * 0.025).max(1e-4);
            let mut next = curve.points.clone();
            for &(left, right) in &ranges {
                next = simplify_span(&next, left, right, tolerance);
            }
            if next != curve.points {
                updates.push((target, next));
            }
        }
        if updates.is_empty() {
            return 0;
        }

        self.begin("Simplify Parameters");
        let mut removed_points = 0;
        if let Some(group) = self.group_mut() {
            for (target, next) in updates {
                let before = group.automation(&target).map_or(0, |a| a.points.len());
                let after = next.len();
                group.automation_mut(&target).points = next;
                removed_points += before.saturating_sub(after);
            }
        }
        self.finish();
        removed_points
    }

    /// Commits traced pitch anchor points into the active group.
    pub fn create_anchor_points(&mut self, points: Vec<PitchPoint>) -> Vec<String> {
        if points.is_empty() || self.group().is_none() {
            return Vec::new();
        }
        let ids: Vec<String> = points.iter().map(|p| p.id.clone()).collect();
        self.begin("Create Anchor Points");
        if let Some(group) = self.group_mut() {
            group
                .pitch_controls
                .extend(points.into_iter().map(PitchControl::Point));
        }
        self.finish();
        ids
    }

    /// Traces sampled `(local_time, pitch_delta_cents)` polylines into `pitchDelta` control points.
    pub fn trace_pitch_to_control_points(
        &mut self,
        segments: &[Vec<(i64, f64)>],
        sensitivity: f32,
    ) -> Result<usize, String> {
        if segments.is_empty() || self.group().is_none() || self.current_track().is_instrumental() {
            return Ok(0);
        }
        let inv = 1.0 - f64::from(sensitivity.clamp(0.0, 1.0));
        // Higher sensitivity (left: More points, 0.0) gives tighter tolerance; lower (right: Fewer points, 1.0) relaxes it.
        let tolerance_cents = inv * inv * 80.0 + 4.0;
        let (low, high) = Parameter::Pitch.range();

        let existing = self
            .automation(&Parameter::Pitch)
            .map(|c| c.points.clone())
            .unwrap_or_default();
        let mut merged: BTreeMap<i64, f64> = existing.into_iter().collect();
        let mut inserted_count = 0;

        for segment in segments {
            if segment.len() < 2 {
                continue;
            }
            let simplified = douglas_peucker(segment, tolerance_cents, QUARTER / 16);
            if simplified.len() < 2 {
                continue;
            }
            let first = simplified.first().unwrap().0;
            let last = simplified.last().unwrap().0;
            merged.retain(|&time, _| time < first || time > last);
            for (time, value) in simplified {
                merged.insert(time, value.clamp(low, high));
                inserted_count += 1;
            }
        }
        if inserted_count == 0 {
            return Ok(0);
        }

        let next: Vec<(i64, f64)> = merged.into_iter().collect();
        self.begin("Trace Pitch into Control Points");
        match self.replace_automation_points(&Parameter::Pitch, next) {
            Ok(_) => {
                self.finish();
                Ok(inserted_count)
            }
            Err(error) => {
                self.cancel();
                Err(error)
            }
        }
    }
}

pub(crate) fn simplify_span(points: &[(i64, f64)], left: i64, right: i64, tolerance: f64) -> Vec<(i64, f64)> {
    let start = points.partition_point(|&(t, _)| t < left);
    let end = points.partition_point(|&(t, _)| t <= right);
    if end <= start + 2 {
        return points.to_vec();
    }
    let slice = &points[start..end];
    let kept = douglas_peucker(slice, tolerance, QUARTER / 32);
    let mut out = Vec::with_capacity(points.len() - (end - start) + kept.len());
    out.extend_from_slice(&points[..start]);
    out.extend(kept);
    out.extend_from_slice(&points[end..]);
    out
}

pub(crate) fn douglas_peucker(points: &[(i64, f64)], tolerance: f64, min_gap: i64) -> Vec<(i64, f64)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0, points.len() - 1)];
    while let Some((first, last)) = stack.pop() {
        if first + 1 >= last {
            continue;
        }
        let (x0, y0) = points[first];
        let (x1, y1) = points[last];
        let span = (x1 - x0) as f64;
        if span <= 0.0 {
            continue;
        }
        let mut worst_idx = None;
        let mut worst_err = tolerance;
        for (idx, point) in points.iter().enumerate().take(last).skip(first + 1) {
            let (xi, yi) = *point;
            if xi - x0 < min_gap && x1 - xi < min_gap {
                continue;
            }
            let frac = (xi - x0) as f64 / span;
            let interp = y0 + (y1 - y0) * frac;
            let err = (yi - interp).abs();
            if err > worst_err {
                worst_err = err;
                worst_idx = Some(idx);
            }
        }
        if let Some(mid) = worst_idx {
            keep[mid] = true;
            stack.push((first, mid));
            stack.push((mid, last));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(&pt, k)| k.then_some(pt))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, Project};
    use std::collections::BTreeSet;

    #[test]
    fn simplify_and_trace_pitch_reduce_redundant_points() {
        let mut project = Project::default();
        let n1 = Note::new(0, QUARTER * 2, 60);
        let id1 = n1.id;
        let group = &mut project.tracks[0].main_group;
        group.notes = vec![n1];
        group.parameters.get_mut("loudness").unwrap().points = vec![
            (0, 0.0),
            (QUARTER / 4, 2.5),
            (QUARTER / 2, 5.0),
            (QUARTER, 10.0),
            (QUARTER * 2, 20.0),
        ];

        let mut editor = Editor::new(project);
        editor.selected = BTreeSet::from([id1]);
        let removed = editor.simplify_parameters(Some(&Parameter::Loudness), None);
        assert_eq!(removed, 3);
        assert_eq!(editor.group().unwrap().parameters["loudness"].points.len(), 2);

        let samples: Vec<(i64, f64)> = (0..=16)
            .map(|i| (i * (QUARTER / 8), if i < 8 { i as f64 * 12.0 } else { 96.0 }))
            .collect();
        let inserted = editor
            .trace_pitch_to_control_points(&[samples], 0.5)
            .expect("trace pitch succeeds");
        assert!(inserted >= 3 && inserted < 17);
        assert_eq!(
            editor.group().unwrap().parameters["pitchDelta"].points.len(),
            inserted
        );

        let anchor_ids = editor.create_anchor_points(vec![PitchPoint::new(0, 60.0), PitchPoint::new(QUARTER, 62.0)]);
        assert_eq!(anchor_ids.len(), 2);
        assert_eq!(editor.group().unwrap().pitch_controls.len(), 2);
    }
}
