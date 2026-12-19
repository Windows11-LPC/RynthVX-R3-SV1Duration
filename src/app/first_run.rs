use super::{App, FileAction};
use eframe::egui::Context;
use rynthvx::synthesis::{
    duration_models,
    install::{self, apps::{self, Copied, Family, FoundApp}},
    settings::{DetectedPhonemeData, SynthesisSettings},
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

/// The pages of first-run setup, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Language,
    Theme,
    Apps,
    Files,
    Audio,
    Start,
}

impl Step {
    pub const ALL: [Self; 6] = [Self::Language, Self::Theme, Self::Apps, Self::Files, Self::Audio, Self::Start];

    pub fn label(self) -> &'static str {
        match self {
            Self::Language => "Language",
            Self::Theme => "Theme",
            Self::Apps => "Official apps",
            Self::Files => "Extra files",
            Self::Audio => "Audio and MIDI",
            Self::Start => "Get started",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1).min(Self::ALL.len() - 1)]
    }

    pub fn previous(self) -> Self {
        Self::ALL[self.index().saturating_sub(1)]
    }
}

/// A question shown over setup before it moves on without something it needs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    NoApps,
    MissingFiles,
}

/// An app in setup's list and whether the user selected it.
pub struct AppChoice {
    pub app: FoundApp,
    pub selected: bool,
    /// The user added it from a folder instead of RynthVX finding it.
    pub custom: bool,
    applied: bool,
}

/// Which files that voices and instruments need are available.
#[derive(Clone, Copy, Default)]
pub struct ExtraFiles {
    pub phoneme_data: bool,
    pub duration_models: usize,
    pub room_models: bool,
}

impl ExtraFiles {
    pub fn complete(self) -> bool {
        self.phoneme_data && self.duration_models > 0 && self.room_models
    }
}

/// First-run setup: its current page and what the user chose.
pub struct FirstRun {
    pub step: Step,
    /// The furthest page reached, which the step list can jump back to.
    pub reached: Step,
    pub confirm: Option<Confirm>,
    pub apps: Vec<AppChoice>,
    /// Copy the selected apps' files into the library instead of reading them in place.
    pub copy: bool,
    /// A folder the user chose that holds no official app.
    pub rejected_folder: Option<PathBuf>,
    pub duration_detection_errors: Vec<String>,
    pub files: ExtraFiles,
    job: Option<(Receiver<Copied>, Step)>,
}

impl FirstRun {
    fn detect() -> Self {
        let mut setup = Self {
            step: Step::Language,
            reached: Step::Language,
            confirm: None,
            apps: Vec::new(),
            copy: false,
            rejected_folder: None,
            duration_detection_errors: Vec::new(),
            files: ExtraFiles::default(),
            job: None,
        };
        for app in apps::detect() {
            setup.push_app(app, false);
        }
        setup
    }

