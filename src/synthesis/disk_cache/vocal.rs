//! Binary disk cache (`RVV1`) for vocal synthesis pitch/phoneme/audio outputs.

use super::{
    atomic_write_file, clear_generation, janitor_prune, level, read_f32_vec, touch_mtime,
    voices_dir, write_f32_slice,
};
use crate::{
    model::{Automation, Extra, PronunciationDictionary, pitch::PitchControl},
    synthesis::{
        audio::{ChannelLayout, RenderedAudio},
        experiments::ExperimentalSettings,
        plan::{NoteInput, OwnerInput},
        rendered::{
            PhonemeTrack, PitchTrack, RenderVisuals, RenderedClip, RenderedPhone,
            RenderedRapControl, Waveform,
        },
        score::PhoneSource,
        settings::VoiceSelection,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{BufReader, Read, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, mpsc},
};

const MAGIC: &[u8; 4] = b"RVV1";
// Bump when cached render behavior or the stored representation changes.
const VOCAL_CACHE_VERSION: u32 = 11;

#[derive(Debug)]
pub(crate) enum VocalCacheHit {
    Full(Arc<RenderedClip>),
    Pitch {
        pitch: PitchTrack,
        phonemes: PhonemeTrack,
        waveform: Box<Waveform>,
    },
}

#[derive(Serialize)]
struct KeyPayload<'a> {
    version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    vietnamese_revision: Option<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rnni_models: Vec<(String, String, u64, Option<u128>)>,
    voice_tag: &'a str,
    experiments: KeyExperiments<'a>,
    content_offset: i64,
    visible_begin: i64,
    visible_end: Option<i64>,
    section_bounds: Option<(i64, Option<i64>)>,
    pitch_offset: i32,
    notes: Vec<KeyNote<'a>>,
    automation: &'a BTreeMap<String, Automation>,
    pitch_controls: &'a [PitchControl],
    system_pitch_delta: Option<&'a Automation>,
    group_options: &'a Extra,
    track_default_is_self: bool,
    database: &'a serde_json::Value,
    instance_options: &'a Extra,
    track_default_database: &'a serde_json::Value,
    track_default_options: &'a Extra,
    track_options: &'a Extra,
    dictionary: Option<&'a PronunciationDictionary>,
    tempo_origin: f64,
    tempo_points: Vec<(i64, f64)>,
    tempo_extensions: &'a Extra,
    tempo_event_extensions: Vec<(i64, &'a Extra)>,
    sample_rate: u32,
    output_options: &'a Extra,
    project_options: &'a Extra,
}

#[derive(Serialize)]
struct KeyExperiments<'a> {
    settings: ExperimentalSettings,
    sources: Vec<(&'a VoiceSelection, &'a str, Option<u64>)>,
}

#[derive(Serialize)]
struct KeyNote<'a> {
    onset: i64,
    duration: i64,
    pitch: i32,
    lyrics: &'a str,
    phonemes: &'a str,
    musical_type: &'a str,
    attributes: &'a Extra,
    extensions: &'a Extra,
}

#[derive(Serialize, Deserialize)]
struct CachedHeader {
    caches_audio: bool,
    note_ids: Vec<u64>,
    sample_rate: u32,
    start_seconds: f64,
    layout_channels: usize,
    sample_len: usize,
    has_components: bool,
    component_offset: usize,
    component_len: usize,
    pitch_start_seconds: f64,
    pitch_frame_seconds: f64,
    pitch_end_seconds: f64,
    pitch_len: usize,
    segments: Vec<Range<usize>>,
    rap_controls: Vec<(u64, f32, f32)>,
    unison_len: Option<[usize; 2]>,
    visibility_mask: Vec<bool>,
    phonemes: Vec<CachedPhone>,
}

#[derive(Serialize, Deserialize)]
struct CachedPhone {
    token: String,
    language: String,
    start_seconds: f64,
    end_seconds: f64,
    predicted_start_seconds: f64,
    predicted_end_seconds: f64,
    source: Option<PhoneSource>,
    boundary_strength: f64,
    boundary_position: f64,
    has_activity: bool,
    strength: f32,
    error: Option<String>,
    predicted_activity: Option<f64>,
    predicted_position: f64,
    #[serde(default)]
    dictionary_selected: bool,
    #[serde(default)]
    dictionary_fallback: bool,
    #[serde(default)]
    dictionary_timing: bool,
    #[serde(default)]
    dictionary_pitch: bool,
}

