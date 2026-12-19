mod polyphony;
pub use polyphony::{VoiceNote, connected_pairs};
mod backend;
pub mod controller;
mod mixing;
mod native;
mod runtime;
pub(crate) use mixing::export::DryExport;
mod performance;
mod pitch_controls;
pub mod pitch;
mod render_cache;
mod render_workers;
mod stitch;
pub use performance::transpose as tuning_transposition;
pub fn players(reference:&crate::model::GroupRef)->Result<usize,String> {
    reference.extra.get("voice").and_then(|v|v.get("choirNumStems"))
        .map_or(Ok(1),|v| {
            v.as_u64().filter(|n|(1..=128).contains(n))
            .map(|n|n as usize).ok_or_else(||"Invalid instrument player count".into())
        })
}
pub mod direction;
pub mod microphones;
mod resolution;
pub mod rewrite;
pub mod rooms;
mod settings;
use crate::model::InstrumentSelection;
pub use runtime::{Instruments, Output};
use serde::{Deserialize, Serialize};
pub use settings::*;
use std::path::PathBuf;

pub fn validate_waveform(path: &std::path::Path, accept_any_v4_signature: bool,
) -> Result<(), String> {
    runtime::WaveFile::read(path.to_path_buf())?;
    native::open_waveform(path, accept_any_v4_signature).map(|_| ())
}

pub fn scan_directory(root: PathBuf, accept_any_v4_signature: bool) -> Result<Catalog, String> {
    let settings = InstrumentSettings {sources:vec![root],accept_any_v4_signature,..Default::default()};
    native::scan(&settings,std::sync::Arc::default())
}

pub struct InstrumentPreview {
    pub pcm: Vec<f32>,
    pub pitch_hz: Vec<f32>,
    pub controls: Vec<EffectiveNote>,
    pub preparation_seconds: f64,
    pub first_pcm_seconds: f64,
}

pub fn preview(
    entry: &Entry, notes: Vec<serde_json::Value>, settings: &InstrumentSettings,
) -> Result<Vec<f32>,String> {
    preview_with_progress(entry, notes, settings, &mut |_| {})
}

pub fn preview_with_mix(
    entry: &Entry, notes: Vec<serde_json::Value>, settings: &InstrumentSettings,
    room: Option<&str>, mic_params: Option<&serde_json::Value>,
) -> Result<Vec<f32>, String> {
    preview_with_pitch(entry, notes, settings, room, mic_params).map(|preview| preview.pcm)
}

pub fn preview_with_progress(
    entry: &Entry, notes: Vec<serde_json::Value>, settings: &InstrumentSettings,
    on_audio: &mut impl FnMut(usize),
) -> Result<Vec<f32>,String> {
    preview_inner(entry, notes, settings, None, None, on_audio).map(|preview| preview.pcm)
}

pub fn preview_with_pitch(
    entry: &Entry, notes: Vec<serde_json::Value>, settings: &InstrumentSettings,
    room: Option<&str>, mic_params: Option<&serde_json::Value>,
) -> Result<InstrumentPreview, String> {
    preview_inner(entry, notes, settings, room, mic_params, &mut |_| {})
}

