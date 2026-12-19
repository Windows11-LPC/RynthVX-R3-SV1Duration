use std::{collections::HashMap, fs, path::Path};

use crate::synthesis::voice::{Result, VoiceError};

mod pinyin;

#[derive(Debug)]
pub struct MandarinLexicon {
    pinyin: pinyin::Pinyin,
    words: HashMap<String, Vec<Vec<String>>>,
    longest_word: usize,
}

impl MandarinLexicon {
    pub fn load(directory: impl AsRef<Path>, legacy:bool) -> Result<Self> {
        let directory = directory.as_ref();
        let pinyin = pinyin::Pinyin::load(&directory.join(if legacy {"mandarin-xsampa-dict.txt"}else{"mandarin-dict.txt"}))?;
        let word_path = directory.join("cedict.txt");
        let mut words: HashMap<String, Vec<Vec<String>>> = HashMap::new();
        let mut longest_word = 0;
        for (index, line) in fs::read_to_string(&word_path)?.lines().enumerate() {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((spellings, pronunciation)) = line.split_once('[') else {
                return Err(malformed_word(&word_path, index));
            };
            let Some(pronunciation) = pronunciation.strip_suffix(']') else {
                return Err(malformed_word(&word_path, index));
            };
            let spellings: Vec<_> = spellings.split_whitespace().collect();
            let pronunciation: Vec<_> = pronunciation
                .split_whitespace()
                .map(|syllable| syllable.to_lowercase().replace("u:", "v").replace('ü', "v"))
                .collect();
            if spellings.len() != 2 || pronunciation.is_empty() {
                return Err(malformed_word(&word_path, index));
            }
            for spelling in spellings {
                longest_word = longest_word.max(spelling.chars().count());
                let alternatives = words.entry(spelling.to_owned()).or_default();
                if !alternatives.contains(&pronunciation) {
                    alternatives.push(pronunciation.clone());
                }
            }
        }
        if words.is_empty() {
            return Err(VoiceError::new("Mandarin word dictionary is empty"));
        }
        Ok(Self {
            pinyin,
            words,
            longest_word,
        })
    }

    pub fn resolve(&self, lyrics: &str) -> Result<Vec<Vec<String>>> {
        let lyrics = lyrics.trim();
        if lyrics.is_empty() {
            return Err(VoiceError::new(
                "Empty Mandarin lyrics require explicit phonemes",
            ));
        }
        if self.words.contains_key(lyrics) {
            return self.resolve_word(lyrics);
        }
        let mut result = Vec::new();
        for token in lyrics.split(|ch: char| ch.is_whitespace() || ch == '\'' || ch == '’') {
            if token.is_empty() {
                continue;
            }
            if self.words.contains_key(token) {
                result.extend(self.resolve_word(token)?);
            } else if token.chars().any(is_han) {
                result.extend(self.resolve_phrase(token)?);
            } else {
                result.extend(self.pinyin.resolve(token)?);
            }
        }
        if result.is_empty() {
            return Err(VoiceError::new("Mandarin lyrics contain no syllables"));
        }
        Ok(result)
    }

    pub(in crate::synthesis::score) fn longest_word_chars(&self) -> usize {
        self.longest_word
    }

    pub(in crate::synthesis::score) fn word_alternatives(
        &self,
        word: &str,
    ) -> Result<Option<Vec<Vec<Vec<String>>>>> {
        let Some(alternatives) = self.words.get(word) else {
            return Ok(None);
        };
        let mut parsed = Vec::with_capacity(alternatives.len());
        for alternative in alternatives {
            if let Ok(phones) = alternative
                .iter()
                .map(|syllable| self.pinyin.syllable(syllable))
                .collect::<Result<Vec<_>>>()
                && !phones.is_empty()
                && phones.iter().all(|s| !s.is_empty())
            {
                parsed.push(phones);
            }
        }
        Ok((!parsed.is_empty()).then_some(parsed))
    }

    fn resolve_word(&self, word: &str) -> Result<Vec<Vec<String>>> {
        let alternatives = self.words.get(word).ok_or_else(|| unknown(word))?;
        for alternative in alternatives {
            let phones = alternative
                .iter()
                .map(|syllable| self.pinyin.syllable(syllable))
                .collect::<Result<Vec<_>>>()?;
            if !phones.is_empty() {
                return Ok(phones);
            }
        }
        Err(unknown(word))
    }

    fn resolve_phrase(&self, phrase: &str) -> Result<Vec<Vec<String>>> {
        let mut boundaries: Vec<_> = phrase.char_indices().map(|(index, _)| index).collect();
        boundaries.push(phrase.len());
        let mut start = 0;
        let mut result = Vec::new();
        while start + 1 < boundaries.len() {
            let last = (start + self.longest_word).min(boundaries.len() - 1);
            let matched = ((start + 1)..=last).rev().find(|&end| {
                self.words
                    .contains_key(&phrase[boundaries[start]..boundaries[end]])
            });
            let Some(end) = matched else {
                return Err(unknown(&phrase[boundaries[start]..]));
            };
            result.extend(self.resolve_word(&phrase[boundaries[start]..boundaries[end]])?);
            start = end;
        }
        Ok(result)
    }
}

fn malformed_word(path: &Path, zero_based_line: usize) -> VoiceError {
    VoiceError::new(format!(
        "{}:{}: expected traditional simplified [pinyin syllables]",
        path.display(),
        zero_based_line + 1
    ))
}

fn unknown(text: &str) -> VoiceError {
    VoiceError::new(format!(
        "No installed Mandarin pronunciation for {text:?}; provide explicit phonemes or spaced pinyin"
    ))
}

pub(in crate::synthesis::score) fn is_han(ch: char) -> bool {
    matches!(ch, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

#[cfg(test)]
mod tests {
    use super::MandarinLexicon;
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};

    #[test]
    fn mandarin_polyphonic_hanzi_uses_first_cedict_reading() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("rynthvx-mandarin-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("mandarin-dict.txt"),
            "he x 7\nzhong ts\\` u N\nchong ts\\`h u N\nqing tsh i N\n",
        )
        .unwrap();
        fs::write(
            dir.join("cedict.txt"),
            "和 和 [he2]\n和 和 [he4]\n重 重 [zhong4]\n重 重 [chong2]\n重慶 重庆 [chong2 qing4]\n",
        )
        .unwrap();
        let lex = MandarinLexicon::load(&dir, false).unwrap();
        assert_eq!(lex.resolve("和").unwrap(), vec![vec!["x", "7"]]);
        assert_eq!(lex.resolve("重").unwrap(), vec![vec!["ts\\`", "u", "N"]]);
        assert_eq!(lex.resolve("重庆").unwrap(), vec![vec!["ts\\`h", "u", "N"], vec!["tsh", "i", "N"]]);
        let alts = lex.word_alternatives("重庆").unwrap().unwrap();
        assert_eq!(alts[0], vec![vec!["ts\\`h", "u", "N"], vec!["tsh", "i", "N"]]);
        assert_eq!(lex.longest_word_chars(), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
