use crate::synthesis::{plan::VoiceInput, voice::VoiceFamily};

/// A voice switch changes which controls are rendered, not which edits the
/// project retains. Filter only the temporary render input; switching back
/// then restores the original values without a conversion or migration.
pub(super) fn for_render(voice: &mut VoiceInput, family: VoiceFamily) {
    for options in [
        &mut voice.instance_options,
        &mut voice.track_default_options,
    ] {
        if let Some(properties) = options
            .get_mut("voice")
            .and_then(serde_json::Value::as_object_mut)
        {
            properties.retain(|key, _| !inactive(key, family));
        }
    }
}

pub(super) fn inactive(key: &str, family: VoiceFamily) -> bool {
    match key {
        "relaxedPronunciation" | "europeanPronunciation" => family == VoiceFamily::Sv2Compatible,
        "consonantStrength"
        | "consonantDuration"
        | crate::model::VIETNAMESE_TONE_INFLECTION_PROPERTY
        | "choirNumStems"
        | "choirPartName"
        | "choirSeatingSeed"
        | "choirSeatingFullSize"
        | "choirSeatingCenterIndex"
        | "choirSeatingSeparation" => {
            matches!(family, VoiceFamily::Sv1 | VoiceFamily::Sv2Compatible)
        }
        "tF0Offset"
        | "tF0Left"
        | "tF0Right"
        | "dF0Left"
        | "dF0Right"
        | "tF0VbrStart"
        | "tF0VbrLeft"
        | "tF0VbrRight"
        | "dF0Vbr"
        | "fF0Vbr"
        | "pF0Vbr"
        | "dF0Jitter"
        | "dF0VbrMod"
        | crate::synthesis::sv1_defaults::IMPROVISE_KEY => {
            matches!(family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible)
        }
        _ => false,
    }
}
