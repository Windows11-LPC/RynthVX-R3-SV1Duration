use std::sync::OnceLock;

pub(super) fn auto_threads() -> Result<usize, String> {
    let available = std::thread::available_parallelism()
        .map_err(|error| format!("Cannot determine synthesis concurrency: {error}"))?
        .get();
    static PHYSICAL: OnceLock<usize> = OnceLock::new();
    let physical = *PHYSICAL.get_or_init(|| physical_cores().unwrap_or(available));
    let limit = if intel() { 8 } else { 32 };
    Ok(physical.min(available).clamp(1, limit))
}

fn intel() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        // CPUID leaf zero is available on every x86-64 processor.
        let vendor = std::arch::x86_64::__cpuid(0);
        vendor.ebx == u32::from_le_bytes(*b"Genu")
            && vendor.edx == u32::from_le_bytes(*b"ineI")
            && vendor.ecx == u32::from_le_bytes(*b"ntel")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

#[cfg(windows)]
fn physical_cores() -> Option<usize> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLogicalProcessorInformationEx(
            relation: u32,
            buffer: *mut u8,
            length: *mut u32,
        ) -> i32;
    }
    let mut length = 0;
    // A null buffer queries the required allocation size for processor-core records.
    unsafe {
        GetLogicalProcessorInformationEx(0, std::ptr::null_mut(), &mut length);
    }
    if length == 0 {
        return None;
    }
    let mut storage = vec![0_usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
    let capacity = storage.len() * std::mem::size_of::<usize>();
    if unsafe { GetLogicalProcessorInformationEx(0, storage.as_mut_ptr().cast(), &mut length) } == 0
        || length as usize > capacity
    {
        return None;
    }
    // The allocation is aligned for the native records and initialized through its full length.
    let bytes =
        unsafe { std::slice::from_raw_parts(storage.as_ptr().cast::<u8>(), length as usize) };
    let mut offset = 0;
    let mut count = 0;
    while offset + 8 <= bytes.len() {
        let relation = u32::from_ne_bytes(bytes[offset..offset + 4].try_into().ok()?);
        let size = u32::from_ne_bytes(bytes[offset + 4..offset + 8].try_into().ok()?) as usize;
        if size < 8 || size > bytes.len() - offset {
            return None;
        }
        if relation == 0 {
            count += 1;
        }
        offset += size;
    }
    (offset == bytes.len() && count > 0).then_some(count)
}

#[cfg(target_os = "linux")]
fn physical_cores() -> Option<usize> {
    let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    let mut cores = std::collections::BTreeSet::new();
    for processor in info.split("\n\n") {
        let field = |name| {
            processor
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find_map(|(key, value)| (key.trim() == name).then(|| value.trim()))
        };
        if let (Some(package), Some(core)) = (field("physical id"), field("core id")) {
            cores.insert((package, core));
        }
    }
    (!cores.is_empty()).then_some(cores.len())
}

#[cfg(target_os = "macos")]
fn physical_cores() -> Option<usize> {
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            old: *mut std::ffi::c_void,
            length: *mut usize,
            new: *mut std::ffi::c_void,
            new_length: usize,
        ) -> i32;
    }
    let mut count = 0_u32;
    let mut length = std::mem::size_of_val(&count);
    let result = unsafe {
        sysctlbyname(
            c"hw.physicalcpu".as_ptr(),
            (&mut count as *mut u32).cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    (result == 0 && length == std::mem::size_of_val(&count) && count > 0).then_some(count as usize)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn physical_cores() -> Option<usize> {
    None
}
