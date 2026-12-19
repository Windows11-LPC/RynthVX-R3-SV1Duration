//! Installs dropped voice and instrument banks into RynthVX's library folders.
//!
//! Voice-local duration DNNI files are retained. A compatible shared duration model
//! is copied into DNNI banks that need one.

mod folders;
mod removal;
pub use removal::{Product, library_roots};
mod models;
mod package;
pub mod apps;
mod zip;

pub use folders::{Kind, folder, phonemes_folder, room_pack, root, voices_root};
use std::path::{Path, PathBuf};

pub struct Installed {
    pub name: String,
    pub kind: Kind,
}

pub fn install(path: &Path) -> Result<Installed, String> {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        _ if path.is_dir() => install_folder(path),
        Some("sfpk" | "svpk") => package::install_archive(path),
        Some("dnni") => models::install_file(path),
        _ => Err(crate::lformat!("{} is not a voice package or model RynthVX can install.", file_name(path))),
    }
}

fn install_folder(path: &Path) -> Result<Installed, String> {
    if is_voice_package(path) {
        return package::install_folder(path);
    }
    models::install_folder(path)
}

/// Whether installing the folder `path` would add nothing new to the library.
fn is_installed(path: &Path) -> bool {
    if is_voice_package(path) {
        return package::is_installed(path);
    }
    models::is_installed(path)
}

fn is_voice_package(path: &Path) -> bool {
    path.join("info.nofs").is_file() || path.join("voice.nofs").is_file()
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Moves a fully assembled `source` into place at `target`, refusing to overwrite.
fn place(source: &Path, target: &Path, name: &str) -> Result<(), String> {
    if target.exists() {
        return Err(crate::lformat!("{} is already installed.", name));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    std::fs::rename(source, target).map_err(|e| format!("Cannot move {} into the library: {e}", name))
}

/// Runs `assemble` in a staging folder, removing it afterwards whatever the outcome.
fn staged<T>(assemble: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let staging = folders::staging()?;
    let result = assemble(&staging);
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn copy_dir(source: &Path, target: &Path) -> Result<(), String> {
    std::fs::create_dir_all(target).map_err(|e| format!("Cannot create {}: {e}", target.display()))?;
    for entry in std::fs::read_dir(source).map_err(|e| format!("Cannot read {}: {e}", source.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let destination: PathBuf = target.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_dir(&entry.path(), &destination)?;
        } else {
            std::fs::copy(entry.path(), &destination)
                .map_err(|e| format!("Cannot copy {}: {e}", entry.path().display()))?;
        }
    }
    Ok(())
}
