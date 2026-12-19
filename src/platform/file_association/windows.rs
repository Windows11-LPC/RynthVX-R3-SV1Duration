use std::{ffi::c_void, path::Path, ptr};

const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
const KEY_SET_VALUE: u32 = 0x2;
const REG_SZ: u32 = 1;
const RRF_RT_REG_SZ: u32 = 2;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        key: isize,
        subkey: *const u16,
        reserved: u32,
        class: *mut u16,
        options: u32,
        access: u32,
        security: *const c_void,
        result: *mut isize,
        disposition: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: isize,
        name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        size: u32,
    ) -> i32;
    fn RegGetValueW(
        key: isize,
        subkey: *const u16,
        name: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHChangeNotify(event: i32, flags: u32, item1: *const c_void, item2: *const c_void);
}

pub(super) fn register(executable: &Path) -> Result<(), String> {
    let executable = executable
        .to_str()
        .ok_or("Executable path is not Unicode")?;
    let command = format!("\"{executable}\" \"%1\"");
    let icon = format!("\"{executable}\",0");
    let mut changed = false;
    for (key, name, value) in [
        (r"Software\Classes\.rvp", "", "RynthVX.Project"),
        (
            r"Software\Classes\.rvp\OpenWithProgids",
            "RynthVX.Project",
            "",
        ),
        (r"Software\Classes\RynthVX.Project", "", "RynthVX Project"),
        (
            r"Software\Classes\RynthVX.Project\DefaultIcon",
            "",
            icon.as_str(),
        ),
        (
            r"Software\Classes\RynthVX.Project\shell\open\command",
            "",
            command.as_str(),
        ),
        (
            r"Software\RynthVX\Capabilities",
            "ApplicationName",
            "RynthVX",
        ),
        (
            r"Software\RynthVX\Capabilities",
            "ApplicationDescription",
            "RynthVX singing synthesis editor",
        ),
        (
            r"Software\RynthVX\Capabilities\FileAssociations",
            ".rvp",
            "RynthVX.Project",
        ),
        (
            r"Software\RegisteredApplications",
            "RynthVX",
            r"Software\RynthVX\Capabilities",
        ),
    ] {
        changed |= set_string(key, name, value)?;
    }
    // Windows protects explicit UserChoice defaults. Register the handler and
    // notify Explorer without attempting to forge or delete UserChoice hashes.
    if changed {
        unsafe {
            SHChangeNotify(0x0800_0000, 0, ptr::null(), ptr::null());
        }
    }
    Ok(())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn set_string(subkey: &str, name: &str, value: &str) -> Result<bool, String> {
    let (subkey, name, value) = (wide(subkey), wide(name), wide(value));
    let mut existing = vec![0u16; value.len()];
    let mut size = std::mem::size_of_val(existing.as_slice()) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            existing.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status == 0 && size as usize == value.len() * 2 && existing == value {
        return Ok(false);
    }
    let mut key = 0;
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null_mut(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(std::io::Error::from_raw_os_error(status).to_string());
    }
    let status = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            std::mem::size_of_val(value.as_slice()) as u32,
        )
    };
    unsafe {
        RegCloseKey(key);
    }
    if status != 0 {
        return Err(std::io::Error::from_raw_os_error(status).to_string());
    }
    Ok(true)
}
