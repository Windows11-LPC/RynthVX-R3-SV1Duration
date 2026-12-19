use crate::{
    ara_model::{
        AraArchiveNote, AraArchivePayload, AraArchiveSourceData, AraDocumentState, AraHostApis,
        AudioModificationModel, AudioSourceModel, ContentReaderData, MusicalContextModel,
        PlaybackRegionModel, RegionSequenceModel, read_ara_cstr,
    },
    ids::{PLUGIN_NAME, VENDOR_NAME, VENDOR_URL, VERSION_STR},
};
use ara2_sys::*;
use rynthvx::{audio_analysis::ExtractedNote, model::Project, storage};
use std::{
    ffi::CString,
    ffi::c_void,
    sync::{Arc, OnceLock},
};

static FACTORY_ID_CSTR: &std::ffi::CStr = c"com.rynthv.ara.factory.v2";
static ARCHIVE_ID_CSTR: &std::ffi::CStr = c"com.rynthv.ara.archive.v2";
static COMPAT_ARCHIVE_ID_CSTR: &std::ffi::CStr = c"com.rynthv.ara.archive.v1";
static PLUGIN_NAME_CSTR: &std::ffi::CStr = c"RynthVX ARA";
static VENDOR_NAME_CSTR: &std::ffi::CStr = c"RynthV";
static INFO_URL_CSTR: &std::ffi::CStr = c"https://github.com/rynthv";
static VERSION_CSTR: &std::ffi::CStr = c"1.0.0";
static DEFAULT_ALGO_ID: &std::ffi::CStr = c"com.rynthv.ara.algorithm.vocal";
static DEFAULT_ALGO_NAME: &std::ffi::CStr = c"RynthV Vocal & Pitch Analysis";

struct SyncCompatIds([ARAPersistentID; 1]);
unsafe impl Sync for SyncCompatIds {}

struct SyncAlgoProps(ARAProcessingAlgorithmProperties);
unsafe impl Sync for SyncAlgoProps {}

static COMPAT_ARCHIVE_IDS: SyncCompatIds = SyncCompatIds([COMPAT_ARCHIVE_ID_CSTR.as_ptr()]);
static ANALYZEABLE_CONTENT_TYPES: [ARAContentType; 5] = [
    kARAContentTypeNotes,
    kARAContentTypeTempoEntries,
    kARAContentTypeBarSignatures,
    kARAContentTypeKeySignatures,
    kARAContentTypeSheetChords,
];

static DEFAULT_ALGO_PROPS: SyncAlgoProps = SyncAlgoProps(ARAProcessingAlgorithmProperties {
    structSize: std::mem::size_of::<ARAProcessingAlgorithmProperties>(),
    persistentID: DEFAULT_ALGO_ID.as_ptr(),
    name: DEFAULT_ALGO_NAME.as_ptr(),
});

pub struct DocumentControllerBox {
    pub state: Arc<AraDocumentState>,
    pub instance: ARADocumentControllerInstance,
}

unsafe fn doc_state_from_ref(doc_ref: ARADocumentControllerRef) -> Option<&'static Arc<AraDocumentState>> {
    if doc_ref.is_null() {
        return None;
    }
    Some(unsafe { &*doc_ref.cast::<Arc<AraDocumentState>>() })
}

unsafe extern "C" fn initialize_ara_with_config(_config: *const ARAInterfaceConfiguration) {}
unsafe extern "C" fn uninitialize_ara() {}

unsafe extern "C" fn create_document_controller_with_document(
    host_instance: *const ARADocumentControllerHostInstance,
    properties: *const ARADocumentProperties,
) -> *const ARADocumentControllerInstance {
    let Some(host_apis) = (unsafe { AraHostApis::from_raw(host_instance) }) else {
        return std::ptr::null();
    };
    let doc_name = if !properties.is_null() {
        let p = unsafe { &*properties };
        let s = read_ara_cstr(p.name);
        if s.is_empty() {
            "Untitled".into()
        } else {
            s
        }
    } else {
        "Untitled".into()
    };

    let state = AraDocumentState::create(host_apis, doc_name);
    let raw_arc = Box::into_raw(Box::new(state));
    let boxed = Box::new(ARADocumentControllerInstance {
        structSize: std::mem::size_of::<ARADocumentControllerInstance>(),
        documentControllerRef: raw_arc.cast(),
        documentControllerInterface: &DOC_CONTROLLER_INTERFACE,
    });
    Box::into_raw(boxed)
}

unsafe extern "C" fn destroy_document_controller(doc_ref: ARADocumentControllerRef) {
    if doc_ref.is_null() {
        return;
    }
    let _ = unsafe { Box::from_raw(doc_ref.cast::<Arc<AraDocumentState>>()) };
}

unsafe extern "C" fn doc_get_factory(_doc_ref: ARADocumentControllerRef) -> *const ARAFactory {
    ara_factory()
}

unsafe extern "C" fn doc_begin_editing(_doc_ref: ARADocumentControllerRef) {}

unsafe extern "C" fn doc_end_editing(doc_ref: ARADocumentControllerRef) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    doc.sync_to_rynthv();
}

unsafe extern "C" fn doc_notify_model_updates(doc_ref: ARADocumentControllerRef) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    doc.sync_to_rynthv();
}

unsafe extern "C" fn doc_begin_restoring_from_archive(
    doc_ref: ARADocumentControllerRef,
    reader_host_ref: ARAArchiveReaderHostRef,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    if let Ok(mut inner) = doc.inner.lock() {
        inner.restoring_archive = true;
    }
    let _ = reader_host_ref;
    kARATrue
}

