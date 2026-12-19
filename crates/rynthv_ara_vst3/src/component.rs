use crate::{
    ara_doc::ara_factory,
    ara_model::AraDocumentState,
    ids::CONTROLLER_CID,
};
use ara2_sys::*;
use rynthv_vst3_common::{
    copy_wstring,
    host_ext::HostExtensionHandles,
    session::PluginSession,
    stream::{read_stream_all, write_stream_all},
    vst3_util::{
        extract_transport, ingest_input_events, ingest_parameter_changes, is_audio_media,
        is_event_media, is_input_dir, is_output_dir, query_host_app, register_session,
        send_session_link_message, with_audio_buffers,
    },
};
use rynthvx::plugin::{HostMode, UiBridgeEvent};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use vst3::{
    Class, ComPtr, ComRef,
    Steinberg::{
        FUnknown, IBStream, IPluginBaseTrait, TBool, TUID,
        Vst::{
            BusDirection, BusInfo, BusInfo_, BusTypes_, IAudioProcessor, IAudioProcessorTrait,
            IComponent, IComponentTrait, IConnectionPoint, IConnectionPointTrait,
            IHostApplication, IMessage, IProcessContextRequirements,
            IProcessContextRequirements_, IProcessContextRequirementsTrait, IoMode, MediaType,
            ProcessData, ProcessSetup, RoutingInfo, SpeakerArr, SpeakerArrangement,
            SymbolicSampleSizes_,
        },
        int32, kInvalidArgument, kNotImplemented, kResultFalse, kResultOk, kResultTrue, tresult,
        uint32,
    },
};

struct ExtensionBinding {
    #[allow(dead_code)]
    id: usize,
    #[allow(dead_code)]
    doc_box: Box<Arc<AraDocumentState>>,
    instance: Box<ARAPlugInExtensionInstance>,
}

unsafe impl Send for ExtensionBinding {}
unsafe impl Sync for ExtensionBinding {}

unsafe extern "C" fn ext_set_playback_region(
    ext_ref: ARAPlugInExtensionRef,
    reg_ref: ARAPlaybackRegionRef,
) {
    if ext_ref.is_null() {
        return;
    }
    let doc = unsafe { &*ext_ref.cast::<Arc<AraDocumentState>>() };
    let reg_id = reg_ref as usize;
    if let Ok(inner) = doc.inner.lock() {
        if !inner.playback_regions.contains_key(&reg_id) {
            return;
        }
        let seq_id = inner.playback_regions[&reg_id].region_sequence_id;
        let group_id = inner
            .region_sequences
            .get(&seq_id)
            .map(|s| s.group_id.clone());
        let start = inner.playback_regions[&reg_id].start_in_playback;
        doc.session.host.push_ui_event(UiBridgeEvent::AraSelectionChanged {
            group_id,
            seek_seconds: Some(start),
        });
    }
}

unsafe extern "C" fn ext_remove_playback_region(
    _ext_ref: ARAPlugInExtensionRef,
    _reg_ref: ARAPlaybackRegionRef,
) {
}

unsafe extern "C" fn playback_add_region(
    pr_ref: ARAPlaybackRendererRef,
    reg_ref: ARAPlaybackRegionRef,
) {
    if pr_ref.is_null() {
        return;
    }
    let doc = unsafe { &*pr_ref.cast::<Arc<AraDocumentState>>() };
    if let Ok(mut inner) = doc.inner.lock() {
        let entry = inner.playback_renderer_regions.entry(1).or_default();
        let rid = reg_ref as usize;
        if !entry.contains(&rid) {
            entry.push(rid);
        }
    }
    doc.sync_to_rynthv();
}

