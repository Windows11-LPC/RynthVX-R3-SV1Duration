use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

mod recovery;
pub use recovery::recover_fields;

/// Import each existing settings file once, leaving other forks' files untouched.
pub fn path(name: &str) -> Result<PathBuf, String> {
    let directory = crate::platform::settings_directory()?;
    let path = directory.join(name);
    if !path.exists() {
        let previous = crate::platform::config_directory()?.join(name);
        match fs::read(&previous) {
            Ok(bytes) => {
                fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
                match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                {
                    Ok(mut file) => {
                        file.write_all(&bytes)
                            .and_then(|_| file.sync_all())
                            .map_err(|error| error.to_string())?;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error.to_string()),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Could not read settings {}: {error}",
                    previous.display()
                ));
            }
        }
    }
    Ok(path)
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.backup")
}

pub fn load<T: DeserializeOwned + Serialize + Default>(path: &Path) -> Result<T, String> {
    load_with_repair(path, |_| Err("Invalid settings".into()))
}

pub fn load_with_repair<T: DeserializeOwned + Serialize + Default>(
    path: &Path,
    repair: impl FnOnce(&[u8]) -> Result<T, String>,
) -> Result<T, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(format!(
                "Could not read settings {}: {error}",
                path.display()
            ));
        }
    };
    let parse_error = if let Some(bytes) = &bytes {
        match serde_json::from_slice::<T>(bytes) {
            Ok(value) => {
                if !backup_path(path).exists() {
                    crate::storage::atomic_write(&backup_path(path), bytes)?;
                }
                return Ok(value);
            }
            Err(error) => error.to_string(),
        }
    } else {
        "Settings file is missing".into()
    };
    let backup = fs::read(backup_path(path))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<T>(&bytes).ok());
    let recovered = match backup {
        Some(value) => value,
        None => match &bytes {
            Some(bytes) => repair(bytes).map_err(|_| {
                format!(
                    "Could not read settings {}: {parse_error}. The file has been preserved.",
                    path.display()
                )
            })?,
            None => return Ok(T::default()),
        },
    };
    if let Some(bytes) = bytes {
        let rejected = path.with_extension(format!("rejected-{}.json", uuid::Uuid::new_v4()));
        crate::storage::atomic_write(&rejected, &bytes)?;
    }
    save(path, &recovered)?;
    Ok(recovered)
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let parent = path.parent().ok_or("Settings path has no parent")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    // Keep the latest successfully serialized settings separately from the active file.
    crate::storage::atomic_write(&backup_path(path), &bytes)?;
    crate::storage::atomic_write(path, &bytes)
}
