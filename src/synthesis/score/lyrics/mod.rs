pub(in crate::synthesis) mod dictionary;
pub(super) mod english;
mod japanese;
mod korean;
pub(in crate::synthesis) mod mandarin;
pub(in crate::synthesis) mod spanish;
pub(in crate::synthesis) use spanish::{dictionary_syllables,spanish_spelling};
mod alphabet;
mod cache;
mod conversion;
mod validation;
pub(super) mod european;
pub(in crate::synthesis::score) mod vietnamese;

use crate::{
    model::Language,
    synthesis::{
        plan::{NoteInput, OwnerInput},
        voice::{Result, VoiceError},
    },
};
use dictionary::Dictionary;
use mandarin::MandarinLexicon;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub struct LyricFrontend {
    pub(in crate::synthesis::score) catalog: crate::model::PhonemeCatalog,
    directory: PathBuf,
    default_language: Language,
    default_language_key:String,
    dictionaries: HashMap<Language, OnceLock<Result<Lexicon>>>,
    local_alphabet: bool,
    lexical_cache: std::sync::Mutex<cache::LexicalCache>,
    pub(in crate::synthesis::score) pronunciation_cache: std::sync::Mutex<super::pronunciation::Cache>,
    pub(in crate::synthesis::score) incremental:bool,
    pub(in crate::synthesis::score) dictionary_voice: Option<String>,
    conversion: Option<std::sync::Arc<crate::synthesis::phone_conversion::PhoneConversion>>,
    vietnamese: vietnamese::Realization,
}

enum Lexicon {
    Mandarin(MandarinLexicon),
    Japanese(japanese::Japanese),
    Korean(korean::Korean),
    Dictionary(Dictionary),
    Spanish(spanish::Spanish),
    European(european::European),
    Vietnamese,
}

impl LyricFrontend {
    pub(in crate::synthesis::score) fn contextual_korean(text: &str) -> bool {
        korean::Korean::contextual_word(text)
    }

    pub(in crate::synthesis::score) fn korean_group(&self, lyrics: &[&str]) -> Result<Vec<Vec<Vec<String>>>> {
        let Lexicon::Korean(frontend) = self.dictionary(Language::Korean)? else {
            return Err(VoiceError::new("Korean pronunciation frontend is unavailable"));
        };
        frontend.resolve_group(lyrics)
    }

    pub(in crate::synthesis::score) fn contextual_mandarin(text: &str) -> bool {
        let mut chars = text.trim().chars();
        chars.next().is_some_and(mandarin::is_han) && chars.next().is_none()
    }

    pub(in crate::synthesis::score) fn mandarin_longest_word(&self) -> Result<usize> {
        let Lexicon::Mandarin(lex) = self.dictionary(Language::Mandarin)? else {
            return Err(VoiceError::new("Mandarin pronunciation frontend is unavailable"));
        };
        Ok(lex.longest_word_chars())
    }

    pub(in crate::synthesis::score) fn mandarin_word_for_model(
        &self,
        word: &str,
        tree: &crate::synthesis::voice::PreparedTree,
    ) -> Result<Option<Vec<Vec<String>>>> {
        let Lexicon::Mandarin(lex) = self.dictionary(Language::Mandarin)? else {
            return Err(VoiceError::new("Mandarin pronunciation frontend is unavailable"));
        };
        let Some(alternatives) = lex.word_alternatives(word)? else {
            return Ok(None);
        };
        for alternative in alternatives {
            let mut valid = true;
            for syllable in &alternative {
                let mut model_tokens = Vec::with_capacity(syllable.len());
                for token in syllable {
                    match self.model_token(Language::Mandarin, token, tree) {
                        Ok(mapped) => model_tokens.push(mapped),
                        Err(_) => {
                            valid = false;
                            break;
                        }
                    }
                }
                if !valid {
                    break;
                }
                if self.conversion.is_some() {
                    if let Ok(converted) = self.convert_tokens(Language::Mandarin, &model_tokens) {
                        model_tokens = converted;
                    } else {
                        valid = false;
                        break;
                    }
                }
                for token in &model_tokens {
                    let Ok(resolved) = self.resolve_token(Language::Mandarin, token, tree) else {
                        valid = false;
                        break;
                    };
                    if resolved.used_silence_fallback {
                        valid = false;
                        break;
                    }
                }
                if !valid {
                    break;
                }
            }
            if valid {
                return Ok(Some(alternative));
            }
        }
        Ok(None)
    }

