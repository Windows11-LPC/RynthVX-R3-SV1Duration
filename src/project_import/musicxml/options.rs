use super::{apply_vocal_dynamics, clear_expression};
use crate::{
    midi::MidiTrackKind,
    model::{Automation, InstrumentTrack, Project, QUARTER},
};

pub fn apply_options(
    project: &mut Project,
    selected: &[bool],
    kinds: &[MidiTrackKind],
    include_expression: bool,
    default_lyrics: &str,
) -> Result<(), String> {
    if selected.len() != project.tracks.len()
        || kinds.len() != project.tracks.len()
        || !project
            .tracks
            .iter()
            .zip(selected)
            .any(|(track, selected)| *selected && !track.main_group.notes.is_empty())
    {
        return Err("Select at least one MusicXML track to import".into());
    }
    if !include_expression {
        clear_expression(project);
    }
    let mut imported_tracks = Vec::new();
    for ((mut track, selected), kind) in std::mem::take(&mut project.tracks)
        .into_iter()
        .zip(selected)
        .zip(kinds)
    {
        if !selected {
            continue;
        }
        track.disp_order = imported_tracks.len() as i32;
        track.main_group.parameters.remove("loudness");
        match kind {
            MidiTrackKind::Instrument => track.instrument = Some(InstrumentTrack::default()),
            MidiTrackKind::Voice => {
                track.instrument = None;
                for note in &mut track.main_group.notes {
                    if note.lyrics.trim().is_empty() && note.phonemes.trim().is_empty() {
                        note.lyrics = default_lyrics.to_owned();
                    }
                }
                if include_expression {
                    for note in track.main_group.notes.clone() {
                        let dynamic = note
                            .attributes
                            .get("dynamic")
                            .and_then(serde_json::Value::as_f64);
                        let curve: Option<Automation> = note
                            .extra
                            .get("dynamics")
                            .cloned()
                            .map(serde_json::from_value)
                            .transpose()
                            .map_err(|error| error.to_string())?;
                        let dynamics = curve.map_or_else(Vec::new, |curve| {
                            curve
                                .points
                                .into_iter()
                                .map(|(position, value)| (position / (QUARTER / 480), value / 4.0))
                                .collect()
                        });
                        apply_vocal_dynamics(&mut track.main_group, &note, dynamic, &dynamics)?;
                    }
                }
            }
        }
        imported_tracks.push(track);
    }
    project.tracks = imported_tracks;
    Ok(())
}
