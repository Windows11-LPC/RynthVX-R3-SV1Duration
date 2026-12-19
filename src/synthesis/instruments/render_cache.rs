//! Finished instrument renders, reused when a note group's render inputs match a previous one:
//! in memory for undo/redo and toggling settings back, on disk across sessions.
//!
//! Keys cover every render input except per-session note ids, plus [`RENDER_VERSION`] and the
//! identity of the performance controller module, so a hit is always exactly the audio this
//! build would render again. Rebuilding RynthVX keeps the cache; changing what a render sounds
//! like must bump [`RENDER_VERSION`].

use super::{EffectiveNote, mixing::Source};
use crate::synthesis::disk_cache::{
    self, atomic_write_file, clear_generation, janitor_prune, read_f32_vec, touch_mtime,
    write_f32_slice,
};
use std::{
    collections::VecDeque,
    fs,
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::SystemTime,
};

/// Renders kept after their group stops using them (undo/redo, toggling back). Long groups
/// run to hundreds of megabytes each, so this stays modest.
const MEMORY_BYTES: usize = 512 << 20;
const MAGIC: &[u8; 4] = b"RVI1";
/// Bump whenever instrument rendering changes its output, so older cached renders stop matching.
const RENDER_VERSION: u32 = 10;

#[derive(Clone)]
pub(super) struct Rendered {
    pub pitch: Vec<f32>,
    pub member_pitch: Vec<Vec<f32>>,
    /// Effective controls in note order (ids are reassigned from the current notes).
    pub controls: Vec<EffectiveNote>,
    pub frames: usize,
    pub chunks: Vec<Arc<[f32]>>,
    pub pitch_only: bool,
}

impl Rendered {
    fn bytes(&self) -> usize {
        4 * (self.pitch.len()
            + self.member_pitch.iter().map(Vec::len).sum::<usize>()
            + self.chunks.iter().map(|chunk| chunk.len()).sum::<usize>())
    }

    /// The finished source stream as a fresh render would leave it.
    pub fn source(&self, origin: i64, expected_end: i64, players: usize) -> Source {
        Source {
            origin,
            expected_end,
            frames: self.frames,
            complete: true,
            control_frames: self.pitch.len(),
            players,
            chunks: self.chunks.clone(),
        }
    }

    /// Controls relabelled with `ids`, the current notes in render order.
    pub fn controls_for(&self, ids: &[u64]) -> Option<Vec<EffectiveNote>> {
        (self.controls.len() == ids.len()).then(|| {
            self.controls
                .iter()
                .zip(ids)
                .map(|(control, id)| EffectiveNote { id: *id, ..control.clone() })
                .collect()
        })
    }
}

#[derive(Default)]
pub(super) struct RenderCache {
    memory: VecDeque<(u64, Arc<Rendered>)>,
    bytes: usize,
}

impl RenderCache {
    pub fn get(&mut self, key: u64) -> Option<Arc<Rendered>> {
        let index = self.memory.iter().position(|(k, _)| *k == key)?;
        let entry = self.memory.remove(index)?;
        let hit = Arc::clone(&entry.1);
        self.memory.push_back(entry);
        Some(hit)
    }

    /// Remembers a finished render; `persist` also writes it to disk in the background.
    pub fn put(&mut self, key: u64, rendered: Rendered, persist: bool) {
        if let Some(index) = self.memory.iter().position(|(k, _)| *k == key) {
            let (_, old) = self.memory.remove(index).expect("index in range");
            self.bytes -= old.bytes();
        }
        let rendered = Arc::new(rendered);
        self.bytes += rendered.bytes();
        self.memory.push_back((key, Arc::clone(&rendered)));
        while self.bytes > MEMORY_BYTES && self.memory.len() > 1 {
            let (_, old) = self.memory.pop_front().expect("non-empty");
            self.bytes -= old.bytes();
        }
        if persist
            && disk_cache::level().allows_write()
            && let Some(path) = disk_path_for_write(key)
        {
            writer(path, rendered, disk_cache::level().caches_audio(), clear_generation(),
            );
        }
    }
}

fn file_identity(path: &Path) -> Option<(u64, Option<u128>)> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|age| age.as_nanos());
    Some((metadata.len(), modified))
}

/// Disk location for `key`, or `None` when disk cache reading is disabled or unavailable.
pub(super) fn disk_path(key: u64) -> Option<PathBuf> {
    if !disk_cache::level().allows_read() {
        return None;
    }
    disk_path_for_write(key)
}

