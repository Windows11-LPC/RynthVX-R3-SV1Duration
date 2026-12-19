mod container;

pub(super) use container::NofsArchive;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use super::{
    Result, VoiceError,
    config::VoiceConfiguration,
    embedded::{self, types},
};

const MAX_METADATA_BYTES: usize = 64 * 1024;
pub(super) const MAX_MODEL_BYTES: usize = 512 * 1024 * 1024;

pub(super) struct Description {
    pub configuration: VoiceConfiguration,
    pub models: Vec<(usize, &'static str)>,
}

pub(super) fn paths(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|path| is_file(path));
    paths.sort();
    Ok(paths)
}

pub(super) fn is_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("nofs"))
}

pub(super) fn database_id(path: &Path) -> Result<String> {
    let resolved = fs::canonicalize(path)?;
    let directory = resolved
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| VoiceError::new("SV1 voice path has no valid database directory"))?;
    Ok(format!("sv1:{directory}"))
}

pub(super) fn describe(archive: &mut NofsArchive) -> Result<Description> {
    let mut metadata = BTreeMap::new();
    let mut metadata_bytes = 0usize;
    let mut models = BTreeMap::new();
    let mut best_f0_rank = 0u8;
    for index in 0..archive.records.len() {
        let key = archive.records[index].key.clone();
        if key.starts_with(b".") || key == b"f0model-configs" {
            let name = std::str::from_utf8(&key)
                .map_err(|_| VoiceError::new("SV1 public metadata key is not UTF-8"))?;
            let value = archive.read(index, MAX_METADATA_BYTES - metadata_bytes)?;
            metadata_bytes += value.len();
            metadata.insert(
                name.to_owned(),
                String::from_utf8(value)
                    .map_err(|_| VoiceError::new("SV1 public metadata value is not UTF-8"))?,
            );
        } else if let Some(rank) = f0_dds_rank(&key) {
            let header = archive.prefix(index, 28)?;
            if embedded::root_type(&header)? != types::F0_WRAPPER_TYPE_ID {
                return Err(VoiceError::new("Unsupported SV1 model type"));
            }
            if rank == best_f0_rank {
                return Err(VoiceError::new(
                    "SV1 model resources have ambiguous stage roles",
                ));
            }
            if rank > best_f0_rank {
                best_f0_rank = rank;
                models.insert("f0", index);
            }
        } else if model_key(&key) {
            let header = archive.prefix(index, 28)?;
            let role = match embedded::root_type(&header)? {
                types::DURATION_TYPE_ID => "duration",
                types::F0_WRAPPER_TYPE_ID => "f0",
                types::TIMBRE_TYPE_ID => "timbre",
                types::VOCODER_TYPE_ID => "vocoder",
                _ => return Err(VoiceError::new("Unsupported SV1 model type")),
            };
            if role == "f0" || models.insert(role, index).is_some() {
                return Err(VoiceError::new(
                    "SV1 model resources have ambiguous stage roles",
                ));
            }
        }
    }
    let missing = ["duration", "f0", "timbre", "vocoder"]
        .into_iter()
        .filter(|role| !models.contains_key(role))
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(VoiceError::new(format!(
            "SV1 voice lacks a supported local model: {}",
            missing.join("、")
        )));
    }
    Ok(Description {
        configuration: VoiceConfiguration::from_nofs(metadata)?,
        models: models
            .into_iter()
            .map(|(role, index)| (index, role))
            .collect(),
    })
}

fn f0_dds_rank(key: &[u8]) -> Option<u8> {
    match key {
        b"f0model-dds3" => Some(3),
        b"f0model-dds2" => Some(2),
        b"f0model-dds" => Some(1),
        _ => None,
    }
}

fn model_key(key: &[u8]) -> bool {
    key.len() == 29
        && key.starts_with(&[0xb3, 0xd8, 0x12, 0x6b, 0x21, 0x18, 0x3f, 0x76])
        && key.ends_with(&[0x06, 0x25, 0x88, 0x49, 0xbd])
}

#[cfg(test)]
mod tests {
    use super::f0_dds_rank;

    #[test]
    fn dds_f0_keys_prefer_highest_generation() {
        assert!(f0_dds_rank(b"f0model-dds3") > f0_dds_rank(b"f0model-dds2"));
        assert!(f0_dds_rank(b"f0model-dds2") > f0_dds_rank(b"f0model-dds"));
        assert_eq!(f0_dds_rank(b"f0model-g5"), None);
    }
}