    /// Fresh full-context frontend for offline comparisons; never a saved setting.
    pub fn without_incremental_cache(&self)->Result<Self> {
        let format=if self.local_alphabet {crate::model::PhonemeFormat::Original} else {crate::model::PhonemeFormat::System};
        let mut copy=Self::with_format(&self.directory,&self.default_language_key,
            &self.dictionaries.keys().map(|language|language.id().to_owned()).collect::<Vec<_>>(),format)?;
        copy.incremental=false;
        copy.conversion=self.conversion.clone();
        copy.dictionary_voice=self.dictionary_voice.clone();
        Ok(copy)
    }

    pub fn set_dictionary_voice(&mut self, database_id: &str, revision: &str) {
        self.dictionary_voice = Some(format!("{database_id}@{revision}"));
    }
    pub(in crate::synthesis::score) fn supports_language(&self, language: Language) -> bool {
        self.dictionaries.contains_key(&language)
    }

    pub fn supports_xsampa(&self)->bool {self.catalog.uses_system_symbols()}

    pub(super) fn xsampa(&self, requested:bool)->bool {requested && self.supports_xsampa()}

    pub fn for_voice(directory:impl AsRef<Path>,config:&crate::synthesis::voice::VoiceConfiguration)->Result<Self> {
        Self::for_voice_with_conversion(directory, config, None)
    }
    pub fn for_voice_with_conversion(directory:impl AsRef<Path>,config:&crate::synthesis::voice::VoiceConfiguration,programme:Option<&Path>)->Result<Self> {
        let directory = directory.as_ref();
        let version = crate::synthesis::settings::PhonemeVersion::configuration(config,false)
            .map_err(VoiceError::new)?;
        let legacy = matches!(version, crate::synthesis::settings::PhonemeVersion::R3Ai2Earlier
            | crate::synthesis::settings::PhonemeVersion::R3Ai2Beta2041
            | crate::synthesis::settings::PhonemeVersion::R3Ai);
        let languages = config.singing_languages();
        if programme.is_some() || legacy && directory.join("phoneme-table.tsv").is_file() {
            let conversion = crate::synthesis::phone_conversion::PhoneConversion::discover(directory, programme)?;
            let mut frontend = Self::with_format(directory, &config.default_language,
                &languages, crate::model::PhonemeFormat::System)?;
            frontend.conversion = Some(conversion);
            return Ok(frontend);
        }
        Self::with_format(directory, &config.default_language, &languages, version.format())
    }
    pub fn with_phone_conversion(directory:impl AsRef<Path>,default_language:&str,supported:&[String],path:&Path)->Result<Self> {
        let conversion=crate::synthesis::phone_conversion::PhoneConversion::discover(directory.as_ref(), Some(path))?;
        Self::with_conversion(directory, default_language, supported, conversion)
    }
    pub fn with_conversion(directory:impl AsRef<Path>, default_language:&str, supported:&[String],
        conversion:std::sync::Arc<crate::synthesis::phone_conversion::PhoneConversion>)->Result<Self> {
        let mut frontend=Self::with_format(directory,default_language,supported,crate::model::PhonemeFormat::System)?;
        frontend.conversion=Some(conversion);
        Ok(frontend)
    }
    pub(super) fn default_language(&self) -> Language {
        self.default_language
    }

    pub(super) fn default_language_key(&self)->&str {
        &self.default_language_key
    }

