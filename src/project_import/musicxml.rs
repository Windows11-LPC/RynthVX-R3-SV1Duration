use crate::model::{Automation, Group, Note, Project};
mod options;
pub use options::apply_options;

pub(super) fn apply_vocal_dynamics(
    group: &mut Group,
    note: &Note,
    dynamic: Option<f64>,
    dynamics: &[(i64, f64)],
) -> Result<(), String> {
    if dynamic.is_none() && dynamics.iter().all(|(_, value)| *value == 0.0) {
        return Ok(());
    }
    let baseline = dynamic.unwrap_or(0.5);
    if !baseline.is_finite() || !(0.0..=1.0).contains(&baseline) {
        return Err("Invalid imported note dynamic".into());
    }
    let end = note
        .onset
        .checked_add(note.duration)
        .ok_or("Imported note end is out of range")?;
    let curve = group
        .parameters
        .entry("loudness".into())
        .or_insert_with(|| Automation {
            mode: "linear".into(),
            ..Default::default()
        });
    curve.insert(note.onset, loudness(baseline));
    curve.insert(end, loudness(baseline));
    if dynamics.is_empty() && note.duration > 1 {
        curve.insert(end - 1, loudness(baseline));
    }
    for &(tick, offset) in dynamics {
        let position = super::data::blick(tick)?;
        if !(0..=note.duration).contains(&position)
            || !offset.is_finite()
            || !(-1.0..=1.0).contains(&offset)
        {
            return Err("Invalid imported note dynamics curve".into());
        }
        curve.insert(
            note.onset + position,
            loudness((baseline + offset).clamp(0.0, 1.0)),
        );
    }
    curve.validate()
}



fn loudness(dynamic: f64) -> f64 {
    // Use the importer's default level (0.5) as 0 dB on the vocal Loudness curve.
    (20.0 * (dynamic / 0.5).max(0.000_001).log10()).clamp(-48.0, 24.0)
}

/// Keeps the basic score when the shared MusicXML expression option is disabled.
fn clear_expression(project: &mut Project) {
    for group in project
        .tracks
        .iter_mut()
        .map(|track| &mut track.main_group)
        .chain(&mut project.library)
    {
        group.parameters.remove("loudness");
        for note in &mut group.notes {
            for key in ["dynamic", "articulations", "articulationsFixed"] {
                note.attributes.remove(key);
            }
            for key in ["dynamics", "detune"] {
                note.extra.remove(key);
            }
        }
    }
}