unsafe extern "C" fn doc_end_restoring_from_archive(
    doc_ref: ARADocumentControllerRef,
    reader_host_ref: ARAArchiveReaderHostRef,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    if let Ok(mut inner) = doc.inner.lock() {
        inner.restoring_archive = false;
    }
    if !reader_host_ref.is_null() {
        let mut all_filter = ARARestoreObjectsFilter {
            structSize: std::mem::size_of::<ARARestoreObjectsFilter>(),
            documentData: kARATrue,
            audioSourceIDsCount: 0,
            audioSourceArchiveIDs: std::ptr::null(),
            audioSourceCurrentIDs: std::ptr::null(),
            audioModificationIDsCount: 0,
            audioModificationArchiveIDs: std::ptr::null(),
            audioModificationCurrentIDs: std::ptr::null(),
        };
        let _ = unsafe { doc_restore_objects_from_archive(doc_ref, reader_host_ref, &mut all_filter) };
    }
    kARATrue
}

unsafe extern "C" fn doc_store_document_to_archive(
    doc_ref: ARADocumentControllerRef,
    writer_host_ref: ARAArchiveWriterHostRef,
) -> ARABool {
    let mut filter = ARAStoreObjectsFilter {
        structSize: std::mem::size_of::<ARAStoreObjectsFilter>(),
        documentData: kARATrue,
        audioSourceRefsCount: 0,
        audioSourceRefs: std::ptr::null(),
        audioModificationRefsCount: 0,
        audioModificationRefs: std::ptr::null(),
    };
    unsafe { doc_store_objects_to_archive(doc_ref, writer_host_ref, &mut filter) }
}

unsafe extern "C" fn doc_restore_objects_from_archive(
    doc_ref: ARADocumentControllerRef,
    reader_host_ref: ARAArchiveReaderHostRef,
    filter: *const ARARestoreObjectsFilter,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    let Some(arch) = (unsafe { doc.host_apis.raw.archivingControllerInterface.as_ref() }) else {
        return kARAFalse;
    };
    let (Some(get_size), Some(read_bytes)) = (arch.getArchiveSize, arch.readBytesFromArchive) else {
        return kARAFalse;
    };
    let host = doc.host_apis.raw.archivingControllerHostRef;
    let size = unsafe { get_size(host, reader_host_ref) };
    if size == 0 || size > 64 * 1024 * 1024 {
        return kARAFalse;
    }
    let mut buf = vec![0_u8; size];
    if unsafe { read_bytes(host, reader_host_ref, 0, size, buf.as_mut_ptr()) } == kARAFalse {
        return kARAFalse;
    }
    let Ok(payload) = serde_json::from_slice::<AraArchivePayload>(&buf) else {
        return kARAFalse;
    };

    let restore_doc = filter.is_null() || unsafe { (*filter).documentData } != kARAFalse;
    if restore_doc && let Some(proj_json) = &payload.project_json {
        if let Ok(loaded) = storage::decode_rvp_bytes(proj_json.as_bytes()) {
            doc.session.load_headless_project(loaded.project);
        }
    }

    if let Ok(mut inner) = doc.inner.lock() {
        for src_data in payload.sources {
            let target_id = if !filter.is_null() {
                let f = unsafe { &*filter };
                if f.audioSourceIDsCount > 0
                    && !f.audioSourceArchiveIDs.is_null()
                    && !f.audioSourceCurrentIDs.is_null()
                {
                    let mut mapped = src_data.persistent_id.clone();
                    for i in 0..f.audioSourceIDsCount {
                        let a_id = read_ara_cstr(unsafe { *f.audioSourceArchiveIDs.add(i) });
                        if a_id == src_data.persistent_id {
                            mapped = read_ara_cstr(unsafe { *f.audioSourceCurrentIDs.add(i) });
                            break;
                        }
                    }
                    mapped
                } else {
                    src_data.persistent_id.clone()
                }
            } else {
                src_data.persistent_id.clone()
            };

            for src in inner.audio_sources.values_mut() {
                if src.persistent_id == target_id {
                    src.detected_bpm = src_data.detected_bpm;
                    src.extracted_notes = src_data
                        .notes
                        .iter()
                        .map(|n| ExtractedNote {
                            onset_seconds: n.onset_seconds,
                            duration_seconds: n.duration_seconds,
                            midi_pitch: n.midi_pitch,
                            detune_cents: n.detune_cents,
                            lyric: n.lyric.clone(),
                            is_slur: n.is_slur,
                        })
                        .collect();
                    src.notes_analyzed = !src.extracted_notes.is_empty();
                    src.tempo_analyzed = src.detected_bpm.is_some();
                }
            }
        }
    }
    doc.sync_to_rynthv();
    kARATrue
}

unsafe extern "C" fn doc_store_objects_to_archive(
    doc_ref: ARADocumentControllerRef,
    writer_host_ref: ARAArchiveWriterHostRef,
    filter: *const ARAStoreObjectsFilter,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    let Some(arch) = (unsafe { doc.host_apis.raw.archivingControllerInterface.as_ref() }) else {
        return kARAFalse;
    };
    let Some(write_bytes) = arch.writeBytesToArchive else {
        return kARAFalse;
    };

    let store_doc = filter.is_null() || unsafe { (*filter).documentData } != kARAFalse;
    doc.sync_live_notes_from_rynthv();
    let project_json = if store_doc {
        let proj = doc
            .session
            .current_project_snapshot()
            .unwrap_or_else(Project::default);
        storage::encode_rvp_bytes(&proj)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    } else {
        None
    };

    let payload = if let Ok(inner) = doc.inner.lock() {
        let allowed_sources: Option<Vec<usize>> = if !filter.is_null() {
            let f = unsafe { &*filter };
            if f.audioSourceRefsCount > 0 && !f.audioSourceRefs.is_null() {
                Some(
                    (0..f.audioSourceRefsCount)
                        .map(|i| unsafe { *f.audioSourceRefs.add(i) } as usize)
                        .collect(),
                )
            } else {
                None
            }
        } else {
            None
        };

        let sources = inner
            .audio_sources
            .values()
            .filter(|s| {
                allowed_sources
                    .as_ref()
                    .is_none_or(|list| list.contains(&s.id))
            })
            .map(|s| AraArchiveSourceData {
                persistent_id: s.persistent_id.clone(),
                detected_bpm: s.detected_bpm,
                notes: s
                    .extracted_notes
                    .iter()
                    .map(|n| AraArchiveNote {
                        onset_seconds: n.onset_seconds,
                        duration_seconds: n.duration_seconds,
                        midi_pitch: n.midi_pitch,
                        detune_cents: n.detune_cents,
                        lyric: n.lyric.clone(),
                        is_slur: n.is_slur,
                    })
                    .collect(),
            })
            .collect();

        AraArchivePayload {
            version: 1,
            document_name: inner.document_name.clone(),
            project_json,
            sources,
        }
    } else {
        return kARAFalse;
    };

    let Ok(bytes) = serde_json::to_vec(&payload) else {
        return kARAFalse;
    };
    let ok = unsafe {
        write_bytes(
            doc.host_apis.raw.archivingControllerHostRef,
            writer_host_ref,
            0,
            bytes.len(),
            bytes.as_ptr(),
        )
    };
    ok
}

