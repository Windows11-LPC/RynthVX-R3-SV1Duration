//! Convert copied groups into note content without importing their voice or group settings.

use super::{Content, curves};
use crate::model::{Automation, Parameter};
use std::collections::BTreeMap;

pub(super) fn notes(data: &Content) -> Result<Content, String> {
    let mut merged = data.clone();
    merged.groups.clear();
    merged.library.clear();
    merged.tracks.clear();
    for (reference, group) in data.groups.iter().zip(&data.library) {
        if reference
            .extra
            .get("isInstrumental")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            return Err("Audio groups cannot be merged into a note group.".into());
        }
        let begin = reference.blick_absolute_begin;
        let mut end = begin;
        for source in &group.notes {
            let onset = source
                .onset
                .checked_add(reference.blick_offset)
                .ok_or("Pasted note time is out of range.")?
                .max(begin);
            let stop = source
                .onset
                .checked_add(source.duration)
                .and_then(|stop| stop.checked_add(reference.blick_offset))
                .ok_or("Pasted note end time is out of range.")?
                .min(reference.visible_end());
            if onset >= stop {
                continue;
            }
            let mut note = source.clone();
            note.onset = onset;
            note.duration = stop
                .checked_sub(onset)
                .ok_or("Pasted note duration is out of range.")?;
            merged.notes.push(note);
            end = end.max(stop);
        }
        if reference.blick_absolute_end >= 0 {
            end = reference.blick_absolute_end;
        }
        if begin >= end {
            continue;
        }
        for (key, source) in group
            .parameters
            .iter()
            .map(|(key, curve)| (key.clone(), curve))
            .chain(
                group
                    .vocal_modes
                    .iter()
                    .map(|(key, curve)| (format!("vocalMode_{key}"), curve)),
            )
        {
            if source.points.is_empty() {
                continue;
            }
            let default = Parameter::ALL
                .iter()
                .find(|parameter| parameter.key() == key)
                .map_or(0.0, |parameter| parameter.default_value())
                as f32;
            let target = merged.parameters.entry(key).or_insert_with(|| Automation {
                points: Vec::new(),
                ..source.clone()
            });
            let mut points: BTreeMap<_, _> = target.points.iter().copied().collect();
            for boundary in [begin, end - 1] {
                let relative = boundary
                    .checked_sub(reference.blick_offset)
                    .ok_or("Paste position is out of range.")?;
                points.insert(boundary, f64::from(source.sample(relative, default)));
            }
            for &(position, value) in &source.points {
                let position = position
                    .checked_add(reference.blick_offset)
                    .ok_or("Paste position is out of range.")?;
                if begin <= position && position < end {
                    points.insert(position, value);
                }
            }
            target.points = points.into_iter().collect();
        }
        for source in &group.pitch_controls {
            let mut control = source.clone();
            curves::shift_control(&mut control, reference.blick_offset, 0, false)?;
            let position = match &control {
                crate::model::PitchControl::Point(point) => point.pos,
                crate::model::PitchControl::Curve(curve) => curve.pos,
                _ => continue,
            };
            if begin <= position && position < end {
                merged.pitch_controls.push(control);
            }
        }
    }
    Ok(merged)
}