    fn push_app(&mut self, app: FoundApp, custom: bool) {
        if app.family == Family::Studio2
            && let Some(library) = &app.library
            && let Err(error) = duration_models::import_from(library)
        {
            self.duration_detection_errors.push(error);
        }
        let selected = custom || !app.items.is_empty();
        self.apps.push(AppChoice { app, selected, custom, applied: false });
        self.files.duration_models = duration_model_count();
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn selected_bytes(&self) -> u64 {
        self.apps.iter().filter(|choice| choice.selected).map(|choice| choice.app.bytes).sum()
    }

    /// Adds the official app in `folder`, or remembers the folder as one without an app.
    pub fn add_folder(&mut self, folder: PathBuf) {
        if self.apps.iter().any(|choice| SynthesisSettings::canonical_same(&choice.app.install, &folder)) {
            self.rejected_folder = None;
            return;
        }
        match apps::inspect(&folder) {
            Some(app) => {
                self.rejected_folder = None;
                self.push_app(app, true);
            }
            None => self.rejected_folder = Some(folder),
        }
    }

    fn refresh_files(&mut self, settings: &SynthesisSettings) {
        let phoneme_roots = settings
            .phoneme_sources
            .iter()
            .cloned()
            .chain(install::phonemes_folder().ok())
            .chain(settings.scan_roots().into_iter().map(|(_, root)| root));
        let phoneme_data = phoneme_roots.into_iter().any(|root| {
            DetectedPhonemeData::detect(&root)
                .into_iter()
                .any(|kind| matches!(kind, DetectedPhonemeData::Ai2 | DetectedPhonemeData::Ai))
        });
        let duration_models = duration_model_count();
        let room_models = settings.instruments.room_pack().is_some_and(|path| path.is_file());
        self.files = ExtraFiles { phoneme_data, duration_models, room_models };
    }

    fn enter(&mut self, step: Step, settings: &SynthesisSettings) {
        if step == Step::Files {
            self.refresh_files(settings);
        }
        self.step = step;
        self.reached = self.reached.max(step);
        self.confirm = None;
    }
}

impl App {
    pub(super) fn begin_first_run(&mut self) {
        if !self.preferences.setup_complete {
            self.first_run = Some(FirstRun::detect());
        }
    }

    /// Ends setup and runs `action`, if any.
    pub fn finish_first_run(&mut self, action: Option<FileAction>, ctx: &Context) {
        self.preferences.setup_complete = true;
        self.first_run = None;
        if let Some(action) = action {
            self.request_file(action, ctx);
        }
    }

    /// Moves setup to `target`. Leaving the apps page forwards uses the selected apps, and
    /// leaving either it or the extra files page asks first when something needed is missing,
    /// unless `confirmed`.
    pub fn go_to_setup_step(&mut self, target: Step, confirmed: bool, ctx: &Context) {
        let settings = self.synthesis.library.settings.clone();
        let Some(setup) = self.first_run.as_mut() else {
            return;
        };
        if setup.busy() {
            return;
        }
        let forward = target > setup.step;
        if forward && setup.step == Step::Apps {
            if setup.apps.is_empty() && !confirmed {
                setup.confirm = Some(Confirm::NoApps);
                return;
            }
            self.apply_setup_apps(target, ctx);
            return;
        }
        if forward && setup.step == Step::Files && !confirmed {
            setup.refresh_files(&settings);
            if !setup.files.complete() {
                setup.confirm = Some(Confirm::MissingFiles);
                return;
            }
        }
        setup.enter(target, &settings);
    }

