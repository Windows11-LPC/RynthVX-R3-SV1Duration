mod inspect;
mod preparation;
mod nofs;
mod styles;
mod shared_duration;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use serde::Serialize;

use super::{
    Result, VoiceError,
    archive::Archive,
    config::{CONFIGURATION_ID, VoiceConfiguration},
    format::FormatContext,
    preparation::PreparedVoice,
    tree::ModuleTree,
};

#[derive(Serialize)]
pub struct VoiceInventory {
    #[serde(skip)]
    pub(crate) standard:Option<super::standard::StdVoice>,
    pub database_id: String,
    pub directory: PathBuf,
    pub display_name: String,
    #[serde(skip)]
    pub source_identity: String,
    /// Stable model and frontend fingerprint used only by persistent render caches.
    #[serde(skip)]
    pub(crate) cache_identity: Option<String>,
    pub resource_count: usize,
    pub graph_count: usize,
    pub tensor_count: usize,
    pub files: Vec<VoiceFile>,
    pub configuration: Option<VoiceConfiguration>,
    #[serde(skip)]
    _models: Vec<LoadedModel>,
    #[serde(skip)]
    preparation: OnceLock<Result<Arc<PreparedVoice>>>,
    #[serde(skip)]
    vocoder_override: Option<Arc<super::vocoder_override::VocoderOverride>>,
}

enum LoadedModel {
    Dnni {
        archive: Arc<Archive>,
        trees: Vec<LoadedTree>,
    },
    Nofs {
        trees: Vec<Vec<u8>>,
    },
}

enum LoadedTree {
    Indexed(ModuleTree),
    Embedded { resource_index: usize },
}

#[derive(Serialize)]
pub struct VoiceFile {
    pub name: String,
    pub bytes: usize,
    pub resources: usize,
    pub borrowed_resources: usize,
    pub encoded_resources: usize,
    pub header_signature_equal_branch_verified: bool,
    pub index_digest_verified: bool,
    pub all_resource_digests_verified: bool,
    pub graphs: Vec<GraphSummary>,
    pub referenced_modules: usize,
    pub unreferenced_resources: usize,
    pub tensors: BTreeMap<&'static str, TensorSummary>,
    pub configuration_parsed: bool,
}

#[derive(Serialize)]
pub struct GraphSummary {
    pub resource_index: usize,
    pub nodes: usize,
    pub root_children: usize,
    pub maximum_depth: usize,
    pub role: &'static str,
}

#[derive(Default, Serialize)]
pub struct TensorSummary {
    pub resources: usize,
    pub borrowed_resources: usize,
    pub decoded_resources: usize,
    pub elements: usize,
    pub scales: usize,
}

impl VoiceInventory {
    fn from_prepared(path:&Path,configuration:VoiceConfiguration,voice:PreparedVoice)->Result<Self> {
        let ready=OnceLock::new();let _=ready.set(Ok(Arc::new(voice)));
        Ok(Self {standard:None,database_id:super::nofs::database_id(path)?.replacen("sv1:","flat:",1),directory:path.to_owned(),
            display_name:configuration.name.clone(),source_identity:source_identity(path),cache_identity:None,resource_count:0,graph_count:4,tensor_count:0,
            files:Vec::new(),configuration:Some(configuration),_models:Vec::new(),preparation:ready,vocoder_override:None})
    }
    pub fn prepare(&self) -> Result<Arc<PreparedVoice>> {
        if self.standard.is_some(){return Err(VoiceError::new("STD banks use their dedicated inference backend"));}
        self.preparation
            .get_or_init(|| {
                let configuration = self.configuration.as_ref()
                    .ok_or_else(|| VoiceError::new("Voice configuration is missing"))?;
                let files = self._models.iter().zip(&self.files)
                    .map(|(model, metadata)| preparation::file(model, metadata, configuration))
                    .collect::<Result<Vec<_>>>()?;
                let mut voice = PreparedVoice::new(
                    files,
                    configuration.family,
                    configuration.f0_enhancement,
                    configuration.speakers.clone(),
                );
                shared_duration::attach(&mut voice, &self.directory)?;
                Ok(Arc::new(voice.with_vocoder_override(self.vocoder_override.clone())
                .with_acoustic_version(&configuration.version)
                .with_sv1_features(configuration.sv1_features.clone())
                .with_vocal_modes(Some(configuration.vocal_mode_names().to_vec()))?))
            })
            .clone()
    }

