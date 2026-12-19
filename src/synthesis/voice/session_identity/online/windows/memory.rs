use std::ffi::c_void;

use zeroize::Zeroizing;

use super::{Result, VoiceError, native::*};

const MAXIMUM_FIELD_BYTES: usize = 256;
pub(super) fn session_field(process: &Handle, slot: usize, identity_offset: usize) -> Result<Zeroizing<Vec<u8>>> {
    let object = pointer(process, slot)?;
    let field_pointer = object
        .checked_add(identity_offset)
        .ok_or_else(|| VoiceError::new("The original editor's model context address is invalid."))?;
    let text = pointer(process, field_pointer)?;

    let mut field = Zeroizing::new(vec![0u8; MAXIMUM_FIELD_BYTES]);
    for offset in 0..MAXIMUM_FIELD_BYTES {
        let address = text
            .checked_add(offset)
            .ok_or_else(|| VoiceError::new("The original editor's model context address is invalid."))?;
        read(process, address, &mut field[offset..offset + 1])?;
        if field[offset] == 0 {

            let mut confirmation = Zeroizing::new(vec![0u8; offset + 1]);
            read(process, text, &mut confirmation)?;
            if pointer(process, slot)? != object || pointer(process, field_pointer)? != text {
                return Err(VoiceError::new(
                    "The original editor's online session changed while reading; retry.",
                ));
            }
            if confirmation[..] != field[..offset + 1] {
                return Err(VoiceError::new(
                    "The original editor's online context changed while reading; retry.",
                ));
            }
            if offset == 0 {
                return Err(VoiceError::new(
                    "The original editor has not prepared an online model context; sign in and load a voice first.",
                ));
            }
            if std::str::from_utf8(&field[..offset]).is_err() {
                return Err(VoiceError::new("The original editor's model context is not valid UTF-8."));
            }
            field.truncate(offset);
            return Ok(field);
        }
    }
    Err(VoiceError::new(
        "The original editor's model context exceeds the safe read limit; import stopped.",
    ))
}

fn pointer(process: &Handle, address: usize) -> Result<usize> {
    let mut bytes = [0; 8];
    read(process, address, &mut bytes)?;
    Ok(u64::from_le_bytes(bytes) as usize)
}

fn read(process: &Handle, address: usize, output: &mut [u8]) -> Result<()> {
    if address < 0x10000
        || address
            .checked_add(output.len())
            .is_none_or(|end| end >= 0x7fff_ffff_ffff)
    {
        return Err(VoiceError::new("The original editor's model context address is unavailable."));
    }
    let mut received = 0;

    let success = unsafe {
        ReadProcessMemory(
            process.0,
            address as *const c_void,
            output.as_mut_ptr().cast(),
            output.len(),
            &mut received,
        )
    };
    if success == 0 || received != output.len() {
        return Err(VoiceError::new(
            "Could not read the original editor's complete online context; confirm that its session is still running.",
        ));
    }
    Ok(())
}
