use super::{VoiceAvailability, VoiceCatalog, VoiceCatalogEntry, VoiceRevision};
use crate::{model::effective_singer_database, synthesis::settings::VoiceSelection};
use serde_json::Value;

mod selection;

impl VoiceCatalogEntry {
    pub fn selection(&self) -> VoiceSelection {
        VoiceSelection {
            database_id: self.database_id.clone(),
            revision: self.revision,
        }
    }
}

impl VoiceCatalog {
    pub fn is_bank_installed(&self, track: &Value, instance: &Value) -> Option<bool> {
        let selected = effective_singer_database(track, instance);
        let id = selected.get("id").and_then(Value::as_str).unwrap_or("");
        let name = selected.get("name").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() && name.is_empty() {
            return None;
        }
        Some(self.entries.iter().any(|e| {
            if id.is_empty() {
                e.display_name == name
                    && selection::backend_preference(e, selected.get("backendType").and_then(Value::as_str).unwrap_or("")).is_some()
            } else {
                e.database_id == id
            }
        }))
    }
    pub fn entry(&self, selection: &VoiceSelection) -> Option<&VoiceCatalogEntry> {
        self.entries
            .iter()
            .find(|e| e.database_id == selection.database_id && e.revision == selection.revision)
    }

    pub fn resolve(
        &self,
        track: &Value,
        instance: &Value,
    ) -> Result<Option<VoiceSelection>, String> {
        let selected = effective_singer_database(track, instance);
        let database = selected
            .as_object()
            .ok_or("Voice database must be an object")?;
        let text = |key| -> Result<&str, String> {
            match database.get(key) {
                None => Ok(""),
                Some(Value::String(s)) => Ok(s),
                _ => Err(format!("Voice database.{key} must be a string")),
            }
        };
        let id = text("id")?;
        let name = text("name")?;
        if id.is_empty() && name.is_empty() {
            return Ok(None);
        }
        let version = text("version")?;
        let revision = if version.is_empty() || version == "-2" {
            None
        } else {
            Some(
                version
                    .parse::<VoiceRevision>()
                    .map_err(|_| format!("Invalid voice revision: {version}"))?,
            )
        };
        let matches = self.entries.iter().filter(|e| {
            if id.is_empty() {
                e.display_name == name
            } else {
                e.database_id == id
            }
        });
        let entry = selection::choose(
            matches,
            revision,
            text("backendType")?,
            !id.is_empty(),
            name,
        )?
        .ok_or_else(|| {
            format!(
                "Voice {} (revision {}) not found; check the databases directory",
                if name.is_empty() { id } else { name },
                if version.is_empty() {
                    "Default"
                } else {
                    version
                }
            )
        })?;
        if let VoiceAvailability::Unsupported(reason) = &entry.availability {
            return Err(format!(
                "Voice {} (revision {}) is unavailable: {reason}",
                entry.display_name, entry.revision,
            ));
        }
        Ok(Some(entry.selection()))
    }
}
