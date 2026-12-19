use super::{Result, ensure, StdError};
use crate::{
    model::{Language as ModelLanguage, PhonemeCatalog, PhonemeFormat},
    synthesis::{
        japanese_kanji::KanjiJsm,
        score::lyrics::{
            dictionary::{Dictionary, PhoneTable},
            mandarin::MandarinLexicon,
            spanish::Spanish,
        },
    },
};
use std::{collections::{HashMap, HashSet}, path::Path};

pub(super) enum Language {
    Japanese(JapaneseLanguage),
    Mandarin(MandarinLexicon),
    Cantonese(Dictionary),
    English(Dictionary),
    Spanish { overrides: Option<PhoneTable>, rules: Spanish },
}

impl Language {
    pub fn load(dir: &Path, bank_language: ModelLanguage, phones: &HashMap<String, usize>) -> Result<Self> {
        let map_load = |err: crate::synthesis::voice::VoiceError| StdError::Invalid(err.to_string());
        match bank_language {
            ModelLanguage::Japanese => JapaneseLanguage::load(dir, phones).map(Self::Japanese),
            ModelLanguage::Mandarin => MandarinLexicon::load(dir, true).map(Self::Mandarin).map_err(map_load),
            ModelLanguage::Cantonese => {
                let catalog = PhonemeCatalog::load_format(dir, PhonemeFormat::Original).map_err(StdError::Invalid)?;
                Dictionary::load(dir, ModelLanguage::Cantonese, &catalog, true).map(Self::Cantonese).map_err(map_load)
            }
            ModelLanguage::English => {
                let catalog = PhonemeCatalog::load_format(dir, PhonemeFormat::Original).map_err(StdError::Invalid)?;
                Dictionary::load(dir, ModelLanguage::English, &catalog, true).map(Self::English).map_err(map_load)
            }
            ModelLanguage::Spanish => {
                let catalog = PhonemeCatalog::load_format(dir, PhonemeFormat::Original).map_err(StdError::Invalid)?;
                let rules = Spanish::load(&catalog).map_err(map_load)?;
                let dict_path = dir.join("spanish-xsampa-dict.txt");
                let overrides = if dict_path.is_file() {
                    Some(PhoneTable::load(&dict_path, false).map_err(map_load)?)
                } else {
                    None
                };
                Ok(Self::Spanish { overrides, rules })
            }
            other => Err(StdError::Unsupported(format!(
                "Unsupported R1 bank language: {}",
                other.id()
            ))),
        }
    }

    pub fn resolve_with_options(
        &self,
        text: &str,
        phones: &HashMap<String, usize>,
        categories: &[(String, String)],
        coda_l: bool,
        european: bool,
    ) -> Result<Vec<Vec<usize>>> {
        ensure(!text.is_empty() && text.len() <= 4096, "R1 lyric exceeds capacity")?;
        if let Some(raw) = text.strip_prefix('.') {
            return resolve_explicit_phones(raw, phones, categories);
        }
        match self {
            Self::Japanese(jp) => jp.resolve_body(text),
            Self::Mandarin(lexicon) => {
                let syllables = lexicon.resolve(text).map_err(|e| StdError::Unsupported(e.to_string()))?;
                Self::map_syllables(&syllables, phones, false, false)
            }
            Self::Cantonese(dict) => {
                let syllables = dict.resolve_with_coda(text, false).map_err(|e| StdError::Unsupported(e.to_string()))?;
                Self::map_syllables(&syllables, phones, false, false)
            }
            Self::English(dict) => {
                let syllables = self.resolve_english_syllables_from_dict(dict, text, phones, coda_l)?;
                Self::map_syllables(&syllables, phones, true, false)
            }
            Self::Spanish { overrides, rules } => {
                let mut out = Vec::new();
                for word in text.split_whitespace() {
                    let lower = word.to_lowercase();
                    let syllables = if let Some(list) = overrides.as_ref().and_then(|table| table.get(&lower).ok()) {
                        rules.split(list)
                    } else {
                        rules.resolve(word, european).map_err(|e| StdError::Unsupported(e.to_string()))?
                    };
                    out.extend(Self::map_syllables(&syllables, phones, false, true)?);
                }
                ensure(!out.is_empty(), "R1 lyric produced no phones")?;
                Ok(out)
            }
        }
    }

