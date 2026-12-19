use crate::model::Language;

/// The voice phone that sings a Vietnamese phoneme, spelled for each phoneme
/// catalogue format: unified system symbols (`phoneme-table.tsv`) and the original
/// per-language phone tables (`<language>-<alphabet>-phones.txt`).
#[derive(Clone, Copy, Debug)]
pub struct PhoneSource {
    pub system: (Language, &'static str),
    pub original: (Language, &'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct VietnamesePhoneme {
    /// RynthVX system symbol, written in the phoneme field.
    pub symbol: &'static str,
    /// X-SAMPA spelling, written when the note uses X-SAMPA.
    pub xsampa: &'static str,
    pub category: &'static str,
    pub example: &'static str,
    pub source: PhoneSource,
    /// Optional source-language conditioning for a Vietnamese phone.
    pub accent: Option<Language>,
}

impl VietnamesePhoneme {
    const fn with_accent(self, language: Language) -> Self {
        Self { accent: Some(language), ..self }
    }
}

use Language::{Cantonese, English, Japanese, Korean, Mandarin, Spanish};

const fn phoneme(
    symbol: &'static str,
    xsampa: &'static str,
    category: &'static str,
    example: &'static str,
    system: (Language, &'static str),
    original: (Language, &'static str),
) -> VietnamesePhoneme {
    VietnamesePhoneme { symbol, xsampa, category, example, source: PhoneSource { system, original }, accent: None }
}

/// Every Vietnamese phoneme of both dialects. Each source is the closest phone
/// that the six shared base languages provide. Older voices merge
/// some sources (h and x, z and zr); the earlier, more frequent phoneme then
/// names the shared phone.
pub const VIETNAMESE_PHONEMES: [VietnamesePhoneme; 45] = [
    phoneme("b", "b_<", "stop", "ba", (Spanish, "b"), (Spanish, "b")),
    // Korean d keeps đ voiced after a vowel, where English d is heard as t and
    // Spanish d softens to [ð]; a glottal closure before it would make it sound like t.
    phoneme("d", "d_<", "stop", "đi", (Korean, "d"), (Korean, "d")).with_accent(Korean),
    phoneme("t", "t", "stop", "ta", (Cantonese, "d"), (Cantonese, "t")),
    phoneme("th", "t_h", "stop", "tha", (Cantonese, "t"), (Cantonese, "th")),
    phoneme("k", "k", "stop", "ca", (Cantonese, "g"), (Cantonese, "k")),
    phoneme("p", "p", "stop", "pin", (Cantonese, "b"), (Cantonese, "p")),
    phoneme("c", "c", "affricate", "cha", (Mandarin, "j"), (Mandarin, "ts\\")),
    phoneme("tr", "t`", "affricate", "tre", (Mandarin, "zh"), (Mandarin, "ts`")),
    phoneme("f", "f", "fricative", "pha", (Cantonese, "f"), (Cantonese, "f")),
    phoneme("v", "v", "fricative", "va", (English, "v"), (English, "v")).with_accent(English),
    phoneme("s", "s", "fricative", "xa", (Cantonese, "s"), (Cantonese, "s")),
    phoneme("sr", "s`", "fricative", "sa", (Mandarin, "sh"), (Mandarin, "s`")),
    phoneme("z", "z", "fricative", "da", (English, "z"), (English, "z")).with_accent(English),
    phoneme("zr", "z`", "fricative", "ra", (Mandarin, "r"), (Mandarin, "z`")),
    phoneme("h", "h", "fricative", "ha", (Cantonese, "h"), (Cantonese, "h")),
    phoneme("x", "x", "fricative", "kha", (Japanese, "hy"), (Japanese, "hy")),
    phoneme("G", "G", "fricative", "ga", (Spanish, "G"), (Spanish, "g")),
    phoneme("m", "m", "nasal", "ma", (Cantonese, "m"), (Cantonese, "m")),
    phoneme("n", "n", "nasal", "na", (Cantonese, "n"), (Cantonese, "n")),
    phoneme("nh", "J", "nasal", "nha", (Japanese, "ny"), (Japanese, "ny")).with_accent(Spanish),
    phoneme("ng", "N", "nasal", "nga", (Cantonese, "ng"), (Cantonese, "N")),
    phoneme("l", "l", "liquid", "la", (Cantonese, "l"), (Cantonese, "l")),
    phoneme("w", "w", "semivowel", "hoa", (Cantonese, "w"), (Cantonese, "w")),
    phoneme("j", "j", "semivowel", "da", (Cantonese, "j"), (Cantonese, "j")),
    phoneme("i", "i", "vowel", "đi", (Cantonese, "ii"), (Cantonese, "i")),
    // Vowels follow the Hanoi formants of Han (1966, ERIC ED082552), matched on
    // an AI 2 voice after t to the source phone and accent with the nearest
    // formants, except ă, ơ and ô, which were chosen by ear in sung lines.
    // Cantonese e is nearer for be, but leaves it too close to bê.
    phoneme("e", "e", "vowel", "bê", (Spanish, "e"), (Spanish, "e")).with_accent(Spanish),
    phoneme("E", "E", "vowel", "be", (English, "ae"), (English, "ae")),
    phoneme("aa", "a:", "vowel", "ba", (Cantonese, "aa"), (Cantonese, "a")),
    // Cantonese short a sounds like â ("tắt" as "tất"); ă sings the long a,
    // and the short-vowel timing keeps it short before a held final.
    phoneme("a", "a", "vowel", "băn", (Cantonese, "aa"), (Cantonese, "a")),
    phoneme("@", "@", "vowel", "cân", (English, "ah"), (English, "ah")).with_accent(English),
    // Korean eo is heard as o in "rơi".
    phoneme("7", "7:", "vowel", "bơ", (Mandarin, "e"), (Mandarin, "7")).with_accent(Mandarin),
    // English uh is as near but rounded; Japanese u keeps ư unrounded.
    phoneme("M", "1", "vowel", "tư", (Japanese, "u"), (Japanese, "u")).with_accent(Japanese),
    phoneme("u", "u", "vowel", "thu", (Cantonese, "uu"), (Cantonese, "u")),
    // Japanese o is heard as â in a short "rồi".
    phoneme("o", "o", "vowel", "cô", (Cantonese, "o"), (Cantonese, "o")),
    // ô before ng and c is short [ʊ]. The long o, and the [ʊ] of Cantonese
    // "dung" in its own accent, both make "đông" sound like "đong"; the same
    // phone in an English accent does not. English uh itself maps to u.
    phoneme("U", "U", "vowel", "ông", (Cantonese, "u"), (Cantonese, "U")).with_accent(English),
    phoneme("O", "O", "vowel", "co", (English, "ao"), (English, "ao")).with_accent(English),
    phoneme("ie", "i@", "diphthong", "tiên", (Mandarin, "ie"), (Mandarin, "ie")),
    // Cantonese final m is heard as n ("tim" as "tinh", "đêm" as "đên").
    phoneme("-m", ":m", "coda", "cam", (English, "m"), (English, "m")).with_accent(English),
    phoneme("-n", ":n", "coda", "can", (Cantonese, "-n"), (Cantonese, ":n")),
    phoneme("-ng", ":N", "coda", "cang", (Cantonese, "-ng"), (Cantonese, ":N")),
    phoneme("-p", "p_}", "coda", "cáp", (Cantonese, "-p"), (Cantonese, ":p_}")),
    phoneme("-t", "t_}", "coda", "cát", (Cantonese, "-t"), (Cantonese, ":t_}")),
    phoneme("-k", "k_}", "coda", "các", (Cantonese, "-k"), (Cantonese, ":k_}")),
    phoneme("-i", ":i", "coda", "cai", (Cantonese, "-i"), (Cantonese, ":i")),
    phoneme("-u", ":u", "coda", "cao", (Cantonese, "-u"), (Cantonese, ":u")),
];

pub fn vietnamese_phoneme(symbol: &str) -> Option<&'static VietnamesePhoneme> {
    VIETNAMESE_PHONEMES.iter().find(|phoneme| phoneme.symbol == symbol)
}
