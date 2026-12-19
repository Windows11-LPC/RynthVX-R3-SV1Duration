use crate::{model::Language, synthesis::plan::NoteInput};

/// Whether each syllable of a note sings a short ă or â before m, n, ng or a
/// glide. Notes with entered phonemes keep the duration model's timing.
pub(in crate::synthesis::score) fn vowel(
    note: &NoteInput,
    language: Language,
    kind: u32,
    syllable: Option<super::Syllable>,
) -> bool {
    if language != Language::Vietnamese || kind != 0 || !note.phonemes.trim().is_empty() {
        return false;
    }
    syllable.is_some_and(|syllable| syllable.short_vowel)
}
