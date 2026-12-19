use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender, TrySendError},
    },
};

const DISPLAY_RECORDS: usize = 256;

#[derive(Default)]
pub(super) struct PipelineLog {
    enabled: bool,
    writer: Option<SyncSender<Value>>,
    path: Option<PathBuf>,
    error: Arc<Mutex<Option<String>>>,
    lines: VecDeque<String>,
    sequence: u64,
    dropped_records: u64,
    started_epoch_ms: u64,
}

impl PipelineLog {
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn lines(&self) -> &VecDeque<String> {
        &self.lines
    }
    pub fn dropped_records(&self) -> u64 {
        self.dropped_records
    }
    pub fn error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn configure(&mut self, enabled: bool, snapshot: Arc<Value>) {
        if !enabled {
            self.record("logging_stopped", snapshot);
            self.writer = None;
            self.enabled = false;
            return;
        }
        self.enabled = true;
        self.lines.clear();
        self.sequence = 0;
        self.dropped_records = 0;
        self.started_epoch_ms = snapshot["captured_epoch_ms"].as_u64().unwrap_or(0);
        self.path = None;
        // Each writer owns its error state, so an old draining writer cannot
        // overwrite the status of a newly enabled session.
        self.error = Arc::default();
        if let Err(error) = self.start() {
            *self.error.lock().unwrap_or_else(|error| error.into_inner()) = Some(error);
        }
        self.record("logging_started", snapshot);
    }

    fn start(&mut self) -> Result<(), String> {
        let path = crate::platform::settings_directory()?
            .join("diagnostics")
            .join(format!(
                "synthesis-{}-{}.jsonl",
                std::process::id(),
                uuid::Uuid::new_v4()
            ));
        let destination = path.clone();
        let errors = Arc::clone(&self.error);
        let (sender, receiver) = mpsc::sync_channel::<Value>(8);
        std::thread::Builder::new()
            .name("synthesis-log".into())
            .spawn(move || {
                let result = (|| -> Result<(), String> {
                    std::fs::create_dir_all(destination.parent().expect("diagnostic directory"))
                        .map_err(|error| error.to_string())?;
                    let file = std::fs::OpenOptions::new()
                        .create_new(true)
                        .write(true)
                        .open(&destination)
                        .map_err(|error| error.to_string())?;
                    let mut file = BufWriter::new(file);
                    while let Ok(record) = receiver.recv() {
                        serde_json::to_writer(&mut file, &record)
                            .map_err(|error| error.to_string())?;
                        file.write_all(b"\n")
                            .and_then(|_| file.flush())
                            .map_err(|error| error.to_string())?;
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    *errors.lock().unwrap_or_else(|error| error.into_inner()) = Some(error);
                }
            })
            .map_err(|error| error.to_string())?;
        self.writer = Some(sender);
        self.path = Some(path);
        Ok(())
    }

    pub fn capture(&mut self, snapshot: Arc<Value>) {
        if self.enabled {
            self.record("snapshot", snapshot);
        }
    }

    fn record(&mut self, event: &str, snapshot: Arc<Value>) {
        self.sequence += 1;
        let timestamp = snapshot["captured_epoch_ms"].as_u64().unwrap_or(0);
        let stats = &snapshot["stats"];
        let voices = snapshot["voices"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|voice| {
                format!(
                    "{}: {}",
                    voice["name"].as_str().unwrap_or("Voice"),
                    voice["worker"]["phase"].as_str().unwrap_or("No worker")
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let summary = format!(
            "{} | {} ready, {} running, {} queued, {} failed | {}",
            snapshot["status"].as_str().unwrap_or("Starting"),
            stats["complete"],
            stats["running"],
            stats["queued"],
            stats["failed"],
            voices
        );
        if self.lines.len() == DISPLAY_RECORDS {
            self.lines.pop_front();
        }
        self.lines.push_back(format!(
            "[+{:.3}s] #{:05} {event}: {summary}",
            timestamp.saturating_sub(self.started_epoch_ms) as f64 / 1000.0,
            self.sequence
        ));
        let record = json!({"log_schema_version": 1, "sequence": self.sequence,
            "event": event, "captured_epoch_ms": timestamp, "summary": summary,
            "dropped_records": self.dropped_records, "snapshot": snapshot.as_ref()});
        if let Some(writer) = &self.writer {
            match writer.try_send(record) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) => self.dropped_records += 1,
                Err(TrySendError::Disconnected(_)) => {
                    self.writer = None;
                    let mut error = self.error.lock().unwrap_or_else(|error| error.into_inner());
                    if error.is_none() {
                        *error = Some("Synthesis log writer stopped.".into());
                    }
                }
            }
        }
    }
}
