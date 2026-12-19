//! RynthVX's own install folders inside its data folder. They are scanned alongside the
//! voice and instrument folders the user configures.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// R3 voices: `<voice id>/<revision>/*.dnni`.
    R3Voice,
    /// R2 AI voices from `.sfpk` packages: `<voice name>/info.nofs`.
    R2Voice,
    /// Legacy custom-edition AI voices from `.sfpk` packages: `<voice name>/info.nofs`.
    R2FlatVoice,
    /// Instruments: `<instrument id>/<revision>/*.dnni`.
    Instrument,
}

impl Kind {
    pub const VOICES: [Self; 3] = [Self::R3Voice, Self::R2Voice, Self::R2FlatVoice];

    pub fn label(self) -> &'static str {
        match self {
            Self::R3Voice => "R3 AI 2",
            Self::R2Voice => "R2 AI",
            Self::R2FlatVoice => "R2 AI Flat",
            Self::Instrument => "Instruments",
        }
    }

    pub fn is_voice(self) -> bool {
        self != Self::Instrument
    }

    fn relative(self) -> &'static str {
        match self {
            Self::R3Voice => "Voices/R3 AI 2",
            Self::R2Voice => "Voices/R2 AI",
            Self::R2FlatVoice => "Voices/R2 AI Flat",
            Self::Instrument => "Instruments",
        }
    }
}

pub fn root() -> Result<PathBuf, String> {
    crate::platform::config_directory().map(|directory| directory.join("Library"))
}

/// RynthVX's single default voices folder (`Library/Voices`), created on demand.
pub fn voices_root() -> Result<PathBuf, String> {
    let path = root()?.join("Voices");
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create library folder {}: {error}", path.display()))?;
    Ok(path)
}

/// RynthVX's phoneme data folder (`Library/Phonemes`), which may not exist yet.
pub fn phonemes_folder() -> Result<PathBuf, String> {
    root().map(|root| root.join("Phonemes"))
}

/// RynthVX's phoneme data folder (`Library/Phonemes`), created on demand.
pub fn phonemes_root() -> Result<PathBuf, String> {
    let path = phonemes_folder()?;
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create library folder {}: {error}", path.display()))?;
    Ok(path)
}

/// Where RynthVX keeps its room model pack (`Library/rooms.drirpack`).
pub fn room_pack() -> Result<PathBuf, String> {
    root().map(|root| root.join("rooms.drirpack"))
}

/// The install folder for `kind`, created on demand.
pub fn folder(kind: Kind) -> Result<PathBuf, String> {
    let path = root()?.join(kind.relative());
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create library folder {}: {error}", path.display()))?;
    Ok(path)
}

/// A fresh scratch folder for assembling an install before it is moved into place.
pub(super) fn staging() -> Result<PathBuf, String> {
    let path = root()?.join(".staging").join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create staging folder {}: {error}", path.display()))?;
    Ok(path)
}
