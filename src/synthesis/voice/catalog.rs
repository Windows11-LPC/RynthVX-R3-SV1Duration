mod dnni;
mod artwork;
pub(super) mod metadata;
mod nofs;
mod resource;
mod flat;
mod names;
mod product;
pub use product::VoiceProductKey;

use std::{
    fs,
    path::{Path, PathBuf},
};

use rayon::prelude::*;
use serde::Serialize;

use super::{Result, VoiceFamily, VoiceRevision};
use metadata::MetadataIndex;
pub use artwork::VoiceArtwork;

#[derive(Clone, Debug, Serialize)]
pub enum VoiceAvailability {

    Loadable,
    IndependentTiming,
    Unsupported(String),
}

impl VoiceAvailability {
    pub fn is_loadable(&self) -> bool {
        matches!(self, Self::Loadable | Self::IndependentTiming)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct VoiceCatalogEntry {
    pub configuration: Option<super::config::VoiceConfiguration>,
    pub database_id: String,
    pub revision: VoiceRevision,
    pub model_version: Option<u8>,
    pub family: Option<VoiceFamily>,
    pub directory: PathBuf,
    pub display_name: String,
    pub vendor: String,
    #[serde(skip)]
    pub localized_names: std::collections::BTreeMap<String, String>,
    #[serde(skip)]
    pub localized_vendors: std::collections::BTreeMap<String, String>,
    pub genres: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    pub pitch_range: Option<String>,
    pub languages: Vec<String>,
    pub icon: Option<VoiceArtwork>,
    pub portrait: Option<VoiceArtwork>,
    pub availability: VoiceAvailability,
}

impl VoiceCatalogEntry {
    pub fn localized_display_name(&self) -> &str {
        self.localized_names.get(crate::i18n::language().key()).map_or(self.display_name.as_str(), String::as_str)
    }
    pub fn localized_vendor(&self) -> &str {
        self.localized_vendors.get(crate::i18n::language().key()).map_or(self.vendor.as_str(), String::as_str)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct VoiceCatalog {
    pub entries: Vec<VoiceCatalogEntry>,
    pub warnings: Vec<String>,
}

impl VoiceCatalog {

    pub fn scan(root: &Path) -> Result<Self> {
        let mut catalog = Self::scan_raw(root)?;
        names::localize(root, &mut catalog);
        Ok(catalog)
    }

    fn scan_raw(root: &Path) -> Result<Self> {
        let selected = root.canonicalize()?;
        let root = selected.as_path();
        let mut catalog = Self::default();
        if super::standard::is_profile(root) {
            catalog.entries.push(super::standard::StdVoice::load(root)?.catalog_entry());
            return Ok(catalog);
        }
        if let Some((entry, warnings)) = super::standard::native_entry(root)? {
            catalog.entries.push(entry);
            catalog.warnings.extend(warnings);
            return Ok(catalog);
        }
        let manifest = if root.is_dir() { root.join("manifest.json") } else { root.to_owned() };
        if super::materialized_flat::is_manifest(&manifest) {
            catalog.entries.push(flat::entry(&manifest)?);
            return Ok(catalog);
        }
        if super::nofs::is_file(root) {
            bank_entry(root, &mut catalog)?;
            return Ok(catalog);
        }
        if let Some(parent) = root.parent()
            && let Some(version) = root.file_name().and_then(|name| name.to_str())
                .and_then(|name| name.parse::<VoiceRevision>().ok())
            && let Some(id) = parent.file_name().and_then(|name| name.to_str())
                .and_then(|name| uuid::Uuid::parse_str(name).ok())
        {
            let metadata = MetadataIndex::load(parent.parent().unwrap_or(parent));
            catalog.entries.extend(dnni::revision(root.to_owned(), id, version, &metadata));
            return Ok(catalog);
        }
        if let Some(id) = root.file_name().and_then(|n| n.to_str()).and_then(|n| uuid::Uuid::parse_str(n).ok()) {
            let metadata = MetadataIndex::load(root.parent().unwrap_or(root));
            dnni::scan(root, id, &mut catalog, &metadata)?;
            if !catalog.entries.is_empty() {
                return Ok(catalog);
            }
        }
        for path in super::nofs::paths(root)? {
            bank_entry(&path, &mut catalog)?;
        }
        let metadata = MetadataIndex::load(root);
        let subdirs = child_dirs(root)?;
        let results: Vec<_> = subdirs
            .par_iter()
            .with_min_len(8)
            .map(|path| scan_bank(path, &metadata, 0))
            .collect();
        for found in results {
            catalog.entries.extend(found.entries);
            catalog.warnings.extend(found.warnings);
        }
        let mut counts = std::collections::BTreeMap::new();
        for entry in &catalog.entries {
            *counts
                .entry((entry.database_id.clone(), entry.revision))
                .or_insert(0usize) += 1;
        }
        for entry in &mut catalog.entries {
            if counts[&(entry.database_id.clone(), entry.revision)] > 1 {
                entry.availability = VoiceAvailability::Unsupported(
                    "Multiple files have the same voice revision; remove duplicates and refresh".to_owned(),
                );
            }
        }
        catalog.entries.sort_by(|left, right| {
            left.display_name.to_lowercase()
                .cmp(&right.display_name.to_lowercase())
                .then_with(||left.display_name.cmp(&right.display_name))
                .then_with(|| left.database_id.cmp(&right.database_id))
                .then_with(|| right.revision.cmp(&left.revision))
        });
        Ok(catalog)
    }
}

fn should_skip_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    name.starts_with('.')
        || name.eq_ignore_ascii_case("models")
        || name.eq_ignore_ascii_case("translations")
        || name.eq_ignore_ascii_case("meta")
        || name.eq_ignore_ascii_case("scripts")
        || name.eq_ignore_ascii_case("lua")
        || name.eq_ignore_ascii_case("plugins")
        || name.to_ascii_lowercase().starts_with("clf-data")
        || name.ends_with(".disabled")
}

fn child_dirs(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let path = entry.path();
            if !should_skip_dir(&path) {
                dirs.push(path);
            }
        }
    }
    Ok(dirs)
}

fn scan_bank(path: &Path, metadata: &MetadataIndex, depth: usize) -> VoiceCatalog {
    const MAX_CONTAINER_DEPTH: usize = 4;
    let mut catalog = VoiceCatalog::default();
    if super::standard::is_profile(path) {
        match super::standard::StdVoice::load(path) {
            Ok(voice) => catalog.entries.push(voice.catalog_entry()),
            Err(error) => catalog.warnings.push(error.to_string()),
        }
        return catalog;
    }
    match super::standard::native_entry(path) {
        Ok(Some((entry, warnings))) => {
            catalog.entries.push(entry);
            catalog.warnings.extend(warnings);
            return catalog;
        }
        Ok(None) => {}
        Err(error) => {
            catalog.warnings.push(format!("{}: {error}", path.display()));
            return catalog;
        }
    }
    let manifest = path.join("manifest.json");
    if super::materialized_flat::is_manifest(&manifest) {
        match flat::entry(&manifest) {
            Ok(entry) => catalog.entries.push(entry),
            Err(error) => catalog.warnings.push(error.to_string()),
        }
        return catalog;
    }
    if let Some(database_id) = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| uuid::Uuid::parse_str(name).ok())
    {
        if let Err(error) = dnni::scan(path, database_id, &mut catalog, metadata) {
            catalog.warnings.push(format!("{}: {error}", path.display()));
        }
        return catalog;
    }
    let mut found_nofs = false;
    match super::nofs::paths(path) {
        Ok(paths) => {
            found_nofs = !paths.is_empty();
            for path in paths {
                if let Err(error) = bank_entry(&path, &mut catalog) {
                    catalog.warnings.push(format!("{}: {error}", path.display()));
                }
            }
        }
        Err(error) => catalog.warnings.push(format!("Cannot read directory {}: {error}", path.display())),
    }
    if found_nofs || depth >= MAX_CONTAINER_DEPTH {
        return catalog;
    }
    match child_dirs(path) {
        Ok(subdirs) => {
            let local_metadata = MetadataIndex::load(path);
            let child_metadata = if local_metadata.is_empty() { metadata } else { &local_metadata };
            if subdirs.len() >= 4 {
                let nested: Vec<_> = subdirs
                    .par_iter()
                    .with_min_len(4)
                    .map(|subdir| scan_bank(subdir, child_metadata, depth + 1))
                    .collect();
                for found in nested {
                    catalog.entries.extend(found.entries);
                    catalog.warnings.extend(found.warnings);
                }
            } else {
                for subdir in subdirs {
                    let found = scan_bank(&subdir, child_metadata, depth + 1);
                    catalog.entries.extend(found.entries);
                    catalog.warnings.extend(found.warnings);
                }
            }
        }
        Err(error) => catalog.warnings.push(format!("Cannot read directory {}: {error}", path.display())),
    }
    catalog
}

fn bank_entry(path:&Path,catalog:&mut VoiceCatalog)->Result<()> {
    match super::standard::native_entry(path)? {
        Some((entry,warnings))=>{catalog.entries.push(entry);catalog.warnings.extend(warnings);},
        None=>catalog.entries.push(nofs::entry(path)?),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn scans_nested_flat_banks_inside_single_parent_folder_and_skips_models() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("rynthvx-nested-scan-{unique}"));
        let flat_bank = root.join("R2 AI Flat").join("Test Singer");
        let models = root.join("models");
        fs::create_dir_all(&flat_bank).unwrap();
        fs::create_dir_all(&models).unwrap();
        fs::write(
            flat_bank.join("info.nofs"),
            r#"{"name":"Test Singer","version":"100","vendor":"Test","language":"english"}"#,
        )
        .unwrap();
        fs::write(models.join("dummy.dnni"), b"not-a-bank").unwrap();

        let catalog = VoiceCatalog::scan(&root).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert_eq!(catalog.entries.len(), 1);
        assert_eq!(catalog.entries[0].display_name, "Test Singer");
    }
}
