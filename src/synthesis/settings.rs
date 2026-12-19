use super::voice::{VoiceCatalog, VoiceRevision};
mod duration_keys;
mod phoneme_data;
mod phoneme_detection;
pub use phoneme_data::{PhonemeData,PhonemeVersion};
pub use phoneme_detection::DetectedPhonemeData;
pub use duration_keys::VoiceDurationKeyOverride;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceSelection {
    pub database_id: String,
    pub revision: VoiceRevision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SynthesisSettings {
    #[serde(default)]
    pub instruments: super::instruments::InstrumentSettings,
    #[serde(default)]
    pub experiments: super::experiments::ExperimentalSettings,
    pub databases: Option<PathBuf>,
    pub sv1_databases: Option<PathBuf>,
    #[serde(default)]
    pub voice_sources: Vec<PathBuf>,
    #[serde(default)]
    pub audio_converter: Option<PathBuf>,
    #[serde(default)]
    pub phoneme_data: PhonemeData,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phoneme_sources: Vec<PathBuf>,
    #[serde(default)]
    pub phone_conversion: Option<PathBuf>,
    #[serde(default)]
    pub r2_vocoder: Option<PathBuf>,
    #[serde(default)]
    pub r2_vocoder_voice: Option<VoiceSelection>,
    #[serde(default)]
    pub vocoder_r3: bool,
    #[serde(default)]
    pub r2_ai_flat_databases: Option<PathBuf>,
    #[serde(default)]
    pub r2_ai_flat_models: Option<PathBuf>,
    pub selected_voice: Option<VoiceSelection>,
    #[serde(default)]
    pub duration_key_override_enabled: bool,
    #[serde(default = "default_duration_key")]
    pub duration_key_override_value: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voice_duration_key_overrides: Vec<VoiceDurationKeyOverride>,
}

fn default_duration_key() -> u64 {
    0
}

impl Default for SynthesisSettings {
    fn default() -> Self {
        Self {
            instruments: Default::default(),
            experiments: Default::default(),
            databases: None, sv1_databases: None, phoneme_data:Default::default(), phoneme_sources: Vec::new(), r2_ai_flat_databases:None, r2_ai_flat_models:None, selected_voice: None,
            voice_sources: Vec::new(),
            audio_converter: None, phone_conversion: None, r2_vocoder: None, r2_vocoder_voice: None, vocoder_r3: false,
            duration_key_override_enabled: false, duration_key_override_value: default_duration_key(),
            voice_duration_key_overrides: Vec::new(),
        }
    }
}

impl SynthesisSettings {
    pub fn duration_key_override(&self) -> Option<u64> {
        self.duration_key_override_enabled.then_some(self.duration_key_override_value)
    }

    pub fn canonical_same(left: &Path, right: &Path) -> bool {
        let a = fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf());
        let b = fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf());
        a == b
    }

    /// Unified user-configured extra voice folders (merging any legacy split path fields).
    pub fn voice_folders(&self) -> Vec<PathBuf> {
        let default_root = super::install::voices_root().ok();
        let mut folders = Vec::new();
        for path in [
            self.databases.as_deref(),
            self.sv1_databases.as_deref(),
            self.r2_ai_flat_databases.as_deref(),
        ]
        .into_iter()
        .flatten()
        .chain(self.voice_sources.iter().map(PathBuf::as_path))
        {
            if default_root.as_deref().is_some_and(|root| Self::canonical_same(root, path)) {
                continue;
            }
            if !folders.iter().any(|existing: &PathBuf| Self::canonical_same(existing, path)) {
                folders.push(path.to_path_buf());
            }
        }
        folders
    }

    pub fn database_roots(&self) -> impl Iterator<Item = (&'static str, &Path)> {
        [
            ("R3 AI 2", self.databases.as_deref()),
            ("R2 AI", self.sv1_databases.as_deref()),
            ("R2 AI Flat",self.r2_ai_flat_databases.as_deref()),
        ]
        .into_iter()
        .filter_map(|(label, path)| path.map(|path| (label, path)))
        .chain(self.voice_sources.iter().map(|path|("",path.as_path())))
    }

    /// Every voice root to scan: RynthVX's default voices folder plus user-added folders.
    pub fn scan_roots(&self) -> Vec<(&'static str, PathBuf)> {
        let mut roots = Vec::new();
        if let Ok(default_root) = super::install::voices_root() {
            roots.push(("", default_root));
        }
        for path in self.voice_folders() {
            roots.push(("", path));
        }
        roots
    }

    pub fn has_databases(&self) -> bool {
        !self.voice_folders().is_empty() || super::install::root().is_ok()
    }

    pub fn path() -> Result<PathBuf, String> {
        crate::settings_store::path("synthesis.json")
    }

    pub fn load() -> Result<Self, String> {
        let path = Self::path()?;
        crate::settings_store::load_with_repair(&path, crate::settings_store::recover_fields::<Self>).map_err(|error| crate::lformat!(
            "Your resource settings could not be opened. Voice and instrument paths are temporarily unavailable. Your saved file has been kept and will not be overwritten.\n\nSettings file: {}\n\nCause: {}",
            path.display(), error
        ))
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path()?;

        Self::load()?;
        crate::settings_store::save(&path, self)
    }

    pub fn selected_directory(&self) -> Result<PathBuf, String> {
        if !self.has_databases() {
            return Err("No voice directory configured.".to_owned());
        }
        let selected = self
            .selected_voice
            .as_ref()
            .ok_or_else(|| "No voice selected.".to_owned())?;
        let mut directories = Vec::new();
        let mut errors = Vec::new();
        for (label, root) in self.scan_roots() {
            match VoiceCatalog::scan(&root) {
                Ok(catalog) => {
                    directories.extend(catalog.entries.into_iter().filter_map(|entry| {
                        (entry.database_id == selected.database_id
                            && entry.revision == selected.revision)
                            .then_some(entry.directory)
                    }))
                }
                Err(error) => errors.push(format!("{label} {}：{error}", root.display())),
            }
        }
        directories.sort();
        directories.dedup();
        match directories.len() {
            1 => Ok(directories.pop().expect("one selected directory")),
            0 => {
                let mut message = format!(
                    "Voice {}/{} is not in the configured voice directories.",
                    selected.database_id, selected.revision
                );
                if !errors.is_empty() {
                    message.push('\n');
                    message.push_str(&errors.join("\n"));
                }
                Err(message)
            }
            _ => Err(format!(
                "Voice {}/{} matches multiple files; check the voice directory configuration.",
                selected.database_id, selected.revision
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_folders_merges_legacy_split_paths_and_deduplicates() {
        let dir = std::env::temp_dir().join("rynthvx-unified-folders-test");
        let a = dir.join("a");
        let b = dir.join("b");
        let settings = SynthesisSettings {
            databases: Some(a.clone()),
            sv1_databases: Some(b.clone()),
            r2_ai_flat_databases: Some(a.clone()),
            voice_sources: vec![b.clone(), dir.join("c")],
            ..Default::default()
        };
        assert_eq!(settings.voice_folders(), vec![a, b, dir.join("c")]);
        assert!(
            settings
                .scan_roots()
                .first()
                .is_some_and(|(_, root)| root.ends_with("Voices"))
        );
    }
}