struct WriteJob {
    path: PathBuf,
    generation: u64,
    header: CachedHeader,
    pitch_values: Arc<[f32]>,
    unison: Option<[Arc<[f32]>; 2]>,
    audio: Option<Arc<RenderedAudio>>,
}

/// Computes a stable key from persistent voice fingerprints and render inputs.
pub(crate) fn cache_key(voice_tag: Option<&str>, input: &OwnerInput) -> Option<u64> {
    let voice_tag = voice_tag?;
    let payload = KeyPayload {
        version: VOCAL_CACHE_VERSION,
        vietnamese_revision: crate::synthesis::score::vietnamese::cache_revision(input),
        rnni_models: crate::synthesis::advanced_dictionary::cache_identity(input),
        voice_tag,
        experiments: KeyExperiments {
            settings: input.experiments.settings,
            sources: input
                .experiments
                .sources
                .iter()
                .map(|s| Some((&s.voice, s.cache_identity.as_deref()?, s.identity_override)))
                .collect::<Option<Vec<_>>>()?,
        },
        content_offset: input.content_offset.0,
        visible_begin: input.visible_begin.0,
        visible_end: input.visible_end.map(|v| v.0),
        section_bounds: input
            .section_bounds
            .map(|(a, b)| (a.0, b.map(|v| v.0))),
        pitch_offset: input.pitch_offset,
        notes: input
            .notes
            .iter()
            .map(|n| KeyNote {
                onset: n.onset.0,
                duration: n.duration,
                pitch: n.pitch,
                lyrics: &n.lyrics,
                phonemes: &n.phonemes,
                musical_type: &n.musical_type,
                attributes: &n.attributes,
                extensions: &n.extensions,
            })
            .collect(),
        automation: &input.automation,
        pitch_controls: &input.pitch_controls,
        system_pitch_delta: input.system_pitch_delta.as_deref(),
        group_options: &input.group_options,
        track_default_is_self: input.voice.track_default_is_self,
        database: &input.voice.database,
        instance_options: &input.voice.instance_options,
        track_default_database: &input.voice.track_default_database,
        track_default_options: &input.voice.track_default_options,
        track_options: &input.voice.track_options,
        dictionary: input.voice.dictionary.as_ref(),
        tempo_origin: input.tempo.origin_seconds,
        tempo_points: input
            .tempo
            .points
            .iter()
            .map(|p| (p.position.0, p.bpm))
            .collect(),
        tempo_extensions: &input.tempo.extensions,
        tempo_event_extensions: input
            .tempo
            .event_extensions
            .iter()
            .map(|(pos, ext)| (pos.0, ext))
            .collect(),
        sample_rate: input.sample_rate,
        output_options: &input.output_options,
        project_options: &input.project_options,
    };
    let encoded = serde_json::to_vec(&payload).ok()?;
    Some(xxhash_rust::xxh3::xxh3_64(&encoded))
}

pub(crate) fn entry_path(key: u64) -> Option<PathBuf> {
    Some(voices_dir()?.join(format!("{key:016x}.bin")))
}

/// Attempts to load a cached vocal render or pitch-only visuals from disk.
pub(crate) fn load(key: u64, current_notes: &[NoteInput]) -> Option<VocalCacheHit> {
    let active_level = level();
    if !active_level.allows_read() {
        return None;
    }
    let path = entry_path(key)?;
    if !path.is_file() {
        return None;
    }
    load_file(&path, current_notes, active_level.caches_audio()).ok()
}