    pub fn resolve_english_names(
        &self,
        text: &str,
        phones: &HashMap<String, usize>,
        categories: &[(String, String)],
        coda_l: bool,
    ) -> Result<Vec<Vec<String>>> {
        ensure(!text.is_empty() && text.len() <= 4096, "R1 lyric exceeds capacity")?;
        if let Some(raw) = text.strip_prefix('.') {
            let ids = resolve_explicit_phones(raw, phones, categories)?;
            return Ok(ids.into_iter().map(|syl| syl.into_iter().map(|id| categories[id].0.clone()).collect()).collect());
        }
        match self {
            Self::English(dict) => self.resolve_english_syllables_from_dict(dict, text, phones, coda_l),
            _ => {
                let ids = self.resolve_with_options(text, phones, categories, coda_l, false)?;
                Ok(ids.into_iter().map(|syl| syl.into_iter().map(|id| categories[id].0.clone()).collect()).collect())
            }
        }
    }

    pub fn map_syllables(
        syllables: &[Vec<String>],
        phones: &HashMap<String, usize>,
        english: bool,
        spanish: bool,
    ) -> Result<Vec<Vec<usize>>> {
        ensure(!syllables.is_empty(), "R1 lyric produced no phones")?;
        let mut out = Vec::with_capacity(syllables.len());
        for syllable in syllables {
            let mut row = Vec::with_capacity(syllable.len());
            for token in syllable {
                let mapped = if english && token == "ll" && !phones.contains_key("ll") {
                    "l"
                } else if english && token == "dx" && !phones.contains_key("dx") {
                    "t"
                } else if spanish && token == "C" && !phones.contains_key("C") && phones.contains_key("T") {
                    "T"
                } else {
                    token.as_str()
                };
                let id = phones
                    .get(mapped)
                    .copied()
                    .ok_or_else(|| StdError::Unsupported(format!("Unknown R1 phoneme: {token}")))?;
                row.push(id);
            }
            if !row.is_empty() {
                out.push(row);
            }
        }
        ensure(!out.is_empty(), "R1 lyric produced no phones")?;
        Ok(out)
    }

    fn resolve_english_syllables_from_dict(
        &self,
        dict: &Dictionary,
        text: &str,
        phones: &HashMap<String, usize>,
        coda_l: bool,
    ) -> Result<Vec<Vec<String>>> {
        let coda_l = coda_l && phones.contains_key("ll");
        let syllables = dict
            .resolve_with_coda(text, coda_l)
            .map_err(|e| StdError::Unsupported(e.to_string()))?;
        ensure(!syllables.is_empty(), "R1 lyric produced no phones")?;
        Ok(syllables)
    }
}

fn resolve_explicit_phones(
    text: &str,
    phones: &HashMap<String, usize>,
    categories: &[(String, String)],
) -> Result<Vec<Vec<usize>>> {
    let tokens = text.split_whitespace().collect::<Vec<_>>();
    ensure(!tokens.is_empty(), "R1 explicit phoneme lyric is empty")?;
    let p = tokens
        .into_iter()
        .map(|p| {
            phones
                .get(p)
                .copied()
                .ok_or_else(|| StdError::Unsupported(format!("Unknown phoneme: {p}")))
        })
        .collect::<Result<Vec<_>>>()?;
    let tier = |phone: usize| match categories[phone].1.as_str() {
        "vowel" | "diphthong" | "silence" => 0,
        "coda" => -1,
        _ => 1,
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, &phone) in p.iter().enumerate() {
        if i == 0 || tier(phone) >= tier(p[i - 1]) {
            groups.push(Vec::new());
        }
        if categories[phone].1 == "silence" && !groups.last().unwrap().is_empty() {
            groups.push(Vec::new());
        }
        groups.last_mut().unwrap().push(phone);
    }
    Ok(groups)
}

