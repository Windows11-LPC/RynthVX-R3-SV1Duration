//! The Vietnamese tone each syllable of a note is sung with.
use crate::{
    model::{Language, SungTone, VIETNAMESE_TONE_INFLECTION_PROPERTY},
    synthesis::{plan::OwnerInput, voice::VoiceFamily},
};

/// Tone metadata follows its syllable through pronunciation and distribution.
pub(in crate::synthesis::score) fn sung(
    syllable: Option<super::Syllable>,
    language: Language,
    kind: u32,
    input: &OwnerInput,
    family: VoiceFamily,
) -> Option<SungTone> {
    let enabled = input
        .voice
        .voice_property(VIETNAMESE_TONE_INFLECTION_PROPERTY)
        .and_then(serde_json::Value::as_str)
        != Some("false");
    if !enabled || family != VoiceFamily::Sv2 || language != Language::Vietnamese || kind != 0 {
        return None;
    }
    syllable.map(|syllable| syllable.tone)
}