unsafe extern "C" fn doc_update_document_properties(
    doc_ref: ARADocumentControllerRef,
    properties: *const ARADocumentProperties,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    if !properties.is_null()
        && let Ok(mut inner) = doc.inner.lock()
    {
        let p = unsafe { &*properties };
        let name = read_ara_cstr(p.name);
        if !name.is_empty() {
            inner.document_name = name;
        }
    }
}

unsafe extern "C" fn doc_create_musical_context(
    doc_ref: ARADocumentControllerRef,
    host_ref: ARAMusicalContextHostRef,
    properties: *const ARAMusicalContextProperties,
) -> ARAMusicalContextRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    let (name, order_index) = if !properties.is_null() {
        let p = unsafe { &*properties };
        (read_ara_cstr(p.name), p.orderIndex)
    } else {
        ("Musical Context".into(), 0)
    };
    let (tempos, meters, tempo_entries, bar_signatures) =
        doc.host_apis.read_musical_context_timeline(host_ref);

    let id = if let Ok(mut inner) = doc.inner.lock() {
        let id = inner.next_handle_id;
        inner.next_handle_id += 1;
        inner.musical_contexts.insert(
            id,
            MusicalContextModel {
                id,
                host_ref,
                name,
                order_index,
                tempos,
                meters,
                tempo_entries,
                bar_signatures,
            },
        );
        id
    } else {
        return std::ptr::null_mut();
    };
    doc.sync_to_rynthv();
    id as ARAMusicalContextRef
}

unsafe extern "C" fn doc_update_musical_context_properties(
    doc_ref: ARADocumentControllerRef,
    ctx_ref: ARAMusicalContextRef,
    properties: *const ARAMusicalContextProperties,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    if !properties.is_null()
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(m) = inner.musical_contexts.get_mut(&(ctx_ref as usize))
    {
        let p = unsafe { &*properties };
        m.name = read_ara_cstr(p.name);
        m.order_index = p.orderIndex;
    }
}

unsafe extern "C" fn doc_update_musical_context_content(
    doc_ref: ARADocumentControllerRef,
    ctx_ref: ARAMusicalContextRef,
    _range: *const ARAContentTimeRange,
    _flags: ARAContentUpdateFlags,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    let host_ref = doc
        .inner
        .lock()
        .ok()
        .and_then(|i| i.musical_contexts.get(&(ctx_ref as usize)).map(|c| c.host_ref));
    let Some(href) = host_ref else {
        return;
    };
    let (tempos, meters, tempo_entries, bar_signatures) =
        doc.host_apis.read_musical_context_timeline(href);
    if let Ok(mut inner) = doc.inner.lock()
        && let Some(c) = inner.musical_contexts.get_mut(&(ctx_ref as usize))
    {
        c.tempos = tempos;
        c.meters = meters;
        c.tempo_entries = tempo_entries;
        c.bar_signatures = bar_signatures;
    }
    doc.sync_to_rynthv();
}

unsafe extern "C" fn doc_destroy_musical_context(
    doc_ref: ARADocumentControllerRef,
    ctx_ref: ARAMusicalContextRef,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && let Ok(mut inner) = doc.inner.lock()
    {
        inner.musical_contexts.remove(&(ctx_ref as usize));
    }
}

unsafe extern "C" fn doc_create_audio_source(
    doc_ref: ARADocumentControllerRef,
    host_ref: ARAAudioSourceHostRef,
    properties: *const ARAAudioSourceProperties,
) -> ARAAudioSourceRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    let (name, pid, sample_count, sample_rate, channel_count, merits_64bit) =
        if !properties.is_null() {
            let p = unsafe { &*properties };
            (
                read_ara_cstr(p.name),
                read_ara_cstr(p.persistentID),
                p.sampleCount,
                p.sampleRate,
                p.channelCount,
                p.merits64BitSamples != kARAFalse,
            )
        } else {
            ("Audio Source".into(), "src".into(), 0, 48_000.0, 2, false)
        };

    let id = if let Ok(mut inner) = doc.inner.lock() {
        let id = inner.next_handle_id;
        inner.next_handle_id += 1;
        inner.audio_sources.insert(
            id,
            AudioSourceModel {
                id,
                host_ref,
                persistent_id: if pid.is_empty() {
                    format!("src-{id}")
                } else {
                    pid
                },
                name,
                sample_count,
                sample_rate,
                channel_count,
                merits_64bit,
                samples_access_enabled: false,
                deactivated_for_undo: false,
                algorithm_index: 0,
                interleaved_samples: Arc::from(Vec::new()),
                extracted_notes: Vec::new(),
                pitch_curve_cents: Vec::new(),
                detected_language: rynthvx::audio_analysis::ExtractLanguage::Auto,
                detected_bpm: None,
                beat_locations: Vec::new(),
                notes_analyzed: false,
                tempo_analyzed: false,
                analyzing: false,
            },
        );
        id
    } else {
        return std::ptr::null_mut();
    };
    id as ARAAudioSourceRef
}

