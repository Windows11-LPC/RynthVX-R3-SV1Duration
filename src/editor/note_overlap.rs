//! Overlap prevention when moving, resizing, or drawing notes in the piano roll,
//! handling both overlapless placement and overlapless resizing modes.

use crate::model::{EntityId, Note, QUARTER};
use std::collections::{BTreeMap, BTreeSet};

/// Minimum neighbor duration preserved when pushing or trimming an adjacent note (`44_100_000` ticks = 1/16 beat).
pub const MIN_OVERLAPLESS_DURATION: i64 = QUARTER / 16;

fn collides(a: &Note, b: &Note, polyphonic: bool) -> bool {
    a.id != b.id && (!polyphonic || a.pitch == b.pitch)
}

fn neighbor_min_duration(orig_duration: i64) -> i64 {
    MIN_OVERLAPLESS_DURATION.min(orig_duration).max(1)
}

/// Restores non-selected notes in `group_notes` to their `baseline_neighbors` onset/duration before
/// recomputing overlap resolution on the current drag frame.
pub fn restore_neighbors(group_notes: &mut [Note], baseline_neighbors: &[Note]) {
    let by_id: BTreeMap<EntityId, &Note> = baseline_neighbors.iter().map(|n| (n.id, n)).collect();
    for note in group_notes {
        if let Some(orig) = by_id.get(&note.id) {
            note.onset = orig.onset;
            note.duration = orig.duration;
        }
    }
}

/// Adjusts overlapping neighbor notes in `group_notes` when moving selected notes by `delta`:
/// - Overlapping the right neighbor shifts its onset rightward (shrinking from its left edge) down to `MIN_OVERLAPLESS_DURATION`.
/// - Overlapping the left neighbor shortens its tail down to `MIN_OVERLAPLESS_DURATION`.
pub fn resolve_move(
    group_notes: &mut [Note],
    baseline_neighbors: &[Note],
    baseline_selected: &[Note],
    delta: i64,
    polyphonic: bool,
) {
    restore_neighbors(group_notes, baseline_neighbors);
    if baseline_neighbors.is_empty() || baseline_selected.is_empty() {
        return;
    }

    let orig_selected_by_id: BTreeMap<EntityId, &Note> =
        baseline_selected.iter().map(|n| (n.id, n)).collect();
    let moved_selected: Vec<(i64, Note)> = group_notes
        .iter()
        .filter_map(|n| orig_selected_by_id.get(&n.id).map(|orig| (orig.onset, n.clone())))
        .collect();
    if moved_selected.is_empty() {
        return;
    }

    let mut adjusted: BTreeMap<EntityId, (i64, i64)> = BTreeMap::new();
    for orig_n in baseline_neighbors {
        let orig_n_end = orig_n.onset.saturating_add(orig_n.duration);
        let min_keep = neighbor_min_duration(orig_n.duration);
        let mut push_start = orig_n.onset;
        let mut trim_end = orig_n_end;
        let mut hit = false;

        for (orig_s_onset, moved_s) in &moved_selected {
            if !collides(moved_s, orig_n, polyphonic) {
                continue;
            }
            let s_start = moved_s.onset;
            let s_end = moved_s.onset.saturating_add(moved_s.duration);
            if s_start >= orig_n_end || orig_n.onset >= s_end {
                continue;
            }
            hit = true;
            let enter_from_right = (orig_n.onset < s_start && s_start < orig_n_end)
                || (orig_n.onset == s_start && (delta < 0 || orig_n.onset < *orig_s_onset));
            if enter_from_right {
                let candidate_end = s_start.max(orig_n.onset.saturating_add(min_keep));
                trim_end = trim_end.min(candidate_end);
            } else {
                let candidate_start = s_end.min(orig_n_end.saturating_sub(min_keep));
                push_start = push_start.max(candidate_start);
            }
        }

        if hit {
            let new_start = push_start.min(orig_n_end.saturating_sub(min_keep));
            let new_end = trim_end.max(new_start.saturating_add(min_keep));
            adjusted.insert(orig_n.id, (new_start, (new_end - new_start).max(1)));
        }
    }

    for note in group_notes {
        if let Some(&(onset, duration)) = adjusted.get(&note.id) {
            note.onset = onset;
            note.duration = duration;
        }
    }
}

