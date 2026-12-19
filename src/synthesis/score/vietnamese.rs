//! Vietnamese syllables in the score: their sung tones and the timing of
//! short vowels.
mod borrow;
mod short;
mod kh;
mod coda;
mod release;
mod onset;
mod syllables;
mod timing;
mod tones;

pub(super) use short::vowel as short_vowel;
pub(super) use syllables::{Syllable, metadata};
pub(super) use coda::quiet_breaths;
pub(super) use release::drop as drop_stop_releases;
pub(crate) use timing::apply as apply_timing;
pub(super) use tones::sung as sung_tone;

pub(crate) fn cache_revision(input: &crate::synthesis::plan::OwnerInput) -> Option<u8> {
    let vietnamese = |value: Option<&serde_json::Value>| {
        value.and_then(serde_json::Value::as_str).and_then(crate::model::Language::parse)
            == Some(crate::model::Language::Vietnamese)
    };
    let selected = vietnamese(input.voice.database.get("languageOverride"))
        || vietnamese(input.voice.track_default_database.get("languageOverride"))
        || input.notes.iter().any(|note| vietnamese(note.attributes.get("languageOverride")));
    selected.then_some(7)
}
