use super::{LyricFrontend, ScorePhone};
use crate::{model::Language, synthesis::voice::{PreparedTree, Result}};

pub(super) fn materialize(
    syllables: Vec<Vec<super::pronunciation::Phone>>, language: Language, frontend: &LyricFrontend,
    tree: &PreparedTree, xsampa: bool, partition: bool,
) -> Result<Vec<Vec<ScorePhone>>> {
    let mut output = Vec::new();
    for syllable in syllables {
        let mut changed = false;
        let mut phones = Vec::with_capacity(syllable.len());
        for phone in syllable {
            let token = match phone {
                super::pronunciation::Phone::Stock(token)=>token,
                super::pronunciation::Phone::Selected(phone)=>{phones.push(*phone);continue;}
            };
            let missing = !frontend.converting() && frontend.resolve_token(language, &token,tree)?.used_silence_fallback
                && frontend.unmapped_phone_class(language, &token)?.is_some();
            changed |= missing;
            let display=if missing {token.clone()}else{frontend.display_token(language,&token,xsampa,tree)?};
            // A Vietnamese phone may sing with another language's accent.
            let accented = (language == Language::Vietnamese)
                .then(|| super::lyrics::vietnamese::model_phone(&token)).flatten();
            let (phone_language, global) = match accented {
                Some((accent, symbol)) => (accent, Some(symbol)),
                None => (language.model_language(), token.strip_prefix("xsampa:")),
            };
            // Noise identity follows pronunciation, not the selected UI alphabet.
            let seed = if missing { token.clone() }
                else if let Some(symbol) = global { format!("xsampa:{symbol}") }
                else { frontend.display_token(language, &token, false, tree)? };
            let stored=global.unwrap_or(&token);
            phones.push(ScorePhone {
                dictionary: None,
                separator:false,
                xsampa:global.is_some(),
                language: phone_language.id().to_owned(),
                token: if missing { "sil".into() } else { stored.to_owned() },
                display_token: (missing || display!=stored).then_some(display),
                vocoder_token: (!missing && seed!=stored).then_some(seed),
                onset_offset_seconds: None,
            });
        }
        // Vietnamese spelling gives one syllable per written syllable; its
        // second vowels and codas belong to that syllable.
        if !partition || language == Language::Vietnamese {
            output.push(phones);
            continue;
        }

        // Divide a note evenly between its nuclei when evenSyllableDuration
        // is on. Codas (-i, -u, -N) are nuclei too: "na-i" over 433 frames is
        // allocated 217/216, not left to the duration model.
        let mut nuclei = Vec::new();
        for (i, phone) in phones.iter().enumerate() {
            let resolved = tree.resolve_phone_alphabet(&phone.language, &phone.token,phone.xsampa)?;
            let silent = changed && (matches!(phone.token.as_str(), "sil" | "pau")
                || matches!(resolved.source_class, Some("silence" | "breath")));
            // Raw lexicon codas carry no class until phone conversion.
            let coda = matches!(
                crate::synthesis::voice::model_phone_symbol(&phone.token).unwrap_or(&phone.token),
                "-i" | "-u" | "-N"
            );
            if silent || coda || matches!(resolved.source_class, Some("vowel" | "diphthong" | "coda")) {
                nuclei.push(i);
            }
        }
        let mut rest = phones;
        let mut consumed = 0;
        for nucleus in nuclei.iter().take(nuclei.len().saturating_sub(1)) {
            let tail = rest.split_off(nucleus + 1 - consumed);
            output.push(rest);
            rest = tail;
            consumed = nucleus + 1;
        }
        output.push(rest);
    }
    Ok(output)
}
