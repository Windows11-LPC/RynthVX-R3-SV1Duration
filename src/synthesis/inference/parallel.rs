mod cpu;

use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::{Arc, Mutex};

static POOL: Mutex<Option<(usize, Arc<ThreadPool>)>> = Mutex::new(None);

pub(super) fn target_thread_count() -> Result<usize, String> {
    let configured = crate::synthesis::disk_cache::render_threads();
    if configured > 0 {
        return Ok(configured.clamp(1, crate::synthesis::disk_cache::MAX_RENDER_THREADS));
    }
    cpu::auto_threads()
}

pub(super) fn pool() -> Result<Arc<ThreadPool>, String> {
    let desired = target_thread_count()?;
    let mut guard = POOL
        .lock()
        .map_err(|_| "Synthesis thread pool lock poisoned".to_string())?;
    if let Some((threads, existing)) = guard.as_ref()
        && *threads == desired
    {
        return Ok(Arc::clone(existing));
    }
    let created = Arc::new(
        ThreadPoolBuilder::new()
            .num_threads(desired)
            .thread_name(|index| format!("synthesis-compute-{index}"))
            .start_handler(|_| crate::synthesis::execution::FloatingPointScope::initialize_worker())
            .build()
            .map_err(|error| format!("Cannot prepare synthesis compute pool: {error}"))?,
    );
    *guard = Some((desired, Arc::clone(&created)));
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_reconfigures_thread_count_dynamically() {
        crate::synthesis::disk_cache::configure(2, crate::synthesis::disk_cache::RenderCacheLevel::All, 4, None);
        let p2 = pool().unwrap();
        assert_eq!(p2.current_num_threads(), 2);

        crate::synthesis::disk_cache::configure(1, crate::synthesis::disk_cache::RenderCacheLevel::All, 4, None);
        let p1 = pool().unwrap();
        assert_eq!(p1.current_num_threads(), 1);

        crate::synthesis::disk_cache::configure(0, crate::synthesis::disk_cache::RenderCacheLevel::All, 4, None);
    }
}
