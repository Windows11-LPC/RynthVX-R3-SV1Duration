use serde::Serialize;
use std::{fs::File, io::Read, path::PathBuf, sync::Arc};

const MAX_ARTWORK_BYTES: u64 = 64 * 1024 * 1024;

pub(super) enum ArtworkRole {
    Avatar,
    Portrait,
}

impl ArtworkRole {
    pub(super) fn from_resource(id: [u8; 16]) -> Option<Self> {
        match u128::from_be_bytes(id) {
            0xb8ee1171c55fb5927807ea16c297a90b
            | 0xa6417d1ec535696a90c40e50c2e08b17
            | 0x99eff93490e55c939ed832f19d9542ec
            | 0x7605328cd3c57e0a0e271b4c590ef368
            | 0xdb7c34f026a76005fbc94064770cf7a9
            | 0x550be9026df5898b6e70beebf545946d => Some(Self::Avatar),
            0x175803adc810aba27ec51bb4df92d5e3
            | 0xd9034be2ee55b382bf88c39ef6a56150
            | 0x6548e7845b2ad4599d1416ed08e96272
            | 0x691000f1b4fc53217efbb81d34ddccdd => Some(Self::Portrait),
            _ => None,
        }
    }

    /// Classifies artwork whose resource ID is not listed above by its shape:
    /// avatars are square, character portraits are taller than they are wide.
    pub(super) fn from_png_header(header: &[u8]) -> Option<Self> {
        let (width, height) = png_dimensions(header).ok()?;
        if width.abs_diff(height) <= width / 20 {
            Some(Self::Avatar)
        } else {
            (height > width).then_some(Self::Portrait)
        }
    }
}

pub(super) const PNG_HEADER_BYTES: usize = 33;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "source", rename_all = "camelCase")]
pub enum VoiceArtwork {
    File {
        path: PathBuf,
        uri: String,
        #[serde(skip)]
        bytes: Arc<[u8]>,
    },
    Embedded {
        uri: String,
        #[serde(skip)]
        bytes: Arc<[u8]>,
    },
}

// Catalog caches store file locations, never trusted decoded image bytes.
// Reload through the same bounded validator when reading an instrument cache.
impl<'de> serde::Deserialize<'de> for VoiceArtwork {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(tag = "source", rename_all = "camelCase")]
        enum StoredArtwork {
            File { path: PathBuf },
        }
        let StoredArtwork::File { path } = StoredArtwork::deserialize(deserializer)?;
        Self::from_file(path).map_err(serde::de::Error::custom)
    }
}

impl VoiceArtwork {
    pub fn from_file(path: PathBuf) -> super::Result<Self> {
        let mut file = File::open(&path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX_ARTWORK_BYTES {
            return Err(super::super::VoiceError::new(
                "The voice image exceeds the file size limit",
            ));
        }
        let mut header = [0; PNG_HEADER_BYTES];
        file.read_exact(&mut header)?;
        validate_png(&header)?;
        let mut bytes = header.to_vec();
        file.take(MAX_ARTWORK_BYTES + 1 - header.len() as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_ARTWORK_BYTES {
            return Err(super::super::VoiceError::new(
                "The voice image exceeds the file size limit",
            ));
        }
        let uri = format!(
            "bytes://voice-artwork/{:032x}.png",
            xxhash_rust::xxh3::xxh3_128(&bytes)
        );
        Ok(Self::File {
            path,
            uri,
            bytes: bytes.into(),
        })
    }

    pub(super) fn embedded(bytes: Vec<u8>) -> super::Result<Self> {
        if bytes.len() as u64 > MAX_ARTWORK_BYTES {
            return Err(super::super::VoiceError::new(
                "The voice image exceeds the file size limit",
            ));
        }
        validate_png(&bytes)?;
        let uri = format!(
            "bytes://voice-artwork/{:032x}.png",
            xxhash_rust::xxh3::xxh3_128(&bytes)
        );
        Ok(Self::Embedded {
            uri,
            bytes: bytes.into(),
        })
    }
}

fn validate_png(bytes: &[u8]) -> super::Result<()> {
    png_dimensions(bytes).map(|_| ())
}

fn png_dimensions(bytes: &[u8]) -> super::Result<(u32, u32)> {
    if bytes.len() < PNG_HEADER_BYTES
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes[8..12] != 13_u32.to_be_bytes()
        || &bytes[12..16] != b"IHDR"
    {
        return Err(super::super::VoiceError::new(
            "The voice image has an invalid PNG header",
        ));
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width == 0
        || height == 0
        || width > 8192
        || height > 16384
        || u64::from(width) * u64::from(height) > 32_000_000
    {
        return Err(super::super::VoiceError::new(
            "The voice image dimensions are invalid or exceed the limit",
        ));
    }
    Ok((width, height))
}
