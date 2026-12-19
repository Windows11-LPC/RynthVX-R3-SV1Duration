use std::{ffi::c_void, os::windows::ffi::OsStringExt, path::PathBuf, ptr};

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetSpecialFolderPathW(
        window: *mut c_void,
        path: *mut u16,
        folder: i32,
        create: i32,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}

const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
const RRF_RT_REG_SZ: u32 = 0x2;

/// Reads a `REG_SZ` value from `HKEY_LOCAL_MACHINE`.
pub(super) fn machine_string(subkey: &str, value: &str) -> Option<String> {
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (subkey, value) = (wide(subkey), wide(value));
    let mut buffer = [0u16; 256];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]).trim().to_owned())
}

const CSIDL_PERSONAL: i32 = 0x05;
const CSIDL_APPDATA: i32 = 0x1a;

pub(super) fn roaming_directory() -> Result<PathBuf, String> {
    special_folder(CSIDL_APPDATA)
        .ok_or_else(|| "Could not locate the current user's roaming configuration directory.".into())
}

pub(super) fn documents_directory() -> Option<PathBuf> {
    special_folder(CSIDL_PERSONAL)
}

fn special_folder(folder: i32) -> Option<PathBuf> {
    let mut buffer = [0u16; 260];
    if unsafe { SHGetSpecialFolderPathW(ptr::null_mut(), buffer.as_mut_ptr(), folder, 0) } == 0 {
        return None;
    }
    let end = buffer.iter().position(|unit| *unit == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..end])))
}
