use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone)]
pub(super) struct Progress(Arc<Mutex<State>>);

struct State {
    phase: &'static str,
    since: Instant,
    frames: usize,
    samples: usize,
    error: Option<String>,
}

impl Default for Progress {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            phase: "Preparing vocoder",
            since: Instant::now(),
            frames: 0,
            samples: 0,
            error: None,
        })))
    }
}

impl Progress {
    pub fn phase(&self, phase: &'static str) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.phase = phase;
        state.since = Instant::now();
    }

    pub fn completed(&self, frames: usize, samples: usize, final_chunk: bool) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.frames += frames;
        state.samples += samples;
        state.phase = if final_chunk {
            "Finished"
        } else {
            "Waiting for acoustic frames"
        };
        state.since = Instant::now();
    }

    pub fn failed(&self, error: &str) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.phase = "Stopped with error";
        state.error = Some(error.into());
        state.since = Instant::now();
    }

    pub fn snapshot(&self) -> serde_json::Value {
        let state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        serde_json::json!({
            "phase": state.phase, "phase_seconds": state.since.elapsed().as_secs_f64(),
            "processed_frames": state.frames, "produced_samples": state.samples, "error": state.error,
        })
    }
}
