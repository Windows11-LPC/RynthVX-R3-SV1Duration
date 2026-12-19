use super::state::Session;
use crate::synthesis::plan::{OwnerId, OwnerInput};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SNAPSHOT_INTERVAL: Duration = Duration::from_millis(250);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone)]
pub(in crate::synthesis::runtime) struct Diagnostics(Arc<Mutex<State>>);

struct State {
    phase: String,
    stage_changed: Instant,
    owner: Option<OwnerId>,
    last_progress: Option<(OwnerId, Instant)>,
    groups: BTreeMap<OwnerId, Value>,
    recent: VecDeque<Value>,
    last_schedule: Option<Instant>,
    scheduler: Value,
    observed_at: BTreeMap<OwnerId, Instant>,
    stage_calls: BTreeMap<String, u64>,
    suppressed_progress: u64,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            phase: "Starting worker".into(),
            stage_changed: Instant::now(),
            owner: None,
            last_progress: None,
            groups: BTreeMap::new(),
            recent: VecDeque::new(),
            last_schedule: None,
            scheduler: Value::Null,
            observed_at: BTreeMap::new(),
            stage_calls: BTreeMap::new(),
            suppressed_progress: 0,
        })))
    }
}

pub(super) struct SessionDiagnostics {
    started: Instant,
    last_snapshot: Option<Instant>,
    last_audio: Instant,
    pub advances: u64,
    pub cursor_starts: u64,
    pub restarts: BTreeMap<&'static str, u64>,
    chunks: u64,
    samples: u64,
}

impl Default for SessionDiagnostics {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            last_snapshot: None,
            last_audio: Instant::now(),
            advances: 0,
            cursor_starts: 0,
            restarts: BTreeMap::new(),
            chunks: 0,
            samples: 0,
        }
    }
}

impl SessionDiagnostics {
    pub fn restarted(&mut self, reason: &'static str) {
        *self.restarts.entry(reason).or_default() += 1;
    }

    pub fn audio(&mut self, chunks: &[crate::synthesis::audio::RenderedAudio]) {
        if !chunks.is_empty() {
            self.last_audio = Instant::now();
            self.chunks += chunks.len() as u64;
            self.samples += chunks
                .iter()
                .map(|audio| audio.frames() as u64)
                .sum::<u64>();
        }
    }
}