fn load_file(
    path: &Path,
    current_notes: &[NoteInput],
    want_audio: bool,
) -> Result<VocalCacheHit, String> {
    let damaged = || "Damaged vocal cache entry".to_owned();
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let file_len = file.metadata().map_err(|e| e.to_string())?.len();
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut prefix = [0u8; 8];
    reader.read_exact(&mut prefix).map_err(|_| damaged())?;
    if &prefix[..4] != MAGIC {
        return Err(damaged());
    }
    let header_len = u32::from_le_bytes(prefix[4..8].try_into().expect("4 bytes")) as usize;
    let mut header_bytes = vec![0u8; header_len];
    reader.read_exact(&mut header_bytes).map_err(|_| damaged())?;
    let header: CachedHeader = serde_json::from_slice(&header_bytes).map_err(|_| damaged())?;

    let unison_floats = header.unison_len.map_or(0, |[a, b]| a + b);
    let audio_floats = if header.caches_audio {
        header.sample_len + if header.has_components { header.component_len * 2 } else { 0 }
    } else {
        0
    };
    let expected_floats = header.pitch_len + unison_floats + audio_floats;
    if file_len != (8 + header_len + 4 * expected_floats) as u64 {
        return Err(damaged());
    }

    let id_map = note_id_remap(&header.note_ids, current_notes)?;
    let remap_id = |id: u64| id_map.get(&id).copied().unwrap_or(id);

    let pitch_values = read_f32_vec(&mut reader, header.pitch_len).map_err(|_| damaged())?;
    let unison_range = if let Some([a, b]) = header.unison_len {
        let va = read_f32_vec(&mut reader, a).map_err(|_| damaged())?;
        let vb = read_f32_vec(&mut reader, b).map_err(|_| damaged())?;
        Some([Arc::from(va), Arc::from(vb)])
    } else {
        None
    };

    let pitch = PitchTrack {
        start_seconds: header.pitch_start_seconds,
        frame_seconds: header.pitch_frame_seconds,
        values: Arc::from(pitch_values),
        segments: header.segments.clone(),
        rap_controls: header
            .rap_controls
            .iter()
            .map(|&(note_id, tone, intonation)| RenderedRapControl {
                note_id: remap_id(note_id),
                tone,
                intonation,
            })
            .collect(),
        unison_range,
    };

    let phonemes = PhonemeTrack::from_phones(
        header
            .phonemes
            .into_iter()
            .map(|p| RenderedPhone {
                token: p.token,
                language: p.language,
                start_seconds: p.start_seconds,
                end_seconds: p.end_seconds,
                predicted_start_seconds: p.predicted_start_seconds,
                predicted_end_seconds: p.predicted_end_seconds,
                source: p.source.map(|s| PhoneSource {
                    note_id: remap_id(s.note_id),
                    phone_index: s.phone_index,
                }),
                boundary_strength: p.boundary_strength,
                boundary_position: p.boundary_position,
                has_activity: p.has_activity,
                strength: p.strength,
                dictionary_selected: p.dictionary_selected,
                dictionary_fallback: p.dictionary_fallback,
                dictionary_timing: p.dictionary_timing,
                dictionary_pitch: p.dictionary_pitch,
                error: p.error.map(|e| Arc::from(e.as_str())),
                predicted_activity: p.predicted_activity,
                predicted_position: p.predicted_position,
            })
            .collect(),
    );

    if header.caches_audio && want_audio {
        let samples = read_f32_vec(&mut reader, header.sample_len).map_err(|_| damaged())?;
        let layout = match header.layout_channels {
            1 => ChannelLayout::Mono,
            2 => ChannelLayout::Stereo,
            _ => return Err(damaged()),
        };
        let mut audio = RenderedAudio::new(header.sample_rate, header.start_seconds, layout, samples)
            .map_err(|e| e.to_string())?;
        if header.has_components {
            let primary = read_f32_vec(&mut reader, header.component_len).map_err(|_| damaged())?;
            let aspiration = read_f32_vec(&mut reader, header.component_len).map_err(|_| damaged())?;
            audio = audio
                .with_components(Arc::from(primary), Arc::from(aspiration), header.component_offset)
                .map_err(|e| e.to_string())?;
        }
        let waveform = Waveform::new(&audio);
        let clip = RenderedClip {
            audio: Arc::new(audio),
            visuals: Arc::new(RenderVisuals {
                pitch,
                waveform,
                phonemes,
            }),
            state: None,
        };
        touch_mtime(path);
        return Ok(VocalCacheHit::Full(Arc::new(clip)));
    }

    let waveform = Waveform::from_pitch_mask(
        header.sample_rate,
        header.pitch_start_seconds,
        header.pitch_end_seconds,
        header.pitch_frame_seconds,
        header.visibility_mask,
    );
    touch_mtime(path);
    Ok(VocalCacheHit::Pitch {
        pitch,
        phonemes,
        waveform: Box::new(waveform),
    })
}

