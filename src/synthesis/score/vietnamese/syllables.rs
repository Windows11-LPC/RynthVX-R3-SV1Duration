use crate::{
    model::{Language, SungTone, VietnameseDialect},
    synthesis::plan::NoteInput,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::synthesis::score) struct Syllable {
    pub tone: SungTone,
    pub short_vowel: bool,
    pub kh_onset: bool,
    pub stop_release: bool,
    pub glottal_onset: bool,
    pub v_onset: bool,
    pub rounded_medial: bool,
    pub breathed_p: bool,
}

pub(in crate::synthesis::score) fn metadata(
    note: &NoteInput,
    language: Language,
    parts: usize,
) -> Vec<Option<Syllable>> {
    if language != Language::Vietnamese {
        return Vec::new();
    }
    let dialect = VietnameseDialect::of(&note.attributes);
    let Some(tones) = super::super::lyrics::vietnamese::tones(&note.lyrics) else {
        return Vec::new();
    };
    let Some(short) = super::super::lyrics::vietnamese::short_vowels(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(kh) = super::super::lyrics::vietnamese::kh_onsets(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(release) = super::super::lyrics::vietnamese::stop_releases(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(glottal) = super::super::lyrics::vietnamese::glottal_onsets(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(v) = super::super::lyrics::vietnamese::v_onsets(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(rounded) = super::super::lyrics::vietnamese::rounded_medials(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(breathed) = super::super::lyrics::vietnamese::breathed_ps(&note.lyrics, dialect) else {
        return Vec::new();
    };
    if [short.len(), kh.len(), release.len(), glottal.len(), v.len(), rounded.len(), breathed.len(), tones.len()].iter().any(|&len| len != parts) {
        return Vec::new();
    }
    tones
        .into_iter()
        .zip(short)
        .zip(kh)
        .zip(release)
        .zip(glottal)
        .zip(v)
        .zip(rounded)
        .zip(breathed)
        .map(|(((((((tone, short_vowel), kh_onset), stop_release), glottal_onset), v_onset), rounded_medial), breathed_p)| {
            Some(Syllable {
                tone: SungTone { tone, dialect },
                short_vowel,
                kh_onset,
                stop_release,
                glottal_onset,
                v_onset,
                rounded_medial,
                breathed_p,
            })
        })
        .collect()
}
