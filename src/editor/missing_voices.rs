use crate::model::{Project, Track, singer_database};
use crate::synthesis::voice::{VoiceCatalog, VoiceCatalogEntry, VoiceFamily, VoiceRevision};
use serde_json::Value;

/// A voice referenced by a project that is not present in the voice catalog.
#[derive(Clone, PartialEq, Eq)]
pub struct MissingVoice {
    pub id: String,
    pub name: String,
    /// Number of singing tracks that use this voice (on the track or on any of its groups).
    pub tracks: usize,
}

impl MissingVoice {
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.id } else { &self.name }
    }
    fn matches(&self, database: &Value) -> bool {
        identity(database) == Some((self.id.as_str(), self.name.as_str()))
    }
}

/// The installed voice that replaces a missing one.
pub struct Replacement {
    pub database_id: String,
    pub name: String,
    pub revision: VoiceRevision,
    pub family: VoiceFamily,
}

impl Replacement {
    pub fn new(entry: &VoiceCatalogEntry) -> Option<Self> {
        Some(Self {
            database_id: entry.database_id.clone(),
            name: entry.display_name.clone(),
            revision: entry.revision,
            family: entry.family?,
        })
    }
}

fn identity(database: &Value) -> Option<(&str, &str)> {
    let text = |key| database.get(key).and_then(Value::as_str).unwrap_or("");
    let (id, name) = (text("id"), text("name"));
    (!id.is_empty() || !name.is_empty()).then_some((id, name))
}

fn singing(track: &Track) -> bool {
    !track.is_instrumental() && !track.is_instrument()
}

/// Lists every voice the project uses that the catalog cannot provide, in track order.
pub fn missing_voices(project: &Project, catalog: &VoiceCatalog) -> Vec<MissingVoice> {
    let mut found: Vec<MissingVoice> = Vec::new();
    for track in project.tracks.iter().filter(|track| singing(track)) {
        let mut counted = Vec::new();
        for reference in track.references() {
            if catalog.is_bank_installed(&track.main_ref.database, &reference.database) != Some(false) {
                continue;
            }
            let Some((id, name)) = identity(singer_database(&track.main_ref.database, &reference.database)) else {
                continue;
            };
            let index = found.iter().position(|voice| voice.id == id && voice.name == name).unwrap_or_else(|| {
                found.push(MissingVoice { id: id.into(), name: name.into(), tracks: 0 });
                found.len() - 1
            });
            if !counted.contains(&index) {
                counted.push(index);
                found[index].tracks += 1;
            }
        }
    }
    found
}

/// Installed voices offered as replacements: the newest loadable revision of each voice.
pub fn replacement_candidates(catalog: &VoiceCatalog) -> Vec<&VoiceCatalogEntry> {
    let mut candidates: Vec<&VoiceCatalogEntry> = Vec::new();
    for entry in catalog.entries.iter().filter(|e| e.family.is_some() && e.availability.is_loadable()) {
        match candidates.iter_mut().find(|c| c.database_id == entry.database_id) {
            Some(existing) if existing.revision < entry.revision => *existing = entry,
            Some(_) => {}
            None => candidates.push(entry),
        }
    }
    candidates
}

/// Points every track and group that names a missing voice at its replacement.
/// Returns whether the project changed.
pub fn replace_voices(project: &mut Project, replacements: &[(MissingVoice, Replacement)]) -> bool {
    let mut changed = false;
    for track in project.tracks.iter_mut().filter(|track| singing(track)) {
        let mut main_replaced = false;
        for (index, reference) in std::iter::once(&mut track.main_ref).chain(&mut track.groups).enumerate() {
            let Some((_, to)) = replacements.iter().find(|(missing, _)| missing.matches(&reference.database)) else {
                continue;
            };
            super::voice::write_singer(
                &mut reference.database,
                Some((&to.database_id, &to.name, to.revision, to.family)),
            );
            main_replaced |= index == 0;
            changed = true;
        }
        if !main_replaced {
            continue;
        }
        // Groups that inherit the track voice may pin a revision of the old voice.
        for group in &mut track.groups {
            if identity(&group.database).is_none()
                && let Some(database) = group.database.as_object_mut()
                && database.contains_key("version")
            {
                database.insert("version".into(), "-2".into());
            }
        }
    }
    changed
}
