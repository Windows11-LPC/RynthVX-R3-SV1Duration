mod editor;
mod image;

use crate::synthesis::voice::{Result, VoiceError};
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetCurrentProcess() -> *mut c_void;
    pub(super) fn CloseHandle(handle: *mut c_void) -> i32;
    fn ReadProcessMemory(
        process: *mut c_void,
        address: *const c_void,
        output: *mut c_void,
        size: usize,
        read: *mut usize,
    ) -> i32;
}

pub(super) struct Handle(pub *mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub(super) fn wide(path: &std::ffi::OsStr) -> Vec<u16> {
    path.encode_wide().chain(Some(0)).collect()
}

pub(super) fn read(process: *mut c_void, address: usize, bytes: &mut [u8]) -> bool {
    let mut received = 0;
    let success = unsafe {
        ReadProcessMemory(
            process,
            address as *const c_void,
            bytes.as_mut_ptr().cast(),
            bytes.len(),
            &mut received,
        )
    };
    success != 0 && received == bytes.len()
}

pub(super) fn extract(path: &Path) -> Result<Vec<u8>> {
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("synthv-studio.exe"))
    {
        return editor::extract(path);
    }
    if path
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("vst3"))
    {
        return Err(VoiceError::new(
            "Expected an installed SV2 editor or VST3 module",
        ));
    }
    let filename = wide(path.as_os_str());
    let module = unsafe { LoadLibraryExW(filename.as_ptr(), std::ptr::null_mut(), 0x1100) };
    if module.is_null() {
        return Err(VoiceError::new(std::io::Error::last_os_error().to_string()));
    }
    // The helper exits immediately afterward; plugin initialization never enters the host UI process.
    image::extract(unsafe { GetCurrentProcess() }, module as usize)
        .ok_or_else(|| VoiceError::new("SV2 module has no supported conversion data"))
}
