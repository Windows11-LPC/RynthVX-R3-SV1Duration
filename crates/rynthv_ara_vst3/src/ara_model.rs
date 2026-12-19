use ara2_sys::*;
use rynthv_vst3_common::{
    bridge::{AraBridgeServer, AraPlaybackDispatch},
    read_cstr,
    session::PluginSession,
    vst3_util::register_session,
};
use rynthvx::{
    audio_analysis::{
        ExtractLanguage, ExtractNotesOptions, ExtractedNote, ExtractedScore, note_extract, tempo,
    },
    editor::build_extracted_vocal_track,
    model::{Project, TrackColor},
    plugin::{
        AraRegionInfo, AraTrackBinding, AraUiState, HostMeterPoint, HostMode, HostTempoPoint,
        UiBridgeEvent, audio::AraRenderClip, sync_time_axis_from_host,
    },
    synthesis::audio::{ChannelLayout, RenderedAudio},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{CString, c_void},
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy)]
pub struct AraHostApis {
    pub raw: ARADocumentControllerHostInstance,
}

unsafe impl Send for AraHostApis {}
unsafe impl Sync for AraHostApis {}

impl AraHostApis {
    pub unsafe fn from_raw(ptr: *const ARADocumentControllerHostInstance) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        Some(Self {
            raw: unsafe { *ptr },
        })
    }

    pub fn request_playback(&self, playing: bool) {
        if let Some(iface) = unsafe { self.raw.playbackControllerInterface.as_ref() } {
            let host = self.raw.playbackControllerHostRef;
            if playing {
                if let Some(f) = iface.requestStartPlayback {
                    unsafe { f(host) };
                }
            } else if let Some(f) = iface.requestStopPlayback {
                unsafe { f(host) };
            }
        }
    }

    pub fn request_playhead(&self, seconds: f64) {
        if let Some(iface) = unsafe { self.raw.playbackControllerInterface.as_ref() }
            && let Some(f) = iface.requestSetPlaybackPosition
        {
            unsafe { f(self.raw.playbackControllerHostRef, seconds.max(0.0)) };
        }
    }

    pub fn request_loop_enabled(&self, enabled: bool) {
        if let Some(iface) = unsafe { self.raw.playbackControllerInterface.as_ref() }
            && let Some(f) = iface.requestEnableCycle
        {
            unsafe {
                f(
                    self.raw.playbackControllerHostRef,
                    if enabled { kARATrue } else { kARAFalse },
                )
            };
        }
    }

    pub fn request_loop_range(&self, start: f64, duration: f64) {
        if let Some(iface) = unsafe { self.raw.playbackControllerInterface.as_ref() }
            && let Some(f) = iface.requestSetCycleRange
        {
            unsafe {
                f(
                    self.raw.playbackControllerHostRef,
                    start.max(0.0),
                    duration.max(0.0),
                )
            };
        }
    }

    pub fn read_musical_context_timeline(
        &self,
        host_ref: ARAMusicalContextHostRef,
    ) -> (
        Vec<HostTempoPoint>,
        Vec<HostMeterPoint>,
        Vec<ARAContentTempoEntry>,
        Vec<ARAContentBarSignature>,
    ) {
        let mut tempos = Vec::new();
        let mut meters = Vec::new();
        let mut tempo_entries = Vec::new();
        let mut bar_entries = Vec::new();

        let Some(content_iface) = (unsafe { self.raw.contentAccessControllerInterface.as_ref() })
        else {
            return (tempos, meters, tempo_entries, bar_entries);
        };
        let host = self.raw.contentAccessControllerHostRef;

        if let (Some(avail), Some(create), Some(count_fn), Some(data_fn), Some(destroy)) = (
            content_iface.isMusicalContextContentAvailable,
            content_iface.createMusicalContextContentReader,
            content_iface.getContentReaderEventCount,
            content_iface.getContentReaderDataForEvent,
            content_iface.destroyContentReader,
        ) {
            if unsafe { avail(host, host_ref, kARAContentTypeTempoEntries) } != kARAFalse {
                let reader = unsafe {
                    create(
                        host,
                        host_ref,
                        kARAContentTypeTempoEntries,
                        std::ptr::null(),
                    )
                };
                if !reader.is_null() {
                    let n = unsafe { count_fn(host, reader) };
                    for i in 0..n {
                        let ptr = unsafe { data_fn(host, reader, i) } as *const ARAContentTempoEntry;
                        if !ptr.is_null() {
                            tempo_entries.push(unsafe { *ptr });
                        }
                    }
                    unsafe { destroy(host, reader) };
                }
            }

            if tempo_entries.len() >= 2 {
                for pair in tempo_entries.windows(2) {
                    let dt = pair[1].timePosition - pair[0].timePosition;
                    let dq = pair[1].quarterPosition - pair[0].quarterPosition;
                    if dt > 1e-6 && dq > 0.0 {
                        let bpm = (60.0 * dq / dt).clamp(20.0, 999.0);
                        tempos.push(HostTempoPoint {
                            position_quarters: pair[0].quarterPosition.max(0.0),
                            bpm,
                        });
                    }
                }
            }

            if unsafe { avail(host, host_ref, kARAContentTypeBarSignatures) } != kARAFalse {
                let reader = unsafe {
                    create(
                        host,
                        host_ref,
                        kARAContentTypeBarSignatures,
                        std::ptr::null(),
                    )
                };
                if !reader.is_null() {
                    let n = unsafe { count_fn(host, reader) };
                    let mut bar_idx = 0_i32;
                    for i in 0..n {
                        let ptr =
                            unsafe { data_fn(host, reader, i) } as *const ARAContentBarSignature;
                        if !ptr.is_null() {
                            let b = unsafe { *ptr };
                            bar_entries.push(b);
                            meters.push(HostMeterPoint {
                                bar_index: bar_idx,
                                numerator: b.numerator.max(1) as u32,
                                denominator: b.denominator.max(1) as u32,
                            });
                            bar_idx += 1;
                        }
                    }
                    unsafe { destroy(host, reader) };
                }
            }
        }

        (tempos, meters, tempo_entries, bar_entries)
    }

    pub fn read_audio_source_samples(
        &self,
        source: &AudioSourceModel,
    ) -> Option<Vec<f32>> {
        let audio_iface = unsafe { self.raw.audioAccessControllerInterface.as_ref() }?;
        let host = self.raw.audioAccessControllerHostRef;
        let create = audio_iface.createAudioReaderForSource?;
        let read_fn = audio_iface.readAudioSamples?;
        let destroy = audio_iface.destroyAudioReader?;

        let frame_count = usize::try_from(source.sample_count.max(0)).ok()?;
        let channels = usize::try_from(source.channel_count.max(1)).ok()?.min(8);
        if frame_count == 0 {
            return Some(Vec::new());
        }

        let mut use_64 = false;
        let mut reader = unsafe { create(host, source.host_ref, kARAFalse) };
        if reader.is_null() {
            use_64 = true;
            reader = unsafe { create(host, source.host_ref, kARATrue) };
        }
        if reader.is_null() {
            return None;
        }

        const CHUNK: usize = 8192;
        let mut interleaved = vec![0.0_f32; frame_count * channels];
        let mut planar_f32: Vec<Vec<f32>> = if !use_64 {
            (0..channels).map(|_| vec![0.0_f32; CHUNK]).collect()
        } else {
            Vec::new()
        };
        let mut planar_f64: Vec<Vec<f64>> = if use_64 {
            (0..channels).map(|_| vec![0.0_f64; CHUNK]).collect()
        } else {
            Vec::new()
        };

        let mut pos = 0usize;
        while pos < frame_count {
            let todo = (frame_count - pos).min(CHUNK);
            if use_64 {
                let ptrs: Vec<*mut c_void> = planar_f64
                    .iter_mut()
                    .map(|c| c.as_mut_ptr().cast())
                    .collect();
                let ok = unsafe {
                    read_fn(host, reader, pos as ARASamplePosition, todo as ARASampleCount, ptrs.as_ptr())
                };
                if ok == kARAFalse {
                    break;
                }
                for frame in 0..todo {
                    for ch in 0..channels {
                        interleaved[(pos + frame) * channels + ch] = planar_f64[ch][frame] as f32;
                    }
                }
            } else {
                let ptrs: Vec<*mut c_void> = planar_f32
                    .iter_mut()
                    .map(|c| c.as_mut_ptr().cast())
                    .collect();
                let ok = unsafe {
                    read_fn(host, reader, pos as ARASamplePosition, todo as ARASampleCount, ptrs.as_ptr())
                };
                if ok == kARAFalse {
                    break;
                }
                for frame in 0..todo {
                    for ch in 0..channels {
                        interleaved[(pos + frame) * channels + ch] = planar_f32[ch][frame];
                    }
                }
            }
            pos += todo;
        }

        unsafe { destroy(host, reader) };
        Some(interleaved)
    }

    pub fn notify_source_analysis_completed(&self, host_ref: ARAAudioSourceHostRef) {
        let Some(upd) = (unsafe { self.raw.modelUpdateControllerInterface.as_ref() }) else {
            return;
        };
        let host = self.raw.modelUpdateControllerHostRef;
        if let Some(prog) = upd.notifyAudioSourceAnalysisProgress {
            unsafe {
                prog(host, host_ref, kARAAnalysisProgressStarted, 0.0);
                prog(host, host_ref, kARAAnalysisProgressCompleted, 1.0);
            }
        }
        if let Some(changed) = upd.notifyAudioSourceContentChanged {
            unsafe {
                changed(
                    host,
                    host_ref,
                    std::ptr::null(),
                    kARAContentUpdateEverythingChanged,
                );
            }
        }
    }

    pub fn notify_region_content_changed(&self, host_ref: ARAPlaybackRegionHostRef) {
        if let Some(upd) = unsafe { self.raw.modelUpdateControllerInterface.as_ref() }
            && let Some(changed) = upd.notifyPlaybackRegionContentChanged
        {
            unsafe {
                changed(
                    self.raw.modelUpdateControllerHostRef,
                    host_ref,
                    std::ptr::null(),
                    kARAContentUpdateEverythingChanged,
                );
            }
        }
    }
}

