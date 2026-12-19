//! Instrument jobs share the bounded inference pool and retain render settings.

use super::Result;
use crate::synthesis::{execution, inference};
use rayon::prelude::*;
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Clone)]
struct Context {
    cancellation: execution::Cancellation,
    zero_gru_weights: bool,
}

impl Context {
    fn capture(cancel: Arc<AtomicBool>) -> Self {
        Self {
            cancellation: execution::Cancellation::from_flag(cancel),
            zero_gru_weights: execution::zero_gru_weights(),
        }
    }

    fn run<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        execution::render_scope(self.cancellation.clone(), self.zero_gru_weights, || {
            if self.cancellation.is_cancelled() {
                return Err("Instrument synthesis cancelled".into());
            }
            work()
        })
    }
}

pub(super) fn map<T: Sync, U: Send>(
    items: &[T],
    cancel: Arc<AtomicBool>,
    work: impl Fn(&T) -> Result<U> + Sync,
) -> Result<Vec<U>> {
    let context = Context::capture(cancel);
    inference::compute_pool()?.install(|| {
        items
            .par_iter()
            .map(|item| context.run(|| work(item)))
            .collect()
    })
}

pub(super) fn map_mut<T: Send, U: Send>(
    items: &mut [T],
    cancel: Arc<AtomicBool>,
    work: impl Fn(usize, &mut T) -> Result<U> + Sync,
) -> Result<Vec<U>> {
    let context = Context::capture(cancel);
    inference::compute_pool()?.install(|| {
        items
            .par_iter_mut()
            .enumerate()
            .map(|(index, item)| context.run(|| work(index, item)))
            .collect()
    })
}

pub(super) fn join<A: Send, B: Send>(
    cancel: Arc<AtomicBool>,
    left: impl FnOnce() -> Result<A> + Send,
    right: impl FnOnce() -> Result<B> + Send,
) -> (Result<A>, Result<B>) {
    let context = Context::capture(cancel);
    rayon::join(|| context.run(left), || context.run(right))
}