unsafe extern "C" fn doc_update_audio_source_properties(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    properties: *const ARAAudioSourceProperties,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    if !properties.is_null()
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(src) = inner.audio_sources.get_mut(&(src_ref as usize))
    {
        let p = unsafe { &*properties };
        src.name = read_ara_cstr(p.name);
        src.sample_count = p.sampleCount;
        src.sample_rate = p.sampleRate;
        src.channel_count = p.channelCount;
        src.merits_64bit = p.merits64BitSamples != kARAFalse;
    }
}

unsafe extern "C" fn doc_update_audio_source_content(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    _range: *const ARAContentTimeRange,
    _flags: ARAContentUpdateFlags,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) } {
        doc.analyze_audio_source(src_ref as usize, true, true);
    }
}

unsafe extern "C" fn doc_enable_audio_source_samples_access(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    enable: ARABool,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    let on = enable != kARAFalse;
    if let Ok(mut inner) = doc.inner.lock()
        && let Some(src) = inner.audio_sources.get_mut(&(src_ref as usize))
    {
        src.samples_access_enabled = on;
    }
    if on {
        doc.analyze_audio_source(src_ref as usize, false, false);
    }
}

unsafe extern "C" fn doc_deactivate_audio_source_for_undo(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    deactivate: ARABool,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(src) = inner.audio_sources.get_mut(&(src_ref as usize))
    {
        src.deactivated_for_undo = deactivate != kARAFalse;
    }
}

unsafe extern "C" fn doc_destroy_audio_source(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && let Ok(mut inner) = doc.inner.lock()
    {
        inner.audio_sources.remove(&(src_ref as usize));
    }
}

unsafe extern "C" fn doc_create_audio_modification(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    host_ref: ARAAudioModificationHostRef,
    properties: *const ARAAudioModificationProperties,
) -> ARAAudioModificationRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    let (name, pid) = if !properties.is_null() {
        let p = unsafe { &*properties };
        (read_ara_cstr(p.name), read_ara_cstr(p.persistentID))
    } else {
        ("Modification".into(), String::new())
    };
    let id = if let Ok(mut inner) = doc.inner.lock() {
        let id = inner.next_handle_id;
        inner.next_handle_id += 1;
        inner.audio_modifications.insert(
            id,
            AudioModificationModel {
                id,
                host_ref,
                audio_source_id: src_ref as usize,
                persistent_id: if pid.is_empty() {
                    format!("mod-{id}")
                } else {
                    pid
                },
                name,
                deactivated_for_undo: false,
            },
        );
        id
    } else {
        return std::ptr::null_mut();
    };
    id as ARAAudioModificationRef
}

unsafe extern "C" fn doc_clone_audio_modification(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
    host_ref: ARAAudioModificationHostRef,
    properties: *const ARAAudioModificationProperties,
) -> ARAAudioModificationRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    let src_id = doc
        .inner
        .lock()
        .ok()
        .and_then(|i| i.audio_modifications.get(&(mod_ref as usize)).map(|m| m.audio_source_id))
        .unwrap_or(0);
    unsafe { doc_create_audio_modification(doc_ref, src_id as ARAAudioSourceRef, host_ref, properties) }
}

unsafe extern "C" fn doc_update_audio_modification_properties(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
    properties: *const ARAAudioModificationProperties,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && !properties.is_null()
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(m) = inner.audio_modifications.get_mut(&(mod_ref as usize))
    {
        m.name = read_ara_cstr(unsafe { (*properties).name });
    }
}

unsafe extern "C" fn doc_deactivate_audio_modification_for_undo(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
    deactivate: ARABool,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(m) = inner.audio_modifications.get_mut(&(mod_ref as usize))
    {
        m.deactivated_for_undo = deactivate != kARAFalse;
    }
}

unsafe extern "C" fn doc_destroy_audio_modification(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && let Ok(mut inner) = doc.inner.lock()
    {
        inner.audio_modifications.remove(&(mod_ref as usize));
    }
}

unsafe extern "C" fn doc_create_playback_region(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
    host_ref: ARAPlaybackRegionHostRef,
    properties: *const ARAPlaybackRegionProperties,
) -> ARAPlaybackRegionRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    if properties.is_null() {
        return std::ptr::null_mut();
    }
    let p = unsafe { &*properties };
    let id = if let Ok(mut inner) = doc.inner.lock() {
        let id = inner.next_handle_id;
        inner.next_handle_id += 1;
        inner.playback_regions.insert(
            id,
            PlaybackRegionModel {
                id,
                host_ref,
                audio_modification_id: mod_ref as usize,
                region_sequence_id: p.regionSequenceRef as usize,
                musical_context_id: p.musicalContextRef as usize,
                start_in_mod: p.startInModificationTime,
                dur_in_mod: p.durationInModificationTime,
                start_in_playback: p.startInPlaybackTime,
                dur_in_playback: p.durationInPlaybackTime,
                flags: p.transformationFlags,
                name: read_ara_cstr(p.name),
            },
        );
        id
    } else {
        return std::ptr::null_mut();
    };
    doc.sync_to_rynthv();
    id as ARAPlaybackRegionRef
}

unsafe extern "C" fn doc_update_playback_region_properties(
    doc_ref: ARADocumentControllerRef,
    reg_ref: ARAPlaybackRegionRef,
    properties: *const ARAPlaybackRegionProperties,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    if !properties.is_null()
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(r) = inner.playback_regions.get_mut(&(reg_ref as usize))
    {
        let p = unsafe { &*properties };
        r.flags = p.transformationFlags;
        r.start_in_mod = p.startInModificationTime;
        r.dur_in_mod = p.durationInModificationTime;
        r.start_in_playback = p.startInPlaybackTime;
        r.dur_in_playback = p.durationInPlaybackTime;
        r.musical_context_id = p.musicalContextRef as usize;
        r.region_sequence_id = p.regionSequenceRef as usize;
        r.name = read_ara_cstr(p.name);
    }
    doc.sync_to_rynthv();
}

