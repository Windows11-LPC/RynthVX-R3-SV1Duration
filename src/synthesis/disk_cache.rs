//! Shared central disk cache and rendering concurrency settings for vocal and instrument synthesis.

pub(crate) mod vocal;

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering},
    },
    time::SystemTime,
};

pub const DEFAULT_CACHE_MAX_GB: usize = 4;
pub const MAX_RENDER_THREADS: usize = 32;
pub const MAX_CACHE_GB_SLIDER: usize = 500;
const BYTES_PER_GB: u64 = 1 << 30;
const IO_CHUNK_FLOATS: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderCacheLevel {
    None,
    Pitch,
    #[default]
    All,
}

impl RenderCacheLevel {
    pub const ALL: [Self; 3] = [Self::None, Self::Pitch, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => crate::i18n::t("Disable caching"),
            Self::Pitch => crate::i18n::t("Cache articulations, phonemes and pitch only"),
            Self::All => crate::i18n::t("Cache articulations, phonemes, pitch and rendered audio"),
        }
    }

    pub fn allows_read(self) -> bool {
        self != Self::None
    }

    pub fn allows_write(self) -> bool {
        self != Self::None
    }

    pub fn caches_audio(self) -> bool {
        self == Self::All
    }

    fn as_u8(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Pitch => 1,
            Self::All => 2,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Pitch,
            _ => Self::All,
        }
    }
}

static RENDER_THREADS: AtomicUsize = AtomicUsize::new(0);
static CACHE_LEVEL: AtomicU8 = AtomicU8::new(2);
static CACHE_MAX_BYTES: AtomicU64 = AtomicU64::new(DEFAULT_CACHE_MAX_GB as u64 * BYTES_PER_GB);
static CLEAR_GENERATION: AtomicU64 = AtomicU64::new(1);

fn location_lock() -> &'static Mutex<Option<PathBuf>> {
    static LOCATION: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    LOCATION.get_or_init(|| Mutex::new(None))
}

/// Applies the user's rendering settings globally across vocal and instrument synthesis.
pub fn configure(
    threads: usize,
    level: RenderCacheLevel,
    max_gb: usize,
    location: Option<PathBuf>,
) {
    RENDER_THREADS.store(threads.min(MAX_RENDER_THREADS), Ordering::Release);
    CACHE_LEVEL.store(level.as_u8(), Ordering::Release);
    CACHE_MAX_BYTES.store((max_gb as u64).saturating_mul(BYTES_PER_GB), Ordering::Release);
    let normalized = location.filter(|path| !path.as_os_str().is_empty());
    if let Ok(mut guard) = location_lock().lock() {
        *guard = normalized;
    }
}

pub fn render_threads() -> usize {
    RENDER_THREADS.load(Ordering::Acquire)
}

pub fn level() -> RenderCacheLevel {
    RenderCacheLevel::from_u8(CACHE_LEVEL.load(Ordering::Acquire))
}

pub fn max_bytes() -> u64 {
    CACHE_MAX_BYTES.load(Ordering::Acquire)
}

pub fn clear_generation() -> u64 {
    CLEAR_GENERATION.load(Ordering::Acquire)
}

pub fn default_root() -> Option<PathBuf> {
    crate::platform::config_directory()
        .ok()
        .map(|dir| dir.join("cache"))
}

pub fn custom_location() -> Option<PathBuf> {
    location_lock().lock().ok().and_then(|guard| guard.clone())
}

pub fn root_dir() -> Option<PathBuf> {
    custom_location().or_else(default_root)
}

pub fn voices_dir() -> Option<PathBuf> {
    root_dir().map(|root| root.join("voices"))
}

pub fn instruments_dir() -> Option<PathBuf> {
    root_dir().map(|root| root.join("instruments"))
}

/// Returns total disk bytes currently occupied by vocal and instrument render caches.
pub fn cache_size_bytes() -> u64 {
    cache_dirs().into_iter().map(|dir| dir_bytes(&dir)).sum()
}

