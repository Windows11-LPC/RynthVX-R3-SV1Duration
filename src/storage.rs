use crate::model::*;
use std::{collections::HashSet, fs, io::Write, path::Path};

mod identity;
mod phoneme_migration;
mod sv1_import;
pub mod sv1_migration;
pub mod ust_export;
mod audio;
mod instrument;
mod native_export;
mod rvp;
mod tunelab;

pub use sv1_migration::{SV1_VERSION_MAX, Sv1MigrationOptions, apply_sv1_migration};

#[derive(Clone, Debug)]
pub struct LoadedProject {
    pub project: Project,
    pub format: ProjectFormat,
    pub source_version: i32,
}

impl LoadedProject {
    pub fn needs_sv1_migration(&self) -> bool {
        self.format == ProjectFormat::Svp
            && self.source_version <= SV1_VERSION_MAX
            && !sv1_migration::has_remembered_decision(&self.project)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectFormat { Rvp, Svp, Ixp, Tlp, Tlpx }

impl ProjectFormat {
    pub const ALL: [Self; 5] = [Self::Rvp, Self::Svp, Self::Ixp, Self::Tlp, Self::Tlpx];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Rvp => "rvp",
            Self::Svp => "svp",
            Self::Ixp => "ixp",
            Self::Tlp => "tlp",
            Self::Tlpx => "tlpx",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rvp => "RynthVX (*.rvp)",
            Self::Svp => "Synthesizer V (*.svp)",
            Self::Ixp => "Instrument X (*.ixp)",
            Self::Tlp => "TuneLab JSON (*.tlp)",
            Self::Tlpx => "TuneLab (*.tlpx)",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?;
        Self::ALL.into_iter().find(|format| extension.eq_ignore_ascii_case(format.extension()))
    }

    pub fn can_save(self, project: &Project) -> bool {
        if matches!(self, Self::Rvp | Self::Svp | Self::Ixp) {
            return true;
        }
        if requires_rvp(project) {
            return false;
        }
        true
    }

    pub fn omits_tracks(self, project: &Project) -> bool {
        project.tracks.iter().any(|track| !native_export::includes_track(self, track))
    }
}

fn requires_rvp(project: &Project) -> bool {
    project.tracks.iter().any(|track| track.rocoflex.is_some()
        || std::iter::once(&track.main_ref).chain(&track.groups)
            .any(|reference| reference.extra.contains_key("advancedDictionary")))
        || project.library.iter().chain(project.tracks.iter().map(|track| &track.main_group))
            .flat_map(|group| &group.notes).any(|note| note.attributes.contains_key("advancedDictionary")
                || note.attributes.contains_key("advancedDictionaryPronunciation"))
        || project.dictionaries.values().any(|dictionary| dictionary.target_model().is_some())
}

/// Update native audio-reference metadata in memory; never writes a file.
pub fn synchronize_audio_references(project: &mut Project) { audio::save(project); }

pub fn load(path: &Path) -> Result<Project, String> {
    load_with_meta(path).map(|loaded| loaded.project)
}

pub fn load_with_meta(path: &Path) -> Result<LoadedProject, String> {
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("The project exceeds the 64 MiB read limit".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let format = ProjectFormat::from_path(path).ok_or("PROJECT_UNSUPPORTED_FORMAT")?;
    decode_project(&bytes, path, format)
}

pub fn decode_rvp_bytes(bytes: &[u8]) -> Result<LoadedProject, String> {
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("The project exceeds the 64 MiB read limit".into());
    }
    decode_project(bytes, Path::new("embedded.rvp"), ProjectFormat::Rvp)
}

pub fn load_svp_bytes(bytes: &[u8], path: &Path) -> Result<Project, String> {
    load_svp_bytes_with_meta(bytes, path).map(|loaded| loaded.project)
}

pub fn load_svp_bytes_with_meta(bytes: &[u8], path: &Path) -> Result<LoadedProject, String> {
    decode_project(bytes, path, ProjectFormat::Svp)
}

fn decode_project(bytes: &[u8], path: &Path, format: ProjectFormat) -> Result<LoadedProject, String> {
    let bytes = if format==ProjectFormat::Tlpx {bytes} else {
        let bytes=bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes);
        bytes.trim_ascii_end().strip_suffix(&[0]).unwrap_or(bytes).trim_ascii_end()
    };
    let mut project: Project = if matches!(format,ProjectFormat::Tlp|ProjectFormat::Tlpx) {tunelab::decode(bytes,format==ProjectFormat::Tlpx)?}
    else if format==ProjectFormat::Ixp {instrument::decode(bytes)?}else{
        serde_json::from_slice(bytes).map_err(|e| format!("Project parsing failed: {e}"))?
    };
    match format {
        ProjectFormat::Rvp => {
            rvp::validate_version(&project)?;
            project.normalize_advanced_dictionaries();
        }
        ProjectFormat::Svp if !(113..=SVP_VERSION).contains(&project.version) => {
            return Err(crate::lformat!("Supported SVP versions: 113–{}. File version: {}.", SVP_VERSION, project.version));
        }
        ProjectFormat::Svp => {
            if project.version < 203 { phoneme_migration::mark(&mut project); }
            for track in &mut project.tracks { track.rocoflex = None; }
            for dictionary in project.dictionaries.values_mut() { dictionary.model = None; }
        }
        ProjectFormat::Ixp|ProjectFormat::Tlp|ProjectFormat::Tlpx => {}
    }
    let source_version = project.version;
    if matches!(format, ProjectFormat::Svp | ProjectFormat::Rvp) {
        sv1_import::prepare(&mut project);
    }
    project.version = RVP_VERSION;
    audio::load(&mut project)?;
    validate(&project)?;
    let base = std::path::absolute(path).map_err(|e| e.to_string())?;
    for track in &mut project.tracks {
        if let Some(clip) = track.instrumental.as_mut().and_then(|t| t.clip.as_mut())
            && clip.path.is_relative()
        {
            clip.path = base.parent().unwrap().join(&clip.path);
        }
    }
    project.tracks.sort_by_key(|t| t.disp_order);
    for group in project
        .library
        .iter_mut()
        .chain(project.tracks.iter_mut().map(|t| &mut t.main_group))
    {
        group.notes.sort_by_key(|n| n.onset);
    }
    Ok(LoadedProject {
        project,
        format,
        source_version,
    })
}