unsafe extern "C" fn doc_destroy_playback_region(
    doc_ref: ARADocumentControllerRef,
    reg_ref: ARAPlaybackRegionRef,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    if let Ok(mut inner) = doc.inner.lock() {
        inner.playback_regions.remove(&(reg_ref as usize));
    }
    doc.sync_to_rynthv();
}

unsafe extern "C" fn doc_is_audio_source_content_available(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    content_type: ARAContentType,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    if let Ok(inner) = doc.inner.lock()
        && let Some(src) = inner.audio_sources.get(&(src_ref as usize))
    {
        let avail = match content_type {
            x if x == kARAContentTypeNotes => !src.extracted_notes.is_empty(),
            x if x == kARAContentTypeTempoEntries => src.detected_bpm.is_some(),
            x if x == kARAContentTypeBarSignatures => src.tempo_analyzed,
            _ => false,
        };
        return if avail { kARATrue } else { kARAFalse };
    }
    kARAFalse
}

unsafe extern "C" fn doc_is_audio_source_analysis_incomplete(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    content_type: ARAContentType,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    if let Ok(inner) = doc.inner.lock()
        && let Some(src) = inner.audio_sources.get(&(src_ref as usize))
    {
        let incomplete = match content_type {
            x if x == kARAContentTypeNotes => !src.notes_analyzed,
            x if x == kARAContentTypeTempoEntries | kARAContentTypeBarSignatures => {
                !src.tempo_analyzed
            }
            _ => false,
        };
        return if incomplete { kARATrue } else { kARAFalse };
    }
    kARAFalse
}

unsafe extern "C" fn doc_request_audio_source_analysis(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    types_count: ARASize,
    content_types: *const ARAContentType,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    let mut want_notes = false;
    let mut want_tempo = false;
    if types_count == 0 || content_types.is_null() {
        want_notes = true;
        want_tempo = true;
    } else {
        for i in 0..types_count {
            match unsafe { *content_types.add(i) } {
                x if x == kARAContentTypeNotes => want_notes = true,
                x if x == kARAContentTypeTempoEntries | kARAContentTypeBarSignatures => {
                    want_tempo = true
                }
                _ => {}
            }
        }
    }
    doc.analyze_audio_source(src_ref as usize, want_notes, want_tempo);
}

unsafe extern "C" fn doc_get_audio_source_content_grade(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    content_type: ARAContentType,
) -> ARAContentGrade {
    if unsafe { doc_is_audio_source_content_available(doc_ref, src_ref, content_type) } != kARAFalse {
        kARAContentGradeDetected
    } else {
        kARAContentGradeInitial
    }
}

unsafe extern "C" fn doc_create_audio_source_content_reader(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    content_type: ARAContentType,
    range: *const ARAContentTimeRange,
) -> ARAContentReaderRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    doc.sync_live_notes_from_rynthv();
    let range_opt = if range.is_null() {
        None
    } else {
        Some(unsafe { *range })
    };
    let Ok(mut inner) = doc.inner.lock() else {
        return std::ptr::null_mut();
    };
    let Some(src) = inner.audio_sources.get(&(src_ref as usize)).cloned() else {
        return std::ptr::null_mut();
    };

    let reader_data = build_content_reader_for_source(&src, content_type, range_opt, 0.0);
    let rid = inner.next_handle_id;
    inner.next_handle_id += 1;
    inner.content_readers.insert(rid, reader_data);
    rid as ARAContentReaderRef
}

unsafe extern "C" fn doc_is_mod_content_available(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
    content_type: ARAContentType,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    let src_id = doc
        .inner
        .lock()
        .ok()
        .and_then(|i| i.audio_modifications.get(&(mod_ref as usize)).map(|m| m.audio_source_id))
        .unwrap_or(0);
    unsafe { doc_is_audio_source_content_available(doc_ref, src_id as ARAAudioSourceRef, content_type) }
}

unsafe extern "C" fn doc_get_mod_content_grade(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
    content_type: ARAContentType,
) -> ARAContentGrade {
    if unsafe { doc_is_mod_content_available(doc_ref, mod_ref, content_type) } != kARAFalse {
        kARAContentGradeAdjusted
    } else {
        kARAContentGradeInitial
    }
}

unsafe extern "C" fn doc_create_mod_content_reader(
    doc_ref: ARADocumentControllerRef,
    mod_ref: ARAAudioModificationRef,
    content_type: ARAContentType,
    range: *const ARAContentTimeRange,
) -> ARAContentReaderRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    let src_id = doc
        .inner
        .lock()
        .ok()
        .and_then(|i| i.audio_modifications.get(&(mod_ref as usize)).map(|m| m.audio_source_id))
        .unwrap_or(0);
    unsafe {
        doc_create_audio_source_content_reader(
            doc_ref,
            src_id as ARAAudioSourceRef,
            content_type,
            range,
        )
    }
}

unsafe extern "C" fn doc_is_region_content_available(
    doc_ref: ARADocumentControllerRef,
    reg_ref: ARAPlaybackRegionRef,
    content_type: ARAContentType,
) -> ARABool {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return kARAFalse;
    };
    let mod_id = doc
        .inner
        .lock()
        .ok()
        .and_then(|i| i.playback_regions.get(&(reg_ref as usize)).map(|r| r.audio_modification_id))
        .unwrap_or(0);
    unsafe { doc_is_mod_content_available(doc_ref, mod_id as ARAAudioModificationRef, content_type) }
}

