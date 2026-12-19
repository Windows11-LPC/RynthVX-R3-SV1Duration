use std::ffi::c_void;
use vst3::{
    ComRef,
    Steinberg::{IBStream, IBStreamTrait, kResultOk},
};

pub unsafe fn read_stream_all(stream: *mut IBStream) -> Vec<u8> {
    let Some(stream) = (unsafe { ComRef::from_raw(stream) }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let mut bytes_read = 0_i32;
        let res = unsafe {
            stream.read(
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as i32,
                &mut bytes_read,
            )
        };
        if res != kResultOk || bytes_read <= 0 {
            break;
        }
        out.extend_from_slice(&chunk[..bytes_read as usize]);
        if out.len() > 64 * 1024 * 1024 {
            break;
        }
    }
    out
}

pub unsafe fn write_stream_all(stream: *mut IBStream, data: &[u8]) -> bool {
    let Some(stream) = (unsafe { ComRef::from_raw(stream) }) else {
        return false;
    };
    let mut offset = 0usize;
    while offset < data.len() {
        let remaining = &data[offset..];
        let to_write = remaining.len().min(i32::MAX as usize) as i32;
        let mut written = 0_i32;
        let res = unsafe {
            stream.write(
                remaining.as_ptr() as *mut c_void,
                to_write,
                &mut written,
            )
        };
        if res != kResultOk || written <= 0 {
            return false;
        }
        offset += written as usize;
    }
    true
}
