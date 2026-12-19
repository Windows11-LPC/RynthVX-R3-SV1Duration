use super::format::{AudioExport, AudioPart};
use crate::{
    model::{Extra, Project},
    synthesis::audio::AudioFileFormat,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub struct ExportRequest {
    pub(super) outputs: Vec<(PathBuf, Option<u64>, AudioPart)>,
    pub(super) labels: Vec<(PathBuf, u64)>,
    pub(super) audio: Option<AudioExport>,
    pub(super) mixers: BTreeMap<u64, Extra>,
    pub(super) vocal_tracks: BTreeSet<u64>,
    pub(super) instrument_tracks: BTreeSet<u64>,
    pub(super) bypass_effects: bool,
}

impl ExportRequest {
    pub fn from_project(
        project: &Project,
        project_path: Option<&Path>,
        converter: Option<&Path>,
    ) -> Result<Self, String> {
        let config = &project.render_config;
        crate::synthesis::mixing_options::validate_export_bypass(config)?;
        crate::synthesis::mixing_options::validate_project_mixer(
            project.extra.get("projectMixer"),
        )?;
        for track in &project.tracks {
            crate::synthesis::mixing_options::validate_track_mixer(track)
                .map_err(|error| format!("Track {}: {error}", track.name))?;
        }
        let text = |key: &str| {
            config
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
        };
        let (export_audio, export_labels) = match text("labExport") {
            "" | "none" => (true, false),
            "withAudio" => (true, true),
            "labelsOnly" => (false, true),
            _ => return Err("Select a valid phoneme label export mode".into()),
        };
        let directory = export_directory(text("destination"), project_path)?;
        if !directory.is_dir() {
            return Err("Select a valid destination folder".into());
        }
        let name = text("filename").trim();
        if name.is_empty()
            || name.ends_with(['.', ' '])
            || name
                .chars()
                .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        {
            return Err("The file name is empty or contains invalid characters".into());
        }
        let stem = name
            .rsplit_once('.')
            .filter(|(_, extension)| {
                AudioFileFormat::ALL
                    .iter()
                    .any(|format| extension.eq_ignore_ascii_case(format.id()))
                    || extension.eq_ignore_ascii_case("aif")
                    || extension.eq_ignore_ascii_case("lab")
            })
            .map_or(name, |(stem, _)| stem);
        if stem.is_empty() || reserved_name(stem) {
            return Err("Use a valid file name".into());
        }
        let audio = if export_audio {
            Some(AudioExport::read(config, converter)?)
        } else {
            None
        };
        let flag = |key: &str| config.get(key).and_then(serde_json::Value::as_bool) == Some(true);
        let mixdown = flag("exportMixDown");
        let bypass_effects = flag("bypassEffects");
        let mixers = project
            .tracks
            .iter()
            .map(|track| {
                let mut mixer = track.mixer.clone();
                if flag("bypassGain") {
                    mixer.insert("gainDecibel".into(), 0.0.into());
                }
                if flag("bypassPan") {
                    mixer.insert("pan".into(), 0.0.into());
                }
                if bypass_effects {
                    mixer.remove("fxParams");
                }
                (track.id, mixer)
            })
            .collect();
        let any_solo = project.tracks.iter().any(|track| {
            track.mixer.get("solo").and_then(serde_json::Value::as_bool) == Some(true)
        });
        let mut outputs = Vec::new();
        let mut labels = Vec::new();
        if mixdown && let Some(audio) = &audio {
            for &(part, suffix) in audio.components.parts() {
                outputs.push((
                    directory.join(format!("{stem}{suffix}.{}", audio.file_format.id())),
                    None,
                    part,
                ));
            }
        }
        for (index, track) in project.tracks.iter().enumerate() {
            let selected = track
                .extra
                .get("renderEnabled")
                .and_then(serde_json::Value::as_bool)
                == Some(true);
            if !selected && !(mixdown && export_labels) {
                continue;
            }
            let safe: String = track
                .name
                .chars()
                .map(|c| {
                    if c.is_control() || "<>:\"/\\|?*".contains(c) {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            let track_stem = format!(
                "{stem}-{:02}-{}",
                index + 1,
                safe.trim_end_matches(['.', ' '])
            );
            if selected && let Some(audio) = &audio {
                for &(part, suffix) in audio.components.parts() {
                    outputs.push((
                        directory.join(format!("{track_stem}{suffix}.{}", audio.file_format.id())),
                        Some(track.id),
                        part,
                    ));
                }
            }
            if !export_labels || track.is_instrument() || track.is_instrumental() {
                continue;
            }
            let audible = track.mixer.get("mute").and_then(serde_json::Value::as_bool)
                != Some(true)
                && (!any_solo
                    || track.mixer.get("solo").and_then(serde_json::Value::as_bool) == Some(true));
            let has_notes = track.visible_references().any(|reference| {
                !reference.mute
                    && project.group(&reference.group_id).is_some_and(|group| {
                        group
                            .notes
                            .iter()
                            .any(|note| reference.note_range(note).is_some())
                    })
            });
            if audible && has_notes {
                labels.push((directory.join(format!("{track_stem}.lab")), track.id));
            }
        }
        if outputs.is_empty() && labels.is_empty() {
            let message = if export_audio {
                "Select mixdown export or at least one track"
            } else {
                "Select at least one audible vocal track, or enable All vocal tracks"
            };
            return Err(message.into());
        }
        let vocal_tracks = project
            .tracks
            .iter()
            .filter(|track| !track.is_instrument() && !track.is_instrumental())
            .map(|track| track.id)
            .collect();
        let instrument_tracks = project
            .tracks
            .iter()
            .filter(|track| track.is_instrument())
            .map(|track| track.id)
            .collect();
        Ok(Self {
            outputs,
            labels,
            audio,
            mixers,
            vocal_tracks,
            instrument_tracks,
            bypass_effects,
        })
    }

    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.outputs
            .iter()
            .map(|(path, _, _)| path.as_path())
            .chain(self.labels.iter().map(|(path, _)| path.as_path()))
    }
}

pub fn export_directory(destination: &str, project_path: Option<&Path>) -> Result<PathBuf, String> {
    let destination = Path::new(if destination.is_empty() {
        "."
    } else {
        destination
    });
    if destination.is_absolute() {
        return Ok(destination.to_owned());
    }
    let project =
        project_path.ok_or("Save the project first, or choose an absolute export folder path.")?;
    let project = std::path::absolute(project).map_err(|e| e.to_string())?;
    let parent = project
        .parent()
        .ok_or("Cannot determine the project folder")?;
    Ok(parent.join(destination))
}

fn reserved_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (1..=9).any(|n| base == format!("COM{n}") || base == format!("LPT{n}"))
}