pub fn save(path: &Path, project: &Project) -> Result<(), String> {
    let format = ProjectFormat::from_path(path).ok_or("PROJECT_UNSUPPORTED_FORMAT")?;
    if !format.can_save(project) {
        return Err(if requires_rvp(project) {
            "RVP_SAVE_REQUIRED"
        } else {
            "PROJECT_FORMAT_INCOMPATIBLE"
        }.into());
    }
    let bytes = encode_project_bytes(Some(path), project, format)?;
    atomic_write(path, &bytes)
}

pub fn encode_rvp_bytes(project: &Project) -> Result<Vec<u8>, String> {
    encode_project_bytes(None, project, ProjectFormat::Rvp)
}

fn encode_project_bytes(
    base_path: Option<&Path>,
    project: &Project,
    format: ProjectFormat,
) -> Result<Vec<u8>, String> {
    let mut ordered = project.clone();
    native_export::prepare(&mut ordered, format);
    if format == ProjectFormat::Svp { phoneme_migration::for_export(&mut ordered)?; }
    if let Some(path) = base_path {
        let base = std::path::absolute(path).map_err(|e| e.to_string())?;
        for track in &mut ordered.tracks {
            if let Some(clip) = track.instrumental.as_mut().and_then(|t| t.clip.as_mut())
                && let Ok(relative) = clip.path.strip_prefix(base.parent().unwrap())
            {
                clip.path = relative.to_owned();
            }
        }
    }
    validate(&ordered)?;
    ordered.version = match format {
        ProjectFormat::Rvp | ProjectFormat::Tlp | ProjectFormat::Tlpx => RVP_VERSION,
        ProjectFormat::Svp => SVP_VERSION,
        ProjectFormat::Ixp => instrument::VERSION,
    };
    audio::save(&mut ordered);
    for group in ordered
        .library
        .iter_mut()
        .chain(ordered.tracks.iter_mut().map(|t| &mut t.main_group))
    {
        group.notes.sort_by_key(|n| n.onset);
    }
    let bytes = if matches!(format, ProjectFormat::Tlp | ProjectFormat::Tlpx) {
        tunelab::encode(&ordered, format == ProjectFormat::Tlpx)?
    } else if format == ProjectFormat::Ixp {
        instrument::encode(&ordered)?
    } else {
        serde_json::to_vec_pretty(&ordered).map_err(|e| e.to_string())?
    };
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("The project exceeds the 64 MiB read limit".into());
    }
    Ok(bytes)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

