#![allow(clippy::missing_safety_doc)]

pub mod bridge;
pub mod host_ext;
pub mod session;
pub mod stream;
#[cfg(windows)]
pub mod view;
#[cfg(windows)]
pub mod view_input;
pub mod vst3_util;

use std::ffi::{CStr, CString, c_char};
use vst3::Steinberg::{char8, char16, tchar};

pub fn copy_cstring(src: &str, dst: &mut [char8]) {
    let c_string = CString::new(src).unwrap_or_default();
    let bytes = c_string.as_bytes_with_nul();
    for (s, d) in bytes.iter().zip(dst.iter_mut()) {
        *d = *s as char8;
    }
    if bytes.len() > dst.len()
        && let Some(last) = dst.last_mut()
    {
        *last = 0;
    }
}

pub fn copy_wstring(src: &str, dst: &mut [char16]) {
    let mut len = 0usize;
    for (unit, d) in src.encode_utf16().zip(dst.iter_mut()) {
        *d = unit as char16;
        len += 1;
    }
    if len < dst.len() {
        dst[len] = 0;
    } else if let Some(last) = dst.last_mut() {
        *last = 0;
    }
}

pub unsafe fn read_wstring(ptr: *const tchar, max_len: usize) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut units = Vec::new();
    for i in 0..max_len {
        let ch = unsafe { *ptr.add(i) } as u16;
        if ch == 0 {
            break;
        }
        units.push(ch);
    }
    String::from_utf16_lossy(&units)
}

pub unsafe fn read_cstr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}
