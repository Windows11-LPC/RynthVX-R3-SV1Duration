use super::Runtime;
use crate::synthesis::render_cache::CacheStats;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod logging;
use logging::PipelineLog;

const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct PipelineDiagnostics {
    last_capture: Option<Instant>,
    log: PipelineLog,
    snapshot: Arc<Value>,
}

impl Runtime {
    /// Metadata only: no audio, model weights, or note lyrics. Shared worker
    /// snapshots remain readable even while a model is taking a long time.
    pub fn pipeline_snapshot(&self) -> Value {
        let playback = self.playback.snapshot();
        let voices: Vec<_> = self
            .voices
            .iter()
            .map(|(key, voice)| {
                let owners: Vec<_> = voice.plan.requests.iter().map(|(owner, request)| {
                json!({
                    "owner": owner, "group_uuid": request.input.group_id,
                    "track": voice.plan.output_controls.get(owner).map(|output| output.track_id),
                    "source_notes": request.input.notes.len(), "coverage": request.coverage,
                    "complete": voice.owners.iter().any(|published| published.owner == *owner),
                })
            }).collect();
                let name = match &voice.state {
                    super::VoiceState::Loaded(inventory) => inventory
                        .configuration
                        .as_ref()
                        .map(|config| config.name.as_str()),
                    _ => None,
                };
                let model = match &voice.state {
                    super::VoiceState::Loaded(inventory) => json!({
                        "directory": inventory.directory,
                        "cache_identity": inventory.cache_identity,
                        "graphs": inventory.graph_count, "resources": inventory.resource_count,
                        "files": inventory.files.iter().map(|file| json!({
                            "name": file.name, "bytes": file.bytes, "graphs": file.graphs,
                        })).collect::<Vec<_>>(),
                    }),
                    _ => Value::Null,
                };
                json!({
                    "selection": key, "name": name, "ready": voice.ready,
                    "revision": voice.revision, "stats": stats(voice.stats),
                    "pitch_preview": voice.pitch_preview,
                    "error": voice.error, "failures": voice.failures,
                    "owners": owners,
                    "model": model,
                    "worker": voice.worker.as_ref().map(|worker| worker.diagnostics.snapshot())
                        .or_else(|| voice.last_worker_diagnostics.clone()),
                })
            })
            .collect();
        json!({
            "schema_version": 1, "process_id": std::process::id(),
            "build": {"version": env!("CARGO_PKG_VERSION"), "debug": cfg!(debug_assertions),
                "commit": env!("RYNTHVX_COMMIT"), "built_at": env!("RYNTHVX_BUILD_TIME"),
                "available_parallelism": std::thread::available_parallelism().map(|value| value.get()).ok()},
            "captured_epoch_ms": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),
            "project_revision": self.last_revision, "request_serial": self.request_serial,
            "transport": {"playing": self.desired_playing, "demand_seconds": self.desired_seconds},
            "stats": stats(self.stats), "status": self.status(), "progress": self.progress,
            "error": self.error, "project_error": self.project_error,
            "binding_errors": self.binding_errors.iter().collect::<Vec<_>>(),
            "pending_voices": self.pending_voices, "voices": voices,
            "audio": {"mix_seconds": self.audio_duration(), "recording_error": self.recording_error,
                "playback_error": self.playback_error(), "output": self.output,
                "export_running": self.export.is_some(), "loop_seconds": self.loop_range,
                "playback": {"ready": playback.ready, "playing": playback.playing,
                    "buffering": playback.buffering, "position_seconds": playback.position_seconds},
                "pending_recording_samples": self.recordings.pending,
                "recording_layers": self.recordings.layers.len()},
            "effects": {"busy": self.effects.busy(), "ready": self.effects.ready(),
                "error": self.effects.error(), "tracks": self.track_effect_progress().collect::<Vec<_>>()},
            "instruments": {"busy": self.instruments.busy(), "errors": self.instruments.errors,
                "pending": self.instruments.pending.len()},
            "instrumental_audio": self.instrumentals.diagnostics(),
            "cache": {"root": crate::synthesis::disk_cache::root_dir(),
                "configured_threads": crate::synthesis::disk_cache::render_threads(),
                "level": format!("{:?}", crate::synthesis::disk_cache::level()),
                "max_bytes": crate::synthesis::disk_cache::max_bytes()},
            "log_write_error": self.pipeline_diagnostics_error(),
            "log_dropped_records": self.pipeline_log_dropped_records(),
        })
    }

    pub fn pipeline_diagnostics_path(&self) -> Option<&Path> {
        self.diagnostics.log.path()
    }

    pub fn live_pipeline_snapshot(&self) -> Arc<Value> {
        Arc::clone(&self.diagnostics.snapshot)
    }

    pub fn pipeline_diagnostics_error(&self) -> Option<String> {
        self.diagnostics.log.error()
    }

    pub fn pipeline_log_lines(&self) -> &std::collections::VecDeque<String> {
        self.diagnostics.log.lines()
    }

    pub fn pipeline_log_dropped_records(&self) -> u64 {
        self.diagnostics.log.dropped_records()
    }

    pub fn configure_pipeline_logging(&mut self, enabled: bool) {
        if self.diagnostics.log.enabled() == enabled {
            return;
        }
        let snapshot = Arc::new(self.pipeline_snapshot());
        self.diagnostics.log.configure(enabled, snapshot);
        self.diagnostics.last_capture = None;
    }

    pub(super) fn update_pipeline_diagnostics(&mut self) {
        self.repaint.request_repaint_after(INTERVAL);
        if self
            .diagnostics
            .last_capture
            .is_some_and(|last| last.elapsed() < INTERVAL)
        {
            return;
        }
        self.diagnostics.last_capture = Some(Instant::now());
        self.diagnostics.snapshot = Arc::new(self.pipeline_snapshot());
        self.diagnostics
            .log
            .capture(Arc::clone(&self.diagnostics.snapshot));
    }
}

fn stats(stats: CacheStats) -> Value {
    json!({
        "queued": stats.queued, "running": stats.running, "complete": stats.ready,
        "failed": stats.failed, "retained_bytes": stats.current_render_bytes,
        "discarded_completions": stats.discarded_completions,
    })
}