unsafe extern "C" fn playback_remove_region(
    pr_ref: ARAPlaybackRendererRef,
    reg_ref: ARAPlaybackRegionRef,
) {
    if pr_ref.is_null() {
        return;
    }
    let doc = unsafe { &*pr_ref.cast::<Arc<AraDocumentState>>() };
    if let Ok(mut inner) = doc.inner.lock() {
        for list in inner.playback_renderer_regions.values_mut() {
            list.retain(|&id| id != reg_ref as usize);
        }
    }
    doc.sync_to_rynthv();
}

unsafe extern "C" fn editor_add_region(
    er_ref: ARAEditorRendererRef,
    reg_ref: ARAPlaybackRegionRef,
) {
    if er_ref.is_null() {
        return;
    }
    let doc = unsafe { &*er_ref.cast::<Arc<AraDocumentState>>() };
    if let Ok(mut inner) = doc.inner.lock() {
        let entry = inner.editor_renderer_items.entry(1).or_default();
        let rid = reg_ref as usize;
        if !entry.0.contains(&rid) {
            entry.0.push(rid);
        }
    }
}

unsafe extern "C" fn editor_remove_region(
    er_ref: ARAEditorRendererRef,
    reg_ref: ARAPlaybackRegionRef,
) {
    if er_ref.is_null() {
        return;
    }
    let doc = unsafe { &*er_ref.cast::<Arc<AraDocumentState>>() };
    if let Ok(mut inner) = doc.inner.lock()
        && let Some(entry) = inner.editor_renderer_items.get_mut(&1)
    {
        entry.0.retain(|&id| id != reg_ref as usize);
    }
}

unsafe extern "C" fn editor_add_seq(er_ref: ARAEditorRendererRef, seq_ref: ARARegionSequenceRef) {
    if er_ref.is_null() {
        return;
    }
    let doc = unsafe { &*er_ref.cast::<Arc<AraDocumentState>>() };
    if let Ok(mut inner) = doc.inner.lock() {
        let entry = inner.editor_renderer_items.entry(1).or_default();
        let sid = seq_ref as usize;
        if !entry.1.contains(&sid) {
            entry.1.push(sid);
        }
    }
}

unsafe extern "C" fn editor_remove_seq(
    er_ref: ARAEditorRendererRef,
    seq_ref: ARARegionSequenceRef,
) {
    if er_ref.is_null() {
        return;
    }
    let doc = unsafe { &*er_ref.cast::<Arc<AraDocumentState>>() };
    if let Ok(mut inner) = doc.inner.lock()
        && let Some(entry) = inner.editor_renderer_items.get_mut(&1)
    {
        entry.1.retain(|&id| id != seq_ref as usize);
    }
}

unsafe extern "C" fn view_notify_selection(
    view_ref: ARAEditorViewRef,
    selection: *const ARAViewSelection,
) {
    if view_ref.is_null() || selection.is_null() {
        return;
    }
    let doc = unsafe { &*view_ref.cast::<Arc<AraDocumentState>>() };
    let sel = unsafe { &*selection };
    let mut group_id = None;
    let seek_seconds = if !sel.timeRange.is_null() {
        Some(unsafe { (*sel.timeRange).start })
    } else {
        None
    };

    if let Ok(mut inner) = doc.inner.lock() {
        inner.selected_region_ids.clear();
        if sel.playbackRegionRefsCount > 0 && !sel.playbackRegionRefs.is_null() {
            for i in 0..sel.playbackRegionRefsCount {
                let rid = unsafe { *sel.playbackRegionRefs.add(i) } as usize;
                inner.selected_region_ids.push(rid);
                if group_id.is_none()
                    && let Some(r) = inner.playback_regions.get(&rid)
                    && let Some(s) = inner.region_sequences.get(&r.region_sequence_id)
                {
                    group_id = Some(s.group_id.clone());
                }
            }
        }
        if group_id.is_none() && sel.regionSequenceRefsCount > 0 && !sel.regionSequenceRefs.is_null()
        {
            let sid = unsafe { *sel.regionSequenceRefs.add(0) } as usize;
            if let Some(s) = inner.region_sequences.get(&sid) {
                group_id = Some(s.group_id.clone());
            }
        }
    }

    doc.session.host.push_ui_event(UiBridgeEvent::AraSelectionChanged {
        group_id,
        seek_seconds,
    });
}