pub(crate) fn validate(p: &Project) -> Result<(), String> {
    let bad = |s: &str| Err(format!("Project validation failed: {s}"));
    identity::validate(p)?;
    if p.tracks.is_empty() {
        return bad("At least one track is required");
    }
    for (name, dictionary) in &p.dictionaries {
        if dictionary.xsampa_entries.iter().chain(&dictionary.legacy_entries).any(|word|!dictionary.entries.contains_key(word)) {
            return bad("Invalid dictionary word or phonemes");
        }
        if name.trim().is_empty() || name != name.trim() {
            return bad("Pronunciation dictionary names cannot be empty or have leading or trailing whitespace");
        }
        if dictionary.entries.iter().any(|(word, phones)| {
            word.trim().is_empty()
                || word != word.trim()
                || phones.split_whitespace().next().is_none()
        }) {
            return bad("Invalid dictionary word or phonemes");
        }
    }
    if p.time.tempo.first().is_none_or(|t| t.position != 0)
        || p.time.meter.first().is_none_or(|m| m.index != 0)
    {
        return bad("The timeline must start at 0");
    }
    if !p.time.start_time_seconds.is_finite()
        || p.time
            .tempo
            .iter()
            .any(|t| !t.bpm.is_finite() || t.bpm <= 0.0 || t.position < 0)
        || p.time
            .tempo
            .windows(2)
            .any(|a| a[0].position >= a[1].position)
    {
        return bad("Tempo must be positive and markers must strictly increase in time");
    }
    if p.time.meter.iter().any(|m| {
        m.index < 0
            || m.numerator == 0
            || m.numerator > 64
            || !m.denominator.is_power_of_two()
            || m.denominator > 64
    }) || p.time.meter.windows(2).any(|a| a[0].index >= a[1].index)
    {
        return bad("Invalid time signature or time-signature position");
    }
    let mut ids = HashSet::new();
    for g in p
        .library
        .iter()
        .chain(p.tracks.iter().map(|t| &t.main_group))
    {
        if g.uuid.is_empty() || !ids.insert(g.uuid.as_str()) {
            return bad("Note group UUID is missing or duplicated");
        }
        if g.notes.iter().any(|n| {
            n.duration <= 0
                || n.onset.checked_add(n.duration).is_none()
                || !(0..=127).contains(&n.pitch)
        }) {
            return bad("Invalid note timing or MIDI pitch");
        }
        for note in &g.notes {
            NotePerformance::from_note(note)
                .map_err(|error| format!("Project validation failed: note {}: {error}", note.lyrics))?;
            TakeSet::from_extra(&note.extra)
                .map_err(|error| format!("Project validation failed: note {}: {error}", note.lyrics))?;
        }
        for (name,curve) in g.parameters.iter().chain(&g.vocal_modes) {
            if name.trim().is_empty() {return bad("Parameter name cannot be empty");}
            curve.validate().map_err(|e|format!("Project validation failed for parameter {name}: {e}"))?;
        }
        for control in &g.pitch_controls {
            match control {
                PitchControl::Point(point) if !point.valid() => {
                    return bad("Invalid pitch-control-point pitch or identifier");
                }
                PitchControl::Curve(curve) if !curve.valid() => {
                    return bad("A freehand pitch curve must contain at least two valid control points in ascending time order");
                }
                _ => {}
            }
        }
    }
    for track in &p.tracks {
        if let Some(rfx) = &track.rocoflex
            && (track.is_instrumental() || !rfx.preset.is_object()
                || !rfx.pregain_db.is_finite() || !rfx.pitch_semitones.is_finite())
        {
            return bad("Invalid Rocoflex preset");
        }
        if track.audio_clip().is_some_and(|c| !c.valid()) {
            return bad("Invalid instrumental file path or time range");
        }
        if track.is_instrumental()
            && (!track.groups.is_empty() || !track.main_group.notes.is_empty())
        {
            return bad("Instrumental tracks cannot contain note groups");
        }
        if track.main_ref.group_id != track.main_group.uuid {
            return bad("Main group reference does not match");
        }
        for r in track.references() {
            TakeSet::from_extra(&r.extra)
                .map_err(|error| format!("Project validation failed: track {}: {error}", track.name))?;
            let Some(group) = p.group(&r.group_id) else {
                return bad("A note group reference has no matching group");
            };

            if r.blick_absolute_end < -1
                || (r.blick_absolute_end != -1 && r.blick_absolute_end < r.blick_absolute_begin)
            {
                return bad("Invalid visible clip range");
            }
            if group.notes.iter().any(|n| {
                n.onset.checked_add(r.blick_offset).is_none()
                    || (n.onset + n.duration).checked_add(r.blick_offset).is_none()
            }) {
                return bad("Instance time overflow");
            }
            if let Some(curve) = &r.system_pitch_delta {
                curve.validate()?;
            }
            if group.pitch_controls.iter().any(|control| match control {
                PitchControl::Point(point) => point.pos.checked_add(r.blick_offset).is_none(),
                PitchControl::Curve(curve) => curve
                    .absolute_points()
                    .any(|(time, _)| time.checked_add(r.blick_offset).is_none()),
                PitchControl::Unsupported(_) => false,
            }) {
                return bad("Instance pitch-control time overflow");
            }
        }
    }
    Ok(())
}
