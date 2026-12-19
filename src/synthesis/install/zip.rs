//! ZIP reader for voice packages: stored and deflated entries, read from the
//! central directory (packages write sizes in trailing data descriptors).

use flate2::{Crc, read::DeflateDecoder};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
};

const END_SIGNATURE: u32 = 0x0605_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;

pub(super) struct Entry {
    pub name: String,
    method: u16,
    crc: u32,
    compressed: u64,
    size: u64,
    local_offset: u64,
}

pub(super) struct Archive {
    file: File,
    pub entries: Vec<Entry>,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self, String> {
        let invalid = || format!("{} is not a valid package archive", path.display());
        let mut file = File::open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        let length = file.metadata().map_err(|e| e.to_string())?.len();
        let tail_length = length.min(22 + 65_535);
        let mut tail = vec![0; tail_length as usize];
        file.seek(SeekFrom::Start(length - tail_length)).map_err(|e| e.to_string())?;
        file.read_exact(&mut tail).map_err(|e| e.to_string())?;
        let end = (0..tail.len().saturating_sub(21))
            .rev()
            .find(|&at| u32_at(&tail, at) == END_SIGNATURE)
            .ok_or_else(invalid)?;
        let count = u16_at(&tail, end + 10);
        let directory_size = u32_at(&tail, end + 12);
        let directory_offset = u32_at(&tail, end + 16);
        if count == u16::MAX || directory_size == u32::MAX || directory_offset == u32::MAX {
            return Err(format!("{} uses ZIP64, which is not supported", path.display()));
        }
        // SVPK prepends an envelope to a regular ZIP; its ZIP offsets omit that prefix.
        let end_offset = length - tail_length + end as u64;
        let prefix = end_offset.checked_sub(u64::from(directory_size))
            .and_then(|start| start.checked_sub(u64::from(directory_offset))).ok_or_else(invalid)?;
        let mut directory = vec![0; directory_size as usize];
        file.seek(SeekFrom::Start(prefix + u64::from(directory_offset))).map_err(|e| e.to_string())?;
        file.read_exact(&mut directory).map_err(|_| invalid())?;
        let mut entries = Vec::with_capacity(count.into());
        let mut at = 0;
        for _ in 0..count {
            if at + 46 > directory.len() || u32_at(&directory, at) != CENTRAL_SIGNATURE {
                return Err(invalid());
            }
            let flags = u16_at(&directory, at + 8);
            let name_length = usize::from(u16_at(&directory, at + 28));
            let extra_length = usize::from(u16_at(&directory, at + 30));
            let comment_length = usize::from(u16_at(&directory, at + 32));
            let name = directory
                .get(at + 46..at + 46 + name_length)
                .ok_or_else(invalid)?;
            if flags & 1 != 0 {
                return Err(format!("{} contains encrypted entries", path.display()));
            }
            entries.push(Entry {
                name: String::from_utf8_lossy(name).into_owned(),
                method: u16_at(&directory, at + 10),
                crc: u32_at(&directory, at + 16),
                compressed: u32_at(&directory, at + 20).into(),
                size: u32_at(&directory, at + 24).into(),
                local_offset: prefix + u64::from(u32_at(&directory, at + 42)),
            });
            at += 46 + name_length + extra_length + comment_length;
        }
        Ok(Self { file, entries })
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.name == name)
            .ok_or_else(|| format!("Package has no {name}"))?;
        let mut bytes = Vec::new();
        self.copy(index, &mut bytes)?;
        Ok(bytes)
    }

    /// Writes every file entry under `destination`, rejecting paths that would escape it.
    pub fn extract_all(&mut self, destination: &Path) -> Result<(), String> {
        for index in 0..self.entries.len() {
            let name = &self.entries[index].name;
            if name.ends_with('/') {
                continue;
            }
            let target = destination.join(safe_relative(name)?);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
            }
            let mut output = File::create(&target).map_err(|e| format!("Cannot write {}: {e}", target.display()))?;
            self.copy(index, &mut output)?;
            output.flush().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn copy(&mut self, index: usize, output: &mut impl Write) -> Result<(), String> {
        let entry = &self.entries[index];
        let broken = || format!("Package entry {} is damaged", entry.name);
        let mut header = [0; 30];
        self.file.seek(SeekFrom::Start(entry.local_offset)).map_err(|e| e.to_string())?;
        self.file.read_exact(&mut header).map_err(|_| broken())?;
        if u32_at(&header, 0) != LOCAL_SIGNATURE {
            return Err(broken());
        }
        let skip = u64::from(u16_at(&header, 26)) + u64::from(u16_at(&header, 28));
        self.file.seek(SeekFrom::Current(skip as i64)).map_err(|e| e.to_string())?;
        let data = (&mut self.file).take(entry.compressed);
        let mut checked = Checked { inner: output, crc: Crc::new() };
        let written = match entry.method {
            0 => io::copy(&mut { data }, &mut checked),
            8 => io::copy(&mut DeflateDecoder::new(data), &mut checked),
            method => return Err(format!("Package entry {} uses unsupported compression {method}", entry.name)),
        }
        .map_err(|e| format!("Cannot unpack {}: {e}", entry.name))?;
        if written != entry.size || checked.crc.sum() != entry.crc {
            return Err(broken());
        }
        Ok(())
    }
}

struct Checked<'a, W: Write> {
    inner: &'a mut W,
    crc: Crc,
}

impl<W: Write> Write for Checked<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.crc.update(&buf[..written]);
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn safe_relative(name: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(name.replace('\\', "/"));
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            _ => return Err(format!("Package entry {name} has an unsafe path")),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("Package entry {name} has an empty path"));
    }
    Ok(clean)
}