unsafe extern "C" fn view_notify_hide_sequences(
    _view_ref: ARAEditorViewRef,
    _count: ARASize,
    _seqs: *const ARARegionSequenceRef,
) {
}

static PLUGIN_EXT_IFACE: ARAPlugInExtensionInterface = ARAPlugInExtensionInterface {
    structSize: std::mem::size_of::<ARAPlugInExtensionInterface>(),
    setPlaybackRegion: Some(ext_set_playback_region),
    removePlaybackRegion: Some(ext_remove_playback_region),
};

static PLAYBACK_RENDERER_IFACE: ARAPlaybackRendererInterface = ARAPlaybackRendererInterface {
    structSize: std::mem::size_of::<ARAPlaybackRendererInterface>(),
    addPlaybackRegion: Some(playback_add_region),
    removePlaybackRegion: Some(playback_remove_region),
};

static EDITOR_RENDERER_IFACE: ARAEditorRendererInterface = ARAEditorRendererInterface {
    structSize: std::mem::size_of::<ARAEditorRendererInterface>(),
    addPlaybackRegion: Some(editor_add_region),
    removePlaybackRegion: Some(editor_remove_region),
    addRegionSequence: Some(editor_add_seq),
    removeRegionSequence: Some(editor_remove_seq),
};

static EDITOR_VIEW_IFACE: ARAEditorViewInterface = ARAEditorViewInterface {
    structSize: std::mem::size_of::<ARAEditorViewInterface>(),
    notifySelection: Some(view_notify_selection),
    notifyHideRegionSequences: Some(view_notify_hide_sequences),
};

pub struct RynthAraProcessor {
    session_id: Mutex<u64>,
    session: Mutex<Arc<PluginSession>>,
    sample_rate: Mutex<f64>,
    host_app: Mutex<Option<ComPtr<IHostApplication>>>,
    connected_peer: Mutex<Option<ComPtr<IConnectionPoint>>>,
    binding: Mutex<Option<ExtensionBinding>>,
    audio_in_active: AtomicBool,
    audio_out_active: AtomicBool,
    event_in_active: AtomicBool,
}

impl Class for RynthAraProcessor {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IProcessContextRequirements,
        IConnectionPoint,
        IPlugInEntryPoint,
        IPlugInEntryPoint2,
    );
}

impl RynthAraProcessor {
    pub fn new() -> Self {
        let session = PluginSession::new(HostMode::Ara2Fx);
        let session_id = register_session(&session);
        Self {
            session_id: Mutex::new(session_id),
            session: Mutex::new(session),
            sample_rate: Mutex::new(48_000.0),
            host_app: Mutex::new(None),
            connected_peer: Mutex::new(None),
            binding: Mutex::new(None),
            audio_in_active: AtomicBool::new(true),
            audio_out_active: AtomicBool::new(true),
            event_in_active: AtomicBool::new(true),
        }
    }

    fn current_session(&self) -> Arc<PluginSession> {
        self.session.lock().expect("session lock").clone()
    }
}

impl Drop for RynthAraProcessor {
    fn drop(&mut self) {
        if let Ok(mut b) = self.binding.lock()
            && let Some(ext) = b.take()
        {
            let _ = ext.id;
        }
    }
}