#[derive(Clone)]
pub struct MusicalContextModel {
    pub id: usize,
    pub host_ref: ARAMusicalContextHostRef,
    pub name: String,
    pub order_index: i32,
    pub tempos: Vec<HostTempoPoint>,
    pub meters: Vec<HostMeterPoint>,
    pub tempo_entries: Vec<ARAContentTempoEntry>,
    pub bar_signatures: Vec<ARAContentBarSignature>,
}

unsafe impl Send for MusicalContextModel {}
unsafe impl Sync for MusicalContextModel {}

#[derive(Clone)]
pub struct RegionSequenceModel {
    pub id: usize,
    pub host_ref: ARARegionSequenceHostRef,
    pub name: String,
    pub order_index: i32,
    pub musical_context_id: usize,
    pub color: Option<ARAColor>,
    pub group_id: String,
}

unsafe impl Send for RegionSequenceModel {}
unsafe impl Sync for RegionSequenceModel {}

#[derive(Clone)]
pub struct AudioSourceModel {
    pub id: usize,
    pub host_ref: ARAAudioSourceHostRef,
    pub persistent_id: String,
    pub name: String,
    pub sample_count: i64,
    pub sample_rate: f64,
    pub channel_count: i32,
    pub merits_64bit: bool,
    pub samples_access_enabled: bool,
    pub deactivated_for_undo: bool,
    pub algorithm_index: i32,
    pub interleaved_samples: Arc<[f32]>,
    pub extracted_notes: Vec<ExtractedNote>,
    pub pitch_curve_cents: Vec<(f64, f64)>,
    pub detected_language: ExtractLanguage,
    pub detected_bpm: Option<f64>,
    pub beat_locations: Vec<f64>,
    pub notes_analyzed: bool,
    pub tempo_analyzed: bool,
    pub analyzing: bool,
}

