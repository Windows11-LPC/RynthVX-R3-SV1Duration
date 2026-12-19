use super::Editor;
use crate::model::Language;

impl Editor {
    pub fn set_note_phoneme_alphabet(
        &mut self,
        xsampa: bool,
        catalog: &crate::model::PhonemeCatalog,
        inherited: Language,
    ) -> Result<(), String> {
        // Validate every conversion before creating the undo transaction.
        let replacements = self
            .notes()
            .iter()
            .filter(|note| self.selected.contains(&note.id))
            .map(|note| {
                let language = note
                    .attributes
                    .get("languageOverride")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.is_empty())
                    .map_or(Ok(inherited), |value| {
                        Language::parse(value).ok_or_else(|| format!("Unsupported language: {value}"))
                    })?;
                let legacy = note.has_legacy_phonemes();
                let original = if legacy {
                    let converter = crate::synthesis::phone_conversion::PhoneConversion::discover(
                        std::path::Path::new(""),
                        None,
                    )
                    .map_err(|error| error.to_string())?;
                    let tokens = note
                        .phonemes
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    converter
                        .direction(0, language.id(), &tokens)
                        .map_err(|error| error.to_string())?
                        .join(" ")
                } else {
                    note.phonemes.clone()
                };
                let old = !legacy
                    && note
                        .attributes
                        .get("phoneset")
                        .and_then(serde_json::Value::as_str)
                        == Some("xsampa");
                let text = if old == xsampa || original.trim().is_empty() {
                    original
                } else {
                    catalog.convert(language, &original, xsampa)?
                };
                Ok((note.id, text))
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.edit_selected_notes("Change phoneme notation", |note| {
            if let Some((_, text)) = replacements.iter().find(|(id, _)| *id == note.id) {
                note.phonemes.clone_from(text);
                note.extra.remove("rynthvLegacyPhonemes");
                if xsampa {
                    note.attributes.insert("phoneset".into(), "xsampa".into());
                } else {
                    note.attributes.remove("phoneset");
                }
                // Alphabet changes keep phoneme ownership, timing and strength.
            }
        });
        Ok(())
    }
    pub fn set_note_phonemes(&mut self, group_id: &str, notes: &[u64], phonemes: &str) {
        let value = phonemes.split_whitespace().collect::<Vec<_>>().join(" ");
        self.begin("Edit the phonemes");
        if let Some(group) = self.project.group_mut(group_id) {
            for note in &mut group.notes {
                if notes.contains(&note.id)
                    && (note.phonemes != value || note.has_legacy_phonemes())
                {
                    if note.has_legacy_phonemes() {
                        note.attributes.insert("phoneset".into(), "system".into());
                    }
                    note.phonemes.clone_from(&value);
                    note.extra.remove("rynthvLegacyPhonemes");
                    note.attributes.remove("phonemes");
                }
            }
        }
        self.finish();
    }

    pub fn set_note_language(&mut self, language: Option<Language>) {
        self.set_note_language_choice(language, None);
    }

    pub fn set_note_advanced_language(&mut self, model: &str) {
        self.set_note_language_choice(None, Some(model));
    }

    fn set_note_language_choice(&mut self, language: Option<Language>, model: Option<&str>) {
        self.edit_selected_notes("Change Note Language", |note| {
            let current_language = note.attributes.get("languageOverride").cloned();
            let current_alphabet = note.attributes.get("phoneset").cloned();
            let old_model = note.attributes.remove("advancedDictionary");
            if let Some(id) = model {
                note.attributes.insert("advancedDictionary".into(), id.into());
            }
            if let Some(language) = language {
                note.attributes
                    .insert("languageOverride".into(), language.id().into());
                note.attributes.remove("phoneset");
            } else {
                note.attributes.remove("languageOverride");
                note.attributes.remove("phoneset");
            }
            if old_model.as_ref() != note.attributes.get("advancedDictionary")
                || current_language.as_ref() != note.attributes.get("languageOverride")
                || current_alphabet.as_ref() != note.attributes.get("phoneset")
            {
                note.phonemes.clear();
                note.attributes.remove("phonemes");
            }
        });
    }

    pub fn set_note_dialect(&mut self, dialect: crate::model::VietnameseDialect) {
        self.edit_selected_notes("Change Vietnamese Dialect", |note| match dialect {
            crate::model::VietnameseDialect::Northern => {
                note.attributes.remove(crate::model::VIETNAMESE_DIALECT_ATTRIBUTE);
            }
            crate::model::VietnameseDialect::Southern => {
                note.attributes
                    .insert(crate::model::VIETNAMESE_DIALECT_ATTRIBUTE.into(), dialect.id().into());
            }
        });
    }

    pub fn set_even_syllables(&mut self, even: bool) {
        self.edit_selected_notes("Adjust Syllable Distribution", |note| {
            note.attributes
                .insert("evenSyllableDuration".into(), even.into());
        });
    }

    fn edit_selected_notes(&mut self, label: &str, mut edit: impl FnMut(&mut crate::model::Note)) {
        if self.selected.is_empty() {
            return;
        }
        self.begin(label);
        let selected = self.selected.clone();
        if let Some(group) = self.group_mut() {
            for note in &mut group.notes {
                if selected.contains(&note.id) {
                    edit(note);
                }
            }
        }
        self.finish();
    }
}