impl IPluginBaseTrait for RynthAraProcessor {
    unsafe fn initialize(&self, context: *mut FUnknown) -> tresult {
        let ext = unsafe { HostExtensionHandles::probe(context) };
        let sess = self.current_session();
        if let Ok(mut slot) = sess.host_ext.lock() {
            *slot = ext.clone();
        }
        if let Ok(mut caps) = sess.host.capabilities.write() {
            *caps = ext.capabilities;
            caps.ara_enabled = true;
        }
        if let Some(ha) = unsafe { query_host_app(context) }
            && let Ok(mut slot) = self.host_app.lock()
        {
            *slot = Some(ha);
        }
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        if let Ok(mut b) = self.binding.lock() {
            b.take();
        }
        if let Ok(mut p) = self.connected_peer.lock() {
            p.take();
        }
        if let Ok(mut ha) = self.host_app.lock() {
            ha.take();
        }
        kResultOk
    }
}

impl IComponentTrait for RynthAraProcessor {
    unsafe fn getControllerClassId(&self, class_id: *mut TUID) -> tresult {
        if class_id.is_null() {
            return kInvalidArgument;
        }
        unsafe { *class_id = CONTROLLER_CID };
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, r#type: MediaType, dir: BusDirection) -> int32 {
        if is_audio_media(r#type) && (is_input_dir(dir) || is_output_dir(dir)) {
            1
        } else if is_event_media(r#type) && is_input_dir(dir) {
            1
        } else {
            0
        }
    }

