//! User-scoped RVP registration for portable editor installations.
use std::{
    path::Path,
    sync::{Mutex, OnceLock},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

type RegistrationResult = Result<(), String>;
static STATUS: OnceLock<Mutex<Option<RegistrationResult>>> = OnceLock::new();

pub fn status() -> Option<RegistrationResult> {
    STATUS
        .get()?
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

pub fn register_in_background() {
    let status = STATUS.get_or_init(|| Mutex::new(None));
    if let Err(error) = std::thread::Builder::new()
        .name("rvp-registration".into())
        .spawn(move || {
            let result = std::env::current_exe()
                .map_err(|error| error.to_string())
                .and_then(|exe| register(&exe));
            *status.lock().unwrap_or_else(|error| error.into_inner()) = Some(result);
        })
    {
        *status.lock().unwrap_or_else(|error| error.into_inner()) = Some(Err(error.to_string()));
    }
}

pub fn register(executable: &Path) -> RegistrationResult {
    if !executable.is_absolute() || !executable.is_file() {
        return Err("RVP registration requires an existing absolute executable path.".into());
    }
    #[cfg(windows)]
    {
        windows::register(executable)
    }
    #[cfg(target_os = "linux")]
    {
        linux::register(executable)
    }
    #[cfg(target_os = "macos")]
    {
        macos::register(executable)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Err("RVP association is unsupported on this platform.".into())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn write_if_changed(path: &Path, contents: &[u8]) -> Result<bool, String> {
    if std::fs::read(path).ok().as_deref() == Some(contents) {
        return Ok(false);
    }
    std::fs::create_dir_all(path.parent().ok_or("Missing registration directory")?)
        .map_err(|error| error.to_string())?;
    crate::storage::atomic_write(path, contents)?;
    Ok(true)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run(command: &mut std::process::Command) -> RegistrationResult {
    let output = command
        .output()
        .map_err(|error| format!("{command:?}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{command:?}: {} ({})",
        String::from_utf8_lossy(&output.stderr).trim(),
        output.status
    ))
}
