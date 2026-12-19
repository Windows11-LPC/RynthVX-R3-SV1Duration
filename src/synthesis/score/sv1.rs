use std::collections::BTreeMap;

use serde_json::Value;
pub(crate) mod pitch;
pub(crate) mod vibrato;

pub(super) fn inherit_voice_properties(voice: &mut crate::synthesis::plan::VoiceInput) {
    let defaults = voice
        .track_default_options
        .get("voice")
        .and_then(Value::as_object)
        .cloned();
    let Some(defaults) = defaults else {
        return;
    };
    let local = voice
        .instance_options
        .entry("voice".into())
        .or_insert_with(|| serde_json::json!({}));
    let Some(local) = local.as_object_mut() else {
        return;
    };
    for (name, value) in defaults {
        if name != "vocalModeParams" && name != "vocalModeInherited" && name != "vocalModePreset" {
            let inherited = local.get(&name)
                .is_none_or(|value| value.is_null() || value.as_str() == Some("default"));
            if inherited {
                local.insert(name, value);
            }
        }
    }
}

/// R2 notes without their own vibrato modulation use the Sing Mode default of
/// their group, then their track. Writing it onto the note lets
/// every vibrato reader see the same resolved value.
pub(super) fn inherit_note_defaults(owner: &mut OwnerInput) {
    let key = crate::synthesis::sv1_defaults::VIBRATO_MODULATION.key;
    let Some(value) = owner.voice.voice_property(key).filter(|value| !value.is_null()).cloned() else {
        return;
    };
    for note in &mut owner.notes {
        if note.attributes.get(key).is_none_or(Value::is_null) {
            note.attributes.insert(key.into(), value.clone());
        }
    }
}

use super::{PreparedPhrase, retakes};
use crate::synthesis::{
    plan::{NoteInput, OwnerInput},
    voice::{Result, VoiceError},
};

/// Legacy controls keep their original units. In particular, phoneme strength
/// is a multiplier with a neutral value of one, not the R3 logarithmic lane.
#[derive(Clone, Debug)]
pub struct Sv1Controls {
    pub duration_scales: Vec<f32>,
    pub phone_strengths: Vec<f32>,
    pub phone_alternatives: Vec<u32>,
    pub pitch_expression: Vec<f32>,
    pub group_pitch_enhancement: Option<f32>,
    pub pitch_enhancement_deltas: Vec<f32>,
    pub timbre_expression: Vec<f32>,
    /// Improvisation input of the pitch model for this note group.
    pub improvise: bool,
}

impl Sv1Controls {
    pub(super) fn new(input: &OwnerInput, phrase: &PreparedPhrase) -> Result<Self> {
        let notes: BTreeMap<_, _> = input.notes.iter().map(|note| (note.id, note)).collect();
        let group_pitch = retakes::legacy_option(Some(&input.voice.instance_options), "pitchTakes")?;
        let mut controls = Self {
            duration_scales: Vec::new(),
            phone_strengths: Vec::new(),
            phone_alternatives: Vec::new(),
            pitch_expression: Vec::with_capacity(phrase.notes.len()),
            group_pitch_enhancement: group_pitch.enhancement,
            pitch_enhancement_deltas: Vec::with_capacity(phrase.notes.len()),
            timbre_expression: Vec::with_capacity(phrase.notes.len()),
            improvise: crate::synthesis::sv1_defaults::improvise(
                input.voice.voice_property(crate::synthesis::sv1_defaults::IMPROVISE_KEY),
            ),
        };
        for source in &phrase.source_note_ids {
            let note = source.and_then(|id| notes.get(&id).copied());
            // An invalid retake list already failed its own note when the score was built
            // (see `options::strip_unsupported`); that note renders without it.
            let note_pitch = retakes::legacy_note(note, "pitchTakes").unwrap_or_default();
            controls.pitch_expression.push(note_pitch.expression + group_pitch.expression);
            controls.pitch_enhancement_deltas.push(note_pitch.enhancement.unwrap_or(0.0));
            controls.timbre_expression.push(
                retakes::legacy_note(note, "timbreTakes").map_or(0.0, |take| take.expression),
            );
        }
        for sources in &phrase.phone_sources {
            for source in sources {
                let note = source.and_then(|source| notes.get(&source.note_id).copied());
                let index = source.map_or(0, |source| source.phone_index);
                let read = |name, default| match note {
                    Some(note) => phone_value(note, name, index, default),
                    None => Ok(default),
                };
                controls.duration_scales.push(read("dur", 1.0)? as f32);
                controls.phone_strengths.push(read("strength", 1.0)? as f32);
                controls.phone_alternatives.push(read("alt", 0.0)? as u32);
            }
        }
        Ok(controls)
    }

