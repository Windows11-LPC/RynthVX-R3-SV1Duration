use std::{
    fs,
    path::{Path, PathBuf},
};

/// Preserve existing files and deduplicate copies by their complete contents.
pub(crate) fn copy_into(source: &Path, directory: &Path) -> Result<(PathBuf, bool), String> {
    let bytes = fs::read(source)
        .map_err(|error| format!("Cannot read duration model {}: {error}", source.display()))?;
    fs::create_dir_all(directory).map_err(|error| {
        format!(
            "Cannot create duration model folder {}: {error}",
            directory.display()
        )
    })?;
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dnni"))
            && entry.metadata().map_err(|error| error.to_string())?.len() == bytes.len() as u64
            && fs::read(&path).map_err(|error| error.to_string())? == bytes
        {
            return Ok((path, false));
        }
    }
    let identity = blake3::hash(&bytes).to_hex();
    for suffix in 0_u64.. {
        let name = if suffix == 0 {
            format!("duration-{identity}.dnni")
        } else {
            format!("duration-{identity}-{suffix}.dnni")
        };
        let target = directory.join(name);
        match fs::read(&target) {
            Ok(existing) if existing == bytes => return Ok((target, false)),
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                crate::storage::atomic_write(&target, &bytes)?;
                return Ok((target, true));
            }
            Err(error) => {
                return Err(format!(
                    "Cannot read duration model {}: {error}",
                    target.display()
                ));
            }
        }
    }
    unreachable!()
}