impl Diagnostics {
    pub fn phase(&self, phase: &str) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.phase = phase.into();
        state.stage_changed = Instant::now();
    }

    pub fn begin(&self, owner: OwnerId, input: &OwnerInput) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.owner = Some(owner);
        state.phase = "Preparing score".into();
        state.stage_changed = Instant::now();
        state.last_progress = None;
        if state.groups.len() >= 256 && !state.groups.contains_key(&owner) {
            let retired = state
                .groups
                .iter()
                .find(|(_, group)| {
                    !matches!(group["state"].as_str(), Some("preparing" | "rendering"))
                })
                .map(|(&owner, _)| owner);
            if let Some(retired) = retired {
                state.groups.remove(&retired);
                state.observed_at.remove(&retired);
            }
        }
        state.groups.insert(
            owner,
            json!({
                "state": "preparing", "group_uuid": input.group_id,
                "source_notes": input.notes.len(), "voice": input.voice.database,
                "voice_options": input.voice.instance_options.get("voice"),
                "track_voice_options": input.voice.track_default_options.get("voice"),
                "publication_blicks": input.publication_range(),
            }),
        );
    }

    /// Record every stage in memory; bound UI events independently so fast
    /// Timbre/Vocoder transitions cannot crowd audio/status events out.
    pub fn progress(&self, owner: OwnerId, stage: &str) -> bool {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        *state.stage_calls.entry(stage.into()).or_default() += 1;
        if state.owner != Some(owner) || state.phase != stage {
            if state.recent.len() == 64 {
                state.recent.pop_front();
            }
            let elapsed = state.stage_changed.elapsed().as_secs_f64();
            state.recent.push_back(
                json!({"owner": owner, "stage": stage, "previous_stage_seconds": elapsed}),
            );
            state.stage_changed = now;
        }
        state.owner = Some(owner);
        state.phase = stage.into();
        let send = state.last_progress.is_none_or(|(previous, last)| {
            previous != owner || now.duration_since(last) >= PROGRESS_INTERVAL
        });
        if send {
            state.last_progress = Some((owner, now));
        } else {
            state.suppressed_progress += 1;
        }
        send
    }

    pub(super) fn observe(&self, session: &mut Session<'_, '_>, target: f64, force: bool) {
        let metrics = &mut session.diagnostics;
        if !force
            && metrics
                .last_snapshot
                .is_some_and(|last| last.elapsed() < SNAPSHOT_INTERVAL)
        {
            return;
        }
        metrics.last_snapshot = Some(Instant::now());
        let detail = json!({
            "elapsed_seconds": metrics.started.elapsed().as_secs_f64(),
            "seconds_since_audio": metrics.last_audio.elapsed().as_secs_f64(),
            "advances": metrics.advances, "cursor_starts": metrics.cursor_starts,
            "cursor_restarts": metrics.restarts,
            "published_chunks": metrics.chunks, "published_samples": metrics.samples,
            "target_seconds": target,
            "pipeline": session.prepared.diagnostics(session.cursor.as_ref(), target),
        });
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state
            .observed_at
            .insert(session.job.request.owner, Instant::now());
        if let Some(group) = state.groups.get_mut(&session.job.request.owner) {
            group["state"] = "rendering".into();
            group["execution"] = detail;
        }
    }

    pub(super) fn schedule(&self, work: &super::state::WorkState<'_, '_>) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if state
            .last_schedule
            .is_some_and(|last| last.elapsed() < SNAPSHOT_INTERVAL)
        {
            return;
        }
        state.last_schedule = Some(Instant::now());
        let stats = work.cache.stats();
        let queued = work.cache.queued_owners();
        let active: Vec<_> = work.sessions.keys().copied().collect();
        for (&owner, group) in &mut state.groups {
            if !work.plan.requests.contains_key(&owner)
                || matches!(group["state"].as_str(), Some("rendering" | "preparing"))
                    && !active.contains(&owner)
                    && queued.contains(&owner)
            {
                group["state"] = "cancelled or superseded".into();
            }
        }
        state.scheduler = json!({
            "revision": work.revision, "demand_seconds": work.demand_seconds,
            "playing": work.playing, "pitch_preview": work.pitch_preview,
            "seek_generation": work.seek_generation,
            "reset_generation": work.reset_generation,
            "queued_owners": queued, "active_sessions": active,
            "preparing_owners": work.preparing, "preparation_limit": work.preparation_limit,
            "next_work": work.next_work(),
            "ready": stats.ready, "running": stats.running, "failed": stats.failed,
            "publication_revision": work.cache.publication_revision(),
        });
    }

    pub fn finished(&self, owner: OwnerId, error: Option<&str>) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(group) = state.groups.get_mut(&owner) {
            group["state"] = if error.is_some() {
                "failed"
            } else {
                "complete"
            }
            .into();
            group["error"] = json!(error);
        }
        if state.owner == Some(owner) {
            state.owner = None;
            state.phase = if error.is_some() { "Failed" } else { "Idle" }.into();
            state.stage_changed = Instant::now();
        }
    }

    pub fn cancelled(&self, owner: OwnerId) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(group) = state.groups.get_mut(&owner) {
            group["state"] = "cancelled".into();
        }
        if state.owner == Some(owner) {
            state.owner = None;
            state.phase = "Cancelled by a newer edit".into();
            state.stage_changed = Instant::now();
        }
    }

    pub fn cache_lookup(&self, owner: OwnerId, result: &str) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(group) = state.groups.get_mut(&owner) {
            group["disk_cache"] = result.into();
        }
    }

    pub fn snapshot(&self) -> Value {
        let state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        json!({
            "phase": state.phase, "phase_seconds": state.stage_changed.elapsed().as_secs_f64(),
            "active_owner": state.owner,
            "groups": state.groups.iter().map(|(owner, group)| {
                let mut detail = group.clone();
                if let Some(observed) = state.observed_at.get(owner) {
                    let age = observed.elapsed().as_secs_f64();
                    detail["observation_age_seconds"] = json!(age);
                    if detail["state"] == "rendering" {
                        for key in ["elapsed_seconds", "seconds_since_audio"] {
                            if let Some(value) = detail["execution"][key].as_f64() {
                                detail["execution"][key] = json!(value + age);
                            }
                        }
                    }
                }
                json!({"owner": owner, "detail": detail})
            }).collect::<Vec<_>>(),
            "recent_stages": state.recent,
            "scheduler": state.scheduler,
            "stage_checkpoint_calls": state.stage_calls,
            "suppressed_progress_events": state.suppressed_progress,
        })
    }
}