/// Resolves single-note edge resizing against adjacent baseline notes, shortening the touched
/// neighbor edge down to `MIN_OVERLAPLESS_DURATION` and clamping the resized note before it erases the neighbor.
pub fn resolve_resize(
    group_notes: &mut [Note],
    baseline_neighbors: &[Note],
    baseline_selected: &[Note],
    resize_left: bool,
    min_selected_len: i64,
    polyphonic: bool,
) {
    restore_neighbors(group_notes, baseline_neighbors);
    if baseline_selected.len() != 1 || baseline_neighbors.is_empty() {
        return;
    }
    let orig_s = &baseline_selected[0];
    let orig_s_end = orig_s.onset.saturating_add(orig_s.duration);
    let Some(live_s) = group_notes.iter().find(|n| n.id == orig_s.id).cloned() else {
        return;
    };

    if resize_left {
        let left_neighbor = baseline_neighbors
            .iter()
            .filter(|n| collides(&live_s, n, polyphonic) && n.onset < orig_s.onset)
            .max_by_key(|n| (n.onset.saturating_add(n.duration), n.onset, n.id));
        if let Some(orig_l) = left_neighbor {
            let orig_l_end = orig_l.onset.saturating_add(orig_l.duration);
            let l_min = neighbor_min_duration(orig_l.duration);
            let min_s_onset = orig_l
                .onset
                .saturating_add(l_min)
                .min(orig_l_end)
                .min(orig_s_end.saturating_sub(min_selected_len));
            let clamped_onset = live_s
                .onset
                .max(min_s_onset)
                .min(orig_s_end.saturating_sub(min_selected_len));
            let clamped_dur = orig_s_end - clamped_onset;
            let l_dur = (clamped_onset < orig_l_end)
                .then(|| (clamped_onset - orig_l.onset).max(l_min));
            for note in group_notes {
                if note.id == live_s.id {
                    note.onset = clamped_onset;
                    note.duration = clamped_dur;
                } else if note.id == orig_l.id
                    && let Some(dur) = l_dur
                {
                    note.duration = dur;
                }
            }
        }
    } else {
        let right_neighbor = baseline_neighbors
            .iter()
            .filter(|n| {
                collides(&live_s, n, polyphonic)
                    && n.onset >= orig_s.onset
                    && (n.onset, n.id) > (orig_s.onset, orig_s.id)
            })
            .min_by_key(|n| (n.onset, n.id));
        if let Some(orig_r) = right_neighbor {
            let orig_r_end = orig_r.onset.saturating_add(orig_r.duration);
            let r_min = neighbor_min_duration(orig_r.duration);
            let max_s_end = orig_r_end
                .saturating_sub(r_min)
                .max(orig_r.onset)
                .max(orig_s.onset.saturating_add(min_selected_len));
            let desired_end = live_s.onset.saturating_add(live_s.duration);
            let clamped_end = desired_end
                .min(max_s_end)
                .max(orig_s.onset.saturating_add(min_selected_len));
            let r_update = (clamped_end > orig_r.onset).then(|| {
                let r_onset = clamped_end.min(orig_r_end.saturating_sub(r_min));
                (r_onset, (orig_r_end - r_onset).max(1))
            });
            for note in group_notes {
                if note.id == live_s.id {
                    note.duration = clamped_end - note.onset;
                } else if note.id == orig_r.id
                    && let Some((onset, dur)) = r_update
                {
                    note.onset = onset;
                    note.duration = dur;
                }
            }
        }
    }
}

