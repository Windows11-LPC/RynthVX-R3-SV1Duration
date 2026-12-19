use std::{
    fs::{File, OpenOptions},
    io::Read,
    os::windows::fs::OpenOptionsExt,
    path::Path,
};

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::{OnlineContextSource, Result, VoiceError};

mod access;
mod memory;
mod native;
mod process;

use native::Handle;

pub(super) fn sources() -> Result<Vec<OnlineContextSource>> {
    let mut sources = Vec::new();
    for process_id in process::candidate_process_ids()? {

        let Ok(process) = Handle::process(process_id, false) else {
            continue;
        };
        if !access::same_user_and_session(&process).unwrap_or(false) {
            continue;
        }
        let Ok(path) = process::image_path(&process) else {
            continue;
        };
        sources.push(OnlineContextSource {
            process_id,
            label: format!(
                "Synthesizer V Studio · PID {process_id} · {}",
                path.display()
            ),
        });
    }
    sources.sort_by_key(|source| source.process_id);
    Ok(sources)
}

pub(super) fn read_field(process_id: u32) -> Result<Zeroizing<Vec<u8>>> {
    let layout = super::super::super::runtime_config::editor_context()?;
    let process = Handle::process(process_id, true)?;
    if !access::same_user_and_session(&process)? {
        return Err(VoiceError::new(
            "Model context can only be imported from the current Windows user's editor in the current session.",
        ));
    }
    let path = process::image_path(&process)?;

    let _verified_executable = verify_executable(&path, &layout.executable_sha256)?;
    let (base, size) = process::main_module(process_id, &path)?;
    if layout.singleton_offset.checked_add(size_of::<u64>()).is_none_or(|end| end > size) {
        return Err(VoiceError::new("The original editor's main module range does not match the validated version."));
    }
    let slot = base
        .checked_add(layout.singleton_offset)
        .ok_or_else(|| VoiceError::new("The original editor's main module address is invalid."))?;
    let field = memory::session_field(&process, slot, layout.identity_pointer_offset)?;

    if process::main_module(process_id, &path)? != (base, size)
        || !access::same_user_and_session(&process)?
    {
        return Err(VoiceError::new(
            "The original editor process changed during import; select the source again.",
        ));
    }
    Ok(field)
}

fn verify_executable(path: &Path, expected_sha256: &[u8; 32]) -> Result<File> {
    const FILE_SHARE_READ: u32 = 1;
    const MAXIMUM_EXECUTABLE_BYTES: u64 = 512 * 1024 * 1024;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    if file.metadata()?.len() > MAXIMUM_EXECUTABLE_BYTES {
        return Err(VoiceError::new(
            "The selected original editor executable size is outside the supported range.",
        ));
    }
    let mut hash = Sha256::new();
    let mut bytes = [0; 64 * 1024];
    loop {
        let count = file.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        hash.update(&bytes[..count]);
    }
    if hash.finalize()[..] != expected_sha256[..] {
        return Err(VoiceError::new(
            "The selected editor does not match the configured model context source",
        ));
    }
    Ok(file)
}