    pub fn preparation(&self) -> Option<&Arc<PreparedVoice>> {
        self.preparation.get()?.as_ref().ok()
    }

    pub(crate) fn import_duration_models(root: &Path) -> Result<usize> { shared_duration::import(root) }

    pub(crate) fn prepare_duration_files(directory: &Path) -> Result<()> {
        Self::load_source(directory)?.prepare().map(|_| ())
    }

    pub(super) fn validate_shared_duration(directory: &Path) -> Result<()> {
        // Use the loader's descriptor and topology checks instead of accepting
        // an arbitrary shared DNNI merely because the duration folder exists.
        let inventory = Self::load_source(directory)?;
        let voice = inventory.prepare()?;
        voice.model("duration").map(|_| ()).map_err(|_| {
            VoiceError::new(
                "No compatible shared duration model is installed for this voice",
            )
        })
    }

    pub fn identity(&self) -> &str {
        &self.source_identity
    }

    pub fn load(directory: &Path) -> Result<Self> {
        let settings = crate::synthesis::settings::SynthesisSettings::load().map_err(VoiceError::new)?;
        let source = if settings.experiments.r2_vocoder {
            if let Some(voice) = &settings.r2_vocoder_voice {
                if settings.r2_vocoder.is_some() { return Err(VoiceError::new("VOCODER_OVERRIDE_INVALID")); }
                let mut donor = settings.clone();
                donor.selected_voice = Some(voice.clone());
                let path = donor.selected_directory().map_err(VoiceError::new)?;
                Some(if settings.vocoder_r3 { super::VocoderSource::R3Voice(path) } else { super::VocoderSource::R2Voice(path) })
            } else { settings.r2_vocoder.clone().map(|path| if settings.vocoder_r3 { super::VocoderSource::R3File(path) } else { super::VocoderSource::R2File(path) }) }
        } else { None };
        Self::load_with_vocoder(directory, settings.experiments.r2_vocoder, source.as_ref())
    }

    pub(crate) fn load_with_vocoder(directory: &Path, required: bool, source: Option<&super::VocoderSource>) -> Result<Self> {
        let mut inventory = Self::load_source(directory)?;
        if required && inventory.configuration.as_ref().is_some_and(|c| c.family.requires_identity()) {
            let source = source.ok_or_else(|| VoiceError::new("VOCODER_OVERRIDE_REQUIRED"))?;
            let model = super::vocoder_override::load(source)?;
            inventory.source_identity.push_str(":r2-vocoder:");
            inventory.source_identity.push_str(&model.identity);
            inventory.vocoder_override = Some(model);
        }
        Ok(inventory)
    }

