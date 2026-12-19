use crate::model::*;
use serde_json::Value;

mod normalize;
mod write;
pub(super) use write::encode;

pub(super) const VERSION: i32 = 200;
// Version 200 is the baseline instrument project format.
const MIN_VERSION: i64 = 200;
const MAX_VERSION: i64 = 204;

pub(super) fn decode(bytes: &[u8]) -> Result<Project, String> {
    let mut value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if !value
        .get("version")
        .and_then(Value::as_i64)
        .is_some_and(|version| (MIN_VERSION..=MAX_VERSION).contains(&version))
    {
        return Err("Unsupported Instrument X project version".into());
    }
    normalize::project(&mut value);
    let mut project: Project =
        serde_json::from_value(value).map_err(|error| format!("Instrument X project: {error}"))?;
    for track in &mut project.tracks {
        if track
            .main_ref
            .extra
            .get("isInstrumental")
            .and_then(Value::as_bool)
            == Some(true)
        {
            track.instrument = None;
            continue;
        }
        // All note tracks in IXP are instruments, including unassigned tracks.
        let instrument = track
            .instrument
            .get_or_insert_with(InstrumentTrack::default);
        if instrument.selection.is_none()
            && let Some(id) = track
                .main_ref
                .database
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
        {
            let revision = track
                .main_ref
                .database
                .get("version")
                .and_then(Value::as_str)
                .ok_or("Instrument X instrument revision is missing")?
                .parse()?;
            instrument.selection = Some(InstrumentSelection {
                database_id: id.to_owned(),
                revision,
            });
        }
    }
    Ok(project)
}
