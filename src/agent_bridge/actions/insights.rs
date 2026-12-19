use super::{Failure, Request, Result, Runtime, Track, Value, json, page};

pub(super) fn articulations(q: &Request, track: &Track, runtime: &Runtime) -> Result<Value> {
    let instrument = track
        .instrument
        .as_ref()
        .ok_or(Failure("WRONG_TRACK_TYPE", "Instrument track required"))?;
    let entry = instrument
        .selection
        .as_ref()
        .and_then(|s| runtime.instruments.entry(s));
    let names = entry
        .map(|entry| entry.articulations.supported())
        .unwrap_or_default();
    let range = page(q, names.len());
    let rows: Vec<_> = names[range.clone()]
        .iter()
        .map(|name| {
            json!({"name":super::bounded(name),"requiresTechniqueAuxiliary":false})
        })
        .collect();
    Ok(
        json!({"available":entry.is_some(),"start":range.start+1,"total":names.len(),"articulations":rows}),
    )
}

pub(super) fn audio_tempo(q: &Request, track: &Track) -> Result<Value> {
    if !track.is_instrumental() {
        return Err(Failure("WRONG_TRACK_TYPE", "Audio track required"));
    }
    let clip = track.audio_clip();
    let bpm = clip.map(|clip| clip.bpm).filter(|bpm| *bpm > 0.0);
    let alternatives: Vec<Value> = clip
        .map(|clip| {
            clip.alternative_bpms
                .iter()
                .copied()
                .map(Value::from)
                .collect()
        })
        .unwrap_or_default();
    let beats: Vec<Value> = clip
        .map(|clip| {
            clip.beat_locations
                .iter()
                .copied()
                .map(Value::from)
                .collect()
        })
        .unwrap_or_default();
    let range = page(q, beats.len());
    let invalid = Failure("INVALID_DATA", "Invalid saved audio tempo metadata");
    if alternatives.len() > 128 {
        return Err(invalid);
    }
    let alternatives: Vec<_> = alternatives
        .iter()
        .map(|v| v.as_f64().filter(|n| *n > 0.).ok_or(invalid))
        .collect::<Result<_>>()?;
    let positions: Vec<_> = beats[range.clone()]
        .iter()
        .map(|v| v.as_f64().filter(|n| *n >= 0.).ok_or(invalid))
        .collect::<Result<_>>()?;
    Ok(
        json!({"available":bpm.is_some(),"bpm":bpm,"alternativeBPMs":alternatives,
        "start":range.start+1,"total":beats.len(),"beatLocations":positions}),
    )
}
