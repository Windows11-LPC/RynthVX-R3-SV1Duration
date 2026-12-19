use super::{rhyme::Rhyme, syllable::Parts};
use crate::model::{VietnameseDialect, VietnameseTone};

const STOP_CODAS: [&str; 3] = ["-p", "-t", "-k"];
const GLOTTAL_CLOSURE: &str = "cl";
const BREATH: &str = "br";

/// Phonemes of one parsed syllable in the given dialect.
pub(super) fn phonemes(parts: &Parts, rhyme: &Rhyme, tone: VietnameseTone, dialect: VietnameseDialect) -> Vec<String> {
    let onset = match dialect {
        VietnameseDialect::Northern => parts.onset.northern,
        VietnameseDialect::Southern => parts.onset.southern,
    };
    let mut phones: Vec<String> = onset.iter().map(|&phone| phone.to_owned()).collect();
    // A vowel-initial syllable starts with a glottal stop, so the end of the
    // syllable before it ("đông anh") does not run into it.
    if phones.is_empty() {
        phones.push(GLOTTAL_CLOSURE.into());
    }
    // Southern "qu" is a plain /w/; every other medial follows its onset.
    if rhyme.medial && phones.last().is_none_or(|phone| phone != "w") {
        phones.push("w".into());
    }
    let mut nucleus: Vec<String> = rhyme.nucleus.iter().map(|&phone| phone.to_owned()).collect();
    let coda = match dialect {
        VietnameseDialect::Northern => northern_coda(parts.coda, &mut nucleus),
        VietnameseDialect::Southern => southern_coda(parts.coda, &mut nucleus),
    };
    if matches!(parts.coda, "ng" | "c")
        && let Some(vowel) = nucleus.last_mut().filter(|vowel| *vowel == "o")
    {
        *vowel = "U".into();
    }
    phones.extend(nucleus);
    phones.extend(coda.iter().map(|&phone| phone.to_owned()));
    phones.extend(rhyme.glide.map(str::to_owned));
    let checked = phones.last().is_some_and(|phone| STOP_CODAS.contains(&phone.as_str()));
    if dialect == VietnameseDialect::Northern && tone == VietnameseTone::Nang && !checked {
        phones.push(GLOTTAL_CLOSURE.into());
    }
    // Vietnamese final stops are unreleased, but on AI 2 voices unreleased t
    // and c sound alike. A light release after the closure keeps them apart
    // before a pause, a vowel or m; before other consonants the score drops
    // it, where it runs into the onset. Every release of p sounds like b and its closure
    // hums like m, so p ends in a short, quiet breath that silences it.
    if let Some(release) = phones.last().and_then(|phone| released(phone)) {
        phones.push(release.into());
    } else if phones.last().is_some_and(|phone| phone == "-p") {
        phones.push(BREATH.into());
    }
    phones
}

/// Whether the phonemes end in a released final t or c.
pub(super) fn stop_release(phonemes: &[String]) -> bool {
    phonemes.len() >= 2 && released(&phonemes[phonemes.len() - 2]) == phonemes.last().map(String::as_str)
}

fn released(coda: &str) -> Option<&'static str> {
    match coda {
        "-t" => Some("t"),
        "-k" => Some("k"),
        _ => None,
    }
}

/// Whether a syllable's short a (ă) or â is followed by a final that can be
/// held: m, n, ng or a glide. The â of "ươ" ends a long vowel and is excluded.
pub(super) fn short_vowel(phonemes: &[String]) -> bool {
    if phonemes.last().is_some_and(|phone| STOP_CODAS.contains(&phone.as_str())) {
        return false;
    }
    phonemes.windows(2).enumerate().any(|(index, pair)| {
        matches!(pair[0].as_str(), "a" | "@")
            && matches!(pair[1].as_str(), "-m" | "-n" | "-ng" | "-i" | "-u")
            && (index == 0 || !super::rhyme::is_nucleus(&phonemes[index - 1..=index]))
    })
}

/// Hà Nội: "anh" and "ach" are [ajŋ] and [ajk]; other finals are as spelled.
fn northern_coda(spelling: &str, nucleus: &mut [String]) -> &'static [&'static str] {
    let palatal = matches!(spelling, "nh" | "ch");
    if palatal && nucleus.last().is_some_and(|vowel| vowel == "aa") {
        if let Some(vowel) = nucleus.last_mut() {
            *vowel = "a".into();
        }
        return if spelling == "nh" { &["-i", "-ng"] } else { &["-i", "-k"] };
    }
    if spelling == "ng" && nucleus.last().is_some_and(|vowel| matches!(vowel.as_str(), "u" | "o" | "O")) {
        return &["-ng", "m"];
    }
    match spelling {
        "m" => &["-m"],
        "n" => &["-n"],
        "ng" | "nh" => &["-ng"],
        "p" => &["-p"],
        "t" => &["-t"],
        "c" | "ch" => &["-k"],
        _ => &[],
    }
}

/// Sài Gòn: "nh" and "ch" become n and t; final n and t are velar unless a
/// centralised i or ê keeps them alveolar.
fn southern_coda(spelling: &str, nucleus: &mut [String]) -> &'static [&'static str] {
    match spelling {
        "m" => &["-m"],
        "ng" => &["-ng"],
        "p" => &["-p"],
        "c" => &["-k"],
        "nh" | "ch" => {
            if !centralise(nucleus)
                && let Some(vowel) = nucleus.last_mut().filter(|vowel| *vowel == "aa")
            {
                *vowel = "a".into();
            }
            if spelling == "nh" { &["-n"] } else { &["-t"] }
        }
        "n" | "t" => match (spelling, centralise(nucleus)) {
            ("n", true) => &["-n"],
            ("n", false) => &["-ng"],
            (_, true) => &["-t"],
            (_, false) => &["-k"],
        },
        _ => &[],
    }
}

/// Southern i and ê before an alveolar final are [ɨ] and [ə]. Returns whether
/// the final vowel was one of them.
fn centralise(nucleus: &mut [String]) -> bool {
    let Some(vowel) = nucleus.last_mut() else {
        return false;
    };
    let central = match vowel.as_str() {
        "i" => "M",
        "e" => "@",
        _ => return false,
    };
    *vowel = central.into();
    true
}