fn preview_inner(
    entry: &Entry, mut notes: Vec<serde_json::Value>, settings: &InstrumentSettings,
    room: Option<&str>, mic_params: Option<&serde_json::Value>,
    on_audio: &mut impl FnMut(usize),
) -> Result<InstrumentPreview, String> {
    let started = std::time::Instant::now();
    let cancel: std::sync::Arc<std::sync::atomic::AtomicBool> = std::sync::Arc::default();
    let onsets:std::collections::BTreeSet<_>=notes.iter().filter_map(|n|n.get("start").and_then(serde_json::Value::as_i64)).collect();
    let ends:std::collections::BTreeSet<_>=notes.iter().filter_map(|n| {
            n.get("start")?.as_i64()?.checked_add(n.get("length")?.as_i64()?)
        }).collect();
    for note in &mut notes {
        let start=note.get("start").and_then(serde_json::Value::as_i64);
        let end=start.and_then(|s|s.checked_add(note.get("length")?.as_i64()?));
        let object=note.as_object_mut().ok_or("Invalid instrument preview note")?;
        object.insert("linked_before".into(),serde_json::Value::Bool(start.is_some_and(|s|ends.contains(&s))),
        );
        object.insert("linked_after".into(),serde_json::Value::Bool(end.is_some_and(|e|onsets.contains(&e))),
        );
    }
    let group = native::prepare_group(settings, entry, notes, 0, 1, cancel.clone(), None)?;
    let controls = group.controls;
    let total_frames = group.frames;
    let mut source = native::start_window(
        group.main,
        group.wave_archive,
        &group.members,
        &[],
        0..total_frames,
        cancel.clone(),
    )?;
    let preparation_seconds = started.elapsed().as_secs_f64();
    let effective_room = room.or(entry.room.as_deref());
    let mut mic_names = entry.microphones.clone();
    mic_names.sort();
    let mic_gains = microphones::Configuration::read(mic_params, &entry.microphones, effective_room)?
        .stereo_gains(&mic_names);
    let gains: Vec<[f32; 2]> = mic_names.iter().map(|n| mic_gains.get(n).copied().unwrap_or([0.0; 2])).collect();
    let room_pack = settings.room_pack();
    let mut microphones = native::room_stream::RoomStream::new(
        &entry.main, &mic_names, effective_room.unwrap_or(""),
        room_pack.as_deref(), settings.accept_any_v4_signature, &[1],
    )?;
    let gain = 10f32.powf(0.450_000_02);
    let model_gain=performance::model_gain(entry.gain_db);
    let mut pcm = Vec::new();
    let mut first_pcm_seconds = None;
    let mut publish = |_:usize,stems:Vec<Vec<f32>>| {
        let frames = stems.first().map_or(0, Vec::len);
        let start = pcm.len();
        pcm.resize(start + frames * 2, 0.0);
        for (stem, [left, right]) in stems.iter().zip(&gains) {
            for (i, &sample) in stem.iter().enumerate() {
                pcm[start + i * 2] += sample * left;
                pcm[start + i * 2 + 1] += sample * right;
            }
        }
        if frames != 0 {
            if first_pcm_seconds.is_none() {
                first_pcm_seconds = Some(started.elapsed().as_secs_f64());
            }
            on_audio(pcm.len() / 2);
        }
        Ok(())
    };
    let mut pitch_hz = vec![f32::NAN; total_frames];
    loop {
        let complete = source.advance_with_pitch(
            cancel.clone(),
            &mut |_,block| {
                let mixed:Vec<[f32;4]> = block.as_chunks::<8>().0.iter().map(|v| {
                        std::array::from_fn(
                    |c| {
                            ((v[c]*gain)*model_gain)+((v[4+c]*gain)*model_gain)
                        })
                    }).collect();
                let frames = mixed.len();
                microphones.feed(&[mixed],frames,false,&cancel,&mut publish)
            },
            &mut |member, at, values| {
                if member == 0 {
                    for (offset, &midi) in values.iter().enumerate() {
                        if let Some(slot) = pitch_hz.get_mut(at + offset) {
                            *slot = if midi.is_finite() {
                                440.0 * 2.0f32.powf((midi - 69.0) / 12.0)
                            } else {
                                f32::NAN
                            };
                        }
                    }
                }
                Ok(())
            },
        )?;
        if complete {break;}
    }
    microphones.feed(&[Vec::new()],0,true,&cancel,&mut publish)?;
    Ok(InstrumentPreview {
        pcm,
        pitch_hz,
        controls,
        preparation_seconds,
        first_pcm_seconds: first_pcm_seconds.unwrap_or_else(|| started.elapsed().as_secs_f64()),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectiveNote {
    pub id: crate::model::EntityId,
    pub dynamic: f32,
    pub articulations: Vec<String>,
    pub vibrato_hz: Option<f32>,
    pub vibrato_phase: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MicrophonePlacement {
    pub position: [f32; 3],
    pub kind: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub selection: InstrumentSelection,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    pub main: PathBuf,
    pub auxiliary: Option<PathBuf>,
    pub pitch_range: Option<[i32; 2]>,
    #[serde(default)]
    pub gain_db: f32,
    pub microphones: Vec<String>,
    #[serde(default)]
    pub close_microphones: std::collections::BTreeMap<String, MicrophonePlacement>,
    pub identity: String,
    #[serde(default)]
    pub room: Option<String>,
    #[serde(default)]
    pub artwork: Option<crate::synthesis::voice::VoiceArtwork>,
    #[serde(default)]
    pub explicit_vibrato: bool,
    pub articulations: articulation::Vocabularies,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UnavailableRevision {
    pub selection: InstrumentSelection,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    pub entries: Vec<Entry>,
    pub warnings: Vec<String>,
    pub unavailable: Vec<UnavailableRevision>,
}
pub mod articulation;
mod note_dynamics;
mod parameter_series;
mod vibrato;
mod waveform;
