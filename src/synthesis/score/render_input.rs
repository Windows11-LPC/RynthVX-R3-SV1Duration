use crate::{
    model::{TakeSet, pitch::PitchControl},
    synthesis::{plan::OwnerInput, voice::VoiceFamily},
};

/// Select the controls this renderer can consume on an already-cloned input.
/// The project and the planner's original input keep all edits for later voice switches.
pub(super) fn for_voice(input: &mut OwnerInput, family: VoiceFamily) {
    super::voice_options::for_render(&mut input.voice, family);
    if family == VoiceFamily::Sv2 {
        return;
    }

    // The older renderers use freehand curves rather than R3 pitch anchors.
    input
        .pitch_controls
        .retain(|control| !matches!(control, PitchControl::Point(_)));
    for note in &mut input.notes {
        if family == VoiceFamily::Sv1 {
            note.attributes.remove("expValueX");
            note.attributes.remove("expValueY");
        }
        for key in [
            "cTimeDispersion",
            "cPhraseTailDispersion",
            "cPitchDispersion",
        ] {
            note.attributes.remove(key);
        }

        let Some(value) = note.extensions.get_mut("takes") else {
            continue;
        };
        // Malformed retakes still reach the normal validator and report their error.
        let Ok(mut takes) = TakeSet::from_value(value) else {
            continue;
        };
        if takes.takes.iter().any(|take| take.seed_duration != 0) {
            for take in &mut takes.takes {
                take.seed_duration = 0;
            }
            *value = takes.to_value();
        }
    }
}