    pub fn new(
        directory: impl AsRef<Path>,
        default_language: &str,
        supported: &[String],
    ) -> Result<Self> {
        Self::with_format(directory,default_language,supported,crate::model::PhonemeFormat::Auto)
    }

    pub fn with_format(
        directory: impl AsRef<Path>,
        default_language: &str,
        supported: &[String],
        format: crate::model::PhonemeFormat,
    ) -> Result<Self> {
        let parse = |id: &str| {
            Language::parse(id).ok_or_else(|| VoiceError::new(format!("Unrecognized voice language: {id}")))
        };
        let default_language_key=default_language.to_owned();
        let default_language = parse(default_language)?;
        let dictionaries = supported
            .iter()


            .map(|id| Ok((parse(id)?, OnceLock::new())))
            .collect::<Result<HashMap<_, _>>>()?;
        if !dictionaries.contains_key(&default_language) {
            return Err(VoiceError::new("The voice does not declare support for its default language"));
        }
        let catalog=crate::model::PhonemeCatalog::load_format(directory.as_ref(),format).map_err(VoiceError::new)?;
        let local_alphabet=!catalog.uses_system_symbols();
        Ok(Self {
            catalog,
            directory: directory.as_ref().to_owned(),
            default_language,
            default_language_key,
            dictionaries,
            local_alphabet,
            lexical_cache: Default::default(),
            pronunciation_cache: Default::default(),
            incremental:true,
            conversion:None,
            vietnamese:Default::default(),
            dictionary_voice:None,
        })
    }

    pub(super) fn language(&self, input: &OwnerInput) -> Result<Language> {
        let language = super::options::language(input, self.default_language)?;
        if !self.dictionaries.contains_key(&language) {
            if input.notes.iter().any(|note| input.voice.advanced_language(&note.attributes).is_some()) {
                return Ok(self.default_language);
            }
            return Err(VoiceError::new(format!(
                "The current voice does not support {}",
                language.label()
            )));
        }
        Ok(language)
    }

    pub(super) fn note_language(&self, note: &NoteInput, inherited: Language) -> Result<Language> {
        let language = super::options::note_language(note, inherited)?;
        if !self.dictionaries.contains_key(&language) {
            return Err(VoiceError::new(format!(
                "The current voice does not support {}",
                language.label()
            )));
        }
        Ok(language)
    }

    fn dictionary(&self, language: Language) -> Result<&Lexicon> {
        self
            .dictionaries
            .get(&language)
            .ok_or_else(|| VoiceError::new(format!("The current voice does not support {}", language.label())))?
            .get_or_init(|| {let legacy=self.local_alphabet; match language {
                Language::Mandarin => MandarinLexicon::load(&self.directory,legacy).map(Lexicon::Mandarin),
                Language::Japanese => {
                    japanese::Japanese::load(&self.directory,&self.catalog).map(Lexicon::Japanese)
                }
                Language::Korean => korean::Korean::load(&self.directory,legacy).map(Lexicon::Korean),
                Language::Spanish => spanish::Spanish::load(&self.catalog).map(Lexicon::Spanish),
                Language::French | Language::German | Language::Portuguese | Language::Italian =>
                    european::European::load(&self.directory,language,&self.catalog,legacy).map(Lexicon::European),
                Language::Vietnamese => Ok(Lexicon::Vietnamese),
                _ => Dictionary::load(&self.directory, language,&self.catalog,legacy).map(Lexicon::Dictionary),
            }})
            .as_ref()
            .map_err(Clone::clone)
    }

    pub(super) fn unmapped_phone_class(&self, language: Language, token: &str) -> Result<Option<&str>> {
        if !matches!(language, Language::French | Language::German | Language::Portuguese | Language::Italian) {
            return Ok(None);
        }
        match self.dictionary(language)? {
            Lexicon::European(frontend) => Ok(frontend.phone_class(token)),
            _ => Ok(None),
        }
    }