fn note_id_remap(cached: &[u64], current: &[NoteInput]) -> Result<HashMap<u64, u64>, String> {
    if cached.len() != current.len() {
        return Err("Vocal cache note count mismatch".into());
    }
    Ok(cached
        .iter()
        .copied()
        .zip(current.iter().map(|n| n.id))
        .collect())
}

/// Queues a completed vocal render for background disk serialization under current cache settings.
pub(crate) fn enqueue_write(key: u64, input: &OwnerInput, clip: &RenderedClip) {
    let active_level = level();
    if !active_level.allows_write() {
        return;
    }
    let Some(path) = entry_path(key) else {
        return;
    };
    let caches_audio = active_level.caches_audio();
    let generation = clear_generation();

    let pitch = &clip.visuals.pitch;
    let visibility_mask: Vec<bool> = pitch.values.iter().map(|value| value.is_finite()).collect();
    let (has_components, component_offset, component_len) = if caches_audio {
        clip.audio
            .components_parts()
            .map_or((false, 0, 0), |(p, _, off)| (true, off, p.len()))
    } else {
        (false, 0, 0)
    };

    let header = CachedHeader {
        caches_audio,
        note_ids: input.notes.iter().map(|n| n.id).collect(),
        sample_rate: clip.audio.sample_rate(),
        start_seconds: clip.audio.start_seconds(),
        layout_channels: clip.audio.layout().channels(),
        sample_len: if caches_audio {
            clip.audio.samples().len()
        } else {
            0
        },
        has_components,
        component_offset,
        component_len,
        pitch_start_seconds: pitch.start_seconds,
        pitch_frame_seconds: pitch.frame_seconds,
        pitch_end_seconds: clip.visuals.waveform.end_seconds(),
        pitch_len: pitch.values.len(),
        segments: pitch.segments.clone(),
        rap_controls: pitch
            .rap_controls
            .iter()
            .map(|r| (r.note_id, r.tone, r.intonation))
            .collect(),
        unison_len: pitch
            .unison_range
            .as_ref()
            .map(|[a, b]| [a.len(), b.len()]),
        visibility_mask,
        phonemes: clip
            .visuals
            .phonemes
            .0
            .iter()
            .map(|p| CachedPhone {
                token: p.token.clone(),
                language: p.language.clone(),
                start_seconds: p.start_seconds,
                end_seconds: p.end_seconds,
                predicted_start_seconds: p.predicted_start_seconds,
                predicted_end_seconds: p.predicted_end_seconds,
                source: p.source,
                boundary_strength: p.boundary_strength,
                boundary_position: p.boundary_position,
                has_activity: p.has_activity,
                strength: p.strength,
                error: p.error.as_deref().map(str::to_owned),
                predicted_activity: p.predicted_activity,
                predicted_position: p.predicted_position,
                dictionary_selected: p.dictionary_selected,
                dictionary_fallback: p.dictionary_fallback,
                dictionary_timing: p.dictionary_timing,
                dictionary_pitch: p.dictionary_pitch,
            })
            .collect(),
    };

    let job = WriteJob {
        path,
        generation,
        header,
        pitch_values: Arc::clone(&pitch.values),
        unison: pitch.unison_range.clone(),
        audio: caches_audio.then(|| Arc::clone(&clip.audio)),
    };
    enqueue(job);
}

fn enqueue(job: WriteJob) {
    static QUEUE: OnceLock<Mutex<mpsc::Sender<WriteJob>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<WriteJob>();
        let _ = std::thread::Builder::new()
            .name("vocal-cache-write".into())
            .spawn(move || {
                for job in receiver {
                    if job.generation == clear_generation() && write_job(&job).is_ok() {
                        janitor_prune();
                    }
                }
            });
        Mutex::new(sender)
    });
    if let Ok(sender) = queue.lock() {
        let _ = sender.send(job);
    }
}

