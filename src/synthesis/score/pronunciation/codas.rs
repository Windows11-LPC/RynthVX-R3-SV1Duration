/// A Japanese coda becomes a standalone nucleus when a continuation note
/// needs the final syllable. Otherwise it stays attached to its vowel.
pub(super) fn allocate_tail(syllables: &mut Vec<Vec<super::Phone>>, continuations: usize) {
    if syllables.len() > continuations {
        return;
    }
    let Some(last) = syllables.last_mut().filter(|phones| phones.len() > 1) else {
        return;
    };
    // Phones chosen by an RNNI model keep their own syllable layout.
    let Some(nucleus) = last.last().and_then(|phone| match phone {
        super::Phone::Stock(token) => Some(token.as_str()),
        super::Phone::Selected(_) => None,
    }).and_then(|token| match token {
        "-i" => Some("i"),
        "-u" => Some("u"),
        "-N" => Some("N"),
        _ => None,
    }) else {
        return;
    };
    last.pop();
    syllables.push(vec![super::Phone::Stock(nucleus.to_owned())]);
}
