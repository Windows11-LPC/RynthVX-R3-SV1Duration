use super::PhoneConversion;
use std::{
    fs,
    path::{Path, PathBuf},
};

const EDITOR: &str = "synthv-studio.exe";
const PLUGIN: &str = "Synthesizer V Studio 2 Plugin.vst3";
const MAX_IMAGE_BYTES: u64 = 128 * 1024 * 1024;

pub(super) fn candidates(directory: &Path) -> Vec<PathBuf> {
    let mut roots = vec![directory.to_owned()];
    if let Some(parent) = directory.parent() {
        roots.push(parent.to_owned());
    }
    if let Ok(settings) = crate::synthesis::settings::SynthesisSettings::load() {
        for source in settings.phoneme_sources {
            if let Some(parent) = source.parent() {
                roots.push(parent.to_owned());
            }
            roots.push(source);
        }
        for version in crate::synthesis::settings::PhonemeVersion::ALL {
            if let Some(source) = settings.phoneme_data.get(version) {
                roots.push(source.to_owned());
                if let Some(parent) = source.parent() {
                    roots.push(parent.to_owned());
                }
            }
        }
    }
    #[cfg(windows)]
    {
        for variable in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(root) = std::env::var_os(variable) {
                let root = PathBuf::from(root);
                roots.push(root.join("Synthesizer V Studio 2 Pro"));
                roots.push(root.join("Common Files/VST3"));
            }
        }
        if let Some(root) = std::env::var_os("LOCALAPPDATA") {
            let root = PathBuf::from(root);
            roots.push(root.join("Programs/Synthesizer V Studio 2 Pro"));
            roots.push(root.join("Programs/Common/VST3"));
        }
    }
    let mut paths = Vec::new();
    // The plugin's loader exposes its data without starting an editor session.
    for name in [PLUGIN, EDITOR] {
        for root in &roots {
            let path = root.join(name);
            if path.is_file() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

pub(super) fn from_image(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return None;
    }
    find(&bytes)
}

pub(super) fn find(bytes: &[u8]) -> Option<Vec<u8>> {
    for (offset, _) in bytes
        .windows(PhoneConversion::SIGNATURE.len())
        .enumerate()
        .filter(|(_, window)| *window == PhoneConversion::SIGNATURE)
    {
        let Some(candidate) = bytes.get(offset..offset.checked_add(PhoneConversion::BYTE_LENGTH)?)
        else {
            continue;
        };
        if PhoneConversion::from_bytes(candidate).is_ok() {
            return Some(candidate.to_vec());
        }
    }
    None
}
