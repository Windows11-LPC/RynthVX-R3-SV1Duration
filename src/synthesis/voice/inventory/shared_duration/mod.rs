mod compatibility;
mod library;

use crate::synthesis::{
    duration_models,
    voice::{
        PreparedVoice, Result, VoiceError, VoiceFamily,
        preparation::{PreparedFile, PreparedModel},
    },
};
use std::{path::Path, sync::Arc};

pub(super) fn attach(voice: &mut PreparedVoice, directory: &Path) -> Result<()> {
    if !matches!(voice.family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible) {
        return Ok(());
    }
    let mut local = None;
    for file in &voice.files {
        for model in &file.trees {
            if model.role == "duration"
                && compatibility::matches(voice, &model.tree).unwrap_or(false)
            {
                local = Some(Arc::clone(&model.tree));
                break;
            }
        }
        if local.is_some() {
            break;
        }
    }
    // Keep the selected local tree and all non-duration stages. Invalid local
    // duration files remain untouched on disk and cannot shadow the replacement.
    for file in &mut voice.files {
        file.trees.retain(|model| {
            model.role != "duration"
                || local
                    .as_ref()
                    .is_some_and(|tree| Arc::ptr_eq(tree, &model.tree))
        });
    }
    if local.is_some() {
        return Ok(());
    }
    let shared = duration_models::directory().map_err(VoiceError::new)?;
    for candidate in library::candidates(&shared)? {
        if !compatibility::matches(voice, &candidate.tree).unwrap_or(false) {
            continue;
        }
        let (path, _) =
            duration_models::copy_into(&candidate.path, directory).map_err(VoiceError::new)?;
        let installed = library::read(&path)?
            .into_iter()
            .find(|model| compatibility::matches(voice, &model.tree).unwrap_or(false))
            .ok_or_else(|| {
                VoiceError::new("Copied duration model is incompatible with this voice")
            })?;
        voice.files.push(PreparedFile {
            name: path.display().to_string(),
            trees: vec![PreparedModel {
                role: "duration",
                tree: installed.tree,
            }],
        });
        break;
    }
    Ok(())
}

pub(super) fn import(root: &Path) -> Result<usize> {
    let shared = duration_models::directory().map_err(VoiceError::new)?;
    let mut copied = 0;
    for path in duration_models::model_files(root)? {
        // Corrupt and unrelated files in an official library cannot seed the
        // shared pool. Each usable standalone model is retained independently.
        let Ok(models) = library::read(&path) else {
            continue;
        };
        if !models.is_empty() {
            copied += usize::from(
                duration_models::copy_into(&path, &shared)
                    .map_err(VoiceError::new)?
                    .1,
            );
        }
    }
    Ok(copied)
}
