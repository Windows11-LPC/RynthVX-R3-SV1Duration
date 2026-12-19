mod common;
mod neural;
mod registry;
mod stages;
pub(crate) mod types;
mod vocoder;

use super::{Result, VoiceError, array, range, u32_at};

struct Entry {
    aliases: [u64; 12],
    id: [u8; 16],
}

pub(crate) struct Record {

    pub bytes: Vec<u8>,
    pub children: Vec<usize>,
}

struct Frame {
    record: Record,
    remaining: usize,
}

pub(crate) fn root_type(bytes: &[u8]) -> Result<[u8; 16]> {
    if u32_at(bytes, 0)? != 0x7fca00ff || !matches!(u32_at(bytes, 8)?, 0x7fca40ff | 0x7fca41ff) {
        return Err(VoiceError::new("Embedded DNNI root header is invalid"));
    }
    let alias = match u32_at(bytes, 4)? {
        1 => registry::tag_hash(&bytes[range(12, 8, bytes.len())?]),
        2 => u64::from_le_bytes(array(bytes, 12)?),
        version => {
            return Err(VoiceError::new(format!(
                "Unsupported embedded DNNI version {version}"
            )));
        }
    };
    Ok(registry::resolve(alias))
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Record>> {
    parse_with(bytes, false)
}

/// Parses an embedded DNNI tree, accepting cleanly framed trailing records left
/// when an external bank tool shrinks a model tree in place.
pub(crate) fn parse_flat(bytes: &[u8]) -> Result<Vec<Record>> {
    parse_with(bytes, true)
}

fn parse_with(bytes: &[u8], allow_trailing_records: bool) -> Result<Vec<Record>> {
    if u32_at(bytes, 0)? != 0x7fca00ff {
        return Err(VoiceError::new("Embedded DNNI signature is invalid"));
    }
    let version = u32_at(bytes, 4)?;
    if !matches!(version, 1 | 2) {
        return Err(VoiceError::new(format!(
            "Unsupported embedded DNNI version {version}"
        )));
    }
    let mut offset = 8;
    let records = consume_tree(bytes, &mut offset, version)?;
    while offset < bytes.len() && allow_trailing_records {
        consume_tree(bytes, &mut offset, version)?;
    }
    if offset != bytes.len() {
        return Err(VoiceError::new(
            "Embedded DNNI tree does not exactly consume its resource",
        ));
    }
    Ok(records)
}

fn consume_tree(bytes: &[u8], offset: &mut usize, version: u32) -> Result<Vec<Record>> {
    let mut frames = vec![open(bytes, offset, version)?];
    let mut records = Vec::new();
    while let Some(frame) = frames.last_mut() {
        if frame.remaining != 0 {
            frame.remaining -= 1;
            frames.push(open(bytes, offset, version)?);
            continue;
        }
        let index = records.len();
        let frame = frames.pop().expect("current inline record exists");
        records.push(frame.record);
        if let Some(parent) = frames.last_mut() {
            parent.record.children.push(index);
        }
    }
    Ok(records)
}

fn open(bytes: &[u8], offset: &mut usize, version: u32) -> Result<Frame> {
    let header = &bytes[range(*offset, 20, bytes.len())?];
    if !matches!(u32_at(header, 0)?, 0x7fca40ff | 0x7fca41ff) {
        return Err(VoiceError::new("Embedded DNNI node marker is invalid"));
    }
    let identity = match version {
        1 => registry::tag_hash(&header[4..12]),
        2 => u64::from_le_bytes(array(header, 4)?),
        _ => unreachable!("embedded version checked"),
    };
    let stored_count = u32_at(header, 12)?;
    let children = if version == 1 {
        stored_count
    } else {
        ((identity as u32 ^ (identity >> 32) as u32 ^ stored_count) ^ 0xac5e7bd5) / 3
    } as usize;
    let length = u32_at(header, 16)? as usize;
    let payload_range = range(*offset + 20, length, bytes.len())?;
    if children > (bytes.len() - payload_range.end) / 20 {
        return Err(VoiceError::new(
            "Embedded DNNI child count exceeds its remaining records",
        ));
    }
    let payload = &bytes[payload_range.clone()];
    let mut record_bytes = Vec::with_capacity(16 + payload.len());
    record_bytes.extend_from_slice(&registry::resolve(identity));
    record_bytes.extend_from_slice(payload);
    *offset = payload_range.end;
    Ok(Frame {
        record: Record {
            bytes: record_bytes,

            children: Vec::new(),
        },
        remaining: children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_v1_leaf(tag: &[u8; 8], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x7fca40ffu32.to_le_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn parse_flat_accepts_framed_trailing_records_while_strict_parse_rejects() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0x7fca00ffu32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&encode_v1_leaf(b"prim1\0\0\0", &[1, 2, 3, 4]));
        bytes.extend_from_slice(&encode_v1_leaf(b"prim1\0\0\0", &[5, 6, 7, 8]));

        assert!(parse(&bytes).is_err());
        let records = parse_flat(&bytes).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(&records[0].bytes[16..], &[1, 2, 3, 4]);

        bytes.extend_from_slice(&[0xff, 0x00]);
        assert!(parse_flat(&bytes).is_err());
    }
}
