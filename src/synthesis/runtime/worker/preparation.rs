use super::Event;
use crate::synthesis::{
    engine::progressive::{self, PreparedRender},
    execution, inference,
    render_cache::RenderJob,
    runtime::{control::Control, events::Events},
    score::LyricFrontend,
    voice::{PreparedVoice, Result, VoiceError},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, mpsc},
};

#[derive(Clone)]
pub(super) struct Context {
    pub voice: Arc<PreparedVoice>,
    pub lexicon: Arc<LyricFrontend>,
    pub identity: Option<u64>,
    pub control: Arc<Control>,
    pub events: Events,
}

pub(super) struct Queue {
    pending: BTreeMap<usize, RenderJob>,
    sender: mpsc::Sender<(usize, RenderJob, Result<PreparedRender>)>,
    receiver: mpsc::Receiver<(usize, RenderJob, Result<PreparedRender>)>,
}

impl Queue {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            pending: BTreeMap::new(),
            sender,
            receiver,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn owners(&self) -> Vec<crate::synthesis::plan::OwnerId> {
        self.pending.values().map(|job| job.request.owner).collect()
    }

    pub fn limit(&self) -> Result<usize> {
        let pool = inference::compute_pool().map_err(VoiceError::new)?;
        Ok(pool.current_num_threads())
    }

    pub fn start(
        &mut self,
        job: RenderJob,
        context: &Context,
        generation: u64,
        revision: u64,
    ) -> Result<()> {
        let pool = inference::compute_pool().map_err(VoiceError::new)?;
        let key = job.cancellation_flag() as *const _ as usize;
        self.pending.insert(key, job.clone());
        let context = context.clone();
        let sender = self.sender.clone();
        pool.spawn(move || {
            let _active = context.control.register(&job, generation);
            let zero = job.request.input.experiments.settings.zero_gru_weights;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                execution::render_scope(job.cancellation(), zero, || {
                    execution::checkpoint()?;
                    progressive::prepare(
                        &context.voice,
                        context.identity,
                        &job.request.input,
                        &context.lexicon,
                        job.base.as_deref(),
                        |stage| {
                            execution::checkpoint()?;
                            let _ = context.events.send(Event::Progress {
                                revision,
                                owner: job.request.owner,
                                stage: stage.label().into(),
                            });
                            Ok(())
                        },
                    )
                })
            }))
            .unwrap_or_else(|panic| {
                let message = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown panic");
                Err(VoiceError::new(format!(
                    "Acoustic preparation panicked: {message}"
                )))
            });
            drop(_active);
            let _ = sender.send((key, job, result));
        });
        Ok(())
    }

    pub fn poll(&mut self) -> Vec<(RenderJob, Result<PreparedRender>)> {
        let mut results = Vec::new();
        while let Ok((key, job, result)) = self.receiver.try_recv() {
            self.pending.remove(&key);
            results.push((job, result));
        }
        results
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        for job in self.pending.values() {
            job.cancellation().cancel();
        }
    }
}