unsafe impl Send for AudioSourceModel {}
unsafe impl Sync for AudioSourceModel {}

#[derive(Clone)]
pub struct AudioModificationModel {
    pub id: usize,
    pub host_ref: ARAAudioModificationHostRef,
    pub audio_source_id: usize,
    pub persistent_id: String,
    pub name: String,
    pub deactivated_for_undo: bool,
}

unsafe impl Send for AudioModificationModel {}
unsafe impl Sync for AudioModificationModel {}

#[derive(Clone)]
pub struct PlaybackRegionModel {
    #[allow(dead_code)]
    pub id: usize,
    pub host_ref: ARAPlaybackRegionHostRef,
    pub audio_modification_id: usize,
    pub region_sequence_id: usize,
    pub musical_context_id: usize,
    pub start_in_mod: f64,
    pub dur_in_mod: f64,
    pub start_in_playback: f64,
    pub dur_in_playback: f64,
    pub flags: ARAPlaybackTransformationFlags,
    pub name: String,
}

unsafe impl Send for PlaybackRegionModel {}
unsafe impl Sync for PlaybackRegionModel {}

pub enum ContentReaderData {
    Notes(Vec<ARAContentNote>),
    Tempos(Vec<ARAContentTempoEntry>),
    Bars(Vec<ARAContentBarSignature>),
    Keys(Vec<ARAContentKeySignature>, #[allow(dead_code)] Vec<CString>),
    Chords(Vec<ARAContentChord>, #[allow(dead_code)] Vec<CString>),
}

unsafe impl Send for ContentReaderData {}
unsafe impl Sync for ContentReaderData {}

impl ContentReaderData {
    pub fn count(&self) -> ARAInt32 {
        match self {
            Self::Notes(v) => v.len() as ARAInt32,
            Self::Tempos(v) => v.len() as ARAInt32,
            Self::Bars(v) => v.len() as ARAInt32,
            Self::Keys(v, _) => v.len() as ARAInt32,
            Self::Chords(v, _) => v.len() as ARAInt32,
        }
    }

    pub fn data_ptr(&self, idx: ARAInt32) -> *const c_void {
        if idx < 0 {
            return std::ptr::null();
        }
        let i = idx as usize;
        match self {
            Self::Notes(v) => v.get(i).map_or(std::ptr::null(), |x| (x as *const ARAContentNote).cast()),
            Self::Tempos(v) => v
                .get(i)
                .map_or(std::ptr::null(), |x| (x as *const ARAContentTempoEntry).cast()),
            Self::Bars(v) => v
                .get(i)
                .map_or(std::ptr::null(), |x| (x as *const ARAContentBarSignature).cast()),
            Self::Keys(v, _) => v
                .get(i)
                .map_or(std::ptr::null(), |x| (x as *const ARAContentKeySignature).cast()),
            Self::Chords(v, _) => v
                .get(i)
                .map_or(std::ptr::null(), |x| (x as *const ARAContentChord).cast()),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AraArchiveNote {
    pub onset_seconds: f64,
    pub duration_seconds: f64,
    pub midi_pitch: i32,
    pub detune_cents: i32,
    pub lyric: String,
    pub is_slur: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AraArchiveSourceData {
    pub persistent_id: String,
    pub detected_bpm: Option<f64>,
    pub notes: Vec<AraArchiveNote>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AraArchivePayload {
    pub version: u32,
    pub document_name: String,
    pub project_json: Option<String>,
    pub sources: Vec<AraArchiveSourceData>,
}

pub struct AraDocumentInner {
    pub document_name: String,
    pub next_handle_id: usize,
    pub musical_contexts: BTreeMap<usize, MusicalContextModel>,
    pub region_sequences: BTreeMap<usize, RegionSequenceModel>,
    pub audio_sources: BTreeMap<usize, AudioSourceModel>,
    pub audio_modifications: BTreeMap<usize, AudioModificationModel>,
    pub playback_regions: BTreeMap<usize, PlaybackRegionModel>,
    pub content_readers: BTreeMap<usize, ContentReaderData>,
    pub playback_renderer_regions: BTreeMap<usize, Vec<usize>>,
    pub editor_renderer_items: BTreeMap<usize, (Vec<usize>, Vec<usize>)>,
    pub selected_region_ids: Vec<usize>,
    pub force_refresh_groups: BTreeSet<String>,
    pub restoring_archive: bool,
}

pub struct AraDocumentState {
    pub host_apis: AraHostApis,
    pub session_id: u64,
    pub session: Arc<PluginSession>,
    pub bridge_server: Mutex<Option<AraBridgeServer>>,
    pub inner: Mutex<AraDocumentInner>,
}

unsafe impl Send for AraDocumentState {}
unsafe impl Sync for AraDocumentState {}

impl AraDocumentState {
    pub fn create(
        host_apis: AraHostApis,
        document_name: String,
    ) -> Arc<Self> {
        let session = PluginSession::new(HostMode::Ara2Fx);
        let session_id = register_session(&session);
        if let Ok(mut caps) = session.host.capabilities.write() {
            caps.ara_enabled = true;
            caps.host_name = "ARA2 Host".into();
        }
        let doc = Arc::new(Self {
            host_apis,
            session_id,
            session: Arc::clone(&session),
            bridge_server: Mutex::new(None),
            inner: Mutex::new(AraDocumentInner {
                document_name: document_name.clone(),
                next_handle_id: 1,
                musical_contexts: BTreeMap::new(),
                region_sequences: BTreeMap::new(),
                audio_sources: BTreeMap::new(),
                audio_modifications: BTreeMap::new(),
                playback_regions: BTreeMap::new(),
                content_readers: BTreeMap::new(),
                playback_renderer_regions: BTreeMap::new(),
                editor_renderer_items: BTreeMap::new(),
                selected_region_ids: Vec::new(),
                force_refresh_groups: BTreeSet::new(),
                restoring_archive: false,
            }),
        });

        let apis_for_bridge = host_apis;
        let bridge_doc_name = document_name.clone();
        let bridge = AraBridgeServer::start(
            document_name,
            Arc::new(move |dispatch| match dispatch {
                AraPlaybackDispatch::SetPlayback(playing) => apis_for_bridge.request_playback(playing),
                AraPlaybackDispatch::SetPlayhead(secs) => apis_for_bridge.request_playhead(secs),
                AraPlaybackDispatch::SetLoopEnabled(en) => apis_for_bridge.request_loop_enabled(en),
                AraPlaybackDispatch::SetLoopRange { start, duration } => {
                    apis_for_bridge.request_loop_range(start, duration);
                }
            }),
        );
        if let Some(b) = bridge {
            b.notify_document_attached(true, &bridge_doc_name);
            if let Ok(mut slot) = doc.bridge_server.lock() {
                *slot = Some(b);
            }
        }

        let weak_doc = Arc::downgrade(&doc);
        session.set_ara_reextract_hook(Some(Arc::new(move |target_group_id| {
            if let Some(d) = weak_doc.upgrade() {
                d.reextract_for_group(target_group_id);
            }
        })));

        doc
    }

    pub fn reextract_for_group(&self, group_id: &str) {
        let source_ids: Vec<usize> = self
            .inner
            .lock()
            .map(|mut inner| {
                inner.force_refresh_groups.insert(group_id.to_owned());
                let seq_id = inner
                    .region_sequences
                    .values()
                    .find(|s| s.group_id == group_id)
                    .map(|s| s.id);
                if let Some(sid) = seq_id {
                    inner
                        .playback_regions
                        .values()
                        .filter(|r| r.region_sequence_id == sid)
                        .filter_map(|r| {
                            inner
                                .audio_modifications
                                .get(&r.audio_modification_id)
                                .map(|m| m.audio_source_id)
                        })
                        .collect()
                } else {
                    inner.audio_sources.keys().copied().collect()
                }
            })
            .unwrap_or_default();

        for src_id in source_ids {
            self.analyze_audio_source(src_id, true, true);
        }
    }

    pub fn analyze_audio_source(&self, source_id: usize, analyze_notes: bool, analyze_tempo: bool) {
        let Some((src_snapshot, need_read)) = (match self.inner.lock() {
            Ok(mut inner) => {
                let Some(src) = inner.audio_sources.get_mut(&source_id) else {
                    return;
                };
                src.analyzing = true;
                let need_read = src.interleaved_samples.is_empty() && src.sample_count > 0;
                Some((src.clone(), need_read))
            }
            Err(_) => None,
        }) else {
            return;
        };

        let samples_vec = if need_read {
            self.host_apis
                .read_audio_source_samples(&src_snapshot)
                .unwrap_or_default()
        } else {
            src_snapshot.interleaved_samples.to_vec()
        };

        let layout = if src_snapshot.channel_count <= 1 {
            ChannelLayout::Mono
        } else {
            ChannelLayout::Stereo
        };
        let sr = (src_snapshot.sample_rate.round() as u32).clamp(8_000, 384_000);
        // Normalize multichannel > 2 down to stereo/mono for RenderedAudio analysis.
        let rendered_samples = if src_snapshot.channel_count > 2 && !samples_vec.is_empty() {
            let ch = src_snapshot.channel_count as usize;
            samples_vec
                .chunks_exact(ch)
                .flat_map(|f| [f[0], f[1]])
                .collect()
        } else {
            samples_vec.clone()
        };

        let rendered = RenderedAudio::new(sr, 0.0, layout, rendered_samples).ok();

        let (bpm, beat_locs) = if analyze_tempo {
            if let Some(ref audio) = rendered {
                let t = tempo::detect_tempo(audio, 0.0);
                (Some(t.bpm), t.beat_locations)
            } else {
                (src_snapshot.detected_bpm, src_snapshot.beat_locations.clone())
            }
        } else {
            (src_snapshot.detected_bpm, src_snapshot.beat_locations.clone())
        };

        let (notes, pitch_curve, lang) = if analyze_notes {
            if let Some(ref audio) = rendered {
                match note_extract::extract_notes_from_audio(audio, &ExtractNotesOptions::default())
                {
                    Ok(score) if !score.notes.is_empty() => (
                        score.notes,
                        score.pitch_curve_cents,
                        score.detected_language,
                    ),
                    _ => (
                        extract_notes_dsp_fallback(audio),
                        Vec::new(),
                        ExtractLanguage::Auto,
                    ),
                }
            } else {
                (Vec::new(), Vec::new(), ExtractLanguage::Auto)
            }
        } else {
            (
                src_snapshot.extracted_notes.clone(),
                src_snapshot.pitch_curve_cents.clone(),
                src_snapshot.detected_language,
            )
        };

        let (host_ref, region_hosts) = if let Ok(mut inner) = self.inner.lock() {
            let mut region_hosts = Vec::new();
            let host_ref = if let Some(src) = inner.audio_sources.get_mut(&source_id) {
                src.interleaved_samples = Arc::from(samples_vec);
                src.detected_bpm = bpm;
                src.beat_locations = beat_locs;
                src.extracted_notes = notes;
                src.pitch_curve_cents = pitch_curve;
                src.detected_language = lang;
                if analyze_notes {
                    src.notes_analyzed = true;
                }
                if analyze_tempo {
                    src.tempo_analyzed = true;
                }
                src.analyzing = false;
                Some(src.host_ref)
            } else {
                None
            };

            let mod_ids: Vec<usize> = inner
                .audio_modifications
                .values()
                .filter(|m| m.audio_source_id == source_id)
                .map(|m| m.id)
                .collect();
            let mut refresh_groups = Vec::new();
            for reg in inner.playback_regions.values() {
                if mod_ids.contains(&reg.audio_modification_id) {
                    region_hosts.push(reg.host_ref);
                    if analyze_notes
                        && let Some(seq) = inner.region_sequences.get(&reg.region_sequence_id)
                    {
                        refresh_groups.push(seq.group_id.clone());
                    }
                }
            }
            inner.force_refresh_groups.extend(refresh_groups);
            (host_ref, region_hosts)
        } else {
            (None, Vec::new())
        };

        if let Some(href) = host_ref {
            self.host_apis.notify_source_analysis_completed(href);
        }
        for rref in region_hosts {
            self.host_apis.notify_region_content_changed(rref);
        }
        self.sync_to_rynthv();
    }

    pub fn sync_live_notes_from_rynthv(&self) {
        let Some(proj) = self.session.current_project_snapshot() else {
            return;
        };
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };

        let seq_groups: Vec<(usize, String)> = inner
            .region_sequences
            .values()
            .map(|s| (s.id, s.group_id.clone()))
            .collect();
        for (seq_id, group_id) in seq_groups {
            let Some(group) = proj.group(&group_id) else {
                continue;
            };
            if group.notes.is_empty() {
                continue;
            }
            let matching_regs: Vec<(usize, f64, f64, f64)> = inner
                .playback_regions
                .values()
                .filter(|r| r.region_sequence_id == seq_id)
                .filter_map(|r| {
                    inner
                        .audio_modifications
                        .get(&r.audio_modification_id)
                        .map(|m| {
                            (
                                m.audio_source_id,
                                r.start_in_playback - r.start_in_mod,
                                r.start_in_mod,
                                r.start_in_mod + r.dur_in_mod,
                            )
                        })
                })
                .collect();
            for (src_id, shift, min_mod, max_mod) in matching_regs {
                let Some(src) = inner.audio_sources.get_mut(&src_id) else {
                    continue;
                };
                let updated: Vec<ExtractedNote> = group
                    .notes
                    .iter()
                    .filter_map(|n| {
                        let start_play = proj.time.seconds_at(n.onset);
                        let end_play = proj.time.seconds_at(n.onset + n.duration);
                        let onset_mod = start_play - shift;
                        let dur = (end_play - start_play).max(0.02);
                        (onset_mod + dur > min_mod && onset_mod < max_mod).then(|| ExtractedNote {
                            onset_seconds: onset_mod.max(0.0),
                            duration_seconds: dur,
                            midi_pitch: n.pitch,
                            detune_cents: n
                                .attributes
                                .get("detune")
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0) as i32,
                            lyric: n.lyrics.clone(),
                            is_slur: n.lyrics == "-",
                        })
                    })
                    .collect();
                if !updated.is_empty() {
                    src.extracted_notes = updated;
                    src.notes_analyzed = true;
                }
            }
        }
    }

    pub fn sync_to_rynthv(&self) {
        let existing_proj = self.session.current_project_snapshot();
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };

        let mut project = Project::default();
        project.tracks.clear();

        if let Some(primary_ctx) = inner.musical_contexts.values().next() {
            if let Ok(mut t) = self.session.host.transport.write() {
                t.ara_tempo_map = primary_ctx.tempos.clone();
                t.ara_meter_map = primary_ctx.meters.clone();
                sync_time_axis_from_host(&mut project, &t);
            }
            if let Ok(bridge) = self.bridge_server.lock()
                && let Some(b) = bridge.as_ref()
            {
                b.broadcast_time_axis(&inner.document_name, &project.time);
            }
        }

        let mut bindings = Vec::new();
        let mut regions_info = Vec::new();
        let mut synced_group_ids = Vec::new();
        let mut ara_clips = Vec::new();

        let mut seqs: Vec<&RegionSequenceModel> = inner.region_sequences.values().collect();
        seqs.sort_by_key(|s| (s.order_index, s.id));

        for (idx, seq) in seqs.iter().enumerate() {
            let mut combined_notes: Vec<ExtractedNote> = Vec::new();
            let mut combined_pitch: Vec<(f64, f64)> = Vec::new();
            let mut lang = ExtractLanguage::Auto;
            let track_muted = existing_proj
                .as_ref()
                .and_then(|p| p.tracks.iter().find(|t| t.main_ref.group_id == seq.group_id || t.groups.iter().any(|g| g.group_id == seq.group_id)))
                .and_then(|t| t.mixer.get("mute"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);

            for reg in inner
                .playback_regions
                .values()
                .filter(|r| r.region_sequence_id == seq.id)
            {
                let Some(mod_model) = inner.audio_modifications.get(&reg.audio_modification_id)
                else {
                    continue;
                };
                let Some(src) = inner.audio_sources.get(&mod_model.audio_source_id) else {
                    continue;
                };

                lang = src.detected_language;
                let shift = reg.start_in_playback - reg.start_in_mod;
                let reg_end_mod = reg.start_in_mod + reg.dur_in_mod;
                for n in &src.extracted_notes {
                    if n.onset_seconds + n.duration_seconds > reg.start_in_mod
                        && n.onset_seconds < reg_end_mod
                    {
                        let mut shifted = n.clone();
                        shifted.onset_seconds = (n.onset_seconds + shift).max(0.0);
                        combined_notes.push(shifted);
                    }
                }
                for &(t_sec, cents) in &src.pitch_curve_cents {
                    if t_sec >= reg.start_in_mod && t_sec <= reg_end_mod {
                        combined_pitch.push(((t_sec + shift).max(0.0), cents));
                    }
                }

                regions_info.push(AraRegionInfo {
                    persistent_id: mod_model.persistent_id.clone(),
                    audio_source_id: src.persistent_id.clone(),
                    group_id: seq.group_id.clone(),
                    start_seconds: reg.start_in_playback,
                    duration_seconds: reg.dur_in_playback,
                    extracted_notes: src.extracted_notes.len(),
                    analyzing: src.analyzing,
                });

                if !src.interleaved_samples.is_empty() {
                    ara_clips.push(AraRenderClip {
                        start_playback_seconds: reg.start_in_playback,
                        duration_seconds: reg.dur_in_playback,
                        start_source_seconds: reg.start_in_mod,
                        source_sample_rate: src.sample_rate.round().max(8_000.0) as u32,
                        channels: src.channel_count.max(1) as usize,
                        samples: Arc::clone(&src.interleaved_samples),
                        muted: track_muted,
                    });
                }
            }

            let score = ExtractedScore {
                notes: combined_notes,
                pitch_curve_cents: combined_pitch,
                detected_language: lang,
            };
            let color = TrackColor::PALETTE[idx % TrackColor::PALETTE.len()].1;
            let (mut track, mut group, mut gref) =
                build_extracted_vocal_track(&project.time, &score, idx, color, &seq.name);
            group.uuid = seq.group_id.clone();
            gref.group_id = seq.group_id.clone();
            if !inner.force_refresh_groups.contains(&seq.group_id)
                && let Some(prev_proj) = existing_proj.as_ref()
                && let Some(prev_group) = prev_proj.group(&seq.group_id)
                && !prev_group.notes.is_empty()
            {
                group = prev_group.clone();
                if let Some(prev_track) = prev_proj
                    .tracks
                    .iter()
                    .find(|t| t.groups.iter().any(|g| g.group_id == seq.group_id))
                {
                    track.mixer = prev_track.mixer.clone();
                    track.disp_color = prev_track.disp_color;
                    track.set_output_bus(prev_track.output_bus());
                    if let Some(prev_gref) = prev_track.groups.iter().find(|g| g.group_id == seq.group_id) {
                        gref.database = prev_gref.database.clone();
                        gref.extra = prev_gref.extra.clone();
                    }
                }
            }
            track.groups.push(gref);
            project.library.push(group);
            project.tracks.push(track);

            synced_group_ids.push(seq.group_id.clone());
            bindings.push(AraTrackBinding {
                persistent_id: format!("seq-{}", seq.id),
                track_name: seq.name.clone(),
                group_id: seq.group_id.clone(),
            });
        }

        inner.force_refresh_groups.clear();

        if project.tracks.is_empty() {
            project = Project::default();
        }

        self.session.host.audio.publish_ara_clips(ara_clips);
        if let Ok(mut ara_ui) = self.session.host.ara_ui.write() {
            let selected_region_id = inner.selected_region_ids.first().and_then(|rid| {
                inner
                    .playback_regions
                    .get(rid)
                    .and_then(|r| inner.audio_modifications.get(&r.audio_modification_id))
                    .map(|m| m.persistent_id.clone())
            });
            *ara_ui = AraUiState {
                document_name: inner.document_name.clone(),
                attached: true,
                synced_group_ids,
                selected_region_id,
                bindings,
                regions: regions_info,
            };
        }

        drop(inner);
        let ui_open = self
            .session
            .shared_app
            .try_lock()
            .is_ok_and(|g| g.app.is_some());
        if ui_open {
            self.session
                .host
                .push_ui_event(UiBridgeEvent::ApplyProject(Box::new(project)));
        } else {
            self.session.load_headless_project(project);
        }
    }
}

/// Pure-Rust monophonic F0/RMS note extractor fallback when external ONNX/a2s assets
/// are unavailable or clip is very short (ensuring deterministic ARA note extraction).
fn extract_notes_dsp_fallback(audio: &RenderedAudio) -> Vec<ExtractedNote> {
    let sr = audio.sample_rate() as f64;
    let channels = audio.layout().channels().max(1);
    let samples = audio.samples();
    let total_frames = samples.len() / channels;
    if sr < 8_000.0 || total_frames < 512 {
        return Vec::new();
    }

    let mono: Vec<f32> = samples
        .chunks_exact(channels)
        .map(|f| f.iter().sum::<f32>() / channels as f32)
        .collect();

    let win = ((sr * 0.04) as usize).max(256).min(total_frames);
    let hop = (win / 2).max(128);
    let min_lag = ((sr / 1_000.0).floor() as usize).max(8);
    let max_lag = ((sr / 65.0).ceil() as usize).min(win / 2);

    let mut frame_pitches: Vec<(f64, i32)> = Vec::new();
    let mut start = 0usize;
    while start + win <= mono.len() {
        let slice = &mono[start..start + win];
        let rms = (slice.iter().map(|s| s * s).sum::<f32>() / win as f32).sqrt();
        let t_sec = start as f64 / sr;
        if rms < 0.015 || max_lag <= min_lag {
            frame_pitches.push((t_sec, -1));
            start += hop;
            continue;
        }

        let mut best_lag = 0usize;
        let mut best_corr = 0.0_f64;
        for lag in min_lag..=max_lag {
            let mut num = 0.0_f64;
            let mut den1 = 0.0_f64;
            let mut den2 = 0.0_f64;
            for i in 0..(win - lag) {
                let a = f64::from(slice[i]);
                let b = f64::from(slice[i + lag]);
                num += a * b;
                den1 += a * a;
                den2 += b * b;
            }
            let denom = (den1 * den2).sqrt();
            if denom > 1e-9 {
                let corr = num / denom;
                if corr > best_corr {
                    best_corr = corr;
                    best_lag = lag;
                }
            }
        }

        if best_corr > 0.72 && best_lag > 0 {
            let freq = sr / best_lag as f64;
            let midi = (69.0 + 12.0 * (freq / 440.0).log2()).round() as i32;
            frame_pitches.push((t_sec, midi.clamp(24, 108)));
        } else {
            frame_pitches.push((t_sec, -1));
        }
        start += hop;
    }

    let hop_sec = hop as f64 / sr;
    let mut out = Vec::new();
    let mut cur: Option<(f64, f64, i32)> = None;
    for (t_sec, pitch) in frame_pitches {
        match (cur, pitch) {
            (None, p) if p >= 0 => cur = Some((t_sec, t_sec + hop_sec, p)),
            (Some((st, _, cp)), p) if p == cp => cur = Some((st, t_sec + hop_sec, cp)),
            (Some((st, en, cp)), p) => {
                if en - st >= 0.04 {
                    out.push(ExtractedNote {
                        onset_seconds: st,
                        duration_seconds: en - st,
                        midi_pitch: cp,
                        detune_cents: 0,
                        lyric: "la".into(),
                        is_slur: false,
                    });
                }
                cur = if p >= 0 {
                    Some((t_sec, t_sec + hop_sec, p))
                } else {
                    None
                };
            }
            _ => {}
        }
    }
    if let Some((st, en, cp)) = cur
        && en - st >= 0.04
    {
        out.push(ExtractedNote {
            onset_seconds: st,
            duration_seconds: en - st,
            midi_pitch: cp,
            detune_cents: 0,
            lyric: "la".into(),
            is_slur: false,
        });
    }
    out
}

pub fn read_ara_cstr(ptr: ARAUtf8String) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { read_cstr(ptr) }
}