    pub fn f0_enhancements(&self, default_enhancement: f32) -> Vec<f32> {
        let base = self.group_pitch_enhancement.unwrap_or(default_enhancement);
        let base = if base.is_finite() { f64::from(base) } else { 0.0 };
        self.pitch_enhancement_deltas
            .iter()
            .map(|&delta| (base + f64::from(delta)).clamp(0.0, 1.0) as f32)
            .collect()
    }

    pub fn acoustic_factors(&self, notes: impl Iterator<Item = usize>) -> Result<Vec<f32>> {
        notes
            .enumerate()
            .map(|(phone, note)| {
                let strength = self.phone_strengths.get(phone).copied();
                let expression = self.timbre_expression.get(note).copied();
                match (strength, expression) {
                    (Some(strength), Some(expression)) => Ok(strength * (1.0 + expression)),
                    _ => Err(VoiceError::new(
                        "SV1 pronunciation controls differ from the phoneme timeline",
                    )),
                }
            })
            .collect()
    }
}

fn phone_value(note: &NoteInput, name: &str, index: usize, default: f64) -> Result<f64> {
    let generated = note.extensions.get("systemAttributes");
    let values = note
        .attributes
        .get(name)
        .or_else(|| generated.and_then(|value| value.get(name)));
    let Some(values) = values else {
        return Ok(default);
    };
    let values = values
        .as_array()
        .ok_or_else(|| VoiceError::new(format!("Invalid SV1 {name} array")))?;
    let Some(value) = values.get(index).filter(|value| !value.is_null()) else {
        return Ok(default);
    };
    let value = value
        .as_f64()
        .filter(|value| (*value as f32).is_finite() && *value >= 0.0)
        .ok_or_else(|| VoiceError::new(format!("Invalid SV1 phoneme {name}")))?;
    if name == "alt" && (value.fract() != 0.0 || value > f64::from(i32::MAX)) {
        return Err(VoiceError::new(
            "SV1 alternate pronunciation must be a nonnegative integer",
        ));
    }
    Ok(value)
}

pub(super) fn validate_array(name: &str, value: &Value) -> bool {
    value.as_array().is_some_and(|values| {
        values.iter().all(|value| {
            value.is_null()
                || value.as_f64().is_some_and(|number| {
                    (number as f32).is_finite()
                        && number >= 0.0
                        && (name != "alt"
                            || (number.fract() == 0.0 && number <= f64::from(i32::MAX)))
                })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::Sv1Controls;

    #[test]
    fn f0_enhancements_combine_voice_group_and_note_deltas() {
        let controls = Sv1Controls {
            duration_scales: Vec::new(),
            phone_strengths: Vec::new(),
            phone_alternatives: Vec::new(),
            pitch_expression: vec![0.0, 0.2, -1.2],
            group_pitch_enhancement: None,
            pitch_enhancement_deltas: vec![0.0, -1.0, -0.35, 0.5],
            timbre_expression: Vec::new(),
            improvise: true,
        };
        assert_eq!(controls.f0_enhancements(1.0), vec![1.0, 0.0, 0.65, 1.0]);

        let mut with_group = controls;
        with_group.group_pitch_enhancement = Some(0.4);
        let actual = with_group.f0_enhancements(1.0);
        for (got, expected) in actual.into_iter().zip([0.4, 0.0, 0.05, 0.9]) {
            assert!((got - expected).abs() < 1e-6, "got {got}, expected {expected}");
        }
    }
}
