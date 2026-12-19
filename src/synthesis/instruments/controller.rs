use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

pub fn path() -> Result<PathBuf, String> {
    crate::platform::config_directory().map(|root| {
        root.join("models")
            .join("instrument-performance")
            .join("instrument_controller.wasm")
    })
}

pub fn installed() -> bool {
    path().is_ok_and(|path| path.is_file())
}

pub(crate) fn evaluate(request: &[u8], cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Instrument performance preparation cancelled".into());
    }
    let result = crate::synthesis::optional_modules::evaluate(&path()?, request)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Instrument performance preparation cancelled".into());
    }
    Ok(result)
}
