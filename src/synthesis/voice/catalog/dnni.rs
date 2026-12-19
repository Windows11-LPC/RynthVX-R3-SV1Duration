use super::{
    VoiceAvailability, VoiceCatalog, VoiceCatalogEntry, metadata::MetadataIndex, resource,
};
use crate::synthesis::voice::{Result, VoiceFamily, VoiceRevision, format::FormatContext};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn scan(
    database: &Path,
    database_id: uuid::Uuid,
    catalog: &mut VoiceCatalog,
    metadata: &MetadataIndex,
) -> Result<()> {
    let revisions = match fs::read_dir(database) {
        Ok(revisions) => revisions,
        Err(error) => {
            catalog
                .warnings
                .push(format!("Could not read voice {database_id}: {error}"));
            return Ok(());
        }
    };
    for revision in revisions {
        let revision = revision?;
        if !revision.file_type()?.is_dir() {
            continue;
        }
        let Ok(version) = revision
            .file_name()
            .to_string_lossy()
            .parse::<VoiceRevision>()
        else {
            continue;
        };
        catalog.entries.extend(self::revision(
            revision.path(),
            database_id,
            version,
            metadata,
        ));
    }
    Ok(())
}

pub(super) fn revision(
    directory: PathBuf,
    database_id: uuid::Uuid,
    version: VoiceRevision,
    metadata: &MetadataIndex,
) -> Option<VoiceCatalogEntry> {
    if crate::synthesis::dnni_kind::instrument_directory(&directory) {
        return None;
    }
    let mut entry = VoiceCatalogEntry {
        configuration: None,
        database_id: database_id.to_string(),
        revision: version,
        model_version: None,
        family: None,
        directory,
        display_name: database_id.to_string(),
        vendor: String::new(),
        localized_names: Default::default(),
        localized_vendors: Default::default(),
        genres: Vec::new(),
        gender: None,
        pitch_range: None,
        languages: Vec::new(),
        icon: None,
        portrait: None,
        availability: VoiceAvailability::Loadable,
    };
    match resource::configuration(&entry.directory, &FormatContext::dnni_v3()) {
        Ok(configuration) => {
            entry.configuration = Some(configuration.metadata);
            entry.model_version = Some(configuration.model_version);
            let family = if configuration.model_version == 1 {
                VoiceFamily::Sv2Compatible
            } else {
                VoiceFamily::Sv2
            };
            entry.family = Some(family);
            let missing = configuration.models.missing(configuration.model_version);
            if configuration.version != version.to_string() {
                entry.availability =
                    VoiceAvailability::Unsupported("Voice configuration revision does not match its directory revision".to_owned());
            } else if missing == ["Duration"] {
                entry.availability = if configuration.model_version == 2 {
                    if crate::synthesis::duration_models::available() {
                        VoiceAvailability::IndependentTiming
                    } else {
                        VoiceAvailability::Unsupported(
                            crate::synthesis::duration_models::MISSING.to_owned(),
                        )
                    }
                } else {
                    match super::super::VoiceInventory::validate_shared_duration(&entry.directory) {
                        Ok(()) => VoiceAvailability::Loadable,
                        Err(error) => VoiceAvailability::Unsupported(error.to_string()),
                    }
                };
            } else if !missing.is_empty() {
                entry.availability = VoiceAvailability::Unsupported(format!(
                    "Local {} model is missing; the installed files cannot synthesize on this device",
                    missing.join("、")
                ));
            }
            entry.display_name = configuration.name;
            entry.vendor = configuration.vendor;
            entry.languages = configuration.languages;
            entry.icon = configuration.icon;
            entry.portrait = configuration.portrait;
            if let Some(display) = metadata.lookup(&entry.display_name, &entry.vendor) {
                entry.genres.clone_from(&display.genres);
                entry.gender.clone_from(&display.gender);
                entry.pitch_range.clone_from(&display.pitch_range);

                if !display.languages.is_empty() {
                    entry.languages.clone_from(&display.languages);
                }
                if entry.icon.is_none() {
                    entry.icon = display
                        .icon_path
                        .clone()
                        .and_then(|path| super::VoiceArtwork::from_file(path).ok());
                }
            }
        }
        Err(error) => {
            entry.availability = VoiceAvailability::Unsupported(error.to_string());
        }
    }
    Some(entry)
}
