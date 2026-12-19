use super::dictionary::{PhoneTable, Phones, WordReadings, read, unknown};
use crate::synthesis::{japanese_kanji::KanjiJsm, voice::{Result, VoiceError}};
use std::{collections::HashMap, path::Path};

mod syllables;

pub(super) struct Japanese {
    phones: PhoneTable,
    kana: HashMap<char, String>,
    words: WordReadings,
    kanji: Option<KanjiJsm>,
    codas: HashMap<String, String>,
    fricatives: std::collections::HashSet<String>,
}

impl Japanese {
    pub(super) fn load(directory: &Path, catalog:&crate::model::PhonemeCatalog) -> Result<Self> {
        let phones = romaji(directory,catalog)?;
        let mut kana = HashMap::new();
        for name in [
            "japanese-hira2romaji-dict.txt",
            "japanese-kata2romaji-dict.txt",
            "japanese-sute2romaji-dict.txt",
        ] {
            for line in read(&directory.join(name))?.lines() {
                let mut fields = line.split_whitespace();
                if let (Some(key), Some(value)) = (fields.next(), fields.next()) {
                    let mut chars = key.chars();
                    if let Some(key) = chars.next()
                        && chars.next().is_none()
                    {
                        kana.insert(key, value.to_owned());
                    }
                }
            }
        }
        let words = WordReadings::load(&directory.join("edict.txt"))?;
        let jsm_path = directory.join("japanese-kanji-jsm.data");
        let kanji = if jsm_path.is_file() {
            Some(KanjiJsm::load(&jsm_path)?)
        } else {
            None
        };
        let codas = catalog
            .for_language(crate::model::Language::Japanese)
            .filter(|entry| entry.category == "coda")
            .filter_map(|entry| {
                entry.symbol.strip_prefix('-').map(|nucleus| {
                    (nucleus.to_owned(), entry.symbol.clone())
                })
            })
            .collect();
        Ok(Self {
            phones,
            kana,
            words,
            kanji,
            codas,
            fricatives: catalog.for_language(crate::model::Language::Japanese)
                .filter(|p|p.category == "fricative").map(|p|p.symbol.clone()).collect(),
        })
    }

    pub(super) fn resolve(&self, lyrics: &str) -> Result<Vec<Phones>> {
        let mut result: Vec<Phones> = Vec::new();
        let mut carried_sokuon = false;
        for token in lyrics
            .split(|ch: char| ch.is_whitespace() || ch == '\'' || ch == '’')
            .filter(|s| !s.is_empty())
        {
            if matches!(token, "っ" | "ッ") {
                carried_sokuon = true;
                continue;
            }
            let mut syllables = if token.is_ascii() {
                self.segment_romaji(&token.to_lowercase())?
            } else if token
                .chars()
                .all(|ch| self.kana.contains_key(&ch) || matches!(ch, 'ー' | 'っ' | 'ッ'))
            {
                self.resolve_kana(token)?
            } else if let Some(reading) = self.words.exact_first(token) {
                let mut out = Vec::new();
                for part in reading.split_whitespace() {
                    out.extend(self.resolve_kana(part)?);
                }
                out
            } else if let Some(kanji) = &self.kanji
                && let Some(reading) = kanji.transliterate(token)
            {
                self.resolve_kana(&reading)?
            } else {
                let mut out = Vec::new();
                for reading in self.words.resolve(token)? {
                    out.extend(self.resolve_kana(&reading)?);
                }
                out
            };
            if std::mem::take(&mut carried_sokuon)
                && let Some(first) = syllables.first_mut()
                && first.first().map(String::as_str) != Some("cl")
            {
                first.insert(0, "cl".to_owned());
            }
            result.extend(syllables::attach_codas(syllables, &self.codas));
        }
        if carried_sokuon {
            if let Some(last) = result.last_mut() {
                last.push("cl".to_owned());
            } else {
                result.push(vec!["cl".to_owned()]);
            }
        }
        if result.is_empty() {
            return Err(unknown(lyrics));
        }
        Ok(result)
    }

    /// Segments romaji while preserving sokuon + yōon clusters (`kkya` -> `cl ky a`)
    /// rather than splitting bare geminated onset consonants.
    fn segment_romaji(&self, token: &str) -> Result<Vec<Phones>> {
        let mut rest = token;
        let mut output = Vec::new();
        while !rest.is_empty() {
            let bytes = rest.as_bytes();
            let direct_multi = (2..=rest.len())
                .rev()
                .filter(|&end| rest.is_char_boundary(end) && self.phones.contains(&rest[..end]))
                .find_map(|end| self.phones.get(&rest[..end]).ok());
            if bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[0] == bytes[1]
                && !matches!(bytes[0], b'a' | b'e' | b'i' | b'o' | b'u' | b'n')
                && direct_multi.is_none()
            {
                let mut tail = self.segment_romaji(&rest[1..])?;
                let first = tail.first_mut().ok_or_else(|| unknown(rest))?;
                first.insert(0, "cl".to_owned());
                output.extend(tail);
                break;
            }
            let end = rest
                .char_indices()
                .map(|(index, _)| index)
                .chain(std::iter::once(rest.len()))
                .filter(|&end| end > 0 && self.phones.contains(&rest[..end]))
                .max()
                .ok_or_else(|| unknown(rest))?;
            let phones = self.phones.get(&rest[..end])?;
            if !phones.is_empty() {
                output.push(phones);
            }
            rest = &rest[end..];
        }
        Ok(output)
    }

