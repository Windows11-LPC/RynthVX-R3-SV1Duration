//! Host operating system and processor names, read at runtime for the About dialog.

/// A readable OS name and release; falls back to the target OS identifier.
pub fn os_name() -> String {
    imp::os_name().unwrap_or_else(|| std::env::consts::OS.to_owned())
}

/// The processor's marketing name; falls back to the target architecture.
pub fn cpu_name() -> String {
    imp::cpu_name().unwrap_or_else(|| std::env::consts::ARCH.to_owned())
}

#[cfg(windows)]
mod imp {
    use super::super::windows::machine_string;

    const VERSION_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

    pub fn os_name() -> Option<String> {
        let product = machine_string(VERSION_KEY, "ProductName")?;
        // Windows 11 still reports "Windows 10" as its product name; the build number tells them apart.
        let build: u32 = machine_string(VERSION_KEY, "CurrentBuildNumber")
            .and_then(|build| build.parse().ok())
            .unwrap_or_default();
        let product = if build >= 22000 { product.replacen("Windows 10", "Windows 11", 1) } else { product };
        Some(match machine_string(VERSION_KEY, "DisplayVersion") {
            Some(release) => format!("{product} {release}"),
            None => product,
        })
    }

    pub fn cpu_name() -> Option<String> {
        machine_string(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub fn os_name() -> Option<String> {
        let release = std::fs::read_to_string("/etc/os-release").ok()?;
        release
            .lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
            .map(|name| name.trim_matches('"').to_owned())
    }

    pub fn cpu_name() -> Option<String> {
        let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
        // x86 reports "model name"; many ARM kernels only report "Hardware" or "Processor".
        ["model name", "Hardware", "Processor"].into_iter().find_map(|field| {
            info.lines()
                .filter(|line| line.starts_with(field))
                .find_map(|line| line.split_once(':'))
                .map(|(_, name)| name.trim().to_owned())
                .filter(|name| !name.is_empty())
        })
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::{
        ffi::{CString, c_char, c_int, c_void},
        ptr,
    };

    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            old: *mut c_void,
            old_len: *mut usize,
            new: *mut c_void,
            new_len: usize,
        ) -> c_int;
    }

    fn sysctl_string(name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        let mut len = 0usize;
        if unsafe { sysctlbyname(name.as_ptr(), ptr::null_mut(), &mut len, ptr::null_mut(), 0) } != 0 {
            return None;
        }
        let mut buffer = vec![0u8; len];
        if unsafe { sysctlbyname(name.as_ptr(), buffer.as_mut_ptr().cast(), &mut len, ptr::null_mut(), 0) } != 0 {
            return None;
        }
        buffer.truncate(len);
        let text = String::from_utf8_lossy(&buffer);
        Some(text.trim_end_matches('\0').trim().to_owned()).filter(|text| !text.is_empty())
    }

    pub fn os_name() -> Option<String> {
        sysctl_string("kern.osproductversion").map(|version| format!("macOS {version}"))
    }

    pub fn cpu_name() -> Option<String> {
        sysctl_string("machdep.cpu.brand_string")
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    pub fn os_name() -> Option<String> {
        None
    }

    pub fn cpu_name() -> Option<String> {
        None
    }
}