/// Deletes all persisted vocal and instrument render cache files and advances the clear generation.
pub fn clear_all() -> Result<(), String> {
    CLEAR_GENERATION.fetch_add(1, Ordering::AcqRel);
    let mut errors = Vec::new();
    for dir in cache_dirs() {
        if let Err(error) = clear_cache_dir(&dir) {
            errors.push(error);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Evicts oldest cache entries across voices and instruments until within the configured size limit.
pub fn janitor_prune() {
    let limit = max_bytes();
    if limit == 0 {
        return;
    }
    prune_dirs(&cache_dirs(), limit);
}

fn cache_dirs() -> Vec<PathBuf> {
    [voices_dir(), instruments_dir()]
        .into_iter()
        .flatten()
        .collect()
}

fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

fn clear_cache_dir(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("Failed to read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            fs::remove_file(&path)
                .map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

pub(crate) fn prune_dirs(dirs: &[PathBuf], limit_bytes: u64) {
    if limit_bytes == 0 {
        return;
    }
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("bin") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                files.push((
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                    path,
                ));
            }
        }
    }
    let mut total: u64 = files.iter().map(|(_, len, _)| *len).sum();
    if total <= limit_bytes {
        return;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    for (_, len, path) in files {
        if total <= limit_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

pub(crate) fn write_f32_slice(out: &mut impl Write, values: &[f32]) -> io::Result<()> {
    let mut buffer = [0u8; IO_CHUNK_FLOATS * 4];
    for block in values.chunks(IO_CHUNK_FLOATS) {
        for (dst, value) in buffer.as_chunks_mut::<4>().0.iter_mut().zip(block) {
            dst.copy_from_slice(&value.to_le_bytes());
        }
        out.write_all(&buffer[..block.len() * 4])?;
    }
    Ok(())
}

pub(crate) fn read_f32_vec(input: &mut impl Read, count: usize) -> io::Result<Vec<f32>> {
    let mut values = Vec::with_capacity(count);
    let mut buffer = [0u8; IO_CHUNK_FLOATS * 4];
    while values.len() < count {
        let take = (count - values.len()).min(IO_CHUNK_FLOATS);
        input.read_exact(&mut buffer[..take * 4])?;
        values.extend(
            buffer[..take * 4]
                .as_chunks::<4>().0.iter()
                .map(|b| f32::from_le_bytes(*b)),
        );
    }
    Ok(values)
}

/// Atomically writes `path` through a sibling `.tmp` file so readers never observe partial entries.
pub(crate) fn atomic_write_file<F>(path: &Path, write_fn: F) -> Result<(), String>
where
    F: FnOnce(&mut BufWriter<fs::File>) -> io::Result<()>,
{
    let folder = path.parent().ok_or("Cache path has no folder")?;
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("tmp");
    let result = (|| -> io::Result<()> {
        let mut out = BufWriter::with_capacity(1 << 20, fs::File::create(&temporary)?);
        write_fn(&mut out)?;
        out.into_inner().map_err(|e| e.into_error())?.sync_all()
    })();
    match result {
        Ok(()) => fs::rename(&temporary, path).map_err(|e| e.to_string()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error.to_string())
        }
    }
}

pub(crate) fn touch_mtime(path: &Path) {
    let _ = fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn prune_dirs_evicts_oldest_across_voices_and_instruments() {
        let root = std::env::temp_dir().join(format!("rynthvx-cache-test-{}", uuid::Uuid::new_v4()));
        let voices = root.join("voices");
        let instruments = root.join("instruments");
        fs::create_dir_all(&voices).unwrap();
        fs::create_dir_all(&instruments).unwrap();

        let now = SystemTime::now();
        let make = |dir: &Path, name: &str, bytes: usize, age_secs: u64| {
            let path = dir.join(name);
            fs::write(&path, vec![1u8; bytes]).unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            let _ = file.set_modified(now - Duration::from_secs(age_secs));
            path
        };

        let oldest = make(&voices, "a.bin", 40, 300);
        let middle = make(&instruments, "b.bin", 40, 200);
        let newest = make(&voices, "c.bin", 40, 100);

        prune_dirs(&[voices.clone(), instruments.clone()], 80);
        assert!(!oldest.exists(), "oldest entry across both folders must be pruned first");
        assert!(middle.exists());
        assert!(newest.exists());

        prune_dirs(&[voices.clone(), instruments.clone()], 40);
        assert!(!middle.exists(), "second-oldest entry must be pruned next");
        assert!(newest.exists());

        clear_cache_dir(&voices).unwrap();
        clear_cache_dir(&instruments).unwrap();
        let _ = fs::remove_dir_all(&root);
    }
}
