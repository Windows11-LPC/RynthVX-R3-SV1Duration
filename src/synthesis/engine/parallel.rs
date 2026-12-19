//! Ordered render jobs on the same bounded pool used by inference kernels.

use super::RenderStage;
use crate::synthesis::{
    execution, inference,
    voice::{Result, VoiceError},
};
use rayon::prelude::*;
use std::{sync::mpsc, time::Duration};

enum Update<T> {
    Progress(RenderStage),
    Finished(Result<Vec<T>>),
}

pub(super) fn map<T: Send, U: Send>(
    items: &mut [T],
    mut checkpoint: impl FnMut(RenderStage) -> Result<()>,
    work: impl Fn(&mut T, &dyn Fn(RenderStage) -> Result<()>) -> Result<U> + Sync,
) -> Result<Vec<U>> {
    let pool = inference::compute_pool().map_err(VoiceError::new)?;
    let cancellation = execution::Cancellation::child(execution::current());
    let zero = execution::zero_gru_weights();
    let (sender, receiver) = mpsc::channel();
    let mut error = None;
    let mut stage = RenderStage::Duration;
    let work = &work;
    pool.in_place_scope(|scope| {
        let worker_cancellation = cancellation.clone();
        scope.spawn(move |_| {
            let result = items
                .par_iter_mut()
                .map(|item| {
                    execution::render_scope(worker_cancellation.clone(), zero, || {
                        execution::checkpoint()?;
                        work(item, &|stage| {
                            sender
                                .send(Update::Progress(stage))
                                .map_err(|_| VoiceError::new("Render coordinator disconnected"))?;
                            execution::checkpoint()
                        })
                    })
                })
                .collect();
            let _ = sender.send(Update::Finished(result));
        });
        loop {
            let update = if rayon::current_thread_index().is_some() {
                // Nested member jobs must not block the pool that executes them.
                match receiver.try_recv() {
                    Ok(update) => Some(update),
                    Err(mpsc::TryRecvError::Empty) => {
                        rayon::yield_now();
                        None
                    }
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
            } else {
                match receiver.recv_timeout(Duration::from_millis(5)) {
                    Ok(update) => Some(update),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            };
            match update {
                Some(Update::Finished(result)) => return error.map_or(result, Err),
                Some(Update::Progress(next)) => stage = next,
                None => {}
            }
            if error.is_none()
                && let Err(failed) = checkpoint(stage)
            {
                cancellation.cancel();
                error = Some(failed);
            }
        }
        Err(error.unwrap_or_else(|| VoiceError::new("Parallel rendering stopped without a result")))
    })
}
