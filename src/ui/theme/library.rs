//! Theme presets: the built-in set and the user's `.rvtheme` files.
//!
//! `.rvtheme` layout (all integers little-endian):
//!
//! | bytes | content                                              |
//! |-------|------------------------------------------------------|
//! | 8     | magic `RVTHEME\0`                                     |
//! | 4     | format version (`1`)                                 |
//! | 4     | manifest length `m`                                  |
//! | m     | UTF-8 JSON manifest `{"name": …, "palette": {…}}`    |
//! | 4     | thumbnail length `t` (`0` when there is none)        |
//! | t     | PNG screenshot of the workspace taken when saved     |

use super::palette::Palette;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "rvtheme";
pub const DEFAULT_PRESET: &str = "Default";
const MAGIC: &[u8; 8] = b"RVTHEME\0";
const VERSION: u32 = 1;
const MANIFEST_LIMIT: usize = 64 * 1024;
const THUMBNAIL_LIMIT: usize = 8 * 1024 * 1024;
const NAME_LIMIT: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    palette: Palette,
}

#[derive(Clone)]
pub struct ThemeFile {
    pub name: String,
    pub palette: Palette,
    /// PNG bytes.
    pub thumbnail: Option<Vec<u8>>,
}

pub fn validate_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::i18n::t("Enter a theme name.").into());
    }
    if name.chars().count() > NAME_LIMIT || name.chars().any(char::is_control) {
        return Err(crate::i18n::t("Theme names must be at most 64 characters without control characters.").into());
    }
    Ok(name)
}

impl ThemeFile {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let manifest = serde_json::to_vec(&Manifest {
            name: validate_name(&self.name)?.to_owned(),
            palette: self.palette,
        })
        .map_err(|e| e.to_string())?;
        let thumbnail = self.thumbnail.as_deref().unwrap_or_default();
        if manifest.len() > MANIFEST_LIMIT || thumbnail.len() > THUMBNAIL_LIMIT {
            return Err(crate::i18n::t("Theme file is too large.").into());
        }
        let mut bytes = Vec::with_capacity(20 + manifest.len() + thumbnail.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&manifest);
        bytes.extend_from_slice(&(thumbnail.len() as u32).to_le_bytes());
        bytes.extend_from_slice(thumbnail);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let invalid = || -> String { crate::i18n::t("Not a valid RynthVX theme file.").into() };
        let rest = bytes.strip_prefix(MAGIC.as_slice()).ok_or_else(invalid)?;
        let (version, rest) = take_u32(rest).ok_or_else(invalid)?;
        if version != VERSION {
            return Err(crate::lformat!("Unsupported theme file version {}.", version));
        }
        let (length, rest) = take_u32(rest).ok_or_else(invalid)?;
        let length = length as usize;
        if length > MANIFEST_LIMIT || rest.len() < length {
            return Err(invalid());
        }
        let (manifest, rest) = rest.split_at(length);
        let manifest: Manifest = serde_json::from_slice(manifest).map_err(|e| format!("{}: {e}", invalid()))?;
        let name = validate_name(&manifest.name)?.to_owned();
        let (length, rest) = take_u32(rest).ok_or_else(invalid)?;
        let length = length as usize;
        if length > THUMBNAIL_LIMIT || rest.len() != length {
            return Err(invalid());
        }
        Ok(Self {
            name,
            palette: manifest.palette,
            thumbnail: (length > 0).then(|| rest.to_vec()),
        })
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        crate::storage::atomic_write(path, &self.encode()?)
    }
}

fn take_u32(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let (head, rest) = bytes.split_first_chunk::<4>()?;
    Some((u32::from_le_bytes(*head), rest))
}

/// Built-in presets ship as ordinary `.rvtheme` files (palette plus screenshot) in `assets/themes`.
const BUILTIN_FILES: [&[u8]; 7] = [
    include_bytes!("../../../assets/themes/Default.rvtheme"),
    include_bytes!("../../../assets/themes/White.rvtheme"),
    include_bytes!("../../../assets/themes/Midnight.rvtheme"),
    include_bytes!("../../../assets/themes/Graphite.rvtheme"),
    include_bytes!("../../../assets/themes/Ember.rvtheme"),
    include_bytes!("../../../assets/themes/Orchid.rvtheme"),
    include_bytes!("../../../assets/themes/Forest.rvtheme"),
];

pub fn builtins() -> &'static [ThemeFile] {
    static BUILTINS: std::sync::OnceLock<Vec<ThemeFile>> = std::sync::OnceLock::new();
    BUILTINS.get_or_init(|| {
        BUILTIN_FILES
            .iter()
            .map(|bytes| ThemeFile::decode(bytes).expect("embedded built-in theme must be valid"))
            .collect()
    })
}

pub fn builtin(name: &str) -> Option<&'static ThemeFile> {
    builtins().iter().find(|preset| preset.name.eq_ignore_ascii_case(name.trim()))
}

pub fn directory() -> Result<PathBuf, String> {
    rynthvx::platform::config_directory().map(|root| root.join("themes"))
}

/// File name for a theme: its name with path-hostile characters replaced.
pub fn file_name(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '(' | ')') { c } else { '_' })
        .collect();
    format!("{}.{EXTENSION}", stem.trim_matches(|c| c == ' ' || c == '.'))
}

pub struct Custom {
    pub path: PathBuf,
    pub theme: ThemeFile,
}

/// Reads every `.rvtheme` in the user's theme folder, sorted by name.
/// Unreadable files are reported rather than silently skipped.
pub fn scan() -> (Vec<Custom>, Vec<String>) {
    let mut themes = Vec::new();
    let mut errors = Vec::new();
    let directory = match directory() {
        Ok(directory) => directory,
        Err(error) => return (themes, vec![error]),
    };
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (themes, errors),
        Err(error) => return (themes, vec![format!("{}: {error}", directory.display())]),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some(EXTENSION) {
            continue;
        }
        match ThemeFile::read(&path) {
            Ok(theme) => themes.push(Custom { path, theme }),
            Err(error) => errors.push(error),
        }
    }
    themes.sort_by_key(|custom| custom.theme.name.to_lowercase());
    (themes, errors)
}