    /// `regional` selects a language's regional pronunciation: European
    /// Spanish, or Southern Vietnamese.
    pub(super) fn resolve(&self, language: Language, lyrics: &str, regional: bool) -> Result<Vec<Vec<String>>> {
        self.resolve_with_inventory(language,lyrics,regional,!self.local_alphabet)
    }

    pub(super) fn resolve_for_model(&self,language:Language,lyrics:&str,regional:bool,
        tree:&crate::synthesis::voice::PreparedTree)->Result<Vec<Vec<String>>> {
        let coda_l=language==Language::English && (self.conversion.is_some() || tree.native_phone_token(language.id(),"ll").is_ok());
        self.resolve_with_inventory(language,lyrics,regional,coda_l)
    }

    fn resolve_with_inventory(&self,language:Language,lyrics:&str,regional:bool,coda_l:bool)->Result<Vec<Vec<String>>> {
        self.cached_lexical(language,lyrics,regional,coda_l,||self.resolve_uncached(language,lyrics,regional,coda_l))
    }

    fn resolve_uncached(&self,language:Language,lyrics:&str,regional:bool,coda_l:bool)->Result<Vec<Vec<String>>> {
        let dictionary = self.dictionary(language)?;
        let result = match dictionary {
            Lexicon::Mandarin(dictionary) => dictionary.resolve(lyrics),
            Lexicon::Japanese(dictionary) => dictionary.resolve(lyrics),
            Lexicon::Korean(dictionary) => dictionary.resolve(lyrics),
            Lexicon::Dictionary(dictionary) => dictionary.resolve_with_coda(lyrics,coda_l),
            Lexicon::Spanish(frontend) => frontend.resolve(lyrics, regional),
            Lexicon::European(frontend) => frontend.resolve(lyrics),
            Lexicon::Vietnamese => vietnamese::resolve(lyrics, if regional {
                crate::model::VietnameseDialect::Southern
            } else {
                crate::model::VietnameseDialect::Northern
            }),
        }?;
        if result.is_empty() || result.iter().any(Vec::is_empty) {
            return Err(VoiceError::new(format!(
                "{} lyrics contain no synthesizable phonemes",
                language.label()
            )));
        }
        Ok(result)
    }

    pub(super) fn link_european_words(&self,language:Language,lyrics:&[&str],words:&mut [Vec<Vec<String>>])->Result<()> {
        if let Some(Ok(Lexicon::European(frontend)))=self.dictionaries.get(&language).and_then(OnceLock::get) {
            frontend.link_words(lyrics,words)?;
        }
        Ok(())
    }

    pub fn lexical_group(&self,language:Language,lyrics:&[&str],regional:bool)->Result<Vec<Vec<Vec<String>>>> {
        let mut words=lyrics.iter().map(|text|self.resolve(language,text,regional)).collect::<Result<Vec<_>>>()?;
        self.link_european_words(language,lyrics,&mut words)?;
        Ok(words)
    }

    pub fn lexical_model_group(&self,tree:&crate::synthesis::voice::PreparedTree,language:Language,
        lyrics:&[&str],regional:bool)->Result<Vec<Vec<Vec<String>>>> {
        let mut words=lyrics.iter().map(|text|self.resolve_for_model(language,text,regional,tree)).collect::<Result<Vec<_>>>()?;
        self.link_european_words(language,lyrics,&mut words)?;
        let mut words=words.into_iter().map(|word|word.into_iter().map(|syllable|syllable.iter()
            .map(|token|self.model_token(language,token,tree)).collect()).collect()).collect::<Result<Vec<Vec<Vec<String>>>>>()?;
        if self.conversion.is_some() {
            let tokens=words.iter().flatten().flatten().cloned().collect::<Vec<_>>();
            let converted=self.convert_tokens(language,&tokens)?;
            for (token,replacement) in words.iter_mut().flatten().flatten().zip(converted) {*token=replacement;}
        }
        Ok(words)
    }
}
