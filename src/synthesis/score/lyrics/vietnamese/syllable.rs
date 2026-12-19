/// A spelled syllable split into onset, vowel letters and final consonant.
pub(super) struct Parts<'a> {
    pub onset: &'static Onset,
    pub vowels: String,
    pub coda: &'a str,
}

/// An onset spelling and its phonemes in Northern and Southern speech.
pub(super) struct Onset {
    pub spelling: &'static str,
    pub northern: &'static [&'static str],
    pub southern: &'static [&'static str],
}

const fn onset(spelling: &'static str, northern: &'static [&'static str], southern: &'static [&'static str]) -> Onset {
    Onset { spelling, northern, southern }
}

const NO_ONSET: Onset = onset("", &[], &[]);

/// Longest spellings first, so that digraphs win over their first letter.
const ONSETS: [Onset; 27] = [
    onset("ngh", &["ng"], &["ng"]),
    onset("ng", &["ng"], &["ng"]),
    onset("nh", &["nh"], &["nh"]),
    onset("ch", &["c"], &["c"]),
    onset("tr", &["c"], &["tr"]),
    onset("th", &["th"], &["th"]),
    onset("ph", &["f"], &["f"]),
    onset("kh", &["k", "h"], &["k", "h"]),
    onset("gh", &["G"], &["G"]),
    onset("gi", &["z"], &["j"]),
    onset("qu", &["k", "w"], &["w"]),
    onset("b", &["b"], &["b"]),
    onset("c", &["k"], &["k"]),
    onset("d", &["z"], &["j"]),
    onset("đ", &["d"], &["d"]),
    onset("g", &["G"], &["G"]),
    onset("h", &["h"], &["h"]),
    onset("k", &["k"], &["k"]),
    onset("l", &["l"], &["l"]),
    onset("m", &["m"], &["m"]),
    onset("n", &["n"], &["n"]),
    onset("p", &["p"], &["p"]),
    onset("r", &["z"], &["zr"]),
    onset("s", &["s"], &["sr"]),
    onset("t", &["t"], &["t"]),
    onset("v", &["v"], &["j"]),
    onset("x", &["s"], &["s"]),
];
const CODAS: [&str; 8] = ["ng", "nh", "ch", "c", "m", "n", "p", "t"];
const VOWEL_LETTERS: &str = "aăâeêioôơuưy";

fn vowel(ch: char) -> bool {
    VOWEL_LETTERS.contains(ch)
}

pub(super) fn split(letters: &str) -> Result<Parts<'_>, String> {
    let onset = ONSETS.iter().find(|onset| letters.starts_with(onset.spelling)).unwrap_or(&NO_ONSET);
    let mut rest = letters[onset.spelling.len()..].to_owned();
    // "gi" spells /z/ and also the vowel /i/ when no other vowel follows it
    // (gì, gìn), and before ê it spells the /iə/ of giếng.
    if onset.spelling == "gi" && !rest.starts_with(|ch: char| vowel(ch) && ch != 'ê') {
        rest.insert(0, 'i');
    }
    let coda = CODAS.into_iter().find(|coda| rest.ends_with(coda) && rest.len() > coda.len()).unwrap_or("");
    let vowels = rest[..rest.len() - coda.len()].to_owned();
    if vowels.is_empty() || !vowels.chars().all(vowel) {
        return Err(format!("{letters} is not a Vietnamese syllable"));
    }
    let coda = &letters[letters.len() - coda.len()..];
    Ok(Parts { onset, vowels, coda })
}