    fn resolve_kana(&self, text: &str) -> Result<Vec<Phones>> {
        let mut result: Vec<Phones> = Vec::new();
        let mut pending = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if matches!(ch, 'っ' | 'ッ') {
                pending.push("cl".to_owned());
                continue;
            }
            if ch == 'ー' {
                let vowel = result
                    .last()
                    .and_then(|phones| phones.last())
                    .filter(|phone| matches!(phone.as_str(), "a" | "i" | "u" | "e" | "o"))
                    .ok_or_else(|| VoiceError::new("A Japanese long vowel lacks a preceding vowel; enter romaji or explicit phonemes"))?;
                result.push(vec![vowel.clone()]);
                continue;
            }
            let mut romanized = self
                .kana
                .get(&ch)
                .cloned()
                .ok_or_else(|| unknown(&ch.to_string()))?;
            if let Some(&next) = chars.peek()
                && let Some(small) = small_kana(next)
            {
                let base = romanized.trim_end_matches(['a', 'i', 'u', 'e', 'o']);
                romanized = if let Some(vowel) = small.strip_prefix('y') {
                    if matches!(base, "sh" | "ch" | "j") {
                        format!("{base}{vowel}")
                    } else {
                        format!("{base}{small}")
                    }
                } else if romanized == "u" {
                    format!("w{small}")
                } else if matches!(romanized.as_str(), "ku" | "gu") {
                    format!("{base}w{small}")
                } else {
                    format!("{base}{small}")
                };
                chars.next();
            }
            let phones = self.phones.get(&romanized)?;
            if let Some(first) = phones.first().filter(|p|self.fricatives.contains(*p)) {
                for closure in &mut pending {
                    if closure == "cl" { closure.clone_from(first); }
                }
            }
            pending.extend(phones);
            result.push(std::mem::take(&mut pending));
        }
        if !pending.is_empty() {
            if let Some(last) = result.last_mut() {
                last.extend(pending);
            } else {
                result.push(pending);
            }
        }
        Ok(result)
    }
}

fn romaji(directory: &Path, catalog:&crate::model::PhonemeCatalog) -> Result<PhoneTable> {
    let mut table = PhoneTable::load(&directory.join("japanese-romaji-dict.txt"), false)?;
    for entry in catalog.for_language(crate::model::Language::Japanese) {
        if matches!(
                entry.category.as_str(),
                "stop" | "fricative" | "affricate" | "aspirate" | "liquid" | "nasal" | "semivowel"
            )
        {

            table.include_literal(&entry.symbol);
        }
    }
    Ok(table)
}