unsafe extern "C" fn doc_get_region_content_grade(
    doc_ref: ARADocumentControllerRef,
    reg_ref: ARAPlaybackRegionRef,
    content_type: ARAContentType,
) -> ARAContentGrade {
    if unsafe { doc_is_region_content_available(doc_ref, reg_ref, content_type) } != kARAFalse {
        kARAContentGradeAdjusted
    } else {
        kARAContentGradeInitial
    }
}

unsafe extern "C" fn doc_create_region_content_reader(
    doc_ref: ARADocumentControllerRef,
    reg_ref: ARAPlaybackRegionRef,
    content_type: ARAContentType,
    range: *const ARAContentTimeRange,
) -> ARAContentReaderRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    doc.sync_live_notes_from_rynthv();
    let range_opt = if range.is_null() {
        None
    } else {
        Some(unsafe { *range })
    };
    let Ok(mut inner) = doc.inner.lock() else {
        return std::ptr::null_mut();
    };
    let Some(reg) = inner.playback_regions.get(&(reg_ref as usize)).cloned() else {
        return std::ptr::null_mut();
    };
    let Some(mod_m) = inner.audio_modifications.get(&reg.audio_modification_id) else {
        return std::ptr::null_mut();
    };
    let Some(src) = inner.audio_sources.get(&mod_m.audio_source_id).cloned() else {
        return std::ptr::null_mut();
    };
    let shift = reg.start_in_playback - reg.start_in_mod;
    let reader_data = build_content_reader_for_source(&src, content_type, range_opt, shift);
    let rid = inner.next_handle_id;
    inner.next_handle_id += 1;
    inner.content_readers.insert(rid, reader_data);
    rid as ARAContentReaderRef
}

fn build_content_reader_for_source(
    src: &AudioSourceModel,
    content_type: ARAContentType,
    range: Option<ARAContentTimeRange>,
    shift_seconds: f64,
) -> ContentReaderData {
    let in_range = |t: f64, d: f64| -> bool {
        range.is_none_or(|r| t + d > r.start && t < r.start + r.duration)
    };
    match content_type {
        x if x == kARAContentTypeNotes => {
            let notes = src
                .extracted_notes
                .iter()
                .filter_map(|n| {
                    let start = (n.onset_seconds + shift_seconds).max(0.0);
                    in_range(start, n.duration_seconds).then(|| {
                        let freq = 440.0 * 2.0_f64.powf((f64::from(n.midi_pitch) - 69.0) / 12.0);
                        ARAContentNote {
                            frequency: freq as f32,
                            pitchNumber: n.midi_pitch,
                            volume: 0.85,
                            startPosition: start,
                            attackDuration: 0.015,
                            noteDuration: n.duration_seconds,
                            signalDuration: n.duration_seconds,
                        }
                    })
                })
                .collect();
            ContentReaderData::Notes(notes)
        }
        x if x == kARAContentTypeTempoEntries => {
            let bpm = src.detected_bpm.unwrap_or(120.0).clamp(20.0, 999.0);
            let mut entries = Vec::new();
            let spb = 60.0 / bpm;
            for q in 0..8 {
                let t = q as f64 * spb;
                entries.push(ARAContentTempoEntry {
                    timePosition: t,
                    quarterPosition: q as f64,
                });
            }
            ContentReaderData::Tempos(entries)
        }
        x if x == kARAContentTypeBarSignatures => ContentReaderData::Bars(vec![ARAContentBarSignature {
            numerator: 4,
            denominator: 4,
            position: 0.0,
        }]),
        x if x == kARAContentTypeKeySignatures => {
            let name = CString::new("C Major").unwrap_or_default();
            let ks = ARAContentKeySignature {
                root: 0,
                intervals: [1, 0, 1, 0, 1, 1, 0, 1, 0, 1, 0, 1],
                name: name.as_ptr(),
                position: 0.0,
            };
            ContentReaderData::Keys(vec![ks], vec![name])
        }
        x if x == kARAContentTypeSheetChords => ContentReaderData::Chords(Vec::new(), Vec::new()),
        _ => ContentReaderData::Notes(Vec::new()),
    }
}

unsafe extern "C" fn doc_get_content_reader_event_count(
    doc_ref: ARADocumentControllerRef,
    reader_ref: ARAContentReaderRef,
) -> ARAInt32 {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return 0;
    };
    doc.inner
        .lock()
        .ok()
        .and_then(|i| i.content_readers.get(&(reader_ref as usize)).map(|r| r.count()))
        .unwrap_or(0)
}

unsafe extern "C" fn doc_get_content_reader_data_for_event(
    doc_ref: ARADocumentControllerRef,
    reader_ref: ARAContentReaderRef,
    event_index: ARAInt32,
) -> *const c_void {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null();
    };
    doc.inner
        .lock()
        .ok()
        .and_then(|i| {
            i.content_readers
                .get(&(reader_ref as usize))
                .map(|r| r.data_ptr(event_index))
        })
        .unwrap_or(std::ptr::null())
}

unsafe extern "C" fn doc_destroy_content_reader(
    doc_ref: ARADocumentControllerRef,
    reader_ref: ARAContentReaderRef,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && let Ok(mut inner) = doc.inner.lock()
    {
        inner.content_readers.remove(&(reader_ref as usize));
    }
}

unsafe extern "C" fn doc_create_region_sequence(
    doc_ref: ARADocumentControllerRef,
    host_ref: ARARegionSequenceHostRef,
    properties: *const ARARegionSequenceProperties,
) -> ARARegionSequenceRef {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return std::ptr::null_mut();
    };
    let (name, order_index, ctx_id, color) = if !properties.is_null() {
        let p = unsafe { &*properties };
        let col = if p.color.is_null() {
            None
        } else {
            Some(unsafe { *p.color })
        };
        (
            read_ara_cstr(p.name),
            p.orderIndex,
            p.musicalContextRef as usize,
            col,
        )
    } else {
        ("ARA Sequence".into(), 0, 0, None)
    };

    let id = if let Ok(mut inner) = doc.inner.lock() {
        let id = inner.next_handle_id;
        inner.next_handle_id += 1;
        inner.region_sequences.insert(
            id,
            RegionSequenceModel {
                id,
                host_ref,
                name: if name.is_empty() {
                    format!("ARA Track {id}")
                } else {
                    name
                },
                order_index,
                musical_context_id: ctx_id,
                color,
                group_id: uuid::Uuid::new_v4().to_string(),
            },
        );
        id
    } else {
        return std::ptr::null_mut();
    };
    doc.sync_to_rynthv();
    id as ARARegionSequenceRef
}

