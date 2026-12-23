mod phonology;

use super::dictionary::{PhoneTable, Phones, unknown};
use crate::synthesis::voice::Result;
use std::path::Path;

pub(super) struct Korean {
    phones: PhoneTable,
    legacy: bool,
}

impl Korean {
    /// Look up a romanized syllable, working around missing bare `w`+vowel
    /// entries (와 → wa, 위 → wi) in SynthV 2's Korean dictionary. The
    /// corresponding `g`-onset syllables are present and contain the same
    /// glide (`gwa g w a`), so reuse their pronunciation without the onset.
    fn syllable_phones(&self, syllable: &str) -> Result<Phones> {
        match self.phones.get(syllable) {
            Ok(phones) => Ok(phones),
            Err(error) => {
                if syllable.starts_with('w')
                    && let Ok(donor) = self.phones.get(&format!("g{syllable}"))
                    && donor.first().is_some_and(|phone| phone == "g")
                {
                    return Ok(donor[1..].to_vec());
                }
                Err(error)
            }
        }
    }

    pub(super) fn contextual_word(text: &str) -> bool {
        phonology::syllables(text).is_some()
    }

    pub(super) fn resolve_group(&self, lyrics: &[&str]) -> Result<Vec<Vec<Phones>>> {
        let mut counts = Vec::with_capacity(lyrics.len());
        let mut joined = Vec::new();
        for text in lyrics {
            let syllables = phonology::syllables(text).ok_or_else(|| unknown(text))?;
            counts.push(syllables.len());
            joined.extend(syllables);
        }
        let romanized = phonology::rewrite(joined);
        let mut phones = romanized
            .iter()
            .map(|syllable| self.syllable_phones(syllable))
            .collect::<Result<Vec<_>>>()?;
        if !self.legacy
            && let Some(initial) = phones.first_mut().and_then(|phones| phones.first_mut())
            && let Some(replacement) = match initial.as_str() {
                "g" => Some("K"),
                "d" => Some("T"),
                "b" => Some("P"),
                "j" => Some("J"),
                _ => None,
            } {
                *initial = replacement.into();
            }
        let mut offset = 0;
        Ok(counts
            .into_iter()
            .map(|count| {
                let word = phones[offset..offset + count].to_vec();
                offset += count;
                word
            })
            .collect())
    }

    pub fn load(directory: &Path, legacy: bool) -> Result<Self> {
        Ok(Self {
            phones: PhoneTable::load(
                &directory.join(if legacy {
                    "korean-xsampa-dict.txt"
                } else {
                    "korean-dict.txt"
                }),
                false,
            )?,
            legacy,
        })
    }

    pub fn resolve(&self, lyrics: &str) -> Result<Vec<Phones>> {
        let mut output = Vec::new();
        for word in lyrics.split_whitespace() {
            let mut syllables = if word.is_ascii() {
                self.phones.segment(&word.to_lowercase())?
            } else {
                let parts = phonology::syllables(word).ok_or_else(|| unknown(word))?;
                let parts = phonology::rewrite(parts);
                parts
                    .into_iter()
                    .map(|part| self.syllable_phones(&part))
                    .collect::<Result<Vec<_>>>()?
            };
            // The dictionary distinguishes voiced onsets from unreleased codas;
            // a word-initial lax stop is the corresponding unvoiced onset.
            if !self.legacy
                && let Some(first) = syllables.first_mut().and_then(|s| s.first_mut())
            {
                let initial = match first.as_str() {
                    "g" => Some("K"),
                    "d" => Some("T"),
                    "b" => Some("P"),
                    "j" => Some("J"),
                    _ => None,
                };
                if let Some(value) = initial {
                    *first = value.into();
                }
            }
            output.extend(syllables);
        }
        if output.is_empty() {
            return Err(unknown(lyrics));
        }
        Ok(output)
    }
}
