mod location;
mod storage;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use super::{Result, VoiceError, platform};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Context {
    voices: Vec<VoiceContext>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VoiceContext {
    voice_name: String,
    model_version: u8,
    identity: u64,

    #[serde(default)]
    machine_fingerprint: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    session_file: Option<PathBuf>,
}

pub(super) fn read_source(voice_name: &str, model_version: u8, path: &Path) -> Result<u64> {
    let context = storage::load_source(path)?;
    find(&context, voice_name, model_version)
        .map(|entry| entry.identity)
        .ok_or_else(|| {
            VoiceError::new(format!(
                "The selected file has no model context for {voice_name} (model version {model_version})."
            ))
        })
}

pub(super) fn save_bound(voice_name: &str, model_version: u8, identity: u64) -> Result<PathBuf> {
    save(
        voice_name,
        model_version,
        identity,
        Some(machine_fingerprint()?),
        None,
    )
}

pub(super) fn save_manual(voice_name: &str, model_version: u8, identity: u64) -> Result<PathBuf> {
    save(voice_name, model_version, identity, None, None)
}

pub(super) fn save_session(voice_name: &str, model_version: u8, identity: u64, source: &Path) -> Result<PathBuf> {
    let source = source.canonicalize()?;
    save(voice_name, model_version, identity, None, Some(source))
}

fn save(
    voice_name: &str,
    model_version: u8,
    identity: u64,
    machine_fingerprint: Option<String>,
    session_file: Option<PathBuf>,
) -> Result<PathBuf> {
    let entry = VoiceContext {
        voice_name: voice_name.to_owned(),
        model_version,
        identity,
        machine_fingerprint,
        session_file,
    };
    let path = context_path()?;
    storage::save(&path, entry)?;
    Ok(path)
}

fn find<'a>(context: &'a Context, voice_name: &str, model_version: u8) -> Option<&'a VoiceContext> {
    context
        .voices
        .iter()
        .find(|entry| entry.voice_name == voice_name && entry.model_version == model_version)
}

fn validate(context: &Context) -> Result<()> {
    for (index, entry) in context.voices.iter().enumerate() {
        let invalid_fingerprint = entry.machine_fingerprint.as_ref().is_some_and(|value| {
            value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
        if entry.session_file.as_ref().is_some_and(|path| !path.is_absolute())
            || entry.voice_name.trim().is_empty()
            || !matches!(entry.model_version, 1 | 2)
            || invalid_fingerprint
            || context.voices[..index].iter().any(|previous| {
                previous.voice_name == entry.voice_name
                    && previous.model_version == entry.model_version
            })
        {
            return Err(VoiceError::new(
                "Model context records are invalid or contain duplicate voices.",
            ));
        }
    }
    Ok(())
}

fn context_path() -> Result<PathBuf> {
    crate::platform::context_directory()
        .map(|directory| directory.join("context.json"))
        .map_err(VoiceError::new)
}

fn machine_fingerprint() -> Result<String> {
    let mut machine = platform::machine_identity()?;
    let digest = Sha256::digest(machine.as_bytes());
    machine.zeroize();
    Ok(super::super::hex(&digest))
}
