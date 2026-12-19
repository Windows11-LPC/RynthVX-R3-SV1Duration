use super::{PhoneConversion, helper, installed};
use crate::synthesis::voice::{Result, VoiceError};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

type CacheKey = (PathBuf, u64, Option<std::time::SystemTime>);
static CACHE: OnceLock<Mutex<HashMap<CacheKey, Arc<PhoneConversion>>>> = OnceLock::new();

fn key(path: &Path) -> Option<CacheKey> {
    let metadata = path.metadata().ok()?;
    metadata
        .is_file()
        .then(|| (path.to_owned(), metadata.len(), metadata.modified().ok()))
}

fn remember(key: CacheKey, conversion: Arc<PhoneConversion>) -> Result<Arc<PhoneConversion>> {
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| VoiceError::new("Phoneme conversion cache is unavailable"))?;
    cache.retain(|(path, _, _), _| path != &key.0);
    cache.insert(key, Arc::clone(&conversion));
    Ok(conversion)
}

fn cached(key: &CacheKey) -> Option<Arc<PhoneConversion>> {
    CACHE.get()?.lock().ok()?.get(key).cloned()
}

fn saved_path() -> Option<PathBuf> {
    crate::platform::config_directory()
        .ok()
        .map(|root| root.join("models/phoneme-conversion.bin"))
}

fn persist(bytes: &[u8]) {
    if let Some(path) = saved_path()
        && let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_ok()
    {
        // Failure to cache must not prevent using successfully extracted data this session.
        let _ = crate::storage::atomic_write(&path, bytes);
    }
}

impl PhoneConversion {
    /// Prefer valid overrides and loose data, then read the user's installed conversion module.
    /// Extracted data is validated by its format and full digest before use or caching.
    pub fn discover(directory: &Path, explicit: Option<&Path>) -> Result<Arc<Self>> {
        let mut candidates: Vec<PathBuf> = explicit.into_iter().map(Path::to_owned).collect();
        candidates.push(directory.join("phoneme-conversion.bin"));
        if let Some(parent) = directory.parent() {
            candidates.push(parent.join("phoneme-conversion.bin"));
        }
        if let Ok(executable) = std::env::current_exe()
            && let Some(parent) = executable.parent()
        {
            candidates.push(parent.join("models/phoneme-conversion.bin"));
            candidates.push(parent.join("data/models/phoneme-conversion.bin"));
        }
        candidates.extend(saved_path());
        let mut invalid_override = None;
        for path in candidates {
            let Some(key) = key(&path) else { continue };
            if let Some(conversion) = cached(&key) {
                return Ok(conversion);
            }
            match Self::load(&path) {
                Ok(conversion) => {
                    if saved_path().as_deref() != Some(path.as_path())
                        && let Ok(bytes) = std::fs::read(&path)
                        && Self::from_bytes(&bytes).is_ok()
                    {
                        persist(&bytes);
                    }
                    return remember(key, Arc::new(conversion));
                }
                Err(error) if explicit == Some(path.as_path()) => invalid_override = Some(error),
                Err(_) => {}
            }
        }
        // Serialize first extraction; concurrent voice workers share the resulting cache.
        static EXTRACTION: Mutex<()> = Mutex::new(());
        let _guard = EXTRACTION
            .lock()
            .map_err(|_| VoiceError::new("Phone-conversion extraction is unavailable"))?;
        if let Some(path) = saved_path()
            && let Some(key) = key(&path)
        {
            if let Some(conversion) = cached(&key) {
                return Ok(conversion);
            }
            if let Ok(conversion) = Self::load(&path) {
                return remember(key, Arc::new(conversion));
            }
        }
        for path in installed::candidates(directory) {
            let Some(key) = key(&path) else { continue };
            if let Some(conversion) = cached(&key) {
                return Ok(conversion);
            }
            let bytes = installed::from_image(&path).or_else(|| helper::request(&path).ok());
            if let Some(bytes) = bytes {
                let conversion = Arc::new(Self::from_bytes(&bytes)?);
                persist(&bytes);
                return remember(key, conversion);
            }
        }
        Err(invalid_override
            .unwrap_or_else(|| VoiceError::new(crate::i18n::t("PHONE_CONVERSION_REQUIRED"))))
    }
}
