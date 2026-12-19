use crate::synthesis::voice::{PHONE_SET_TYPE_ID, PhoneSet, Result, VoiceError, embedded::Record};
use std::path::Path;

pub(super) fn apply(
    records: &mut [Record],
    voice_directory: Option<&Path>,
    data_directory: Option<&Path>,
) -> Result<()> {
    for record in records {
        if record.bytes.get(..16) != Some(PHONE_SET_TYPE_ID.as_slice()) {
            continue;
        }
        let embedded = PhoneSet::parse(&record.bytes);
        let name = table_name(&record.bytes)?;
        if !name.contains("phones") {
            embedded?;
            continue;
        }
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(VoiceError::new("Invalid Flat phone table name"));
        }
        let filename = format!("{name}.data");
        let bundled = voice_directory
            .map(|directory| directory.join("phonesets").join(&filename))
            .filter(|path| path.is_file());
        let external = data_directory
            .map(|directory| directory.join(&filename))
            .filter(|path| path.is_file());
        let Some(source) = bundled.or(external) else {
            // Flat leaves an embedded table intact when no replacement is supplied.
            embedded.map_err(|_| {
                VoiceError::new(format!("Flat phoneme data is missing: {filename}"))
            })?;
            continue;
        };

        // The hook replaces named tables even when they already contain a full vocabulary.
        let mut replacement = record.bytes[..16].to_vec();
        replacement.extend(super::super::read(&source, 4 * 1024 * 1024)?);
        let classes = [
            "vowel",
            "diphthong",
            "coda",
            "stop",
            "affricate",
            "aspirate",
            "fricative",
            "nasal",
            "liquid",
            "semivowel",
            "silence",
            "breath",
            "trill",
        ];
        replacement.extend_from_slice(&(classes.len() as u32).to_le_bytes());
        for class in classes {
            super::string(&mut replacement, class);
        }
        PhoneSet::parse(&replacement)?;
        record.bytes = replacement;
    }
    Ok(())
}

fn table_name(bytes: &[u8]) -> Result<&str> {
    let length = bytes
        .get(16..20)
        .ok_or_else(|| VoiceError::new("Flat phone table reference is invalid"))?;
    let length = u32::from_le_bytes(length.try_into().unwrap()) as usize;
    let end = 20usize
        .checked_add(length)
        .ok_or_else(|| VoiceError::new("Flat phone table name is too long"))?;
    let name = bytes
        .get(20..end)
        .ok_or_else(|| VoiceError::new("Flat phone table reference is truncated"))?;
    std::str::from_utf8(name).map_err(|error| VoiceError::new(error.to_string()))
}
