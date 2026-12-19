use super::App;
use crate::{model::Language, synthesis::settings::VoiceSelection};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct State {
    loaded: BTreeSet<VoiceSelection>,
    pending: BTreeSet<VoiceSelection>,
}
impl State {
    pub fn queue(&mut self, selection: VoiceSelection) {
        self.pending.insert(selection);
    }
}
impl App {
    pub(crate) fn request_language_detection(&mut self) {
        self.language_detection
            .pending
            .extend(self.synthesis.loaded_voice_keys().cloned());
    }
    pub(super) fn detect_loaded_voice_languages(&mut self) {
        if !self.preferences.editor.automatic_language_detection {
            self.language_detection = State::default();
            return;
        }
        let loaded: BTreeSet<_> = self.synthesis.loaded_voice_keys().cloned().collect();
        self.language_detection
            .pending
            .extend(loaded.difference(&self.language_detection.loaded).cloned());
        self.language_detection.loaded = loaded;
        if self.editor.is_editing() || self.lyric.is_some() {
            return;
        }
        let ready: BTreeSet<_> = self
            .language_detection
            .pending
            .intersection(&self.language_detection.loaded)
            .cloned()
            .collect();
        if ready.is_empty() {
            return;
        }
        self.language_detection
            .pending
            .retain(|key| !ready.contains(key));
        let mut updates = Vec::new();
        for track in &self.editor.project.tracks {
            if track.is_instrument() || track.is_instrumental() {
                continue;
            }
            if override_set(&track.main_ref) {
                continue;
            }
            for reference in track.visible_references() {
                if override_set(reference) {
                    continue;
                }
                let Ok(Some(key)) = self.synthesis.resolve_voice(track, reference) else {
                    continue;
                };
                if !ready.contains(&key) {
                    continue;
                }
                let Some(configuration) = self
                    .synthesis
                    .inventory(&key)
                    .and_then(|voice| voice.configuration.as_ref())
                else {
                    continue;
                };
                let Some(group) = self.editor.project.group(&reference.group_id) else {
                    continue;
                };
                let text = group
                    .notes
                    .iter()
                    .filter(|note| reference.note_range(note).is_some())
                    .map(|note| note.lyrics.as_str())
                    .filter(|text| text.chars().any(char::is_alphabetic))
                    .collect::<Vec<_>>()
                    .join(" ");
                let Some(info) = whatlang::detect(&text).filter(|info| info.is_reliable()) else {
                    continue;
                };
                let Some(mut language) = detected_language(info.lang()) else {
                    continue;
                };
                let supported = configuration.singing_languages();
                if language == Language::Mandarin
                    && configuration.default_language == Language::Cantonese.id()
                {
                    language = Language::Cantonese;
                }
                if !supported.iter().any(|id| id == language.id()) {
                    continue;
                }
                updates.push((track.id, reference.id, language));
            }
        }
        if updates.is_empty() {
            return;
        }
        self.editor
            .begin(crate::i18n::t("Automatic Language Detection"));
        for (track_id, reference_id, language) in updates {
            let Some(track) = self
                .editor
                .project
                .tracks
                .iter_mut()
                .find(|track| track.id == track_id)
            else {
                continue;
            };
            if let Some(reference) = std::iter::once(&mut track.main_ref)
                .chain(track.groups.iter_mut())
                .find(|reference| reference.id == reference_id)
                && let Some(database) = reference.database.as_object_mut()
            {
                database.insert("languageOverride".into(), language.id().into());
                database.insert("phonesetOverride".into(), "".into());
                reference.extra.insert(
                    crate::model::AUTOMATIC_LANGUAGE_PROPERTY.into(),
                    language.id().into(),
                );
            }
        }
        self.editor.finish();
    }
}
fn override_set(reference: &crate::model::GroupRef) -> bool {
    let language = reference
        .database
        .get("languageOverride")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty());
    language.is_some()
        && language
            != reference
                .extra
                .get(crate::model::AUTOMATIC_LANGUAGE_PROPERTY)
                .and_then(serde_json::Value::as_str)
}
fn detected_language(language: whatlang::Lang) -> Option<Language> {
    use whatlang::Lang;
    Some(match language {
        Lang::Eng => Language::English,
        Lang::Cmn => Language::Mandarin,
        Lang::Jpn => Language::Japanese,
        Lang::Spa => Language::Spanish,
        Lang::Kor => Language::Korean,
        Lang::Fra => Language::French,
        Lang::Deu => Language::German,
        Lang::Por => Language::Portuguese,
        Lang::Ita => Language::Italian,
        Lang::Vie => Language::Vietnamese,
        _ => return None,
    })
}
