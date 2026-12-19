use super::App;
use eframe::egui::Context;
use rynthvx::synthesis::install::{self, Installed};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

/// Banks dropped onto the voice or instrument manager, installed on a background thread.
#[derive(Default)]
pub struct LibraryInstall {
    job: Option<Receiver<Vec<Result<Installed, String>>>>,
    /// Outcome of the last finished install, one line per dropped item.
    pub results: Vec<Result<String, String>>,
}

impl LibraryInstall {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

impl App {
    pub(super) fn install_library_files(&mut self, paths: Vec<PathBuf>, ctx: &Context) {
        if self.library_install.busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        match std::thread::Builder::new().name("library-install".into()).spawn(move || {
            let _ = tx.send(paths.iter().map(|path| install::install(path)).collect());
            wake.request_repaint();
        }) {
            Ok(_) => {
                self.library_install.results.clear();
                self.library_install.job = Some(rx);
            }
            Err(error) => self.library_install.results = vec![Err(error.to_string())],
        }
    }

    pub(super) fn poll_library_install(&mut self) {
        let Some(job) = &self.library_install.job else {
            return;
        };
        let outcomes = match job.try_recv() {
            Ok(outcomes) => outcomes,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => vec![Err("The install stopped unexpectedly.".into())],
        };
        self.library_install.job = None;
        let voices = outcomes.iter().flatten().any(|installed| installed.kind.is_voice());
        let instruments = outcomes.iter().flatten().any(|installed| !installed.kind.is_voice());
        self.library_install.results = outcomes
            .into_iter()
            .map(|outcome| outcome.map(|installed| installed.name))
            .collect();
        if voices {
            self.synthesis.rescan_voices();
        }
        if instruments {
            self.synthesis.rescan_instruments();
        }
    }
}
