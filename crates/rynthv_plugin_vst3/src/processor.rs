use crate::ids::CONTROLLER_CID;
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
use rynthvx::plugin::{HostMode, MAX_PLUGIN_STEREO_BUSES};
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

pub struct RynthPluginProcessor {
    session_id: u64,
    session: Arc<PluginSession>,
    sample_rate: Mutex<f64>,
    host_app: Mutex<Option<ComPtr<IHostApplication>>>,
    connected_peer: Mutex<Option<ComPtr<IConnectionPoint>>>,
    active_output_buses: [AtomicBool; MAX_PLUGIN_STEREO_BUSES],
    event_bus_active: AtomicBool,
}

impl Class for RynthPluginProcessor {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IProcessContextRequirements,
        IConnectionPoint,
    );
}

impl RynthPluginProcessor {
    pub fn new() -> Self {
        let session = PluginSession::new(HostMode::Vst3Instrument);
        let session_id = register_session(&session);
        Self {
            session_id,
            session,
            sample_rate: Mutex::new(48_000.0),
            host_app: Mutex::new(None),
            connected_peer: Mutex::new(None),
            active_output_buses: std::array::from_fn(|i| AtomicBool::new(i == 0)),
            event_bus_active: AtomicBool::new(true),
        }
    }
}

impl IPluginBaseTrait for RynthPluginProcessor {
    unsafe fn initialize(&self, context: *mut FUnknown) -> tresult {
        let ext = unsafe { HostExtensionHandles::probe(context) };
        if let Ok(mut slot) = self.session.host_ext.lock() {
            *slot = ext.clone();
        }
        if let Ok(mut caps) = self.session.host.capabilities.write() {
            *caps = ext.capabilities;
        }
        if let Some(ha) = unsafe { query_host_app(context) }
            && let Ok(mut slot) = self.host_app.lock()
        {
            *slot = Some(ha);
        }
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        if let Ok(mut peer) = self.connected_peer.lock() {
            peer.take();
        }
        if let Ok(mut ha) = self.host_app.lock() {
            ha.take();
        }
        kResultOk
    }
}

impl IComponentTrait for RynthPluginProcessor {
    unsafe fn getControllerClassId(&self, class_id: *mut TUID) -> tresult {
        if class_id.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            *class_id = CONTROLLER_CID;
        }
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, r#type: MediaType, dir: BusDirection) -> int32 {
        if is_audio_media(r#type) && is_output_dir(dir) {
            MAX_PLUGIN_STEREO_BUSES as int32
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
        if bus.is_null() || index < 0 {
            return kInvalidArgument;
        }
        let idx = index as usize;
        let out = unsafe { &mut *bus };
        if is_audio_media(r#type) && is_output_dir(dir) && idx < MAX_PLUGIN_STEREO_BUSES {
            let name = if idx == 0 {
                "Master".to_string()
            } else {
                format!("Output {}", idx + 1)
            };
            out.mediaType = r#type;
            out.direction = dir;
            out.channelCount = 2;
            copy_wstring(&name, &mut out.name);
            out.busType = if idx == 0 {
                BusTypes_::kMain
            } else {
                BusTypes_::kAux
            };
            out.flags = if idx == 0 {
                BusInfo_::BusFlags_::kDefaultActive as uint32
            } else {
                0
            };
            kResultOk
        } else if is_event_media(r#type) && is_input_dir(dir) && idx == 0 {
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
        if is_audio_media(r#type)
            && is_output_dir(dir)
            && (0..MAX_PLUGIN_STEREO_BUSES as i32).contains(&index)
        {
            self.active_output_buses[index as usize].store(state != 0, Ordering::Release);
            kResultOk
        } else if is_event_media(r#type) && is_input_dir(dir) && index == 0 {
            self.event_bus_active.store(state != 0, Ordering::Release);
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if state == 0 {
            self.session.host.audio.drain_retired();
        }
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        if state.is_null() {
            return kInvalidArgument;
        }
        let bytes = unsafe { read_stream_all(state) };
        if self.session.apply_restored_state(&bytes).is_err() {
            return kResultFalse;
        }
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let Ok(bytes) = self.session.serialize_state() else {
            return kResultFalse;
        };
        if unsafe { write_stream_all(state, &bytes) } {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

impl IAudioProcessorTrait for RynthPluginProcessor {
    unsafe fn setBusArrangements(
        &self,
        _inputs: *mut SpeakerArrangement,
        num_ins: int32,
        outputs: *mut SpeakerArrangement,
        num_outs: int32,
    ) -> tresult {
        if num_ins != 0 {
            return kResultFalse;
        }
        if num_outs < 1 || num_outs > MAX_PLUGIN_STEREO_BUSES as int32 || outputs.is_null() {
            return kResultFalse;
        }
        let slice = unsafe { std::slice::from_raw_parts(outputs, num_outs as usize) };
        if slice.iter().all(|&arr| arr == SpeakerArr::kStereo) {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(
        &self,
        dir: BusDirection,
        index: int32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if arr.is_null() {
            return kInvalidArgument;
        }
        if is_output_dir(dir) && (0..MAX_PLUGIN_STEREO_BUSES as i32).contains(&index) {
            unsafe { *arr = SpeakerArr::kStereo };
            kResultOk
        } else {
            kInvalidArgument
        }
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
        self.session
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
        let num_samples = d.numSamples.max(0) as usize;
        let fallback_sr = self.sample_rate.try_lock().map_or(48_000.0, |g| *g);
        let transport = unsafe { extract_transport(d.processContext, fallback_sr) };
        self.session.host.note_transport_from_audio(&transport);
        if let Ok(mut t_slot) = self.session.host.transport.try_write() {
            t_slot.update_context_fields(&transport);
        }
        if !d.inputEvents.is_null() && self.event_bus_active.load(Ordering::Acquire) {
            unsafe { ingest_input_events(d.inputEvents, &self.session.host.midi) };
        }
        if !d.inputParameterChanges.is_null() {
            unsafe { ingest_parameter_changes(d.inputParameterChanges, &self.session.host.midi) };
        }

        unsafe {
            with_audio_buffers(
                d.inputs,
                d.numInputs,
                d.outputs,
                d.numOutputs,
                num_samples,
                |in_ch, out_ch| {
                    self.session.host.audio.render_block(
                        num_samples,
                        &transport,
                        &self.session.host.midi,
                        in_ch,
                        out_ch,
                    );
                },
            );
        }
        self.session.host.audio.drain_retired();
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}

impl IProcessContextRequirementsTrait for RynthPluginProcessor {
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

impl IConnectionPointTrait for RynthPluginProcessor {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        if other.is_null() {
            return kInvalidArgument;
        }
        let ptr = unsafe { ComRef::from_raw(other) }.map(|r| r.to_com_ptr());
        if let Ok(mut slot) = self.connected_peer.lock() {
            *slot = ptr;
        }
        let ha = self.host_app.lock().ok().and_then(|g| g.clone());
        unsafe {
            send_session_link_message(other, ha.as_ref(), self.session_id, None);
        }
        kResultOk
    }

    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        if let Ok(mut slot) = self.connected_peer.lock() {
            slot.take();
        }
        kResultOk
    }

    unsafe fn notify(&self, _message: *mut IMessage) -> tresult {
        kResultOk
    }
}
