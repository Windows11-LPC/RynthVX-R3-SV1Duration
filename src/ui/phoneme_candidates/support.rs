type CachedResults<K, V> = Arc<Mutex<HashMap<K, Result<V, String>>>>;

use crate::{
    app::App,
    model::Language,
    synthesis::{score::LyricFrontend, voice::PreparedVoice},
};
use eframe::egui::*;
use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub(crate) struct Support {
    frontend: Arc<LyricFrontend>,
    voice: Arc<PreparedVoice>,
    validation: CachedResults<(Language, String, bool), ()>,
    upgrades: CachedResults<(Language, String), String>,
}

impl Support {
    pub fn for_app(app: &App, ctx: &Context) -> Result<Self, String> {
        let key = app.voice_selection().ok_or("No voice loaded")?;
        let entry = app.synthesis.library.entry(&key).ok_or("No voice loaded")?;
        let inventory = app.voice_inventory().ok_or("No voice loaded")?;
        let configuration = inventory.configuration.as_ref().ok_or("No voice loaded")?;
        let (directory, _) = super::resources(app)?;
        let stamp = super::resources::source_stamp(app)?;
        let conversion = app.synthesis.library.settings.converter_for(entry)?;
        let id = Id::new((
            "phoneme-support",
            &inventory.source_identity,
            &directory,
            stamp,
            conversion,
        ));
        if let Some(cached) = ctx.data(|data| data.get_temp::<Result<Self, String>>(id)) {
            return cached;
        }
        let result: Result<Self, String> = (|| {
            let voice = inventory.prepare().map_err(|error| error.to_string())?;
            voice.phoneme_model().map_err(|error| error.to_string())?;
            let frontend =
                LyricFrontend::for_voice_with_conversion(&directory, configuration, conversion)
                    .map_err(|error| error.to_string())?;
            Ok(Self {
                frontend: Arc::new(frontend),
                voice,
                validation: Default::default(),
                upgrades: Default::default(),
            })
        })();
        ctx.data_mut(|data| data.insert_temp(id, result.clone()));
        result
    }

    pub fn validate(&self, language: Language, text: &str, xsampa: bool) -> Result<(), String> {
        let key = (language, text.to_owned(), xsampa);
        let mut cache = self
            .validation
            .lock()
            .map_err(|_| "Phoneme validation cache is unavailable".to_owned())?;
        if let Some(result) = cache.get(&key) {
            return result.clone();
        }
        let tree = self
            .voice
            .phoneme_model()
            .map_err(|error| error.to_string())?;
        let result = self
            .frontend
            .validate_phonemes(language, text, xsampa, tree)
            .map_err(|error| error.to_string());
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(key, result.clone());
        result
    }

    fn upgrade(&self, language: Language, text: &str) -> Result<String, String> {
        let key = (language, text.to_owned());
        let mut cache = self
            .upgrades
            .lock()
            .map_err(|_| "Phoneme migration cache is unavailable".to_owned())?;
        if let Some(value) = cache.get(&key) {
            return value.clone();
        }
        let result = self
            .frontend
            .upgrade_legacy_phonemes(language, text)
            .map_err(|error| error.to_string());
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(key, result.clone());
        result
    }
}

pub(in crate::ui) fn spell_check(
    app: &App,
    ui: &Ui,
    output: &text_edit::TextEditOutput,
    text: &str,
    language: Option<Language>,
    xsampa: bool,
) {
    if super::standard_voice(app) || text.trim().is_empty() {
        return;
    }
    let Some(language) = language else { return };
    let support = match Support::for_app(app, ui.ctx()) {
        Ok(support) => support,
        Err(error) => {
            (*output.response).clone().on_hover_text(error);
            return;
        }
    };
    let mut issues = Vec::<(Range<usize>, String)>::new();
    let mut start = None;
    let characters = text.chars().collect::<Vec<_>>();
    for index in 0..=characters.len() {
        if index < characters.len() && !characters[index].is_whitespace() {
            start.get_or_insert(index);
        } else if let Some(begin) = start.take() {
            let token = characters[begin..index].iter().collect::<String>();
            if let Err(error) = support.validate(language, &token, xsampa) {
                issues.push((begin..index, error));
            }
        }
    }
    if issues.is_empty()
        && let Err(error) = support.validate(language, text, xsampa) {
            issues.push((0..characters.len(), error));
        }
    let painter = ui.painter().with_clip_rect(output.text_clip_rect);
    for (range, _) in &issues {
        let begin = output
            .galley
            .pos_from_cursor(text::CCursor::new(range.start));
        let end = output.galley.pos_from_cursor(text::CCursor::new(range.end));
        let y = output.galley_pos.y + begin.bottom() - 1.0;
        painter.hline(
            output.galley_pos.x + begin.left()..=output.galley_pos.x + end.left(),
            y,
            Stroke::new(1.0, Color32::LIGHT_RED),
        );
    }
    if !issues.is_empty() {
        let message = issues
            .into_iter()
            .map(|(_, error)| error)
            .collect::<Vec<_>>()
            .join("\n");
        (*output.response).clone().on_hover_text(message);
    }
}

pub(in crate::ui) fn validate_text(
    app: &App,
    ctx: &Context,
    language: Language,
    text: &str,
    xsampa: bool,
) -> Result<(), String> {
    if super::standard_voice(app) {
        return Ok(());
    }
    Support::for_app(app, ctx)?.validate(language, text, xsampa)
}

pub(in crate::ui) fn manual_text(
    app: &App,
    ctx: &Context,
    note: &crate::model::Note,
) -> Result<String, String> {
    if !note.has_legacy_phonemes() || !super::xsampa_enabled(app) {
        return Ok(note.phonemes.clone());
    }
    let language = super::language(app, note).ok_or("No phoneme language selected")?;
    Support::for_app(app, ctx)?.upgrade(language, &note.phonemes)
}

pub(in crate::ui) fn dictionary_text(
    app: &App,
    ctx: &Context,
    dictionary: &crate::model::PronunciationDictionary,
    word: &str,
) -> Result<String, String> {
    let phones = dictionary
        .entries
        .get(word)
        .ok_or("Dictionary entry was removed")?;
    if !dictionary.legacy_entries.contains(word) || !super::xsampa_enabled(app) {
        return Ok(phones.clone());
    }
    Support::for_app(app, ctx)?.upgrade(dictionary.language, phones)
}
