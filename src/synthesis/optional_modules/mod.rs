mod host_math;
mod invocation;

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};
use wasmi::{Engine, Module};

struct CachedModule {
    modified: Option<SystemTime>,
    bytes: u64,
    module: Arc<Module>,
    model_modified: Option<SystemTime>,
    model_bytes: u64,
    model: Option<Arc<Vec<u8>>>,
}

fn model_meta(path: &Path) -> Result<Option<(Option<SystemTime>, u64)>, String> {
    match fs::metadata(path) {
        Ok(meta) => Ok(Some((meta.modified().ok(), meta.len()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot inspect module data {}: {error}", path.display())),
    }
}

pub(crate) fn evaluate(path: &Path, input: &[u8]) -> Result<Vec<u8>, String> {
    if input.len() > 16 * 1024 * 1024 {
        return Err("Optional module request exceeds 16 MiB".into());
    }
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedModule>>> = OnceLock::new();
    let engine = ENGINE.get_or_init(Engine::default);
    let metadata = fs::metadata(path)
        .map_err(|error| format!("Cannot read optional module {}: {error}", path.display()))?;
    let modified = metadata.modified().ok();
    let model_path = path.with_extension("json");
    let model_info = model_meta(&model_path)?;
    let (module, model) = {
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| "Optional module cache is unavailable")?;
        let (mod_time, mod_len) = model_info.unwrap_or((None, 0));
        if let Some(cached) = cache.get(path)
            && cached.modified == modified
            && cached.bytes == metadata.len()
            && cached.model_modified == mod_time
            && cached.model_bytes == mod_len
            && cached.model.is_some() == model_info.is_some()
        {
            (Arc::clone(&cached.module), cached.model.clone())
        } else {
            let module = if let Some(cached) = cache.get(path)
                && cached.modified == modified
                && cached.bytes == metadata.len()
            {
                Arc::clone(&cached.module)
            } else {
                let bytes = fs::read(path).map_err(|error| error.to_string())?;
                let module =
                    Arc::new(Module::new(engine, &bytes[..]).map_err(|error| {
                        format!("Invalid optional module {}: {error}", path.display())
                    })?);
                if let Some(import) = module
                    .imports()
                    .find(|import| !host_math::supports(import.module(), import.name()))
                {
                    return Err(format!(
                        "Unsupported optional module import: {}.{}",
                        import.module(),
                        import.name()
                    ));
                }
                module
            };
            let model = match fs::read(&model_path) {
                Ok(bytes) => Some(Arc::new(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(format!(
                        "Cannot read module data {}: {error}",
                        model_path.display()
                    ));
                }
            };
            let (mod_time, mod_len) = model_meta(&model_path)?.unwrap_or((None, 0));
            cache.insert(
                path.to_owned(),
                CachedModule {
                    modified,
                    bytes: metadata.len(),
                    module: Arc::clone(&module),
                    model_modified: mod_time,
                    model_bytes: mod_len,
                    model: model.clone(),
                },
            );
            (module, model)
        }
    };
    invocation::run(
        engine,
        &module,
        input,
        model.as_deref().map(Vec::as_slice),
    )
    .map_err(|error| format!("Optional module {}: {error}", path.display()))
}
