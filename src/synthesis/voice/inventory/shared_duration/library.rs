use super::super::{LoadedTree, inspect};
use crate::synthesis::{
    stages::{compatible_duration::CompatibleDurationStage, duration::DurationStage},
    voice::{PreparedTree, Result, VoiceError, archive::Archive, format::FormatContext},
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

#[derive(Clone)]
pub(super) struct Candidate {
    pub path: PathBuf,
    pub tree: Arc<PreparedTree>,
}
struct CachedFile {
    modified: Option<SystemTime>,
    bytes: u64,
    models: Vec<Candidate>,
}

pub(super) fn candidates(root: &Path) -> Result<Vec<Candidate>> {
    let paths: Vec<PathBuf> = crate::synthesis::duration_models::model_files(root)?
        .into_iter()
        .filter(|path| path.file_name().is_none_or(|name| name != "sv1_duration.dnni"))
        .collect();
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedFile>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| VoiceError::new("Shared model cache is unavailable"))?;
    cache.retain(|path, _| paths.contains(path));
    let mut models = Vec::new();
    let mut failure = None;
    for path in paths {
        let metadata = fs::metadata(&path)?;
        let modified = metadata.modified().ok();
        if let Some(cached) = cache.get(&path)
            && cached.modified == modified
            && cached.bytes == metadata.len()
        {
            models.extend(cached.models.iter().cloned());
            continue;
        }
        match read(&path) {
            Ok(prepared) => {
                models.extend(prepared.iter().cloned());
                cache.insert(
                    path,
                    CachedFile {
                        modified,
                        bytes: metadata.len(),
                        models: prepared,
                    },
                );
            }
            Err(error) => failure = Some(error),
        }
    }
    if models.is_empty()
        && let Some(error) = failure
    {
        return Err(error);
    }
    Ok(models)
}

pub(super) fn read(path: &Path) -> Result<Vec<Candidate>> {
    let archive = Arc::new(Archive::load(path, &FormatContext::dnni_v3())?);
    if !inspect::duration_only(&archive) {
        return Ok(Vec::new());
    }
    let (file, trees) = inspect::file(path, &archive)?;
    let mut prepared = Vec::new();
    for (summary, source) in file.graphs.iter().zip(&trees) {
        if summary.role != "duration" {
            continue;
        }
        let tree = match source {
            LoadedTree::Indexed(graph) => {
                let index = archive
                    .index(graph.root().resource)
                    .ok_or_else(|| VoiceError::new("Shared model root is absent"))?;
                let legacy = archive.prefix(index, 16)?[..]
                    == crate::synthesis::stages::compatible_duration::ROOT_TYPE_ID[..];
                PreparedTree::prepare_execution(Arc::clone(&archive), graph, legacy)?
            }
            LoadedTree::Embedded { resource_index } => PreparedTree::prepare_embedded_execution(
                &archive.read(*resource_index, None)?,
                true,
            )?,
        };
        if CompatibleDurationStage::validate(&tree).is_err()
            && DurationStage::prepare(&tree, 0, None).is_err()
            && DurationStage::prepare(&tree, 0, Some(0)).is_err()
        {
            continue;
        }
        prepared.push(Candidate {
            path: path.to_owned(),
            tree: Arc::new(tree),
        });
    }
    Ok(prepared)
}
