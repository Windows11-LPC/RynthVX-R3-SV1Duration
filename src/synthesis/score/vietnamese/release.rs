//! The light release after a final t or c runs into a consonant that follows
//! it: "mệt nhoài" sounds like "mệt twy" and "tít và" like "tít về". Before a
//! consonant the closure alone is enough, so the release is dropped. Before m
//! ("chút mưa") it stays.
use super::super::ScoreNote;
use crate::synthesis::voice::{PreparedTree, Result};

/// Onsets the release is kept before: m, and the glottal closure that starts a
/// vowel-initial syllable.
const KEPT_BEFORE: [&str; 2] = ["m", "cl"];

pub(in crate::synthesis::score) fn drop(notes: &mut [ScoreNote], tree: &PreparedTree) -> Result<()> {
    for index in 1..notes.len() {
        let next = &notes[index];
        if !notes[index - 1].stop_release || next.kind != 0 || next.leading_gap_seconds > 0.0 {
            continue;
        }
        let Some(onset) = next.phones.first() else { continue };
        if KEPT_BEFORE.contains(&onset.token.as_str()) {
            continue;
        }
        let class = tree.resolve_phone_alphabet(&onset.language, &onset.token, onset.xsampa)?.source_class;
        if matches!(class, Some("vowel" | "diphthong" | "silence")) {
            continue;
        }
        let previous = &mut notes[index - 1];
        previous.phones.pop();
        previous.stop_release = false;
    }
    Ok(())
}