fn disk_path_for_write(key: u64) -> Option<PathBuf> {
    let controller = super::controller::path().ok().as_deref().and_then(file_identity);
    let name = xxhash_rust::xxh3::xxh3_64(&serde_json::to_vec(&(key, RENDER_VERSION, controller)).ok()?);
    let folder = disk_cache::instruments_dir()?;
    Some(folder.join(format!("{name:016x}.bin")))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Header {
    pitch: usize,
    members: Vec<usize>,
    frames: usize,
    samples: usize,
    controls: Vec<EffectiveNote>,
    #[serde(default)]
    pitch_only: bool,
}

struct WriteRequest {
    path: PathBuf,
    rendered: Arc<Rendered>,
    caches_audio: bool,
    generation: u64,
}

/// Queues `rendered` for the single background writer, so entries are written one at a time.
fn writer(path: PathBuf, rendered: Arc<Rendered>, caches_audio: bool, generation: u64) {
    static QUEUE: OnceLock<Mutex<mpsc::Sender<WriteRequest>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<WriteRequest>();
        let _ = std::thread::Builder::new()
            .name("instrument-cache-write".into())
            .spawn(move || {
                for job in receiver {
                    if job.generation == clear_generation()
                        && write(&job.path, &job.rendered, job.caches_audio).is_ok()
                    {
                        janitor_prune();
                    }
                }
            });
        Mutex::new(sender)
    });
    if let Ok(sender) = queue.lock() {
        let _ = sender.send(WriteRequest {
            path,
            rendered,
            caches_audio,
            generation,
        });
    }
}

/// Streams the entry to disk without building a copy in memory.
fn write(path: &Path, rendered: &Rendered, caches_audio: bool) -> Result<(), String> {
    let samples = if caches_audio {
        rendered.chunks.iter().map(|chunk| chunk.len()).sum()
    } else {
        0
    };
    let header = serde_json::to_vec(&Header {
        pitch: rendered.pitch.len(),
        members: rendered.member_pitch.iter().map(Vec::len).collect(),
        frames: rendered.frames,
        samples,
        controls: rendered.controls.clone(),
        pitch_only: !caches_audio,
    })
    .map_err(|e| e.to_string())?;
    atomic_write_file(path, |out| {
        out.write_all(MAGIC)?;
        out.write_all(&(header.len() as u32).to_le_bytes())?;
        out.write_all(&header)?;
        write_f32_slice(out, &rendered.pitch)?;
        for member in &rendered.member_pitch {
            write_f32_slice(out, member)?;
        }
        if caches_audio {
            for chunk in &rendered.chunks {
                write_f32_slice(out, chunk)?;
            }
        }
        Ok(())
    })
}

pub(super) fn load(path: &Path) -> Result<Rendered, String> {
    let level = disk_cache::level();
    if !level.allows_read() {
        return Err("Render cache disabled".into());
    }
    let damaged = || "Damaged instrument cache entry".to_owned();
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    let mut input = BufReader::with_capacity(1 << 20, file);
    let mut prefix = [0u8; 8];
    input.read_exact(&mut prefix).map_err(|_| damaged())?;
    if &prefix[..4] != MAGIC {
        return Err(damaged());
    }
    let header_length = u32::from_le_bytes(prefix[4..8].try_into().expect("four bytes")) as usize;
    let mut header = vec![0u8; header_length];
    input.read_exact(&mut header).map_err(|_| damaged())?;
    let header: Header = serde_json::from_slice(&header).map_err(|_| damaged())?;
    let expected = header.pitch + header.members.iter().sum::<usize>() + header.samples;
    if length != (8 + header_length + 4 * expected) as u64 {
        return Err(damaged());
    }
    let pitch = read_f32_vec(&mut input, header.pitch).map_err(|_| damaged())?;
    let member_pitch = header
        .members
        .iter()
        .map(|n| read_f32_vec(&mut input, *n))
        .collect::<std::io::Result<_>>()
        .map_err(|_| damaged())?;
    let include_audio = !header.pitch_only && level.caches_audio();
    let chunks = if include_audio {
        vec![Arc::from(read_f32_vec(&mut input, header.samples).map_err(|_| damaged())?,
        )]
    } else {
        Vec::new()
    };
    // Touch the entry so pruning keeps recently used renders.
    touch_mtime(path);
    Ok(Rendered {
        pitch,
        member_pitch,
        controls: header.controls,
        frames: header.frames,
        chunks,
        pitch_only: !include_audio,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_and_load_respects_pitch_only_header() {
        let dir = std::env::temp_dir().join(format!("rynthvx-inst-cache-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("entry.bin");
        let rendered = Rendered {
            pitch: vec![60.0, 61.0],
            member_pitch: vec![vec![60.0, 61.0]],
            controls: Vec::new(),
            frames: 2,
            chunks: vec![Arc::from(vec![0.25_f32; 2 * 240 * 8])],
            pitch_only: false,
        };
        disk_cache::configure(0, disk_cache::RenderCacheLevel::All, 4, None);
        write(&path, &rendered, false).unwrap();
        let loaded = load(&path).unwrap();
        assert!(loaded.pitch_only);
        assert!(loaded.chunks.is_empty());
        assert_eq!(loaded.pitch, vec![60.0, 61.0]);
        let _ = fs::remove_dir_all(&dir);
    }
}
