use std::path::{Path, PathBuf};

mod system;
pub mod file_association;
#[cfg(windows)]
mod windows;

pub use system::{cpu_name, os_name};

pub fn context_directory() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        windows::roaming_directory().map(|root| root.join("RynthV"))
    }
    #[cfg(not(windows))]
    {
        config_directory()
    }
}

/// The current user's roaming application data folder (`%APPDATA%`).
#[cfg(windows)]
pub fn roaming_directory() -> Option<PathBuf> {
    windows::roaming_directory().ok()
}

/// The current user's Documents folder, following any redirection.
#[cfg(windows)]
pub fn documents_directory() -> Option<PathBuf> {
    windows::documents_directory()
}

pub fn open_in_file_manager(path: &Path) -> Result<(), String> {
    let command = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(command)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn config_directory() -> Result<PathBuf, String> {
    config_root().map(|root| root.join("RynthV"))
}

/// Fork-specific settings; installed libraries and caches keep their existing data paths.
pub fn settings_directory() -> Result<PathBuf, String> {
    config_root().map(|root| root.join("RynthVX"))
}

#[cfg(windows)]
fn config_root() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "LOCALAPPDATA is not set; cannot locate the user configuration directory.".into())
}

#[cfg(target_os = "linux")]
fn config_root() -> Result<PathBuf, String> {

    if let Some(root) = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(root);
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|home| home.join(".config"))
        .ok_or_else(|| "XDG_CONFIG_HOME and HOME are not absolute paths; cannot locate the user configuration directory.".into())
}

#[cfg(target_os = "macos")]
fn config_root() -> Result<PathBuf, String> {
    // macOS convention: ~/Library/Application Support. $HOME is always absolute.
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|home| home.join("Library").join("Application Support"))
        .ok_or_else(|| "HOME is not an absolute path; cannot locate the user configuration directory.".into())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn config_root() -> Result<PathBuf, String> {
    Err("User configuration directories are unsupported on this platform.".into())
}