unsafe extern "C" fn doc_update_region_sequence_properties(
    doc_ref: ARADocumentControllerRef,
    seq_ref: ARARegionSequenceRef,
    properties: *const ARARegionSequenceProperties,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    if !properties.is_null()
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(seq) = inner.region_sequences.get_mut(&(seq_ref as usize))
    {
        let p = unsafe { &*properties };
        seq.name = read_ara_cstr(p.name);
        seq.order_index = p.orderIndex;
        seq.musical_context_id = p.musicalContextRef as usize;
    }
    doc.sync_to_rynthv();
}

unsafe extern "C" fn doc_destroy_region_sequence(
    doc_ref: ARADocumentControllerRef,
    seq_ref: ARARegionSequenceRef,
) {
    let Some(doc) = (unsafe { doc_state_from_ref(doc_ref) }) else {
        return;
    };
    let sid = seq_ref as usize;
    if let Ok(mut inner) = doc.inner.lock() {
        inner.region_sequences.remove(&sid);
        for (_, items) in inner.editor_renderer_items.iter_mut() {
            items.1.retain(|&id| id != sid);
        }
        let surviving = &inner.playback_regions;
        let dead_regions: std::collections::HashSet<usize> = surviving
            .iter()
            .filter(|(_, region)| region.region_sequence_id == sid)
            .map(|(id, _)| *id)
            .collect();
        if !dead_regions.is_empty() {
            inner
                .selected_region_ids
                .retain(|rid| !dead_regions.contains(rid));
        }
    }
    doc.sync_to_rynthv();
}

unsafe extern "C" fn doc_get_head_and_tail_time(
    _doc_ref: ARADocumentControllerRef,
    _reg_ref: ARAPlaybackRegionRef,
    head: *mut ARATimeDuration,
    tail: *mut ARATimeDuration,
) {
    if !head.is_null() {
        unsafe { *head = 0.0 };
    }
    if !tail.is_null() {
        unsafe { *tail = 0.0 };
    }
}

unsafe extern "C" fn doc_get_algo_count(_doc_ref: ARADocumentControllerRef) -> ARAInt32 {
    1
}

unsafe extern "C" fn doc_get_algo_props(
    _doc_ref: ARADocumentControllerRef,
    index: ARAInt32,
) -> *const ARAProcessingAlgorithmProperties {
    if index == 0 {
        &DEFAULT_ALGO_PROPS.0
    } else {
        std::ptr::null()
    }
}

unsafe extern "C" fn doc_get_algo_for_source(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
) -> ARAInt32 {
    unsafe { doc_state_from_ref(doc_ref) }
        .and_then(|d| {
            d.inner
                .lock()
                .ok()
                .and_then(|i| i.audio_sources.get(&(src_ref as usize)).map(|s| s.algorithm_index))
        })
        .unwrap_or(0)
}

unsafe extern "C" fn doc_req_algo_for_source(
    doc_ref: ARADocumentControllerRef,
    src_ref: ARAAudioSourceRef,
    algo: ARAInt32,
) {
    if let Some(doc) = unsafe { doc_state_from_ref(doc_ref) }
        && let Ok(mut inner) = doc.inner.lock()
        && let Some(src) = inner.audio_sources.get_mut(&(src_ref as usize))
    {
        src.algorithm_index = algo;
    }
}

unsafe extern "C" fn doc_is_licensed(
    _doc_ref: ARADocumentControllerRef,
    _is_host_full: ARABool,
    _content_types_count: ARASize,
    _content_types: *const ARAContentType,
    _flags: ARAPlaybackTransformationFlags,
) -> ARABool {
    kARATrue
}

unsafe extern "C" fn doc_store_audio_source_chunk(
    doc_ref: ARADocumentControllerRef,
    writer: ARAArchiveWriterHostRef,
    src_ref: ARAAudioSourceRef,
    out_doc_archive_id: *mut ARAPersistentID,
    out_open_auto: *mut ARABool,
) -> ARABool {
    if !out_doc_archive_id.is_null() {
        unsafe { *out_doc_archive_id = ARCHIVE_ID_CSTR.as_ptr() };
    }
    if !out_open_auto.is_null() {
        unsafe { *out_open_auto = kARAFalse };
    }
    let refs = [src_ref];
    let mut filter = ARAStoreObjectsFilter {
        structSize: std::mem::size_of::<ARAStoreObjectsFilter>(),
        documentData: kARAFalse,
        audioSourceRefsCount: 1,
        audioSourceRefs: refs.as_ptr(),
        audioModificationRefsCount: 0,
        audioModificationRefs: std::ptr::null(),
    };
    unsafe { doc_store_objects_to_archive(doc_ref, writer, &mut filter) }
}

unsafe extern "C" fn doc_is_mod_preserving_signal(
    _doc_ref: ARADocumentControllerRef,
    _mod_ref: ARAAudioModificationRef,
) -> ARABool {
    kARATrue
}

