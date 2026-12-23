use serde_json::Value;

use crate::{
    model::{Extra, Language, NoteMode, NotePerformance, database_language, pitch::PitchControl},
    synthesis::{
        plan::{NoteInput, OwnerInput},
        voice::{Result, VoiceError, VoiceFamily},
    },
};

pub(super) fn validate_owner(input: &OwnerInput, family: VoiceFamily) -> Result<()> {
    for (name, curve) in &input.automation {
        let parameter = crate::model::Parameter::ALL.into_iter().find(|p|p.key()==name);
        let neutral = parameter.as_ref().is_some_and(|p|curve.points.iter().all(|(_,value)|*value==p.default_value()));
        if curve.extra.keys().any(|key|key!="scriptData")
            || (!curve.points.is_empty() && !matches!(name.as_str(),"pitchDelta"|"vibratoEnv"|"mouthOpening"|"toneShift"|"loudness"|"tension"|"breathiness"|"voicing"|"gender"|"rapIntonation") && !name.starts_with("vocalMode_") && !neutral) {
            return unsupported(format!("automation {name}"));
        }
    }
    // Parameter slot 10 is stored for round-trip compatibility but not marshaled into synthesis.
    // The Rap Intonation lane uses per-note rIntonation/rTone instead.
    for control in &input.pitch_controls {
        if matches!(control, PitchControl::Point(_)) && family != VoiceFamily::Sv2 {
            return Err(VoiceError::new(
                "Pitch control points require second-generation voices; use freehand pitch for this voice.",
            ));
        }
        let extra = match control {
            PitchControl::Curve(curve) if curve.valid() => &curve.extra,
            PitchControl::Point(point) if point.valid() => &point.extra,
            PitchControl::Unsupported(_) => return unsupported("unknown pitch control"),
            _ => return Err(VoiceError::new("Invalid pitch control")),
        };
        if let Some(key) = extra.keys().find(|key| key.as_str() != "scriptData") {
            return unsupported(format!("pitch control option {key}"));
        }
    }
    for (key, value) in &input.group_options {
        if key != "vocalModes" || !empty_object(value) {
            return unsupported(format!("group option {key}"));
        }
    }
    for (label, values) in [
        ("instance", &input.voice.instance_options),
        ("track default", &input.voice.track_default_options),
    ] {
        for (key, value) in values {
            let supported = match key.as_str() {
                "rynthvExperiments" => true,
                "isInstrumental" => value.as_bool() == Some(false),
                "dictionary" | "advancedDictionary" => value.is_string(),
                "voicePresetName" => value.as_str() == Some(""),
                "voice" => {
                    validate_voice(value, label, family,
                        input.experiments.settings.active(input.experiments.settings.dds_controls),
                        input.experiments.settings.style_coefficient_range())?;
                    true
                }
                "takes" => {
                    super::retakes::validate_instance(value)?;
                    true
                }
                // R3 reads the active legacy pair through TakeSet::from_extra.
                "pitchTakes" | "timbreTakes"
                    if matches!(family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible) => true,
                "pitchTakes" | "timbreTakes" if family == VoiceFamily::Sv1 => {
                    super::retakes::legacy_active(value)?;
                    true
                }
                "pitchTakes" | "timbreTakes" => super::retakes::neutral_legacy(value),
                _ => false,
            };
            if !supported {
                return unsupported(format!("{label} option {key}"));
            }
        }
    }
    let dictionary = input
        .voice
        .instance_options
        .get("dictionary")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .or_else(|| {
            input
                .voice
                .track_default_options
                .get("dictionary")
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    if !dictionary.is_empty() && input.voice.dictionary.is_none() {
        return Err(VoiceError::new(format!(
            "Pronunciation dictionary not found in project: {dictionary}"
        )));
    }
    if let Some(key) = input.voice.track_options.keys().next() {
        return unsupported(format!("track option {key}"));
    }
    if let Some(key) = input.project_options.keys().next() {
        return unsupported(format!("project option {key}"));
    }
    if let Some(key) = input.output_options.keys().next() {
        return unsupported(format!("render option {key}"));
    }
    if !input.tempo.extensions.is_empty() || !input.tempo.event_extensions.is_empty() {
        return unsupported("additional tempo mapping options");
    }
    Ok(())
}

/// Removes the attributes and options of `note` that `family` cannot render, so one note
/// carrying edits for another voice (for example R3 phoneme timing after switching to R2)
/// fails alone instead of the whole group. Returns what was removed, for the note's error.
pub(super) fn strip_unsupported(note: &mut NoteInput, family: VoiceFamily) -> Result<Option<String>> {
    validate_performance(
        NotePerformance::from_parts(&note.musical_type, &note.attributes)
            .map_err(VoiceError::new)?,
        family,
    )?;
    let mut removed = Vec::new();
    note.attributes.retain(|key, value| {
        let supported = attribute_supported(key, value, family);
        if !supported { removed.push(format!("attribute {key}")); }
        supported
    });
    let mut failure = None;
    note.extensions.retain(|key, value| {
        let supported = extension_supported(key, value, family).unwrap_or_else(|error| {
            failure.get_or_insert(error.to_string());
            false
        });
        if !supported { removed.push(format!("option {key}")); }
        supported
    });
    if removed.is_empty() {
        return Ok(None);
    }
    let mut message = format!("Synthesis does not yet support note {} {}", note.id, removed.join(", "));
    if let Some(failure) = failure {
        message.push_str(&format!(" ({failure})"));
    }
    Ok(Some(message))
}

fn attribute_supported(key: &str, value: &Value, family: VoiceFamily) -> bool {
    match key {
        "muted" => value.is_boolean(),
        "evenSyllableDuration" => value.is_boolean(),
        "languageOverride" => value
            .as_str()
            .is_some_and(|id| id.is_empty() || Language::parse(id).is_some()),

        // SV2 projects store the per-note alphabet as `phonesetOverride`
        // (e.g. korean + xsampa), while RynthVX's own edits use `phoneset`.
        // Both describe the notation of the same phoneme text; treating the
        // SV2 spelling as unsupported produced a spurious note error ("!") on
        // every affected note even though its phonemes rendered correctly.
        "phoneset" | "phonesetOverride" | "advancedDictionary" => value.is_string(),
        "advancedDictionaryPronunciation" => value.is_object(),
        crate::model::VIETNAMESE_DIALECT_ATTRIBUTE => value
            .as_str()
            .is_some_and(|id| crate::model::VietnameseDialect::parse(id).is_some()),

        "expValueX" | "expValueY" | "dF0VbrMod" | "rTone" | "rIntonation" => true,
        "tF0Offset" | "tF0Left" | "tF0Right" | "dF0Left" | "dF0Right" if family == VoiceFamily::Sv1 && value.is_null() => true,
        "tF0Offset" | "tF0Left" | "tF0Right" | "dF0Left" | "dF0Right" =>
            value.as_f64().is_some_and(|v| (v as f32).is_finite()),
        "tF0VbrStart" | "tF0VbrLeft" | "tF0VbrRight" | "dF0Vbr" | "pF0Vbr" | "fF0Vbr" | "dF0Jitter"
            if family == VoiceFamily::Sv1 => value.is_null()
                || value.as_f64().is_some_and(|value| (value as f32).is_finite()),
        "dur" | "strength" | "alt" if matches!(family, VoiceFamily::Sv1 | VoiceFamily::R1Std) =>
            super::sv1::validate_array(key, value),
        "tNoteOffset" if matches!(family, VoiceFamily::Sv1 | VoiceFamily::R1Std) =>
            value.is_null() || value.as_f64().is_some_and(|v| (v as f32).is_finite()),
        // R3 imports strength as phoneme offsets in imported_expression;
        // manual vibrato and duration/alternate arrays remain R2 controls.
        "tF0VbrStart" | "tF0VbrLeft" | "tF0VbrRight" | "dF0Vbr" | "pF0Vbr" | "fF0Vbr" | "dF0Jitter"
        | "dur" | "leftOffset" | "strength" | "alt"
            if matches!(family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible) => true,
        "cTimeDispersion" | "cPhraseTailDispersion" | "cPitchDispersion" if family == VoiceFamily::Sv2 => true,
        "phonemes" if family == VoiceFamily::R1Std => value.as_array().is_some_and(|rows| {
            rows.iter().all(|r| {
                r.as_object().is_some_and(|v| {
                    v.iter().all(|(k, v)| match k.as_str() {
                        "leftOffset" | "strength" => {
                            v.is_null() || v.as_f64().is_some_and(|n| (n as f32).is_finite())
                        }
                        "alt" => {
                            v.is_null()
                                || v.as_i64().is_some_and(|n| (0..=i64::from(i32::MAX)).contains(&n))
                        }
                        _ => false,
                    })
                })
            })
        }),
        "phonemes" if family==VoiceFamily::Sv2=>value.as_array().is_some_and(|rows|rows.iter().all(|r|r.as_object().is_some_and(|v|v.iter().all(|(k,v)|matches!(k.as_str(),"leftOffset"|"activity"|"position"|"strength") || (k=="alt" && v.as_i64()==Some(0)))))),
        _ => false,
    }
}

fn extension_supported(key: &str, value: &Value, family: VoiceFamily) -> Result<bool> {
    Ok(match key {
        "accent" => matches!(value.as_str(), Some("" | "1" | "2" | "3" | "4" | "5")),
        "rynthvBlendWeights" => value.is_object(),
        "rynthvLegacyPhonemes" => value.is_string(),
        "detune" => value.as_f64().is_some_and(f64::is_finite),

        "instantMode" => value.is_boolean(),
        "systemAttributes" => value.is_object(),
        // The active legacy pair becomes modern Take 1 unless explicitly reset.
        "pitchTakes" | "timbreTakes"
            if matches!(family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible) => true,
        "pitchTakes" | "timbreTakes" if family == VoiceFamily::Sv1 => {
            super::retakes::legacy_active(value)?;
            true
        }
        "pitchTakes" | "timbreTakes" => super::retakes::neutral_legacy(value),
        "takes" => {
            super::retakes::validate(value, family)?;
            true
        }
        _ => false,
    })
}

pub(super) fn validate_performance(value: NotePerformance, family: VoiceFamily) -> Result<()> {
    value.validate().map_err(VoiceError::new)?;
    if family == VoiceFamily::Sv1 && (value.expression_x != 0.0 || value.expression_y != 0.0) {
        return Err(VoiceError::new("Native first-generation voices do not support two-dimensional expression."));
    }
    if family.is_standard() && value.mode == NoteMode::Rap {
        return Err(VoiceError::new("R1 voices do not support rap synthesis yet."));
    }
    Ok(())
}

pub(super) fn language(input: &OwnerInput, default: Language) -> Result<Language> {
    let mut selected = default;
    for database in [&input.voice.track_default_database, &input.voice.database] {
        selected = database_language(database, selected).map_err(VoiceError::new)?;
        validate_phone_set(database.get("phonesetOverride"), selected)?;
    }
    Ok(selected)
}

pub(super) fn note_language(note: &NoteInput, inherited: Language) -> Result<Language> {
    let language = match note.attributes.get("languageOverride") {
        None => inherited,
        Some(Value::String(id)) if id.is_empty() => inherited,
        Some(Value::String(id)) => Language::parse(id)
            .ok_or_else(|| VoiceError::new(format!("Invalid language on note {}: {id}", note.id)))?,
        Some(_) => return unsupported(format!("note {} non-string language override", note.id)),
    };
    validate_phone_set(note.attributes.get("phoneset"), language)?;
    Ok(language)
}

fn validate_phone_set(value: Option<&Value>, language: Language) -> Result<()> {
    match value {
        None => Ok(()),
        Some(Value::String(id)) if id.is_empty() || id == "system" || id == "xsampa" || id == language.phoneme_alphabet() => Ok(()),
        Some(value) => Err(VoiceError::new(format!(
            "{} requires phoneme set {}, but the current value is {value}",
            language.label(),
            language.phoneme_alphabet()
        ))),
    }
}

pub(super) fn muted(attributes: &Extra) -> Result<bool> {
    match attributes.get("muted") {
        None => Ok(false),
        Some(Value::Bool(muted)) => Ok(*muted),
        _ => unsupported("non-boolean note mute"),
    }
}

fn validate_voice(
    value: &Value,
    scope: &str,
    family: VoiceFamily,
    dds: bool,
    style_range: Option<(f32, f32)>,
) -> Result<()> {
    let Some(object) = value.as_object() else {
        return unsupported(format!("{scope} non-object voice"));
    };
    if family == VoiceFamily::Sv2 {
        crate::synthesis::unison::UnisonSettings::from_voice(Some(value))?;
    }
    for (key, value) in object {
        if super::voice_options::inactive(key, family) {
            continue;
        }
        let supported = match key.as_str() {

            "paramLoudness" if matches!(family, VoiceFamily::Sv1 | VoiceFamily::Sv2 | VoiceFamily::R1Std) || dds => value.as_f64()
                .is_some_and(|v| v.is_finite() && (-24.0..=24.0).contains(&v)),
            "paramToneShift" if matches!(family, VoiceFamily::Sv1 | VoiceFamily::Sv2) || dds => value.as_f64()
                .is_some_and(|v|v.is_finite()&&v.abs()<=800.0),
            "paramTension"|"paramBreathiness"|"paramGender" if matches!(family, VoiceFamily::Sv1 | VoiceFamily::Sv2 | VoiceFamily::R1Std) || dds => value.as_f64()
                .is_some_and(|v|v.is_finite()&&(-2.0..=2.0).contains(&v)),
            "transposeCents" | "transposeSemitones" => value.as_f64()
                .is_some_and(|v|v.is_finite() && v.abs()<=1_000_000.0),
            "consonantStrength"|"consonantDuration" if family==VoiceFamily::Sv2 => value.as_f64()
                .is_some_and(|v|v.is_finite() && (-1.0..=1.0).contains(&v)),
            "relaxedPronunciation" | "europeanPronunciation" if matches!(family, VoiceFamily::Sv1 | VoiceFamily::Sv2 | VoiceFamily::R1Std) =>
                matches!(value.as_str(), Some("default" | "true" | "false")),
            crate::model::VIETNAMESE_TONE_INFLECTION_PROPERTY if family == VoiceFamily::Sv2 =>
                matches!(value.as_str(), Some("default" | "true" | "false")),
            crate::synthesis::sv1_defaults::IMPROVISE_KEY if family == VoiceFamily::Sv1 =>
                matches!(value.as_str(), Some("default" | "true" | "false")),
            "paramLoudness" | "paramTension" | "paramBreathiness" | "paramGender"
            | "paramToneShift" => {
                value.as_f64() == Some(0.0)
            }
            "vocalModeInherited" => value.is_boolean(),
            "tF0Offset" | "tF0Left" | "tF0Right" | "dF0Left" | "dF0Right"
            | "tF0VbrStart" | "tF0VbrLeft" | "tF0VbrRight" | "dF0Vbr" | "fF0Vbr" | "pF0Vbr" | "dF0Jitter"
                if family == VoiceFamily::Sv1 => value.is_null()
                    || value.as_f64().is_some_and(|value| (value as f32).is_finite()),
            "dF0VbrMod" if family == VoiceFamily::Sv1 => value.is_null()
                || value.as_f64().is_some_and(|value| crate::synthesis::sv1_defaults::VIBRATO_MODULATION.contains(value)),
            // R3 keeps R2 note defaults in the project but does not render them,
            // matching its handling of the per-note R2 pitch controls.
            "tF0Offset" | "tF0Left" | "tF0Right" | "dF0Left" | "dF0Right"
            | "tF0VbrStart" | "tF0VbrLeft" | "tF0VbrRight" | "dF0Vbr" | "fF0Vbr" | "pF0Vbr" | "dF0Jitter" | "dF0VbrMod"
                if matches!(family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible) => true,
            crate::synthesis::sv1_defaults::IMPROVISE_KEY
                if matches!(family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible) =>
                matches!(value.as_str(), Some("default" | "true" | "false")),
            // UI preset label string (e.g. "Customized"); the weights live in vocalModeParams.
            "vocalModePreset" => value.is_string(),
            "vocalModeParams" if matches!(family,VoiceFamily::Sv1|VoiceFamily::Sv2|VoiceFamily::Sv2Compatible) => {
                let controls: crate::model::PublicModeMap = serde_json::from_value(value.clone())
                    .map_err(|error| VoiceError::new(format!("Invalid {scope} vocal modes: {error}")))?;
                crate::synthesis::vocal_modes::validate_range(&controls, style_range)?;
                true
            }
            "vocalModeParams" => empty_object(value),
            "choirNumStems"|"choirPartName"|"choirSeatingSeed"|"choirSeatingFullSize"
            |"choirSeatingCenterIndex"|"choirSeatingSeparation" => {
                true
            },
            _ => false,
        };
        if !supported {
            return unsupported(format!("{scope} voice.{key} = {value}"));
        }
    }
    Ok(())
}

fn empty_object(value: &Value) -> bool {
    value.as_object().is_some_and(|object| object.is_empty())
}

fn unsupported<T>(feature: impl std::fmt::Display) -> Result<T> {
    Err(VoiceError::new(format!(
        "Synthesis does not yet support {feature}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sv1_allows_rap_mode_and_still_rejects_expression_xy() {
        let rap = NotePerformance {
            mode: NoteMode::Rap,
            ..Default::default()
        };
        assert!(validate_performance(rap, VoiceFamily::Sv1).is_ok());
        assert!(validate_performance(rap, VoiceFamily::Sv2).is_ok());
        assert!(validate_performance(rap, VoiceFamily::R1Std).is_err());

        let xy = NotePerformance {
            expression_x: 0.25,
            ..Default::default()
        };
        assert!(validate_performance(xy, VoiceFamily::Sv1).is_err());
    }

    #[test]
    fn r1_std_accepts_sv1_phoneme_controls_offsets_and_voice_options() {
        let nums = serde_json::json!([1.2, null, 0.8]);
        assert!(attribute_supported("dur", &nums, VoiceFamily::R1Std));
        assert!(attribute_supported("strength", &nums, VoiceFamily::R1Std));
        assert!(attribute_supported("alt", &serde_json::json!([0, 2, 1]), VoiceFamily::R1Std));
        assert!(!attribute_supported("alt", &serde_json::json!([-1]), VoiceFamily::R1Std));
        assert!(attribute_supported("tNoteOffset", &serde_json::json!(-0.05), VoiceFamily::R1Std));
        assert!(attribute_supported(
            "phonemes",
            &serde_json::json!([{"leftOffset": -0.02, "strength": 0.4, "alt": 2}]),
            VoiceFamily::R1Std,
        ));
        assert!(!attribute_supported(
            "phonemes",
            &serde_json::json!([{"activity": 0.5}]),
            VoiceFamily::R1Std,
        ));
        let voice = serde_json::json!({
            "relaxedPronunciation": "false",
            "europeanPronunciation": "true",
            "paramLoudness": 3.0,
            "paramTension": 0.5,
        });
        assert!(validate_voice(&voice, "voice", VoiceFamily::R1Std, false, None).is_ok());
        let bad_tone = serde_json::json!({"paramToneShift": 100.0});
        assert!(validate_voice(&bad_tone, "voice", VoiceFamily::R1Std, false, None).is_err());
    }

    #[test]
    fn sv2_phoneset_override_is_a_supported_note_attribute() {
        let value = serde_json::json!("xsampa");
        for family in [VoiceFamily::Sv2, VoiceFamily::Sv1] {
            assert!(attribute_supported("phonesetOverride", &value, family));
            assert!(attribute_supported("phoneset", &value, family));
            assert!(!attribute_supported("phonesetOverride", &serde_json::json!(4), family));
        }
    }
}
