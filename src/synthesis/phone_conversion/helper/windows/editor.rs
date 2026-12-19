use super::{Handle, image, wide};
use crate::synthesis::voice::{Result, VoiceError};
use std::{
    ffi::c_void,
    mem::size_of,
    path::Path,
    ptr,
    time::{Duration, Instant},
};

#[repr(C)]
struct Startup {
    size: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    chars_x: u32,
    chars_y: u32,
    fill: u32,
    flags: u32,
    show: u16,
    reserved_size: u16,
    reserved_bytes: *mut u8,
    stdin: *mut c_void,
    stdout: *mut c_void,
    stderr: *mut c_void,
}

#[repr(C)]
struct ProcessInfo {
    process: *mut c_void,
    thread: *mut c_void,
    id: u32,
    thread_id: u32,
}

#[repr(C)]
struct Module {
    size: u32,
    id: u32,
    process_id: u32,
    global_usage: u32,
    process_usage: u32,
    base: *mut u8,
    bytes: u32,
    handle: *mut c_void,
    name: [u16; 256],
    path: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateProcessW(
        application: *const u16,
        command: *mut u16,
        process_security: *const c_void,
        thread_security: *const c_void,
        inherit: i32,
        flags: u32,
        environment: *const c_void,
        directory: *const u16,
        startup: *const Startup,
        info: *mut ProcessInfo,
    ) -> i32;
    fn CreateJobObjectW(security: *const c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(job: *mut c_void, class: i32, data: *const c_void, size: u32)
    -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    fn TerminateProcess(process: *mut c_void, code: u32) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn ResumeThread(thread: *mut c_void) -> u32;
    fn CreateToolhelp32Snapshot(flags: u32, id: u32) -> *mut c_void;
    fn Module32FirstW(snapshot: *mut c_void, module: *mut Module) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: *const c_void,
        flags: u32,
        access: u32,
        security: *const c_void,
    ) -> *mut c_void;
    fn CloseDesktop(desktop: *mut c_void) -> i32;
}

struct Desktop(*mut c_void);
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe {
            CloseDesktop(self.0);
        }
    }
}

struct EditorProcess {
    process: Handle,
    _job: Handle,
    id: u32,
}
impl Drop for EditorProcess {
    fn drop(&mut self) {
        unsafe {
            TerminateProcess(self.process.0, 0);
            WaitForSingleObject(self.process.0, 1000);
        }
    }
}

fn error() -> VoiceError {
    VoiceError::new(std::io::Error::last_os_error().to_string())
}

pub(super) fn extract(path: &Path) -> Result<Vec<u8>> {
    let name = format!("RynthVX-resource-{}", uuid::Uuid::new_v4());
    let mut desktop_name = wide(std::ffi::OsStr::new(&name));
    let desktop = Desktop(unsafe {
        CreateDesktopW(
            desktop_name.as_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            0x01ff,
            ptr::null(),
        )
    });
    if desktop.0.is_null() {
        return Err(error());
    }
    let job = Handle(unsafe { CreateJobObjectW(ptr::null(), ptr::null()) });
    if job.0.is_null() {
        return Err(error());
    }
    // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: a timed-out helper also terminates its editor child.
    #[repr(C, align(8))]
    struct JobLimits([u8; 144]);
    let mut limits = JobLimits([0; 144]);
    limits.0[16..20].copy_from_slice(&0x2000_u32.to_le_bytes());
    if unsafe {
        SetInformationJobObject(
            job.0,
            9,
            limits.0.as_ptr().cast(),
            size_of::<JobLimits>() as u32,
        )
    } == 0
    {
        return Err(error());
    }
    let filename = wide(path.as_os_str());
    let mut command = wide(std::ffi::OsStr::new(&format!("\"{}\"", path.display())));
    let directory = wide(path.parent().unwrap_or(Path::new(".")).as_os_str());
    let mut startup: Startup = unsafe { std::mem::zeroed() };
    startup.size = size_of::<Startup>() as u32;
    startup.desktop = desktop_name.as_mut_ptr();
    startup.flags = 1; // STARTF_USESHOWWINDOW, SW_HIDE.
    let mut info: ProcessInfo = unsafe { std::mem::zeroed() };
    if unsafe {
        CreateProcessW(
            filename.as_ptr(),
            command.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            0x08000004,
            ptr::null(),
            directory.as_ptr(),
            &startup,
            &mut info,
        )
    } == 0
    {
        return Err(error());
    }
    let process = EditorProcess {
        process: Handle(info.process),
        _job: job,
        id: info.id,
    };
    let thread = Handle(info.thread);
    if unsafe { AssignProcessToJobObject(process._job.0, process.process.0) } == 0 {
        return Err(error());
    }
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        return Err(error());
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if unsafe { WaitForSingleObject(process.process.0, 0) } == 0 {
            break;
        }
        if let Some(base) = image_base(process.id)
            && let Some(bytes) = image::extract(process.process.0, base)
        {
            return Ok(bytes);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(VoiceError::new(
        "Installed SV2 editor did not expose supported conversion data",
    ))
}

fn image_base(id: u32) -> Option<usize> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(0x8, id) };
    if snapshot == ptr::without_provenance_mut(usize::MAX) {
        return None;
    }
    let snapshot = Handle(snapshot);
    let mut module: Module = unsafe { std::mem::zeroed() };
    module.size = size_of::<Module>() as u32;
    (unsafe { Module32FirstW(snapshot.0, &mut module) } != 0).then_some(module.base as usize)
}
