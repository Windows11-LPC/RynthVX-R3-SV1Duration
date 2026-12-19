use crate::model::{Extra, Track};
use serde_json::Value;

pub(super) fn validate_project_mixer(value: Option<&Value>) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    let object = value.as_object().ok_or("Project projectMixer must be an object")?;
    for (key, value) in object {
        match key.as_str() {
            "linkRoomSettings" if value.is_boolean() => {}
            _ => return Err(format!("Unsupported project mixer setting projectMixer.{key} = {value}")),
        }
    }
    Ok(())
}

pub(super) fn validate_mixer(mixer: &Extra) -> Result<(), String> {
    for (key, value) in mixer {
        let supported = match key.as_str() {
            "gainDecibel" | "pan" => value.as_f64().is_some_and(f64::is_finite),
            "mute" | "solo" | "display" => value.is_boolean(),
            "fxPresetName" => value.is_string(),
            // Microphone settings belong to the inactive instrument source on voice tracks.
            "micPresetName" | "micParams" => true,
            "fxParams" => {
                super::effects::Configuration::read(value)?;
                true
            }
            "scriptData" => true,
            _ => false,
        };
        if !supported {
            return Err(format!("Unsupported mixer setting {key} = {value}"));
        }
    }
    Ok(())
}

pub(super) fn voice_mixer(mixer: &Extra) -> Extra {
    mixer.iter()
        .filter(|(key, _)| !matches!(key.as_str(), "micParams" | "micPresetName"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

pub(super) fn validate_track_mixer(track: &Track) -> Result<(), String> {
    if track.is_instrument() {
        validate_instrument_mixer(&track.mixer)
    } else {
        validate_mixer(&track.mixer)
    }
}
pub(super) fn validate_instrument_mixer(mixer:&Extra)->Result<(),String> {
    let mut rest=mixer.clone();
    if let Some(value)=rest.get("fxParams")
        && super::effects::Configuration::read(value)?.room.is_some() {
            return Err("Room Sound is a voice effect; instruments use their microphone room".into());
        }
    if let Some(value)=rest.remove("micParams") {super::instruments::microphones::Configuration::parse(&value)?;}
    if let Some(value)=rest.remove("micPresetName")&& !value.is_string(){return Err("Invalid microphone preset name".into());}
    validate_mixer(&rest)
}

pub(super) fn validate_export_bypass(config: &Extra) -> Result<(), String> {
    for key in ["bypassPan", "bypassGain", "bypassEffects"] {
        match config.get(key) {
            None | Some(Value::Bool(_)) => {}
            Some(_) => return Err(format!("Export option {key} must be boolean")),
        }
    }
    Ok(())
}
