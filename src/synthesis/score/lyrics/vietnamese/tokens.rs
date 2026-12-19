//! Vietnamese phonemes on a voice. Each phoneme sings the shared-table phone of
//! its source language, so every model token is an X-SAMPA token of the
//! voice's unified phone table. Phones sing with Vietnamese's host language
//! accent unless the phoneme names another, which its token then spells as
//! `xsampa@<language>:<phone>`.
use super::super::LyricFrontend;
use crate::{
    model::{Language, VIETNAMESE_PHONEMES, VietnamesePhoneme, vietnamese_phoneme},
    synthesis::voice::{PreparedTree, ResolvedPhone, Result, VoiceError},
};
use std::{collections::HashMap, sync::OnceLock};

const XSAMPA_PREFIX: &str = "xsampa:";
const ACCENT_PREFIX: &str = "xsampa@";

/// Model tokens of the Vietnamese phonemes, resolved once per voice.
#[derive(Default)]
pub(in crate::synthesis::score) struct Realization(OnceLock<HashMap<&'static str, Result<String>>>);

fn host() -> Language {
    Language::Vietnamese.model_language()
}

/// The accent language and unified phone of a Vietnamese model token, or
/// `None` when the token is not a unified phone.
pub(in crate::synthesis::score) fn model_phone(token: &str) -> Option<(Language, &str)> {
    if let Some(symbol) = token.strip_prefix(XSAMPA_PREFIX) {
        return Some((host(), symbol));
    }
    let (language, symbol) = token.strip_prefix(ACCENT_PREFIX)?.split_once(':')?;
    Some((Language::parse(language)?, symbol))
}

impl LyricFrontend {
    pub(in crate::synthesis::score) fn vietnamese_model_token(&self, token: &str, tree: &PreparedTree) -> Result<String> {
        if let Some((language, symbol)) = model_phone(token) {
            tree.resolve_phone_alphabet(language.id(), symbol, true)?;
            return Ok(token.to_owned());
        }
        match vietnamese_phoneme(token) {
            Some(phoneme) => self.vietnamese_tokens(tree)[phoneme.symbol].clone(),
            // Phones shared by every language: sil, cl, br and pau.
            None => self.unified_token(host(), token, tree).map(|symbol| format!("{XSAMPA_PREFIX}{symbol}")),
        }
    }

    pub(in crate::synthesis::score) fn vietnamese_resolve<'a>(&self, token: &str, tree: &'a PreparedTree)
        -> Result<ResolvedPhone<'a>> {
        let model = self.vietnamese_model_token(token, tree)?;
        let (language, symbol) = model_phone(&model).expect("Vietnamese model tokens are unified phones");
        tree.resolve_phone_alphabet(language.id(), symbol, true)
    }

    pub(in crate::synthesis::score) fn vietnamese_input_token(&self, token: &str, xsampa: bool, tree: &PreparedTree)
        -> Result<String> {
        if !self.xsampa(xsampa) {
            return self.vietnamese_model_token(token, tree);
        }
        match self.catalog.xsampa(Language::Vietnamese, token) {
            Some(entry) => self.vietnamese_model_token(&entry.symbol, tree),
            None => self.vietnamese_model_token(&format!("{XSAMPA_PREFIX}{token}"), tree),
        }
    }

    pub(in crate::synthesis::score) fn vietnamese_display_token(&self, token: &str, xsampa: bool, tree: &PreparedTree)
        -> Result<String> {
        let model = self.vietnamese_model_token(token, tree)?;
        let tokens = self.vietnamese_tokens(tree);
        let phoneme = VIETNAMESE_PHONEMES.iter()
            .find(|phoneme| tokens[phoneme.symbol].as_ref().is_ok_and(|candidate| *candidate == model));
        Ok(match phoneme {
            Some(phoneme) if self.xsampa(xsampa) => phoneme.xsampa.to_owned(),
            Some(phoneme) => phoneme.symbol.to_owned(),
            None => model_phone(&model).map_or(model.as_str(), |(_, symbol)| symbol).to_owned(),
        })
    }

    fn vietnamese_tokens(&self, tree: &PreparedTree) -> &HashMap<&'static str, Result<String>> {
        self.vietnamese.0.get_or_init(|| {
            VIETNAMESE_PHONEMES.iter().map(|phoneme| (phoneme.symbol, self.realize(phoneme, tree))).collect()
        })
    }

    fn realize(&self, phoneme: &VietnamesePhoneme, tree: &PreparedTree) -> Result<String> {
        let (language, symbol) = if self.local_alphabet { phoneme.source.original } else { phoneme.source.system };
        let unified = self.unified_token(language, symbol, tree).map_err(|error| {
            VoiceError::new(format!("Vietnamese phoneme {} is unavailable on this voice: {error}", phoneme.symbol))
        })?;
        Ok(match phoneme.accent {
            Some(accent) => {
                tree.resolve_phone_alphabet(accent.id(), &unified, true)?;
                format!("{ACCENT_PREFIX}{}:{unified}", accent.id())
            }
            None => format!("{XSAMPA_PREFIX}{unified}"),
        })
    }

    /// The unified-table phone of one source-language phone.
    fn unified_token(&self, language: Language, symbol: &str, tree: &PreparedTree) -> Result<String> {
        let model = self.model_token(language, symbol, tree)?;
        let converted = self.convert_tokens(language, std::slice::from_ref(&model))?;
        let resolved = self.resolve_token(language, &converted[0], tree)?;
        if resolved.used_silence_fallback {
            return Err(VoiceError::new(format!("{} has no model phone for {symbol}", language.label())));
        }
        Ok(resolved.unified_symbol.to_owned())
    }
}
