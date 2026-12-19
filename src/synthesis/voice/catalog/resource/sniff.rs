//! Finds voice artwork stored under resource IDs the catalog does not list.
//!
//! Banks repackaged by other editions keep their avatar and portrait PNGs under different IDs,
//! so any small resource whose payload begins with a PNG header is classified by its shape.

use std::{fs::File, io::{Read, Seek, SeekFrom}};

use super::{FileMetadata, payload};
use crate::synthesis::voice::{
    Result, array, catalog::{VoiceArtwork, artwork::{ArtworkRole, PNG_HEADER_BYTES}},
    format::FormatContext, stream, u32_at,
};

const MAX_ARTWORK_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn is_candidate(length: u64) -> bool {
    (PNG_HEADER_BYTES as u64..=MAX_ARTWORK_BYTES as u64).contains(&length)
}

pub(super) fn fill(
    file: &mut File,
    records: &[&[u8; 56]],
    material: &[u8; 32],
    context: &FormatContext,
    metadata: &mut FileMetadata,
) {
    for record in records {
        if metadata.icon.is_some() && metadata.portrait.is_some() {
            break;
        }
        // Artwork is cosmetic: an unreadable resource is skipped rather than failing the voice.
        let Ok(Some(role)) = role(file, *record, material, context) else { continue };
        let slot = match role {
            ArtworkRole::Avatar => &mut metadata.icon,
            ArtworkRole::Portrait => &mut metadata.portrait,
        };
        if slot.is_none() {
            *slot = payload::read(file, *record, material, context, MAX_ARTWORK_BYTES)
                .and_then(VoiceArtwork::embedded)
                .ok();
        }
    }
}

/// Reads only the first bytes of a resource and classifies it when it is a PNG.
fn role(file: &mut File, record: &[u8; 56], material: &[u8; 32], context: &FormatContext) -> Result<Option<ArtworkRole>> {
    file.seek(SeekFrom::Start(u64::from(u32_at(record, 48)?)))?;
    let mut header = [0u8; PNG_HEADER_BYTES];
    file.read_exact(&mut header)?;
    let header = match u32_at(record, 32)? {
        1 => stream::decode(&header, &context.constants, material, &array(record, 36)?, 0)?,
        _ => header.to_vec(),
    };
    Ok(ArtworkRole::from_png_header(&header))
}
