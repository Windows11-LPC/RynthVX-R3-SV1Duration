use std::collections::HashMap;

/// A standalone nucleus remains a syllable. After another nucleus, the
/// installed Japanese coda spelling belongs to that preceding syllable.
pub(super) fn attach_codas(
    syllables: Vec<Vec<String>>,
    codas: &HashMap<String, String>,
) -> Vec<Vec<String>> {
    let mut output: Vec<Vec<String>> = Vec::with_capacity(syllables.len());
    for syllable in syllables {
        if let [nucleus] = syllable.as_slice()
            && let Some(coda) = codas.get(nucleus)
            && let Some(previous) = output.last_mut()
            && previous
                .last()
                .is_some_and(|phone| matches!(phone.as_str(), "a" | "i" | "u" | "e" | "o" | "N"))
        {
            previous.push(coda.clone());
            continue;
        }
        output.push(syllable);
    }
    output
}