fn small_kana(ch: char) -> Option<&'static str> {
    match ch {
        'ゃ' | 'ャ' => Some("ya"),
        'ゅ' | 'ュ' => Some("yu"),
        'ょ' | 'ョ' => Some("yo"),
        'ぁ' | 'ァ' => Some("a"),
        'ぃ' | 'ィ' => Some("i"),
        'ぅ' | 'ゥ' => Some("u"),
        'ぇ' | 'ェ' => Some("e"),
        'ぉ' | 'ォ' => Some("o"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::LyricFrontend;
    use crate::model::Language;
    use std::{fs, path::PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "rynthvx_jp_test_{}_{}",
                name,
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_jsm(path: &std::path::Path) {
        let mut buf = vec![0u8, 0u8];
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&3u32.to_le_bytes());
        let emissions = [
            ("捨", &[("す", 0.5f32), ("す_て", 0.2)][..]),
            ("て", &[("て", 0.9)][..]),
        ];
        let transitions = [
            ("#", &[("捨,す", 0.8f32)][..]),
            ("捨,す", &[("て,て", 0.9)][..]),
            ("て,て", &[("#", 0.9)][..]),
        ];
        let n1: u32 = emissions.iter().map(|(_, v)| 1 + v.len() as u32).sum();
        let n2: u32 = transitions.iter().map(|(_, v)| 1 + v.len() as u32).sum();
        buf.extend_from_slice(&n1.to_le_bytes());
        buf.extend_from_slice(&n2.to_le_bytes());
        for &(key, vals) in emissions.iter().chain(transitions.iter()) {
            buf.extend_from_slice(key.as_bytes());
            buf.push(0);
            buf.extend_from_slice(&(vals.len() as u16).to_le_bytes());
            for &(target, prob) in vals {
                buf.extend_from_slice(target.as_bytes());
                buf.push(0);
                buf.extend_from_slice(&prob.to_le_bytes());
            }
        }
        fs::write(path, buf).unwrap();
    }

    #[test]
    fn resolves_edict_first_and_jsm_kanji_fallback() {
        let dir = TempDir::new("edict_jsm");
        fs::write(
            dir.0.join("japanese-romaji.txt"),
            "a vowel\ni vowel\nu vowel\ne vowel\no vowel\nh aspirate\nn nasal\nm nasal\ns fricative\nt stop\nsil silence\n",
        )
        .unwrap();
        fs::write(
            dir.0.join("japanese-romaji-dict.txt"),
            "a a\ni i\nha h a\nna n a\nsu s u\nte t e\n",
        )
        .unwrap();
        fs::write(
            dir.0.join("japanese-hira2romaji-dict.txt"),
            "あ a\nい i\nは ha\nな na\nす su\nて te\n",
        )
        .unwrap();
        fs::write(dir.0.join("japanese-kata2romaji-dict.txt"), "ア a\n").unwrap();
        fs::write(dir.0.join("japanese-sute2romaji-dict.txt"), "ぁ a\n").unwrap();
        fs::write(dir.0.join("edict.txt"), "花 [はな]\n愛 [あい]\n愛 [まな]\n").unwrap();
        write_jsm(&dir.0.join("japanese-kanji-jsm.data"));

        let frontend = LyricFrontend::new(&dir.0, "japanese", &["japanese".to_owned()]).unwrap();
        assert_eq!(
            frontend.resolve(Language::Japanese, "花", false).unwrap(),
            vec![vec!["h", "a"], vec!["n", "a"]]
        );
        assert_eq!(
            frontend.resolve(Language::Japanese, "愛", false).unwrap(),
            vec![vec!["a"], vec!["i"]]
        );
        assert_eq!(
            frontend.resolve(Language::Japanese, "捨て", false).unwrap(),
            vec![vec!["s", "u"], vec!["t", "e"]]
        );
        assert!(frontend.resolve(Language::Japanese, "彁", false).is_err());
    }

    #[test]
    fn optional_fixture_resolves_full_japanese_lyrics() {
        let Some(dir) = std::env::var_os("RYNTHV_CLF_DATA2").map(PathBuf::from) else {
            return;
        };
        if !dir.join("japanese-kanji-jsm.data").is_file() {
            return;
        }
        let frontend = LyricFrontend::new(&dir, "japanese", &["japanese".to_owned()]).unwrap();
        for lyric in ["恋をして", "捨てて", "未来", "紫陽花", "昨日", "今日", "愛", "花"] {
            let resolved = frontend.resolve(Language::Japanese, lyric, false).unwrap();
            assert!(!resolved.is_empty(), "{lyric}");
        }
        assert!(frontend.resolve(Language::Japanese, "彁", false).is_err());
    }

    #[test]
    fn resolves_sokuon_followed_by_yoon_in_kana_and_romaji() {
        use super::Japanese;
        use crate::model::PhonemeCatalog;
        let dir = TempDir::new("ja-sokuon-yoon");
        let tsv = concat!(
            "Language\tPhoneme (System)\tPhoneme (XSAMPA)\tSys. Category\n",
            "japanese\ta\ta\tvowel\n",
            "japanese\ti\ti\tvowel\n",
            "japanese\tu\tu\tvowel\n",
            "japanese\tk\tk\tstop\n",
            "japanese\tky\tky\tstop\n",
            "japanese\tpy\tpy\tstop\n",
            "japanese\tcl\tcl\tsilence\n",
        );
        fs::write(dir.0.join("phoneme-table.tsv"), tsv).unwrap();
        fs::write(
            dir.0.join("japanese-romaji-dict.txt"),
            "cl cl\na a\nki k i\nkya ky a\nkyu ky u\npyu py u\nkka cl k a\n",
        )
        .unwrap();
        fs::write(dir.0.join("japanese-hira2romaji-dict.txt"), "き ki\nぴ pi\n").unwrap();
        fs::write(dir.0.join("japanese-kata2romaji-dict.txt"), "キ ki\n").unwrap();
        fs::write(dir.0.join("japanese-sute2romaji-dict.txt"), "ゃ ya\nゅ yu\n").unwrap();
        fs::write(dir.0.join("edict.txt"), "愛 愛 [あい]\n").unwrap();
        let catalog = PhonemeCatalog::load(&dir.0).unwrap();
        let ja = Japanese::load(&dir.0, &catalog).unwrap();

        assert_eq!(ja.resolve("っきゃ").unwrap(), vec![vec!["cl", "ky", "a"]]);
        assert_eq!(ja.resolve("っ きゃ").unwrap(), vec![vec!["cl", "ky", "a"]]);
        assert_eq!(ja.resolve("kkya").unwrap(), vec![vec!["cl", "ky", "a"]]);
        assert_eq!(ja.resolve("ppyu").unwrap(), vec![vec!["cl", "py", "u"]]);
    }
}