fn write_job(job: &WriteJob) -> Result<(), String> {
    let header = serde_json::to_vec(&job.header).map_err(|e| e.to_string())?;
    atomic_write_file(&job.path, |out| {
        out.write_all(MAGIC)?;
        out.write_all(&(header.len() as u32).to_le_bytes())?;
        out.write_all(&header)?;
        write_f32_slice(out, &job.pitch_values)?;
        if let Some([a, b]) = &job.unison {
            write_f32_slice(out, a)?;
            write_f32_slice(out, b)?;
        }
        if let Some(audio) = &job.audio {
            write_f32_slice(out, audio.samples())?;
            if let Some((primary, aspiration, _)) = audio.components_parts() {
                write_f32_slice(out, primary)?;
                write_f32_slice(out, aspiration)?;
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vocal_cache_roundtrips_all_and_pitch_only_with_note_remap() {
        let dir = std::env::temp_dir().join(format!("rynthvx-vocal-cache-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("entry.bin");

        let audio = RenderedAudio::new(48_000, 0.0, ChannelLayout::Mono, vec![0.1; 480]).unwrap();
        let pitch = PitchTrack {
            start_seconds: 0.0,
            frame_seconds: 0.005,
            values: Arc::from(vec![60.0, 62.0]),
            segments: vec![0..2],
            rap_controls: Arc::from(vec![RenderedRapControl {
                note_id: 10,
                tone: 0.25,
                intonation: 0.5,
            }]),
            unison_range: None,
        };
        let header = CachedHeader {
            caches_audio: false,
            note_ids: vec![10],
            sample_rate: 48_000,
            start_seconds: 0.0,
            layout_channels: 1,
            sample_len: 0,
            has_components: false,
            component_offset: 0,
            component_len: 0,
            pitch_start_seconds: 0.0,
            pitch_frame_seconds: 0.005,
            pitch_end_seconds: 0.01,
            pitch_len: 2,
            segments: pitch.segments.clone(),
            rap_controls: vec![(10, 0.25, 0.5)],
            unison_len: None,
            visibility_mask: vec![true, false],
            phonemes: vec![CachedPhone {
                token: "a".into(),
                language: "english".into(),
                start_seconds: 0.0,
                end_seconds: 0.01,
                predicted_start_seconds: 0.0,
                predicted_end_seconds: 0.01,
                source: Some(PhoneSource {
                    note_id: 10,
                    phone_index: 0,
                }),
                boundary_strength: 0.5,
                boundary_position: 0.5,
                has_activity: true,
                strength: 0.1,
                error: None,
                predicted_activity: Some(0.5),
                predicted_position: 0.5,
                dictionary_selected: false,
                dictionary_fallback: false,
                dictionary_timing: false,
                dictionary_pitch: false,
            }],
        };

        let job = WriteJob {
            path: path.clone(),
            generation: 1,
            header,
            pitch_values: Arc::clone(&pitch.values),
            unison: None,
            audio: None,
        };
        write_job(&job).unwrap();

        let remapped_notes = vec![NoteInput {
            id: 99,
            onset: crate::synthesis::plan::LocalBlick(0),
            duration: 1000,
            pitch: 60,
            lyrics: "la".into(),
            phonemes: String::new(),
            musical_type: "singing".into(),
            attributes: Default::default(),
            extensions: Default::default(),
        }];
        match load_file(&path, &remapped_notes, true).unwrap() {
            VocalCacheHit::Pitch {
                pitch,
                phonemes,
                waveform,
            } => {
                assert_eq!(pitch.rap_controls[0].note_id, 99);
                assert_eq!(phonemes.0[0].source.unwrap().note_id, 99);
                assert!(waveform.pitch_visible(0.0));
                assert!(!waveform.pitch_visible(0.005));
            }
            VocalCacheHit::Full(_) => panic!("Expected pitch-only cache hit"),
        }

        // Now test full cache write & load
        let full_job = WriteJob {
            path: path.clone(),
            generation: 1,
            header: CachedHeader {
                caches_audio: true,
                sample_len: audio.samples().len(),
                ..job.header
            },
            pitch_values: Arc::clone(&pitch.values),
            unison: None,
            audio: Some(Arc::new(audio)),
        };
        write_job(&full_job).unwrap();
        match load_file(&path, &remapped_notes, true).unwrap() {
            VocalCacheHit::Full(clip) => {
                assert_eq!(clip.audio.frames(), 480);
                assert_eq!(clip.visuals.phonemes.0[0].source.unwrap().note_id, 99);
            }
            VocalCacheHit::Pitch { .. } => panic!("Expected full cache hit"),
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
