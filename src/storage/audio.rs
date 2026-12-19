use crate::model::{AudioClip, InstrumentalTrack, Project};
use serde_json::{Value, json};
use std::path::PathBuf;

pub(super) fn load(project: &mut Project) -> Result<(), String> {
    for track in &mut project.tracks {
        if track.main_ref.extra.get("isInstrumental").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let audio = track.main_ref.extra.get("audio");
        let filename = audio.and_then(|a| a.get("filename")).and_then(Value::as_str).unwrap_or("");
        let clip = if filename.is_empty() {
            None
        } else {
            let duration_seconds = audio.and_then(|a| a.get("duration"))
                .and_then(Value::as_f64).ok_or("Instrumental file lacks a valid duration")?;
            let bpm = audio.and_then(|a| a.get("bpm"))
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0);
            let alternative_bpms = audio.and_then(|a| a.get("alternativeBPMs"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_f64)
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .collect()
                })
                .unwrap_or_default();
            let beat_locations = audio.and_then(|a| a.get("beatLocations"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_f64)
                        .filter(|v| v.is_finite())
                        .collect()
                })
                .unwrap_or_default();
            Some(AudioClip {
                path: PathBuf::from(filename),
                onset_seconds: project.time.seconds_at(track.main_ref.blick_offset),
                duration_seconds,
                trim_begin_seconds: (track.main_ref.blick_absolute_begin != track.main_ref.blick_offset)
                    .then(||project.time.seconds_at(track.main_ref.blick_absolute_begin)),
                trim_end_seconds: (track.main_ref.blick_absolute_end != -1)
                    .then(||project.time.seconds_at(track.main_ref.blick_absolute_end)),
                bpm,
                alternative_bpms,
                beat_locations,
            })
        };
        track.instrumental = Some(InstrumentalTrack { clip });
    }
    Ok(())
}

pub(super) fn save(project: &mut Project) {
    for track in &mut project.tracks {
        let Some(instrumental) = &track.instrumental else { continue; };
        track.main_ref.extra.insert("isInstrumental".into(), json!(true));
        let mut audio = track.main_ref.extra.remove("audio")
            .filter(Value::is_object).unwrap_or_else(|| json!({
                "bpm": 0.0, "alternativeBPMs": [], "beatLocations": []
            }));
        if let Some(clip) = &instrumental.clip {

            if project.time.seconds_at(track.main_ref.blick_offset) != clip.onset_seconds {
                track.main_ref.blick_offset = project.time.position_at(clip.onset_seconds);
            }
            let begin=clip.trim_begin_seconds.unwrap_or(clip.onset_seconds);
            if project.time.seconds_at(track.main_ref.blick_absolute_begin) != begin {
                track.main_ref.blick_absolute_begin=project.time.position_at(begin);
            }
            if let Some(end)=clip.trim_end_seconds {
                if track.main_ref.blick_absolute_end == -1 || project.time.seconds_at(track.main_ref.blick_absolute_end) != end {
                    track.main_ref.blick_absolute_end=project.time.position_at(end);
                }
            } else { track.main_ref.blick_absolute_end= -1; }
            audio["filename"] = json!(clip.path);
            audio["duration"] = json!(clip.duration_seconds);
            audio["bpm"] = json!(clip.bpm);
            audio["alternativeBPMs"] = json!(clip.alternative_bpms);
            audio["beatLocations"] = json!(clip.beat_locations);
        } else {
            audio["filename"] = json!("");
            audio["duration"] = json!(0.0);
            audio["bpm"] = json!(0.0);
            audio["alternativeBPMs"] = json!([]);
            audio["beatLocations"] = json!([]);
        }
        track.main_ref.extra.insert("audio".into(), audio);
    }
}
