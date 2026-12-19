use crate::{model::PitchControl, synthesis::plan::OwnerInput};
use std::ops::Range;

pub(super) fn changed_notes(old: &OwnerInput, new: &OwnerInput) -> Option<Range<usize>> {
    if old.notes.len() != new.notes.len() || new.notes.is_empty() {
        return None;
    }
    let mut equivalent = old.clone();
    let mut first = None;
    let mut end = 0;
    for (index, (previous, current)) in equivalent.notes.iter_mut().zip(&new.notes).enumerate() {
        let mut attributes = previous.attributes.clone();
        if let Some(phones) = current.attributes.get("phonemes") {
            attributes.insert("phonemes".into(), phones.clone());
        } else {
            attributes.remove("phonemes");
        }
        let phone_edit =
            attributes == current.attributes && previous.attributes != current.attributes;
        if previous.pitch != current.pitch
            || previous.lyrics != current.lyrics
            || previous.phonemes != current.phonemes
            || phone_edit
        {
            first.get_or_insert(index);
            end = index + 1;
        }
        previous.pitch = current.pitch;
        previous.lyrics.clone_from(&current.lyrics);
        previous.phonemes.clone_from(&current.phonemes);
        if phone_edit {
            previous.attributes = attributes;
        }
    }
    if old.pitch_controls != new.pitch_controls {
        let (left, right) = changed_control_bounds(&old.pitch_controls, &new.pitch_controls)?;
        // Include the notes on either side when a control lies in a gap.
        let mut start = new
            .notes
            .partition_point(|note| note.onset.0.saturating_add(note.duration) < left)
            .min(new.notes.len() - 1);
        if new.notes[start].onset.0 > left {
            start = start.saturating_sub(1);
        }
        let stop = new
            .notes
            .partition_point(|note| note.onset.0 <= right)
            .max(start + 1)
            .min(new.notes.len());
        first = Some(first.map_or(start, |index: usize| index.min(start)));
        end = end.max(stop);
        equivalent.pitch_controls.clone_from(&new.pitch_controls);
    }
    if equivalent != *new
        || new.content_offset.0 < 0
        || new.notes.iter().any(|note| {
            note.onset.0 < 0
                || note.duration <= 0
                || note
                    .attributes
                    .get("muted")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true)
        })
        || new
            .notes
            .windows(2)
            .any(|pair| pair[0].onset.0.saturating_add(pair[0].duration) > pair[1].onset.0)
    {
        return None;
    }
    Some(first?..end)
}

fn changed_control_bounds(before: &[PitchControl], after: &[PitchControl]) -> Option<(i64, i64)> {
    let changed = before
        .iter()
        .filter(|control| !after.contains(control))
        .chain(after.iter().filter(|control| !before.contains(control)));
    let mut bounds = None;
    for control in changed {
        let (left, right) = match control {
            PitchControl::Point(point) if point.valid() => (point.pos, point.pos),
            PitchControl::Curve(curve) if curve.valid() => curve.range()?,
            _ => return None,
        };
        bounds = Some(bounds.map_or((left, right), |(begin, end): (i64, i64)| {
            (begin.min(left), end.max(right))
        }));
    }
    bounds
}
