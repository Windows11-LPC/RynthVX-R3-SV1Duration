use super::read;
use crate::synthesis::phone_conversion::{PhoneConversion, installed};
use std::ffi::c_void;

fn word(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn integer(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?) as usize)
}

pub(super) fn extract(process: *mut c_void, base: usize) -> Option<Vec<u8>> {
    let mut header = [0u8; 4096];
    if !read(process, base, &mut header) || &header[..2] != b"MZ" {
        return None;
    }
    let pe = integer(&header, 60)?;
    if header.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let count = usize::from(word(&header, pe + 6)?).min(96);
    let table = pe.checked_add(24 + usize::from(word(&header, pe + 20)?))?;
    for index in 0..count {
        let section = table.checked_add(index * 40)?;
        let flags = integer(&header, section + 36)?;
        // Conversion data is read-only data. Never scan or invoke native rendering code.
        if flags & 0x40000000 == 0 || flags & 0x20000000 != 0 {
            continue;
        }
        let size = integer(&header, section + 8)?;
        let offset = integer(&header, section + 12)?;
        if !(PhoneConversion::BYTE_LENGTH..=128 * 1024 * 1024).contains(&size) {
            continue;
        }
        let mut cursor = 0;
        while cursor < size {
            let count = (size - cursor).min(128 * 1024);
            let mut bytes = vec![0u8; count];
            if read(
                process,
                base.checked_add(offset)?.checked_add(cursor)?,
                &mut bytes,
            ) && let Some(data) = installed::find(&bytes)
            {
                return Some(data);
            }
            if count <= PhoneConversion::BYTE_LENGTH {
                break;
            }
            cursor += count - PhoneConversion::BYTE_LENGTH + 1;
        }
    }
    None
}