pub(super) struct JapaneseLanguage {
    words: HashMap<String, Vec<usize>>,
    ascii_lengths: Vec<usize>,
    kana: HashMap<char, String>,
    small: HashMap<char, String>,
    readings: HashMap<String, Vec<String>>,
    kanji: Option<KanjiJsm>,
    prefixes: HashSet<String>,
    lengths: Vec<usize>,
}
impl JapaneseLanguage {
    pub fn load(dir: &Path, phones: &HashMap<String, usize>) -> Result<Self> {
        let mut words = HashMap::new();
        for line in std::fs::read_to_string(dir.join("japanese-romaji-dict.txt"))?.lines() {
            let mut fields = line.trim_end_matches('\r').split(' ');
            let key = fields.next().unwrap_or("");
            if key.is_empty() { continue; }
            let value = fields.map(|p| phones.get(p).copied().ok_or_else(||
                StdError::Invalid(format!("Unknown R1 resource phone {p}"))))
                .collect::<Result<Vec<_>>>()?;
            words.insert(key.to_owned(), value);
        }
        let mut ascii_lengths = words.iter().filter(|(key, value)|
            key.is_ascii() && !key.is_empty() && key.len() <= 256 && !value.is_empty())
            .map(|(key, _)| key.len()).collect::<Vec<_>>();
        ascii_lengths.sort_unstable_by(|a, b| b.cmp(a)); ascii_lengths.dedup();
        let mut kana = HashMap::new();
        let mut small = HashMap::new();
        for name in ["japanese-hira2romaji-dict.txt", "japanese-kata2romaji-dict.txt",
                     "japanese-sute2romaji-dict.txt"] {
            let target = if name == "japanese-sute2romaji-dict.txt" { &mut small } else { &mut kana };
            for line in std::fs::read_to_string(dir.join(name))?.lines() {
                if line.is_empty() { continue; }
                let fields = line.split(' ').collect::<Vec<_>>();
                ensure(fields.len() == 2 && fields[0].chars().count() == 1 &&
                    !fields[1].is_empty() && fields[1].len() <= 256 &&
                    fields[1].bytes().all(|b| (33..=126).contains(&b)), "Invalid R1 kana table")?;
                target.insert(fields[0].chars().next().unwrap(), fields[1].to_owned());
            }
        }
        let mut readings: HashMap<String, Vec<String>> = HashMap::new();
        for line in std::fs::read_to_string(dir.join("edict.txt"))?.lines() {
            if line.starts_with(['#', '/']) || line.is_empty() { continue; }
            let (key, value) = if let Some((key, value)) = line.split_once(" [") {
                (key, value.strip_suffix(']').ok_or_else(|| StdError::Invalid("Invalid R1 EDICT row".into()))?)
            } else {
                ensure(!line.chars().any(|c| c.is_control() || c == ' ' || c == '[' || c == ']'),
                    "Invalid R1 bare EDICT key")?;
                (line, "")
            };
            ensure(!key.is_empty() && key.len() <= 4096, "R1 EDICT key exceeds capacity")?;
            let row = readings.entry(key.to_owned()).or_default();
            if !row.iter().any(|r| r == value) { row.push(value.to_owned()); }
        }
        let mut prefixes: HashSet<String> = readings.keys().cloned().collect();
        let mut combinations = Vec::new();
        for (&glyph, modifier) in &small {
            if modifier == "tsu" { continue; }
            for base in kana.keys() { combinations.push(format!("{base}{glyph}")); }
        }
        combinations.extend(kana.keys().map(char::to_string));
        for key in combinations {
            prefixes.insert(key.clone());
            prefixes.insert(format!("\u{3063}{key}"));
            prefixes.insert(format!("\u{30c3}{key}"));
        }
        ensure(prefixes.len() <= 262144, "R1 normalizer exceeds prefix capacity")?;
        let jsm_path = dir.join("japanese-kanji-jsm.data");
        let kanji = if jsm_path.is_file() {
            Some(KanjiJsm::load(&jsm_path).map_err(|_| StdError::Invalid("Invalid R1 kanji JSM".into()))?)
        } else {
            None
        };
        let mut lengths = prefixes.iter().map(String::len).collect::<Vec<_>>();
        lengths.sort_unstable_by(|a, b| b.cmp(a)); lengths.dedup();
        Ok(Self {words, ascii_lengths, kana, small, readings, kanji, prefixes, lengths})
    }
    fn resolve_body(&self, text: &str) -> Result<Vec<Vec<usize>>> {
        let mut out = Vec::new();
        for token in text.split_whitespace() {
            if token.is_ascii() {
                out.extend(self.ascii_syllables(token)?); continue;
            }
            if let Some(entries) = self.readings.get(token)
                && (entries.len() == 1 || self.kanji.is_some())
            {
                let reading = if entries[0].is_empty() { token } else { &entries[0] };
                for mora in self.romanize(reading)? { out.push(self.lookup(&mora)?); }
                continue;
            }
            let saved_len = out.len();
            let mut at = 0;
            let mut prefix_ok = true;
            while at < token.len() {
                let remainder = &token[at..];
                let Some(key) = self.lengths.iter().find_map(|&length| remainder.get(..length)
                    .filter(|key| self.prefixes.contains(*key))) else {
                    prefix_ok = false;
                    break;
                };
                let reading = if let Some(entries) = self.readings.get(key) {
                    if entries.len() != 1 && self.kanji.is_none() {
                        return Err(StdError::Unsupported("Ambiguous R1 EDICT word; supply kana or explicit phones".into()));
                    }
                    if entries[0].is_empty() { key } else { &entries[0] }
                } else { key };
                for mora in self.romanize(reading)? { out.push(self.lookup(&mora)?); }
                at += key.len();
            }
            if !prefix_ok {
                out.truncate(saved_len);
                let reading = self.kanji.as_ref().and_then(|model| model.transliterate(token))
                    .ok_or_else(|| StdError::Unsupported("R1 Japanese normalizer has no resolved prefix".into()))?;
                for mora in self.romanize(&reading)? { out.push(self.lookup(&mora)?); }
            }
        }
        ensure(!out.is_empty(), "R1 lyric produced no phones")?;
        Ok(out)
    }
    fn lookup(&self, mora: &str) -> Result<Vec<usize>> {
        self.words.get(mora).filter(|row| !row.is_empty()).cloned().ok_or_else(||
            StdError::Unsupported(format!("No R1 mora pronunciation for {mora}")))
    }
    fn ascii_syllables(&self, token: &str) -> Result<Vec<Vec<usize>>> {
        if self.words.contains_key(token) { return Ok(vec![self.lookup(token)?]); }
        ensure(!token.is_empty() && token.len() <= 256 && token.is_ascii(),
            "R1 romaji word exceeds its bounded ASCII domain")?;
        let mut next = vec![None; token.len() + 1];
        next[token.len()] = Some(token.len());
        for start in (0..token.len()).rev() {
            if token[start..].starts_with("nn") && next[start + 1].is_some()
                && self.words.get("n").is_some_and(|row| !row.is_empty()) {
                next[start] = Some(start + 1); continue;
            }
            for &length in &self.ascii_lengths {
                let end = start + length;
                if end <= token.len() && next[end].is_some()
                    && self.words.get(&token[start..end]).is_some_and(|row| !row.is_empty()) {
                    next[start] = Some(end); break;
                }
            }
        }
        ensure(next[0].is_some(), "R1 romaji word has no complete dictionary segmentation")?;
        let mut result = Vec::new();
        let mut start = 0;
        let mut count = 0;
        while start < token.len() {
            let end = next[start].ok_or_else(|| StdError::Invalid("Incomplete R1 dictionary segmentation".into()))?;
            let phones = self.lookup(&token[start..end])?;
            count += phones.len();
            ensure(count <= 4096, "R1 segmented word exceeds phone capacity")?;
            result.push(phones); start = end;
        }
        Ok(result)
    }
    fn romanize(&self, reading: &str) -> Result<Vec<String>> {
        let mut result: Vec<String> = Vec::new();
        for ch in reading.chars() {
            if let Some(modifier) = self.small.get(&ch) {
                if modifier == "tsu" { result.push("cl".into()); }
                else if let Some(previous) = result.last_mut() {
                    if previous.len() > 1 { *previous = combine(previous, modifier); }
                    else if previous == "u" { *previous = format!("w{modifier}"); }
                    else if previous == "i" { *previous = format!("y{modifier}"); }
                    else { result.push(modifier.clone()); }
                } else { result.push(modifier.clone()); }
                continue;
            }
            let roman = if let Some(value) = self.kana.get(&ch) { value.clone() }
                else if ch == '\u{30fc}' { result.last().and_then(|p| p.chars().last())
                    .map(|p| p.to_string()).ok_or_else(|| StdError::Unsupported("R1 long vowel lacks prior mora".into()))? }
                else { return Err(StdError::Unsupported(format!("No R1 reading for {ch}"))); };
            if result.last().is_some_and(|p| p == "cl") {
                *result.last_mut().unwrap() = format!("{}{roman}", &roman[..1]);
            } else { result.push(roman); }
        }
        for i in 1..result.len() {
            if result[i] == "i" && result[i-1].ends_with('e') { result[i] = "e".into(); }
            else if result[i] == "u" && result[i-1].ends_with('o') { result[i] = "o".into(); }
        }
        Ok(result)
    }
}
fn combine(previous: &str, vowel: &str) -> String {
    if previous.len() == 2 {
        if previous == "ku" { return format!("kw{vowel}"); }
        if previous == "gu" { return format!("gw{vowel}"); }
        if ["hi", "ki", "gi", "mi", "ni", "bi", "pi", "ri"].contains(&previous) {
            return format!("{}y{}", &previous[..1], &vowel[vowel.len()-1..]);
        }
        return format!("{}{vowel}", &previous[..1]);
    }
    if previous.len() == 3 && vowel.len() == 1 { return format!("{}{vowel}", &previous[..2]); }
    format!("{}{}", &previous[..previous.len()-1], &vowel[1..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("rynthvx_r1_lang_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn phone_map(rows: &[(&str, &str)]) -> (HashMap<String, usize>, Vec<(String, String)>) {
        let mut selectors = HashMap::new();
        let mut categories = Vec::new();
        for (idx, &(sym, cat)) in rows.iter().enumerate() {
            selectors.insert(sym.to_owned(), idx);
            categories.push((sym.to_owned(), cat.to_owned()));
        }
        (selectors, categories)
    }

    #[test]
    fn mandarin_and_cantonese_r1_resolve_hanzi_and_romanization() {
        let dir = temp_dir("zh_yue");
        fs::write(dir.join("mandarin-xsampa-phones.txt"), "sil silence\nn nasal\ni vowel\nh fricative\naU diphthong\n").unwrap();
        fs::write(dir.join("mandarin-xsampa-dict.txt"), "ni n i\nhao x aU\n").unwrap();
        fs::write(dir.join("mandarin-xsampa-phones.txt"), "sil silence\nn nasal\ni vowel\nx fricative\naU diphthong\n").unwrap();
        fs::write(dir.join("cedict.txt"), "你 你 [ni3]\n好 好 [hao3]\n").unwrap();

        fs::write(dir.join("cantonese-xsampa-phones.txt"), "sil silence\nn nasal\nei diphthong\n").unwrap();
        fs::write(dir.join("cantonese-xsampa-dict.txt"), "nei n ei\n").unwrap();
        fs::write(dir.join("cedict-canto.txt"), "你 你 [nei5]\n").unwrap();

        let (zh_map, zh_cats) = phone_map(&[("sil", "silence"), ("n", "nasal"), ("i", "vowel"), ("x", "fricative"), ("aU", "diphthong")]);
        let zh = Language::load(&dir, ModelLanguage::Mandarin, &zh_map).unwrap();
        assert_eq!(zh.resolve_with_options("你好", &zh_map, &zh_cats, false, false).unwrap(), vec![vec![1, 2], vec![3, 4]]);
        assert_eq!(zh.resolve_with_options("ni", &zh_map, &zh_cats, false, false).unwrap(), vec![vec![1, 2]]);

        let (yue_map, yue_cats) = phone_map(&[("sil", "silence"), ("n", "nasal"), ("ei", "diphthong")]);
        let yue = Language::load(&dir, ModelLanguage::Cantonese, &yue_map).unwrap();
        assert_eq!(yue.resolve_with_options("你", &yue_map, &yue_cats, false, false).unwrap(), vec![vec![1, 2]]);
        assert_eq!(yue.resolve_with_options("nei5", &yue_map, &yue_cats, false, false).unwrap(), vec![vec![1, 2]]);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn english_and_spanish_r1_respect_coda_l_and_european_flags() {
        let dir = temp_dir("en_es");
        fs::write(dir.join("english-arpabet-phones.txt"), "sil silence\nh aspirate\neh vowel\nl liquid\now vowel\nf fricative\naw diphthong\n").unwrap();
        fs::write(dir.join("english-arpabet-dict.txt"), "hello HH EH L OW\nfall F AO L\n").unwrap();
        fs::write(dir.join("english-arpabet-phones.txt"), "sil silence\nhh aspirate\neh vowel\nl liquid\now vowel\nf fricative\nao vowel\n").unwrap();
        fs::write(dir.join("spanish-xsampa-phones.txt"), "sil silence\ns fricative\nC fricative\na vowel\ni vowel\np stop\n").unwrap();
        fs::write(dir.join("spanish-xsampa-dict.txt"), "papa p a p a\n").unwrap();

        let (en_map, en_cats) = phone_map(&[("sil", "silence"), ("hh", "aspirate"), ("eh", "vowel"), ("l", "liquid"), ("ow", "vowel"), ("f", "fricative"), ("ao", "vowel")]);
        let en = Language::load(&dir, ModelLanguage::English, &en_map).unwrap();
        // Without "ll" in phone table, coda_l falls back to "l" cleanly.
        assert_eq!(en.resolve_with_options("fall", &en_map, &en_cats, true, false).unwrap(), vec![vec![5, 6, 3]]);
        assert_eq!(en.resolve_with_options(".hh eh l ow", &en_map, &en_cats, false, false).unwrap(), vec![vec![1, 2], vec![3, 4]]);

        let (es_map, es_cats) = phone_map(&[("sil", "silence"), ("s", "fricative"), ("C", "fricative"), ("a", "vowel"), ("i", "vowel"), ("p", "stop")]);
        let es = Language::load(&dir, ModelLanguage::Spanish, &es_map).unwrap();
        // Dict override splits into syllables.
        assert_eq!(es.resolve_with_options("papa", &es_map, &es_cats, false, false).unwrap(), vec![vec![5, 3], vec![5, 3]]);
        // Rule-based G2P honors european flag ("s" vs "C").
        assert_eq!(es.resolve_with_options("si", &es_map, &es_cats, false, false).unwrap(), vec![vec![1, 4]]);
        assert_eq!(es.resolve_with_options("ci", &es_map, &es_cats, false, false).unwrap(), vec![vec![1, 4]]);
        assert_eq!(es.resolve_with_options("ci", &es_map, &es_cats, false, true).unwrap(), vec![vec![2, 4]]);

        fs::remove_dir_all(&dir).unwrap();
    }
}