    unsafe fn getBusInfo(
        &self,
        r#type: MediaType,
        dir: BusDirection,
        index: int32,
        bus: *mut BusInfo,
    ) -> tresult {
        if bus.is_null() || index != 0 {
            return kInvalidArgument;
        }
        let out = unsafe { &mut *bus };
        if is_audio_media(r#type) && is_input_dir(dir) {
            out.mediaType = r#type;
            out.direction = dir;
            out.channelCount = 2;
            copy_wstring("Audio In", &mut out.name);
            out.busType = BusTypes_::kMain;
            out.flags = BusInfo_::BusFlags_::kDefaultActive as uint32;
            kResultOk
        } else if is_audio_media(r#type) && is_output_dir(dir) {
            out.mediaType = r#type;
            out.direction = dir;
            out.channelCount = 2;
            copy_wstring("Audio Out", &mut out.name);
            out.busType = BusTypes_::kMain;
            out.flags = BusInfo_::BusFlags_::kDefaultActive as uint32;
            kResultOk
        } else if is_event_media(r#type) && is_input_dir(dir) {
            out.mediaType = r#type;
            out.direction = dir;
            out.channelCount = 16;
            copy_wstring("MIDI In", &mut out.name);
            out.busType = BusTypes_::kMain;
            out.flags = BusInfo_::BusFlags_::kDefaultActive as uint32;
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn getRoutingInfo(
        &self,
        _in_info: *mut RoutingInfo,
        _out_info: *mut RoutingInfo,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        r#type: MediaType,
        dir: BusDirection,
        index: int32,
        state: TBool,
    ) -> tresult {
        if index != 0 {
            return kInvalidArgument;
        }
        let on = state != 0;
        if is_audio_media(r#type) && is_input_dir(dir) {
            self.audio_in_active.store(on, Ordering::Release);
            kResultOk
        } else if is_audio_media(r#type) && is_output_dir(dir) {
            self.audio_out_active.store(on, Ordering::Release);
            kResultOk
        } else if is_event_media(r#type) && is_input_dir(dir) {
            self.event_in_active.store(on, Ordering::Release);
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if state == 0 {
            self.current_session().host.audio.drain_retired();
        }
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        if state.is_null() {
            return kInvalidArgument;
        }
        let bytes = unsafe { read_stream_all(state) };
        if self.current_session().apply_restored_state(&bytes).is_err() {
            return kResultFalse;
        }
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let Ok(bytes) = self.current_session().serialize_state() else {
            return kResultFalse;
        };
        if unsafe { write_stream_all(state, &bytes) } {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

impl IAudioProcessorTrait for RynthAraProcessor {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        num_ins: int32,
        outputs: *mut SpeakerArrangement,
        num_outs: int32,
    ) -> tresult {
        if num_ins != 1 || num_outs != 1 || inputs.is_null() || outputs.is_null() {
            return kResultFalse;
        }
        if unsafe { *inputs == SpeakerArr::kStereo && *outputs == SpeakerArr::kStereo } {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(
        &self,
        _dir: BusDirection,
        index: int32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if arr.is_null() || index != 0 {
            return kInvalidArgument;
        }
        unsafe { *arr = SpeakerArr::kStereo };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, symbolic_sample_size: int32) -> tresult {
        if symbolic_sample_size == SymbolicSampleSizes_::kSample32 {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> uint32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if setup.is_null() {
            return kInvalidArgument;
        }
        let s = unsafe { *setup };
        if s.symbolicSampleSize != SymbolicSampleSizes_::kSample32 {
            return kResultFalse;
        }
        if let Ok(mut sr) = self.sample_rate.lock() {
            *sr = s.sampleRate.max(8_000.0);
        }
        self.current_session()
            .host
            .audio
            .prepare(s.sampleRate, s.maxSamplesPerBlock.max(1) as usize);
        kResultOk
    }

    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        if data.is_null() {
            return kInvalidArgument;
        }
        let d = unsafe { &*data };
        if d.symbolicSampleSize != SymbolicSampleSizes_::kSample32 {
            return kResultFalse;
        }
        let sess = self.current_session();
        let num_samples = d.numSamples.max(0) as usize;
        let fallback_sr = self.sample_rate.try_lock().map_or(48_000.0, |g| *g);
        let transport = unsafe { extract_transport(d.processContext, fallback_sr) };
        sess.host.note_transport_from_audio(&transport);
        if let Ok(mut t_slot) = sess.host.transport.try_write() {
            t_slot.update_context_fields(&transport);
        }
        if !d.inputEvents.is_null() && self.event_in_active.load(Ordering::Acquire) {
            unsafe { ingest_input_events(d.inputEvents, &sess.host.midi) };
        }
        if !d.inputParameterChanges.is_null() {
            unsafe { ingest_parameter_changes(d.inputParameterChanges, &sess.host.midi) };
        }

        unsafe {
            with_audio_buffers(
                d.inputs,
                d.numInputs,
                d.outputs,
                d.numOutputs,
                num_samples,
                |in_ch, out_ch| {
                    sess.host.audio.render_block(
                        num_samples,
                        &transport,
                        &sess.host.midi,
                        in_ch,
                        out_ch,
                    );
                },
            );
        }
        sess.host.audio.drain_retired();
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}

impl IProcessContextRequirementsTrait for RynthAraProcessor {
    unsafe fn getProcessContextRequirements(&self) -> uint32 {
        (IProcessContextRequirements_::Flags_::kNeedSystemTime
            | IProcessContextRequirements_::Flags_::kNeedContinousTimeSamples
            | IProcessContextRequirements_::Flags_::kNeedProjectTimeMusic
            | IProcessContextRequirements_::Flags_::kNeedBarPositionMusic
            | IProcessContextRequirements_::Flags_::kNeedCycleMusic
            | IProcessContextRequirements_::Flags_::kNeedTempo
            | IProcessContextRequirements_::Flags_::kNeedTimeSignature
            | IProcessContextRequirements_::Flags_::kNeedTransportState) as uint32
    }
}

impl IConnectionPointTrait for RynthAraProcessor {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        if other.is_null() {
            return kInvalidArgument;
        }
        if let Ok(mut p) = self.connected_peer.lock() {
            *p = unsafe { ComRef::from_raw(other) }.map(|r| r.to_com_ptr());
        }
        let ha = self.host_app.lock().ok().and_then(|g| g.clone());
        let sid = self.session_id.lock().map_or(0, |s| *s);
        unsafe {
            send_session_link_message(other, ha.as_ref(), sid, None);
        }
        kResultOk
    }

    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        if let Ok(mut p) = self.connected_peer.lock() {
            p.take();
        }
        kResultOk
    }

    unsafe fn notify(&self, _message: *mut IMessage) -> tresult {
        kResultOk
    }
}

impl IPlugInEntryPointTrait for RynthAraProcessor {
    unsafe fn getFactory(&self) -> *const ARAFactory {
        ara_factory()
    }

    unsafe fn bindToDocumentController(
        &self,
        document_controller_ref: ARADocumentControllerRef,
    ) -> *const ARAPlugInExtensionInstance {
        unsafe {
            self.bindToDocumentControllerWithRoles(
                document_controller_ref,
                kARAPlaybackRendererRole | kARAEditorRendererRole | kARAEditorViewRole,
                kARAPlaybackRendererRole | kARAEditorRendererRole | kARAEditorViewRole,
            )
        }
    }
}

impl IPlugInEntryPoint2Trait for RynthAraProcessor {
    unsafe fn getFactory(&self) -> *const ARAFactory {
        ara_factory()
    }

    unsafe fn bindToDocumentControllerWithRoles(
        &self,
        document_controller_ref: ARADocumentControllerRef,
        _known_roles: ARAPlugInInstanceRoleFlags,
        assigned_roles: ARAPlugInInstanceRoleFlags,
    ) -> *const ARAPlugInExtensionInstance {
        if document_controller_ref.is_null() {
            return std::ptr::null();
        }
        let doc = Arc::clone(unsafe { &*document_controller_ref.cast::<Arc<AraDocumentState>>() });
        if let Ok(mut s) = self.session.lock() {
            *s = Arc::clone(&doc.session);
        }
        if let Ok(mut sid) = self.session_id.lock() {
            *sid = doc.session_id;
        }
        if let Ok(Some(peer)) = self.connected_peer.lock().map(|g| g.clone()) {
            let ha = self.host_app.lock().ok().and_then(|g| g.clone());
            unsafe {
                send_session_link_message(peer.as_ptr(), ha.as_ref(), doc.session_id, None);
            }
        }

        let has_pb = (assigned_roles & kARAPlaybackRendererRole) != 0;
        let has_ed = (assigned_roles & kARAEditorRendererRole) != 0;
        let has_view = (assigned_roles & kARAEditorViewRole) != 0;
        let doc_box = Box::new(doc);
        let ptr_to_doc: *const Arc<AraDocumentState> = &*doc_box;
        let instance = Box::new(ARAPlugInExtensionInstance {
            structSize: std::mem::size_of::<ARAPlugInExtensionInstance>(),
            plugInExtensionRef: ptr_to_doc as ARAPlugInExtensionRef,
            plugInExtensionInterface: &PLUGIN_EXT_IFACE,
            playbackRendererRef: if has_pb {
                ptr_to_doc as ARAPlaybackRendererRef
            } else {
                std::ptr::null_mut()
            },
            playbackRendererInterface: if has_pb {
                &PLAYBACK_RENDERER_IFACE
            } else {
                std::ptr::null()
            },
            editorRendererRef: if has_ed {
                ptr_to_doc as ARAEditorRendererRef
            } else {
                std::ptr::null_mut()
            },
            editorRendererInterface: if has_ed {
                &EDITOR_RENDERER_IFACE
            } else {
                std::ptr::null()
            },
            editorViewRef: if has_view {
                ptr_to_doc as ARAEditorViewRef
            } else {
                std::ptr::null_mut()
            },
            editorViewInterface: if has_view {
                &EDITOR_VIEW_IFACE
            } else {
                std::ptr::null()
            },
        });
        let binding = ExtensionBinding {
            id: 1,
            doc_box,
            instance,
        };

        let ret_ptr: *const ARAPlugInExtensionInstance = &*binding.instance;
        if let Ok(mut slot) = self.binding.lock() {
            *slot = Some(binding);
        }
        ret_ptr
    }
}
