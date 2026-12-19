mod decode;
pub(crate) use decode::load;

use super::{audio::RenderedAudio, rendered::Waveform};
use crate::model::Project;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};

pub struct AudioAsset {
    pub audio: Arc<RenderedAudio>,
    pub waveforms: Vec<Waveform>,
}

enum Entry {
    Loading(mpsc::Receiver<Result<Arc<AudioAsset>, String>>),
    Ready(Arc<AudioAsset>),
    Failed(String),
}

#[derive(Default)]
pub struct AudioLibrary {
    entries: BTreeMap<PathBuf, Entry>,
    import: Option<PathBuf>,
    pub generation: u64,
}

impl AudioLibrary {
    pub(crate) fn diagnostics(&self) -> serde_json::Value {
        let entries: Vec<_> = self.entries.iter().map(|(path, entry)| {
            let (state, error, frames) = match entry {
                Entry::Loading(_) => ("loading", None, None),
                Entry::Ready(asset) => ("ready", None, Some(asset.audio.frames())),
                Entry::Failed(error) => ("failed", Some(error.as_str()), None),
            };
            serde_json::json!({"path": path, "state": state, "error": error, "frames": frames})
        }).collect();
        serde_json::json!({"generation": self.generation, "import": self.import, "assets": entries})
    }

    pub fn begin_import(&mut self, path: PathBuf, ctx: &eframe::egui::Context) {
        self.import = Some(path.clone());
        self.retry(&path, ctx);
    }

    pub fn finish_import(&mut self) {
        self.import = None;
    }

    pub fn reconcile(&mut self, project: &Project, ctx: &eframe::egui::Context) {
        let mut paths: BTreeSet<_> = project
            .tracks
            .iter()
            .filter_map(|t| t.audio_clip().map(|c| c.path.clone()))
            .collect();
        paths.extend(self.import.iter().cloned());
        self.entries.retain(|path, _| paths.contains(path));
        for path in paths {
            self.request(path, ctx);
        }
    }

    pub fn poll(&mut self) {
        for entry in self.entries.values_mut() {
            let Entry::Loading(rx) = entry else { continue };
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => continue,
                Err(mpsc::TryRecvError::Disconnected) => Err("The audio loading thread stopped unexpectedly".into()),
            };
            *entry = match result {
                Ok(asset) => Entry::Ready(asset),
                Err(error) => Entry::Failed(error),
            };
            self.generation = self.generation.wrapping_add(1);
        }
    }

    pub fn asset(&self, path: &Path) -> Option<&Arc<AudioAsset>> {
        match self.entries.get(path) {
            Some(Entry::Ready(asset)) => Some(asset),
            _ => None,
        }
    }

    pub fn error(&self, path: &Path) -> Option<&str> {
        match self.entries.get(path) {
            Some(Entry::Failed(error)) => Some(error),
            _ => None,
        }
    }

    pub fn retry(&mut self, path: &Path, ctx: &eframe::egui::Context) {
        self.entries.remove(path);
        self.request(path.to_owned(), ctx);
        self.generation = self.generation.wrapping_add(1);
    }

    fn request(&mut self, path: PathBuf, ctx: &eframe::egui::Context) {
        if self.entries.contains_key(&path) {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let file = path.clone();
        let ctx = ctx.clone();
        let result = thread::Builder::new()
            .name("audio-import".into())
            .spawn(move || {
                let result = decode::load(&file)
                    .map(Arc::new)
                    .map_err(|error| format!("{}：{error}", file.display()));
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        self.entries.insert(
            path,
            match result {
                Ok(_) => Entry::Loading(rx),
                Err(error) => Entry::Failed(format!("Could not load audio: {error}")),
            },
        );
    }
}
