use super::{
    PreparedTree, PreparedVoice, Result, VoiceConfiguration, VoiceError,
    standard::{StdResources, StdVoice},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn bytes(hash: &mut Sha256, value: &[u8]) {
    hash.update((value.len() as u64).to_le_bytes());
    hash.update(value);
}

fn resource(hash: &mut Sha256, path: &Path) -> Result<()> {
    resource_tree(hash, path, &mut HashSet::new())
}

fn resource_tree(hash: &mut Sha256, path: &Path, ancestors: &mut HashSet<PathBuf>) -> Result<()> {
    if path.is_dir() {
        let directory = path.canonicalize()?;
        if !ancestors.insert(directory.clone()) {
            return Err(VoiceError::new("Resource directory contains a cycle"));
        }
        hash.update([0]);
        let mut entries = fs::read_dir(path)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        entries.sort();
        hash.update((entries.len() as u64).to_le_bytes());
        for entry in entries {
            bytes(
                hash,
                entry.file_name().unwrap_or_default().as_encoded_bytes(),
            );
            resource_tree(hash, &entry, ancestors)?;
        }
        ancestors.remove(&directory);
        return Ok(());
    }
    let mut file = fs::File::open(path)?;
    hash.update([1]);
    hash.update(file.metadata()?.len().to_le_bytes());
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(())
}

fn model(tree: &PreparedTree) -> Result<[u8; 32]> {
    tree.cache_fingerprint
        .get_or_init(|| {
            let mut hash = Sha256::new();
            hash.update((tree.root_index() as u64).to_le_bytes());
            hash.update([u8::from(tree.legacy_numeric())]);
            hash.update((tree.nodes().len() as u64).to_le_bytes());
            hash.update(tree.source_fingerprint());
            for (index, node) in tree.nodes().iter().enumerate() {
                hash.update((index as u64).to_le_bytes());
                hash.update((node.resource_index as u64).to_le_bytes());
                hash.update(node.type_id);
                hash.update((node.children.len() as u64).to_le_bytes());
                for child in &node.children {
                    hash.update((*child as u64).to_le_bytes());
                }
            }
            Ok(hash.finalize().into())
        })
        .clone()
}

fn configuration(hash: &mut Sha256, configuration: &VoiceConfiguration) -> Result<()> {
    let encoded =
        serde_json::to_vec(configuration).map_err(|error| VoiceError::new(error.to_string()))?;
    bytes(hash, &encoded);
    // An omitted legacy setting inherits the model payload, which can differ from
    // the displayed default. Keep omission distinct from an explicit override.
    if configuration.family == super::VoiceFamily::Sv1 {
        let config = &configuration.sv1_features.f0_configs;
        for value in [
            config.temperature_override,
            config.position_scale_override,
            config.flagged_temperature_scale_override,
        ] {
            match value {
                Some(value) => {
                    hash.update([1]);
                    hash.update(value.to_bits().to_le_bytes());
                }
                None => hash.update([0]),
            }
        }
    }
    Ok(())
}

fn independent_duration(hash: &mut Sha256) -> Result<()> {
    bytes(hash, b"independent-duration");
    let module = crate::synthesis::duration_models::module_path().map_err(VoiceError::new)?;
    resource(hash, &module)?;
    let data = module.with_extension("json");
    match fs::metadata(&data) {
        Ok(_) => {
            hash.update([1]);
            resource(hash, &data)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => hash.update([0]),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub(crate) fn prepared(
    voice: &PreparedVoice,
    config: &VoiceConfiguration,
    dictionaries: &Path,
    conversion: Option<&str>,
) -> Result<String> {
    let mut hash = Sha256::new();
    configuration(&mut hash, config)?;
    hash.update([
        u8::from(voice.dds_half_precision_language),
        u8::from(voice.retained_acoustic_noise_only),
    ]);
    for role in ["duration", "f0", "timbre", "vocoder"] {
        bytes(&mut hash, role.as_bytes());
        if role == "duration" && voice.uses_independent_timing() {
            independent_duration(&mut hash)?;
        } else {
            hash.update(model(voice.model(role)?)?);
        }
    }
    resource(&mut hash, dictionaries)?;
    bytes(&mut hash, conversion.unwrap_or_default().as_bytes());
    Ok(super::hex(&hash.finalize()))
}

pub(crate) fn standard(voice: &StdVoice) -> Result<String> {
    let mut hash = Sha256::new();
    configuration(&mut hash, &voice.configuration)?;
    match &voice.resources {
        StdResources::R1 {
            metadata,
            data,
            language_directory,
            renderer_library,
        } => {
            for path in [metadata, data, language_directory, renderer_library] {
                resource(&mut hash, path)?;
            }
        }
        StdResources::R2 {
            bank,
            classifier_directory,
            f0_model,
        } => {
            for path in [bank, classifier_directory, f0_model] {
                resource(&mut hash, path)?;
            }
        }
    }
    Ok(super::hex(&hash.finalize()))
}
