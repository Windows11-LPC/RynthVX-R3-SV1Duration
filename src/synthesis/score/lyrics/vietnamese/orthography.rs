use crate::model::VietnameseTone::{self, Hoi, Huyen, Nang, Nga, Ngang, Sac};

/// A syllable's letters with the tone mark removed. Vowel letters keep their
/// quality marks (ă â ê ô ơ ư), and đ stays distinct from d.
pub(super) struct Spelling {
    pub letters: String,
    pub tone: VietnameseTone,
}

/// Precomposed vowels, one row per vowel letter, in `TONE_ORDER`.
const TONED_VOWELS: [&str; 12] = [
    "aàáảãạ", "ăằắẳẵặ", "âầấẩẫậ", "eèéẻẽẹ", "êềếểễệ", "iìíỉĩị",
    "oòóỏõọ", "ôồốổỗộ", "ơờớởỡợ", "uùúủũụ", "ưừứửữự", "yỳýỷỹỵ",
];
const TONE_ORDER: [VietnameseTone; 6] = [Ngang, Huyen, Sac, Hoi, Nga, Nang];

const COMBINING_GRAVE: char = '\u{300}';
const COMBINING_ACUTE: char = '\u{301}';
const COMBINING_TILDE: char = '\u{303}';
const COMBINING_HOOK: char = '\u{309}';
const COMBINING_DOT_BELOW: char = '\u{323}';
const COMBINING_CIRCUMFLEX: char = '\u{302}';
const COMBINING_BREVE: char = '\u{306}';
const COMBINING_HORN: char = '\u{31b}';

/// Splits one syllable, in composed or decomposed Unicode, into its letters
/// and tone.
pub(super) fn decompose(syllable: &str) -> Result<Spelling, String> {
    let mut letters = String::with_capacity(syllable.len());
    let mut tone = Ngang;
    let mut set_tone = |marked: VietnameseTone| {
        if marked == Ngang {
            return Ok(());
        }
        if tone != Ngang {
            return Err(format!("{syllable} has more than one tone mark"));
        }
        tone = marked;
        Ok(())
    };
    for ch in syllable.chars().flat_map(char::to_lowercase) {
        if let Some(marked) = combining_tone(ch) {
            set_tone(marked)?;
        } else if matches!(ch, COMBINING_CIRCUMFLEX | COMBINING_BREVE | COMBINING_HORN) {
            let base = letters.pop().ok_or_else(|| format!("{syllable} starts with a combining mark"))?;
            letters.push(modified_vowel(base, ch).ok_or_else(|| format!("{syllable} has an invalid vowel mark"))?);
        } else if let Some((row, column)) = toned_vowel(ch) {
            letters.extend(TONED_VOWELS[row].chars().next());
            set_tone(TONE_ORDER[column])?;
        } else if ch == 'đ' || ch.is_ascii_lowercase() {
            letters.push(ch);
        } else {
            return Err(format!("{syllable} contains a character outside Vietnamese spelling: {ch}"));
        }
    }
    Ok(Spelling { letters, tone })
}

fn combining_tone(ch: char) -> Option<VietnameseTone> {
    match ch {
        COMBINING_GRAVE => Some(Huyen),
        COMBINING_ACUTE => Some(Sac),
        COMBINING_HOOK => Some(Hoi),
        COMBINING_TILDE => Some(Nga),
        COMBINING_DOT_BELOW => Some(Nang),
        _ => None,
    }
}

/// Row and tone column of a precomposed vowel. Plain vowels sit in column 0.
fn toned_vowel(ch: char) -> Option<(usize, usize)> {
    TONED_VOWELS.iter().enumerate().find_map(|(row, forms)| {
        forms.chars().position(|form| form == ch).map(|column| (row, column))
    })
}

fn modified_vowel(base: char, mark: char) -> Option<char> {
    match (base, mark) {
        ('a', COMBINING_CIRCUMFLEX) => Some('â'),
        ('a', COMBINING_BREVE) => Some('ă'),
        ('e', COMBINING_CIRCUMFLEX) => Some('ê'),
        ('o', COMBINING_CIRCUMFLEX) => Some('ô'),
        ('o', COMBINING_HORN) => Some('ơ'),
        ('u', COMBINING_HORN) => Some('ư'),
        _ => None,
    }
}