/// Resolves note overlaps when creating or drawing a note (`created_id`) over `baseline_neighbors`.
pub fn resolve_create(
    group_notes: &mut [Note],
    baseline_neighbors: &[Note],
    created_id: EntityId,
    min_len: i64,
    polyphonic: bool,
) {
    restore_neighbors(group_notes, baseline_neighbors);
    if baseline_neighbors.is_empty() {
        return;
    }
    let Some(mut created) = group_notes.iter().find(|n| n.id == created_id).cloned() else {
        return;
    };

    let selected_ids = BTreeSet::from([created_id]);
    let _ = &selected_ids;

    // Trim any baseline note enclosing the created note's start, or adjust exact-onset collisions.
    let mut adjustments: BTreeMap<EntityId, (i64, i64)> = BTreeMap::new();
    for orig_n in baseline_neighbors {
        if !collides(&created, orig_n, polyphonic) {
            continue;
        }
        let orig_n_end = orig_n.onset.saturating_add(orig_n.duration);
        let n_min = neighbor_min_duration(orig_n.duration);
        if orig_n.onset < created.onset && created.onset < orig_n_end {
            adjustments.insert(
                orig_n.id,
                (orig_n.onset, (created.onset - orig_n.onset).max(n_min)),
            );
        } else if orig_n.onset == created.onset {
            if orig_n_end <= created.onset.saturating_add(created.duration) {
                created.duration = (orig_n.duration / 2).max(min_len).min(created.duration);
            }
            let created_end = created.onset.saturating_add(created.duration);
            let new_n_onset = created_end.min(orig_n_end.saturating_sub(n_min));
            adjustments.insert(
                orig_n.id,
                (new_n_onset, (orig_n_end - new_n_onset).max(1)),
            );
        }
    }

    // Clamp created note's right edge before the next non-contained neighbor.
    if let Some(next_n) = baseline_neighbors
        .iter()
        .filter(|n| collides(&created, n, polyphonic) && n.onset > created.onset)
        .min_by_key(|n| (n.onset, n.id))
    {
        let created_end = created.onset.saturating_add(created.duration);
        if created_end > next_n.onset {
            created.duration = (next_n.onset - created.onset).max(min_len.min(next_n.onset - created.onset));
        }
    }

    for note in group_notes {
        if note.id == created_id {
            note.onset = created.onset;
            note.duration = created.duration;
        } else if let Some(&(onset, duration)) = adjustments.get(&note.id) {
            note.onset = onset;
            note.duration = duration;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(onset: i64, duration: i64, pitch: i32) -> Note {
        Note::new(onset, duration, pitch)
    }

    #[test]
    fn move_right_pushes_neighbor_onset_and_drag_back_restores() {
        let a = mk(0, QUARTER, 60);
        let b = mk(QUARTER, QUARTER, 62);
        let a_id = a.id;
        let b_id = b.id;

        let baseline_neighbors = vec![b.clone()];
        let baseline_selected = vec![a.clone()];
        let mut live = vec![a.clone(), b.clone()];

        // Drag note A rightward by +0.5 beat so it overlaps B [QUARTER..2*QUARTER].
        live[0].onset = QUARTER / 2;
        resolve_move(&mut live, &baseline_neighbors, &baseline_selected, QUARTER / 2, false);
        let live_b = live.iter().find(|n| n.id == b_id).unwrap();
        assert_eq!(live_b.onset, QUARTER + QUARTER / 2);
        assert_eq!(live_b.duration, QUARTER / 2);

        // Dragging A all the way onto C's range or back left to 0 restores B cleanly.
        live[0].onset = 0;
        resolve_move(&mut live, &baseline_neighbors, &baseline_selected, 0, false);
        let live_b = live.iter().find(|n| n.id == b_id).unwrap();
        assert_eq!(live_b.onset, QUARTER);
        assert_eq!(live_b.duration, QUARTER);
        assert_eq!(live.iter().find(|n| n.id == a_id).unwrap().onset, 0);
    }

    #[test]
    fn move_left_shortens_previous_neighbor_down_to_min_duration() {
        let a = mk(0, QUARTER, 60);
        let b = mk(QUARTER, QUARTER, 64);
        let a_id = a.id;
        let baseline_neighbors = vec![a.clone()];
        let baseline_selected = vec![b.clone()];
        let mut live = vec![a, b];

        // Drag note B left nearly all the way to t = 0.
        live[1].onset = 10;
        resolve_move(&mut live, &baseline_neighbors, &baseline_selected, -QUARTER + 10, false);
        let live_a = live.iter().find(|n| n.id == a_id).unwrap();
        assert_eq!(live_a.onset, 0);
        assert_eq!(live_a.duration, MIN_OVERLAPLESS_DURATION);
    }

    #[test]
    fn polyphonic_tracks_allow_different_pitch_overlap_and_resolve_same_pitch() {
        let chord_lo = mk(QUARTER, QUARTER, 60);
        let chord_hi = mk(QUARTER, QUARTER, 64);
        let moving = mk(0, QUARTER, 60);
        let lo_id = chord_lo.id;
        let hi_id = chord_hi.id;

        let baseline_neighbors = vec![chord_lo.clone(), chord_hi.clone()];
        let baseline_selected = vec![moving.clone()];
        let mut live = vec![moving, chord_lo, chord_hi];
        live[0].onset = QUARTER / 2;

        resolve_move(&mut live, &baseline_neighbors, &baseline_selected, QUARTER / 2, true);
        let live_lo = live.iter().find(|n| n.id == lo_id).unwrap();
        let live_hi = live.iter().find(|n| n.id == hi_id).unwrap();
        assert_eq!(live_lo.onset, QUARTER + QUARTER / 2, "same-pitch note yields space");
        assert_eq!(live_hi.onset, QUARTER, "different-pitch harmony stays intact");
    }

    #[test]
    fn resize_right_shortens_next_neighbor_and_clamps_before_erasing() {
        let mut a = mk(0, QUARTER, 60);
        let b = mk(QUARTER, QUARTER, 60);
        let a_id = a.id;
        let b_id = b.id;
        let baseline_neighbors = vec![b.clone()];
        let baseline_selected = vec![a.clone()];

        a.duration = QUARTER * 3;
        let mut live = vec![a, b];
        resolve_resize(
            &mut live,
            &baseline_neighbors,
            &baseline_selected,
            false,
            MIN_OVERLAPLESS_DURATION,
            false,
        );
        let live_a = live.iter().find(|n| n.id == a_id).unwrap();
        let live_b = live.iter().find(|n| n.id == b_id).unwrap();
        assert_eq!(live_a.onset + live_a.duration, QUARTER * 2 - MIN_OVERLAPLESS_DURATION);
        assert_eq!(live_b.onset, live_a.onset + live_a.duration);
        assert_eq!(live_b.duration, MIN_OVERLAPLESS_DURATION);
    }
}