static DOC_CONTROLLER_INTERFACE: ARADocumentControllerInterface = ARADocumentControllerInterface {
    structSize: std::mem::size_of::<ARADocumentControllerInterface>(),
    destroyDocumentController: Some(destroy_document_controller),
    getFactory: Some(doc_get_factory),
    beginEditing: Some(doc_begin_editing),
    endEditing: Some(doc_end_editing),
    notifyModelUpdates: Some(doc_notify_model_updates),
    beginRestoringDocumentFromArchive: Some(doc_begin_restoring_from_archive),
    endRestoringDocumentFromArchive: Some(doc_end_restoring_from_archive),
    storeDocumentToArchive: Some(doc_store_document_to_archive),
    updateDocumentProperties: Some(doc_update_document_properties),
    createMusicalContext: Some(doc_create_musical_context),
    updateMusicalContextProperties: Some(doc_update_musical_context_properties),
    updateMusicalContextContent: Some(doc_update_musical_context_content),
    destroyMusicalContext: Some(doc_destroy_musical_context),
    createAudioSource: Some(doc_create_audio_source),
    updateAudioSourceProperties: Some(doc_update_audio_source_properties),
    updateAudioSourceContent: Some(doc_update_audio_source_content),
    enableAudioSourceSamplesAccess: Some(doc_enable_audio_source_samples_access),
    deactivateAudioSourceForUndoHistory: Some(doc_deactivate_audio_source_for_undo),
    destroyAudioSource: Some(doc_destroy_audio_source),
    createAudioModification: Some(doc_create_audio_modification),
    cloneAudioModification: Some(doc_clone_audio_modification),
    updateAudioModificationProperties: Some(doc_update_audio_modification_properties),
    deactivateAudioModificationForUndoHistory: Some(doc_deactivate_audio_modification_for_undo),
    destroyAudioModification: Some(doc_destroy_audio_modification),
    createPlaybackRegion: Some(doc_create_playback_region),
    updatePlaybackRegionProperties: Some(doc_update_playback_region_properties),
    destroyPlaybackRegion: Some(doc_destroy_playback_region),
    isAudioSourceContentAvailable: Some(doc_is_audio_source_content_available),
    isAudioSourceContentAnalysisIncomplete: Some(doc_is_audio_source_analysis_incomplete),
    requestAudioSourceContentAnalysis: Some(doc_request_audio_source_analysis),
    getAudioSourceContentGrade: Some(doc_get_audio_source_content_grade),
    createAudioSourceContentReader: Some(doc_create_audio_source_content_reader),
    isAudioModificationContentAvailable: Some(doc_is_mod_content_available),
    getAudioModificationContentGrade: Some(doc_get_mod_content_grade),
    createAudioModificationContentReader: Some(doc_create_mod_content_reader),
    isPlaybackRegionContentAvailable: Some(doc_is_region_content_available),
    getPlaybackRegionContentGrade: Some(doc_get_region_content_grade),
    createPlaybackRegionContentReader: Some(doc_create_region_content_reader),
    getContentReaderEventCount: Some(doc_get_content_reader_event_count),
    getContentReaderDataForEvent: Some(doc_get_content_reader_data_for_event),
    destroyContentReader: Some(doc_destroy_content_reader),
    createRegionSequence: Some(doc_create_region_sequence),
    updateRegionSequenceProperties: Some(doc_update_region_sequence_properties),
    destroyRegionSequence: Some(doc_destroy_region_sequence),
    getPlaybackRegionHeadAndTailTime: Some(doc_get_head_and_tail_time),
    restoreObjectsFromArchive: Some(doc_restore_objects_from_archive),
    storeObjectsToArchive: Some(doc_store_objects_to_archive),
    getProcessingAlgorithmsCount: Some(doc_get_algo_count),
    getProcessingAlgorithmProperties: Some(doc_get_algo_props),
    getProcessingAlgorithmForAudioSource: Some(doc_get_algo_for_source),
    requestProcessingAlgorithmForAudioSource: Some(doc_req_algo_for_source),
    isLicensedForCapabilities: Some(doc_is_licensed),
    storeAudioSourceToAudioFileChunk: Some(doc_store_audio_source_chunk),
    isAudioModificationPreservingAudioSourceSignal: Some(doc_is_mod_preserving_signal),
};

static ARA_FACTORY_INSTANCE: OnceLock<ARAFactory> = OnceLock::new();

pub fn ara_factory() -> *const ARAFactory {
    let _ = (PLUGIN_NAME, VENDOR_NAME, VENDOR_URL, VERSION_STR);
    ARA_FACTORY_INSTANCE.get_or_init(|| ARAFactory {
        structSize: std::mem::size_of::<ARAFactory>(),
        lowestSupportedApiGeneration: kARAAPIGeneration_2_0_Final,
        highestSupportedApiGeneration: kARAAPIGeneration_2_3_Final,
        factoryID: FACTORY_ID_CSTR.as_ptr(),
        initializeARAWithConfiguration: Some(initialize_ara_with_config),
        uninitializeARA: Some(uninitialize_ara),
        plugInName: PLUGIN_NAME_CSTR.as_ptr(),
        manufacturerName: VENDOR_NAME_CSTR.as_ptr(),
        informationURL: INFO_URL_CSTR.as_ptr(),
        version: VERSION_CSTR.as_ptr(),
        createDocumentControllerWithDocument: Some(create_document_controller_with_document),
        documentArchiveID: ARCHIVE_ID_CSTR.as_ptr(),
        compatibleDocumentArchiveIDsCount: COMPAT_ARCHIVE_IDS.0.len(),
        compatibleDocumentArchiveIDs: COMPAT_ARCHIVE_IDS.0.as_ptr(),
        analyzeableContentTypesCount: ANALYZEABLE_CONTENT_TYPES.len(),
        analyzeableContentTypes: ANALYZEABLE_CONTENT_TYPES.as_ptr(),
        supportedPlaybackTransformationFlags: kARAPlaybackTransformationNoChanges
            | kARAPlaybackTransformationTimestretch
            | kARAPlaybackTransformationTimestretchReflectingTempo
            | kARAPlaybackTransformationContentBasedFades,
        supportsStoringAudioFileChunks: kARATrue,
    })
}
