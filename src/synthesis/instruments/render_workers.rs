use std::sync::{Arc, Mutex, OnceLock, mpsc};

type Task = Box<dyn FnOnce() + Send + 'static>;

const MAX_WORKERS: usize = 3;

pub(super) fn count() -> usize {
    let configured = crate::synthesis::disk_cache::render_threads();
    if configured > 0 {
        return (configured / 2).clamp(1, configured.min(MAX_WORKERS));
    }
    std::thread::available_parallelism().map_or(1, |threads| (threads.get() / 8).clamp(1, MAX_WORKERS))
}

/// Render contexts move between work units; the operating-system workers stay alive.
pub(super) fn spawn(task: impl FnOnce() + Send + 'static) {
    static QUEUE: OnceLock<mpsc::Sender<Task>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Task>();
        let receiver = Arc::new(Mutex::new(receiver));
        for index in 0..MAX_WORKERS {
            let receiver = receiver.clone();
            std::thread::Builder::new()
                .name(format!("instrument-render-{index}"))
                .spawn(move || {
                    loop {
                        let task = match receiver
                            .lock()
                            .expect("Instrument worker queue poisoned")
                            .recv()
                        {
                            Ok(task) => task,
                            Err(_) => break,
                        };
                        // A failed job disconnects its own result channel, while the worker remains usable.
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                    }
                })
                .expect("Cannot create instrument render worker");
        }
        sender
    });
    queue
        .send(Box::new(task))
        .expect("Instrument render workers stopped");
}