    /// Reads the newly selected apps' files in place, or copies them on a background thread
    /// and moves to `target` once that is done.
    fn apply_setup_apps(&mut self, target: Step, ctx: &Context) {
        let Some(setup) = self.first_run.as_mut() else {
            return;
        };
        setup.confirm = None;
        let mut selected = Vec::new();
        for choice in setup.apps.iter_mut().filter(|choice| choice.selected && !choice.applied) {
            choice.applied = true;
            selected.push(choice.app.clone());
        }
        if selected.is_empty() {
            self.enter_setup_step(target);
            return;
        }
        if !setup.copy {
            self.read_in_place(&selected);
            self.enter_setup_step(target);
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new().name("first-run-copy".into()).spawn(move || {
            let _ = sender.send(apps::copy(&selected));
            wake.request_repaint();
        });
        match spawned {
            Ok(_) => {
                if let Some(setup) = self.first_run.as_mut() {
                    setup.job = Some((receiver, target));
                }
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// Moves setup to `step` without using apps or asking about missing files.
    pub fn enter_setup_step(&mut self, step: Step) {
        let settings = self.synthesis.library.settings.clone();
        if let Some(setup) = self.first_run.as_mut() {
            setup.enter(step, &settings);
        }
    }

    pub(super) fn poll_first_run(&mut self) {
        let Some((job, target)) = self.first_run.as_ref().and_then(|setup| setup.job.as_ref()) else {
            return;
        };
        let target = *target;
        let copied = match job.try_recv() {
            Ok(copied) => copied,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Copied {
                errors: vec![crate::i18n::t("Copying stopped unexpectedly.").into()],
                ..Copied::default()
            },
        };
        if let Some(setup) = self.first_run.as_mut() {
            setup.job = None;
        }
        if let Some(folder) = copied.phoneme_folder {
            self.add_phoneme_sources([folder]);
        }
        if let Some(room_pack) = copied.room_pack {
            self.set_room_pack(room_pack);
        }
        if copied.instruments {
            self.synthesis.rescan_instruments();
        }
        if copied.voices {
            self.synthesis.rescan_voices();
        }
        if !copied.errors.is_empty() {
            self.error = Some(copied.errors.join("\n"));
        }
        self.enter_setup_step(target);
    }

    /// Copies the chosen duration model files into the duration model folder.
    pub fn add_duration_models(&mut self, files: Vec<PathBuf>) {
        match duration_models::directory().and_then(|folder| copy_files(&files, &folder)) {
            Ok(()) => self.refresh_setup_files(),
            Err(error) => self.error = Some(error),
        }
    }

    /// Adds a folder holding phoneme data as a phoneme data source.
    pub fn add_phoneme_folder(&mut self, folder: PathBuf) {
        self.add_phoneme_sources([folder]);
        self.refresh_setup_files();
    }

    /// Copies a room model pack into the library and uses it.
    pub fn add_room_pack(&mut self, file: &Path) {
        match apps::install_room_pack(file) {
            Ok(path) => {
                self.set_room_pack(path);
                self.refresh_setup_files();
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn refresh_setup_files(&mut self) {
        let settings = self.synthesis.library.settings.clone();
        if let Some(setup) = self.first_run.as_mut() {
            setup.refresh_files(&settings);
        }
    }

    fn set_room_pack(&mut self, path: PathBuf) {
        let mut instruments = self.synthesis.library.settings.instruments.clone();
        instruments.room_pack = Some(path);
        self.synthesis.set_instrument_settings(instruments);
    }

    fn read_in_place(&mut self, selected: &[FoundApp]) {
        let mut voice_sources = self.synthesis.library.settings.voice_folders();
        for library in selected.iter().filter(|app| app.family.has_voices()).filter_map(|app| app.library.clone()) {
            push_unique(&mut voice_sources, library);
        }
        self.synthesis.set_voice_sources(voice_sources);
        self.add_phoneme_sources(
            selected.iter().filter(|app| app.phoneme_data.is_some()).map(|app| app.install.clone()),
        );

        let mut instruments = self.synthesis.library.settings.instruments.clone();
        for app in selected.iter().filter(|app| app.family == Family::InstrumentX) {
            if let Some(library) = &app.library {
                push_unique(&mut instruments.sources, library.clone());
            }
            if app.room_pack.is_some() {
                instruments.room_pack = app.room_pack.clone();
            }
        }
        self.synthesis.set_instrument_settings(instruments);
    }

    fn add_phoneme_sources(&mut self, folders: impl IntoIterator<Item = PathBuf>) {
        let mut sources = self.synthesis.library.settings.phoneme_sources.clone();
        for folder in folders {
            push_unique(&mut sources, folder);
        }
        self.synthesis.set_phoneme_sources(sources);
    }
}

fn duration_model_count() -> usize {
    duration_models::directory()
        .ok()
        .and_then(|folder| duration_models::model_files(&folder).ok())
        .map_or(0, |files| files.len())
}

fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.iter().any(|existing| SynthesisSettings::canonical_same(existing, &path)) {
        paths.push(path);
    }
}

fn copy_files(files: &[PathBuf], folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    for file in files {
        let name = file.file_name().ok_or_else(|| format!("{} is not a file.", file.display()))?;
        std::fs::copy(file, folder.join(name)).map_err(|error| format!("Cannot copy {}: {error}", file.display()))?;
    }
    Ok(())
}