    fn load_source(directory: &Path) -> Result<Self> {
        let standard=if super::standard::is_profile(directory) {
            Some(super::standard::StdVoice::load(directory)?)
        }else{super::standard::native_voice(directory)?};
        if let Some(standard)=standard {
            return Ok(Self {database_id:standard.database_id.clone(),directory:standard.profile.clone(),
                display_name:standard.configuration.name.clone(),source_identity:source_identity(&standard.profile),cache_identity:None,
                resource_count:0,graph_count:0,tensor_count:0,files:Vec::new(),configuration:Some(standard.configuration.clone()),
                _models:Vec::new(),preparation:OnceLock::new(),vocoder_override:None,standard:Some(standard)});
        }
        if super::flat::is_profile(directory) {
            let (voice,configuration)=super::flat::load(directory)?;
            return Self::from_prepared(directory,configuration,voice);
        }
        let manifest=if directory.is_dir() {directory.join("manifest.json")}else{directory.to_owned()};
        if super::materialized_flat::is_manifest(&manifest) {
            let mut configuration=super::materialized_flat::metadata(&manifest)?;
            let voice=super::load_materialized_flat(&manifest)?;
            configuration.resolve_embedded_styles(voice.vocal_modes.as_deref().unwrap_or_default())?;
            return Self::from_prepared(&manifest,configuration,voice);
        }
        if super::nofs::is_file(directory) {
            return nofs::load(directory);
        }
        let nofs_files = super::nofs::paths(directory)?;
        if !nofs_files.is_empty() {
            if nofs_files.len() != 1 {
                return Err(VoiceError::new(
                    "The SV1 directory contains multiple voices; select an exact revision from the voice list",
                ));
            }
            let has_dnni = fs::read_dir(directory)?.try_fold(false, |found, entry| {
                let path = entry?.path();
                Ok::<_, std::io::Error>(
                    found
                        || (path.is_file()
                            && path
                                .extension()
                                .is_some_and(|extension| extension.eq_ignore_ascii_case("dnni"))),
                )
            })?;
            if has_dnni {
                return Err(VoiceError::new(
                    "The directory contains both SV1 and SV2 models; select an exact voice file or revision directory",
                ));
            }
            return Self::load_source(&nofs_files[0]);
        }
        let context = FormatContext::dnni_v3();
        let mut paths = fs::read_dir(directory)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        paths.retain(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dnni"))
        });
        paths.sort();
        if paths.is_empty() {
            return Err(VoiceError::new(format!(
                "No DNNI model files in {}",
                directory.display()
            )));
        }
        let mut inventory = Self {
            standard:None,
            database_id: directory
                .parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned(),
            directory: directory.to_owned(),
            files: Vec::new(),
            configuration: None,
            display_name: String::new(),
            source_identity: source_identity(directory),
            cache_identity: None,
            resource_count: 0,
            graph_count: 0,
            tensor_count: 0,
            _models: Vec::new(),
            preparation: OnceLock::new(),
            vocoder_override: None,
        };
        let mut file_failure = None;
        for path in paths {
            let loaded = Archive::load(&path, &context).and_then(|archive| {
                let archive = Arc::new(archive);
                inspect::file(&path, &archive).map(|(file, trees)| (archive, file, trees))
            });
            let (archive, file, trees) = match loaded {
                Ok(loaded) => loaded,
                Err(error) => { file_failure = Some(error); continue; }
            };
            if let Some(index) = archive.index(CONFIGURATION_ID) {
                if inventory.configuration.is_some() {
                    return Err(VoiceError::new(
                        "Multiple voice configuration resources need explicit model routing",
                    ));
                }
                inventory.configuration =
                    Some(VoiceConfiguration::parse(&archive.read(index, None)?)?);
            }
            inventory.files.push(file);
            inventory._models.push(LoadedModel::Dnni { archive, trees });
        }
        let complete_core = ["f0", "timbre", "vocoder"].iter().all(|role| {
            inventory.files.iter().flat_map(|file| &file.graphs).any(|graph| graph.role == *role)
        });
        if let Some(error) = file_failure && (inventory.configuration.is_none() || !complete_core) {
            return Err(error);
        }
        let names = if inventory.configuration.is_some() {
            inventory.embedded_style_names()?
        } else {
            Vec::new()
        };
        if let Some(configuration) = &mut inventory.configuration {
            configuration.resolve_embedded_styles(&names)?;
        }
        for file in &inventory.files {
            inventory.resource_count += file.resources;
            inventory.graph_count += file.graphs.len();
            inventory.tensor_count += file
                .tensors
                .values()
                .map(|tensor| tensor.resources)
                .sum::<usize>();
        }
        inventory.display_name = inventory.configuration.as_ref().map_or_else(
            || "Unrecognized voice".to_owned(),
            |configuration| configuration.name.clone(),
        );
        Ok(inventory)
    }
}

fn source_identity(path: &Path) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LOAD: AtomicU64 = AtomicU64::new(1);
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    format!("{}#{}", path.display(), LOAD.fetch_add(1, Ordering::Relaxed))
}
