//! R3 voice and instrument models: `<id>/<revision>/*.dnni`.
//!
//! A model file does not record which voice or instrument it belongs to; that comes only from
//! the `<id>/<revision>` folders it sits in. Files outside that layout are refused rather than
//! installed under an invented ID, which would not match projects that use the bank.

use super::{Installed, Kind, file_name, folders, place, staged};
use crate::synthesis::{
    dnni_kind::{self, DnniKind},
    voice::VoiceRevision,
};
use std::path::{Path, PathBuf};

pub(super) fn install_file(path: &Path) -> Result<Installed, String> {
    let kind = model_kind(path)?;
    let name = file_name(path);
    let (id, revision) = path
        .parent()
        .and_then(|revision| Some((identifier(revision.parent()?)?, revision_name(revision)?)))
        .ok_or_else(|| {
            crate::lformat!(
                "Can't tell which voice or instrument {} belongs to. Drop the folder named with its ID instead.",
                name
            )
        })?;
    let source = path.parent().expect("checked above");
    staged(|staging| {
        let assembled = staging.join(&revision);
        std::fs::create_dir_all(&assembled).map_err(|e| e.to_string())?;
        // The model plus the revision's small metadata files; other models stay with the user.
        for entry in std::fs::read_dir(source).map_err(|e| e.to_string())?.filter_map(Result::ok) {
            let file = entry.path();
            let metadata = file.is_file() && !is_model(&file);
            if file == path || metadata {
                std::fs::copy(&file, assembled.join(entry.file_name()))
                    .map_err(|e| format!("Cannot copy {}: {e}", file.display()))?;
            }
        }
        prepare_duration(kind, &assembled)?;
        place(&assembled, &folders::folder(kind)?.join(&id).join(&revision), &name)?;
        Ok(Installed { name: name.clone(), kind })
    })
}

pub(super) fn install_folder(path: &Path) -> Result<Installed, String> {
    let name = file_name(path);
    let unsupported = || crate::lformat!("{} is not a voice package or model RynthVX can install.", name);
    if let Some(id) = identifier(path) {
        let revisions: Vec<PathBuf> = subfolders(path).into_iter().filter(|r| revision_name(r).is_some()).collect();
        let kind = revisions.iter().find_map(|revision| folder_kind(revision)).ok_or_else(unsupported)?;
        let target = folders::folder(kind)?.join(&id);
        let fresh: Vec<_> = revisions
            .iter()
            .filter(|revision| !target.join(revision.file_name().unwrap_or_default()).exists())
            .collect();
        if fresh.is_empty() {
            return Err(crate::lformat!("{} is already installed.", name));
        }
        return staged(|staging| {
            for revision in fresh {
                let revision_name = file_name(revision);
                let assembled = staging.join(&revision_name);
                super::copy_dir(revision, &assembled)?;
                prepare_duration(kind, &assembled)?;
                place(&assembled, &target.join(&revision_name), &name)?;
            }
            Ok(Installed { name: name.clone(), kind })
        });
    }
    let revision = revision_name(path).ok_or_else(unsupported)?;
    let id = path.parent().and_then(identifier).ok_or_else(|| {
        crate::lformat!(
            "Can't tell which voice or instrument {} belongs to. Drop the folder named with its ID instead.",
            name
        )
    })?;
    let kind = folder_kind(path).ok_or_else(unsupported)?;
    staged(|staging| {
        let assembled = staging.join(&revision);
        super::copy_dir(path, &assembled)?;
        prepare_duration(kind, &assembled)?;
        place(&assembled, &folders::folder(kind)?.join(&id).join(&revision), &name)?;
        Ok(Installed { name: name.clone(), kind })
    })
}

fn model_kind(path: &Path) -> Result<Kind, String> {
    match dnni_kind::read(path) {
        Ok(DnniKind::Voice) => Ok(Kind::R3Voice),
        Ok(DnniKind::Instrument) => Ok(Kind::Instrument),
        _ => Err(crate::lformat!("{} is not a voice package or model RynthVX can install.", file_name(path))),
    }
}

/// The kind of the first recognised model in a revision folder.
fn folder_kind(revision: &Path) -> Option<Kind> {
    let mut models: Vec<PathBuf> = std::fs::read_dir(revision)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| is_model(path))
        .collect();
    models.sort();
    models.iter().find_map(|path| model_kind(path).ok())
}

fn is_model(path: &Path) -> bool {
    path.is_file() && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("dnni"))
}

/// Whether every revision inside the `<id>` folder `path` is already in the library.
pub(super) fn is_installed(path: &Path) -> bool {
    let Some(id) = identifier(path) else {
        return false;
    };
    subfolders(path)
        .iter()
        .filter_map(|revision| Some((revision_name(revision)?, folder_kind(revision)?)))
        .all(|(revision, kind)| folders::folder(kind).is_ok_and(|target| target.join(&id).join(revision).exists()))
}

fn identifier(folder: &Path) -> Option<String> {
    let name = folder.file_name()?.to_str()?;
    uuid::Uuid::parse_str(name).ok().map(|_| name.to_owned())
}

fn revision_name(folder: &Path) -> Option<String> {
    let name = folder.file_name()?.to_str()?;
    name.parse::<VoiceRevision>().ok().map(|_| name.to_owned())
}

fn subfolders(path: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(path)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

fn prepare_duration(kind: Kind, directory: &Path) -> Result<(), String> {
    if kind == Kind::R3Voice { crate::synthesis::duration_models::prepare_bank(directory)?; }
    Ok(())
}
