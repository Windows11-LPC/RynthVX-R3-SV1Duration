//! Voice packages: native `.svpk` archives and `.sfpk` archives or unpacked folders.
//! Installed as `<voice name>/` in the R2 AI or custom-edition library folder.

use super::{Installed, Kind, folders, place, staged, zip::Archive};
use crate::synthesis::voice::VoiceCatalog;
use std::path::Path;

pub(super) fn install_archive(path: &Path) -> Result<Installed, String> {
    let mut archive = Archive::open(path)?;
    let config_name = if archive.entries.iter().any(|entry| entry.name == "package-config") {
        "package-config"
    } else { "config.json" };
    let config = archive.read(config_name)?;
    let name = voice_name(&config, path)?;
    if !archive.entries.iter().any(|entry| matches!(entry.name.as_str(), "info.nofs" | "voice.nofs")) {
        return Err(crate::lformat!("{} is not a voice package RynthVX can install.", super::file_name(path)));
    }
    staged(|staging| {
        let voice = staging.join(&name);
        archive.extract_all(&voice)?;
        settle(&voice, &name)
    })
}

pub(super) fn install_folder(path: &Path) -> Result<Installed, String> {
    let name = folder_voice_name(path)?;
    staged(|staging| {
        let voice = staging.join(&name);
        super::copy_dir(path, &voice)?;
        settle(&voice, &name)
    })
}

/// Whether the unpacked voice folder `path` is already in the R2 AI or custom-edition library.
pub(super) fn is_installed(path: &Path) -> bool {
    let Ok(name) = folder_voice_name(path) else {
        return false;
    };
    [Kind::R2Voice, Kind::R2FlatVoice]
        .into_iter()
        .any(|kind| folders::folder(kind).is_ok_and(|library| library.join(&name).exists()))
}

fn folder_voice_name(path: &Path) -> Result<String, String> {
    let config = if path.join("package-config").is_file() { "package-config" } else { "config.json" };
    match std::fs::read(path.join(config)) {
        Ok(config) => voice_name(&config, path),
        Err(_) => folder_name(&super::file_name(path)),
    }
}

/// Classifies the assembled voice and moves it into its library folder.
fn settle(voice: &Path, name: &str) -> Result<Installed, String> {
    let catalog = VoiceCatalog::scan(voice)
        .map_err(|error| crate::lformat!("{} is not a valid voice package: {}", name, error))?;
    let entry = catalog
        .entries
        .first()
        .ok_or_else(|| crate::lformat!("{} is not a voice package RynthVX can install.", name))?;
    let kind = if entry.database_id.starts_with("flat:") { Kind::R2FlatVoice } else { Kind::R2Voice };
    place(voice, &folders::folder(kind)?.join(name), name)?;
    Ok(Installed { name: name.to_owned(), kind })
}

fn voice_name(config: &[u8], path: &Path) -> Result<String, String> {
    let config: serde_json::Value = serde_json::from_slice(config)
        .map_err(|_| crate::lformat!("{} is not a voice package RynthVX can install.", super::file_name(path)))?;
    folder_name(config.get("name").or_else(|| config.get("productName")).and_then(serde_json::Value::as_str).unwrap_or_default())
}

/// The voice name made safe as a folder name.
fn folder_name(name: &str) -> Result<String, String> {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_end_matches('.').trim_end().to_owned();
    if clean.is_empty() || clean.starts_with('.') {
        return Err("The voice package has no usable name.".into());
    }
    Ok(clean)
}
