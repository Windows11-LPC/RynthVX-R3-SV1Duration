use super::Editor;
use crate::model::Language;
use crate::synthesis::voice::{VoiceFamily, VoiceRevision};

impl Editor {
    pub fn voice_toggle(&self, key: &str, default: bool, inherit: bool) -> Result<(crate::model::EntityId, bool), String> {
        toggle_label(key)?;
        if self.current_track().is_instrumental() {return Err("Instrumental tracks have no voice settings".into());}
        let reference = self.active_ref().unwrap_or(&self.current_track().main_ref);
        let value = match reference.extra.get("voice").and_then(|v|v.get(key))
            .or_else(|| inherit.then(|| self.current_track().main_ref.extra.get("voice").and_then(|voice| voice.get(key))).flatten()) {
            None => default,
            Some(value) => match value.as_str() {
                Some("default") => default,
                Some("true") => true,
                Some("false") => false,
                _ => return Err("Invalid saved voice setting".into()),
            },
        };
        Ok((reference.id, value))
    }

    pub fn set_voice_toggle(&mut self, reference_id: crate::model::EntityId, key: &str, enabled: bool)
        -> Result<(), String> {
        let label=toggle_label(key)?;
        if self.is_editing() {return Err("Finish the current edit first".into());}
        if self.current_track().is_instrumental() {return Err("Instrumental tracks have no voice settings".into());}
        let reference = self.active_ref().unwrap_or(&self.current_track().main_ref);
        if reference.id != reference_id {return Err("The selected note group has changed".into());}
        let mut next = reference.extra.clone();
        next.entry("voice".into()).or_insert_with(||serde_json::json!({}))
            .as_object_mut().ok_or("voice must be an object")?
            .insert(key.into(), if enabled {"true"} else {"false"}.into());
        if next == reference.extra {return Ok(());}
        self.begin(label);
        let track = self.project.tracks.iter_mut().find(|track|track.id==self.track)
            .expect("selected track exists");
        std::iter::once(&mut track.main_ref).chain(&mut track.groups)
            .find(|reference|reference.id==reference_id).expect("validated reference").extra=next;
        self.finish();
        Ok(())
    }

    pub fn set_track_voice(
        &mut self,
        singer: Option<(&str, &str, VoiceRevision, VoiceFamily)>,
    ) -> Result<(), String> {
        if self.current_track().is_instrumental() {
            return Err("Instrumental tracks cannot select a singer".into());
        }
        let targets = self.track_edit_targets(self.track);
        if self.project.tracks.iter()
            .filter(|track| targets.contains(&track.id) && !track.is_instrument() && !track.is_instrumental())
            .flat_map(crate::model::Track::references)
            .any(|reference| !reference.database.is_object())
        {
            return Err("The track voice's database field must be an object".into());
        }
        self.begin("Change Track Singer");
        for track in self.project.tracks.iter_mut()
            .filter(|track| targets.contains(&track.id) && !track.is_instrument() && !track.is_instrumental()) {
            for reference in std::iter::once(&mut track.main_ref).chain(&mut track.groups) {
                write_singer(&mut reference.database, singer);
            }
        }
        self.finish();
        Ok(())
    }

    pub fn set_voice_language(&mut self, language: Option<Language>) -> Result<(), String> {
        self.set_voice_language_choice(language, None)
    }

    pub fn set_voice_advanced_language(&mut self, model: &str) -> Result<(), String> {
        self.set_voice_language_choice(None, Some(model))
    }

    fn set_voice_language_choice(&mut self, language: Option<Language>, model: Option<&str>) -> Result<(), String> {
        let target = self.active_ref().unwrap_or(&self.current_track().main_ref);
        let target_id = target.id;
        let database = target
            .database
            .as_object()
            .ok_or("The voice's database field must be an object")?;
        let value = language.map_or("", Language::id);
        let alphabet = language.map_or("", Language::phoneme_alphabet);
        if target.extra.get("advancedDictionary").and_then(serde_json::Value::as_str) == model
            && database
            .get("languageOverride")
            .and_then(serde_json::Value::as_str)
            == Some(value)
            && database
                .get("phonesetOverride")
                .and_then(serde_json::Value::as_str)
                == Some(alphabet)
        {
            return Ok(());
        }
        self.begin("Change Voice Language");
        let track = self
            .project
            .tracks
            .iter_mut()
            .find(|track| track.id == self.track)
            .expect("selected track exists");
        let reference = std::iter::once(&mut track.main_ref)
            .chain(&mut track.groups)
            .find(|reference| reference.id == target_id)
            .expect("selected reference exists");
        if let Some(id) = model {
            reference.extra.insert("advancedDictionary".into(), id.into());
        } else {
            reference.extra.remove("advancedDictionary");
        }
        let database = reference
            .database
            .as_object_mut()
            .expect("validated database");
        database.insert("languageOverride".into(), value.into());
        database.insert("phonesetOverride".into(), alphabet.into());
        reference.extra.remove(crate::model::AUTOMATIC_LANGUAGE_PROPERTY);
        self.finish();
        Ok(())
    }
}

fn toggle_label(key: &str) -> Result<&'static str,String> {
    match key {
        "relaxedPronunciation" => Ok("Toggle Relaxed Consonants"),
        "europeanPronunciation" => Ok("Toggle European Pronunciation"),
        crate::model::VIETNAMESE_TONE_INFLECTION_PROPERTY => Ok("Toggle Vietnamese Tone Inflections"),
        crate::synthesis::sv1_defaults::IMPROVISE_KEY => Ok("Toggle Improvise Note Attack and Release"),
        _ => Err("Unknown voice setting".into()),
    }
}

/// Writes a singer selection into a reference's `database` object; `None` clears it.
pub(super) fn write_singer(
    database: &mut serde_json::Value,
    singer: Option<(&str, &str, VoiceRevision, VoiceFamily)>,
) {
    if !database.is_object() {
        *database = serde_json::json!({});
    }
    let database = database.as_object_mut().expect("database object");
    database.remove("id");
    let (name, version, backend) = match singer {
        Some((id, name, version, family)) => {
            database.insert("id".into(), id.into());
            (name, version.to_string(), match family {
                VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible => "SVR3",
                VoiceFamily::Sv1 | VoiceFamily::R1Std | VoiceFamily::R2Std => "",
            })
        }
        None => ("", "-2".to_owned(), ""),
    };
    database.insert("name".into(), name.into());
    database.insert("version".into(), version.into());
    for key in ["language", "phoneset"] {
        database.insert(key.into(), "".into());
    }
    database.insert("backendType".into(), backend.into());
}
