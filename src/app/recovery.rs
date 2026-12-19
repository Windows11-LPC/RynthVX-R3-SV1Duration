use super::App;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(60);

pub struct RecoveryState {
    session_id: String,
    active_file: Option<PathBuf>,
    last_revision: u64,
    last_check: Instant,
}

impl Default for RecoveryState {
    fn default() -> Self {
        Self {
            session_id: uuid::Uuid::new_v4().to_string(),
            active_file: None,
            last_revision: 0,
            last_check: Instant::now(),
        }
    }
}

impl RecoveryState {
    pub fn directory() -> Result<PathBuf, String> {
        rynthvx::platform::config_directory().map(|dir| dir.join("recovery"))
    }

    pub fn clear(&mut self) {
        if let Some(path) = self.active_file.take() {
            let _ = std::fs::remove_file(path);
        }
        self.last_revision = 0;
    }

    fn snapshot_path(&self) -> Result<PathBuf, String> {
        Self::directory().map(|dir| dir.join(format!("recovery-{}.rvp", self.session_id)))
    }
}

impl App {
    /// Creates (if needed) and opens the auto-recovery directory in the system file manager.
    pub fn open_recovery_folder(&mut self) {
        let result = RecoveryState::directory().and_then(|path| {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            let command = if cfg!(windows) {
                "explorer.exe"
            } else if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            };
            std::process::Command::new(command)
                .arg(path)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(())
        });
        if let Err(error) = result {
            self.error = Some(error);
        }
    }

    /// Periodically writes an `.rvp` recovery snapshot for dirty sessions and removes it once clean.
    pub(super) fn poll_recovery(&mut self) {
        if !self.editor.dirty() {
            self.recovery.clear();
            return;
        }
        if self.editor.is_editing() || self.recovery.last_check.elapsed() < AUTOSAVE_INTERVAL {
            return;
        }
        self.recovery.last_check = Instant::now();
        if self.recovery.active_file.is_some() && self.recovery.last_revision == self.editor.revision
        {
            return;
        }
        let Ok(path) = self.recovery.snapshot_path() else {
            return;
        };
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return;
        }
        let project = self.project_for_save();
        if crate::storage::save(&path, &project).is_ok() {
            self.recovery.active_file = Some(path);
            self.recovery.last_revision = self.editor.revision;
        }
    }
}
