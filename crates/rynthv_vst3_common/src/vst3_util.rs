use crate::session::PluginSession;
use rynthvx::plugin::{
    HostTransportSnapshot,
    midi::{MIDI_CONTROLLERS_PER_CHANNEL, TOTAL_MIDI_PARAMS, VirtualMidiEvent, VirtualMidiQueue},
};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::{CString, c_void},
    sync::{
        Arc, LazyLock, Mutex, Weak,
        atomic::{AtomicPtr, AtomicU64, Ordering},
    },
};
use vst3::{
    Class, ComPtr, ComRef, ComWrapper, Interface,
    Steinberg::{
        FIDString, FUnknown, TBool, TUID,
        Vst::{
            AudioBusBuffers, BusDirection, BusDirections_, Event, Event_::EventTypes_,
            IAttributeList, IAttributeListTrait, IConnectionPoint, IConnectionPointTrait,
            IEventList, IEventListTrait, IHostApplication, IHostApplicationTrait, IMessage,
            IMessageTrait, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait,
            MediaType, MediaTypes_, ParamID, ParamValue, ParameterInfo, ParameterInfo_,
            ProcessContext, ProcessContext_, ProgramListID, TChar, UnitID, UnitInfo,
            kNoParentUnitId, kNoProgramListId, kRootUnitId,
        },
        int16, int32, int64, kInvalidArgument, kResultFalse, kResultOk, kResultTrue, tresult, uint32,
    },
};

pub fn compare_cid(cid: FIDString, target: &TUID) -> bool {
    if cid.is_null() {
        return false;
    }
    let slice = unsafe { std::slice::from_raw_parts(cid.cast::<u8>(), 16) };
    let target_bytes: &[u8; 16] = unsafe { &*(target as *const TUID).cast::<[u8; 16]>() };
    slice == target_bytes
}

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
static SESSION_REGISTRY: LazyLock<Mutex<HashMap<u64, Weak<PluginSession>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn register_session(session: &Arc<PluginSession>) -> u64 {
    let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut map) = SESSION_REGISTRY.lock() {
        map.retain(|_, v| v.strong_count() > 0);
        map.insert(id, Arc::downgrade(session));
    }
    id
}

pub fn lookup_session(id: u64) -> Option<Arc<PluginSession>> {
    SESSION_REGISTRY
        .lock()
        .ok()
        .and_then(|map| map.get(&id).and_then(Weak::upgrade))
}

#[derive(Clone)]
enum AttrValue {
    Int(i64),
    Float(f64),
    Text(String),
    Binary(Vec<u8>),
}

pub struct LocalVst3Message {
    msg_id: Mutex<CString>,
    attrs: Mutex<BTreeMap<String, AttrValue>>,
    attr_ptr: AtomicPtr<IAttributeList>,
}

impl Class for LocalVst3Message {
    type Interfaces = (IMessage, IAttributeList);
}

impl LocalVst3Message {
    pub fn new(id: &str) -> ComWrapper<Self> {
        let wrapper = ComWrapper::new(Self {
            msg_id: Mutex::new(CString::new(id).unwrap_or_default()),
            attrs: Mutex::new(BTreeMap::new()),
            attr_ptr: AtomicPtr::new(std::ptr::null_mut()),
        });
        if let Some(attr_ref) = wrapper.as_com_ref::<IAttributeList>() {
            wrapper
                .attr_ptr
                .store(attr_ref.as_ptr(), Ordering::Release);
        }
        wrapper
    }
}

impl IMessageTrait for LocalVst3Message {
    unsafe fn getMessageID(&self) -> FIDString {
        self.msg_id
            .lock()
            .map_or(c"".as_ptr(), |g| g.as_ptr())
    }

    unsafe fn setMessageID(&self, id: FIDString) {
        if id.is_null() {
            return;
        }
        let s = unsafe { crate::read_cstr(id) };
        if let Ok(mut g) = self.msg_id.lock() {
            *g = CString::new(s).unwrap_or_default();
        }
    }

    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.attr_ptr.load(Ordering::Acquire)
    }
}

impl IAttributeListTrait for LocalVst3Message {
    unsafe fn setInt(&self, id: FIDString, value: int64) -> tresult {
        let key = unsafe { crate::read_cstr(id) };
        if let Ok(mut m) = self.attrs.lock() {
            m.insert(key, AttrValue::Int(value));
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getInt(&self, id: FIDString, value: *mut int64) -> tresult {
        if value.is_null() {
            return kInvalidArgument;
        }
        let key = unsafe { crate::read_cstr(id) };
        if let Ok(m) = self.attrs.lock()
            && let Some(AttrValue::Int(v)) = m.get(&key)
        {
            unsafe { *value = *v };
            return kResultOk;
        }
        kResultFalse
    }

    unsafe fn setFloat(&self, id: FIDString, value: f64) -> tresult {
        let key = unsafe { crate::read_cstr(id) };
        if let Ok(mut m) = self.attrs.lock() {
            m.insert(key, AttrValue::Float(value));
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getFloat(&self, id: FIDString, value: *mut f64) -> tresult {
        if value.is_null() {
            return kInvalidArgument;
        }
        let key = unsafe { crate::read_cstr(id) };
        if let Ok(m) = self.attrs.lock()
            && let Some(AttrValue::Float(v)) = m.get(&key)
        {
            unsafe { *value = *v };
            return kResultOk;
        }
        kResultFalse
    }

    unsafe fn setString(&self, id: FIDString, string: *const TChar) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        let key = unsafe { crate::read_cstr(id) };
        let text = unsafe { crate::read_wstring(string, 4096) };
        if let Ok(mut m) = self.attrs.lock() {
            m.insert(key, AttrValue::Text(text));
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getString(&self, id: FIDString, string: *mut TChar, size_in_bytes: uint32) -> tresult {
        if string.is_null() || size_in_bytes < 2 {
            return kInvalidArgument;
        }
        let key = unsafe { crate::read_cstr(id) };
        if let Ok(m) = self.attrs.lock()
            && let Some(AttrValue::Text(text)) = m.get(&key)
        {
            let slice =
                unsafe { std::slice::from_raw_parts_mut(string, (size_in_bytes / 2) as usize) };
            crate::copy_wstring(text, slice);
            return kResultOk;
        }
        kResultFalse
    }

    unsafe fn setBinary(&self, id: FIDString, data: *const c_void, size_in_bytes: uint32) -> tresult {
        if data.is_null() && size_in_bytes > 0 {
            return kInvalidArgument;
        }
        let key = unsafe { crate::read_cstr(id) };
        let bytes = if size_in_bytes == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size_in_bytes as usize) }
                .to_vec()
        };
        if let Ok(mut m) = self.attrs.lock() {
            m.insert(key, AttrValue::Binary(bytes));
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getBinary(
        &self,
        id: FIDString,
        data: *mut *const c_void,
        size_in_bytes: *mut uint32,
    ) -> tresult {
        if data.is_null() || size_in_bytes.is_null() {
            return kInvalidArgument;
        }
        let key = unsafe { crate::read_cstr(id) };
        if let Ok(m) = self.attrs.lock()
            && let Some(AttrValue::Binary(bytes)) = m.get(&key)
        {
            unsafe {
                *data = bytes.as_ptr().cast();
                *size_in_bytes = bytes.len() as uint32;
            }
            return kResultOk;
        }
        kResultFalse
    }
}

pub unsafe fn query_host_app(context: *mut FUnknown) -> Option<ComPtr<IHostApplication>> {
    if context.is_null() {
        return None;
    }
    let mut host_ptr = std::ptr::null_mut();
    let iid: TUID = unsafe { std::mem::transmute(<IHostApplication as Interface>::IID) };
    if unsafe { ((*(*context).vtbl).queryInterface)(context, &iid, &mut host_ptr) } == kResultOk
        && !host_ptr.is_null()
    {
        unsafe { ComPtr::from_raw(host_ptr.cast::<IHostApplication>()) }
    } else {
        None
    }
}

pub unsafe fn create_vst3_message(
    host_app: Option<&ComPtr<IHostApplication>>,
    message_id: &str,
) -> ComPtr<IMessage> {
    if let Some(app) = host_app {
        let mut msg_cid: TUID = unsafe { std::mem::transmute(<IMessage as Interface>::IID) };
        let mut msg_iid: TUID = unsafe { std::mem::transmute(<IMessage as Interface>::IID) };
        let mut obj: *mut c_void = std::ptr::null_mut();
        if unsafe { app.createInstance(&mut msg_cid, &mut msg_iid, &mut obj) }
            == kResultOk
            && !obj.is_null()
            && let Some(ptr) = unsafe { ComRef::from_raw(obj.cast::<IMessage>()) }
        {
            let owned = unsafe { ComPtr::from_raw(ptr.as_ptr()) }.unwrap_or_else(|| {
                LocalVst3Message::new(message_id)
                    .to_com_ptr::<IMessage>()
                    .expect("LocalVst3Message implements IMessage")
            });
            let c_id = CString::new(message_id).unwrap_or_default();
            unsafe { owned.setMessageID(c_id.as_ptr()) };
            return owned;
        }
    }
    LocalVst3Message::new(message_id)
        .to_com_ptr::<IMessage>()
        .expect("LocalVst3Message implements IMessage")
}

pub unsafe fn send_session_link_message(
    peer: *mut IConnectionPoint,
    host_app: Option<&ComPtr<IHostApplication>>,
    session_id: u64,
    serialized_state: Option<&[u8]>,
) {
    let Some(conn) = (unsafe { ComRef::from_raw(peer) }) else {
        return;
    };
    let msg = unsafe { create_vst3_message(host_app, "RynthVSessionLink") };
    let attrs_ptr = unsafe { msg.getAttributes() };
    if let Some(attrs) = unsafe { ComRef::from_raw(attrs_ptr) } {
        unsafe {
            attrs.setInt(c"pid".as_ptr(), i64::from(std::process::id()));
            attrs.setInt(c"sid".as_ptr(), session_id as i64);
            if let Some(bytes) = serialized_state {
                attrs.setBinary(c"state".as_ptr(), bytes.as_ptr().cast(), bytes.len() as u32);
            }
        }
    }
    unsafe {
        conn.notify(msg.as_ptr());
    }
}

pub unsafe fn handle_controller_notify(
    message: *mut IMessage,
    session_slot: &Mutex<Arc<PluginSession>>,
    handler_slot: &Mutex<Option<ComPtr<vst3::Steinberg::Vst::IComponentHandler>>>,
) -> tresult {
    let Some(msg) = (unsafe { ComRef::from_raw(message) }) else {
        return kInvalidArgument;
    };
    let msg_id_ptr = unsafe { msg.getMessageID() };
    if msg_id_ptr.is_null() {
        return kResultFalse;
    }
    let msg_id = unsafe { crate::read_cstr(msg_id_ptr) };
    if msg_id != "RynthVSessionLink" && msg_id != "RynthVStateSync" {
        return kResultFalse;
    }
    let attrs_ptr = unsafe { msg.getAttributes() };
    let Some(attrs) = (unsafe { ComRef::from_raw(attrs_ptr) }) else {
        return kResultFalse;
    };

    let mut pid = 0_i64;
    let mut sid = 0_i64;
    if msg_id == "RynthVSessionLink"
        && unsafe { attrs.getInt(c"pid".as_ptr(), &mut pid) } == kResultOk
        && pid == i64::from(std::process::id())
        && unsafe { attrs.getInt(c"sid".as_ptr(), &mut sid) } == kResultOk
        && sid > 0
        && let Some(shared) = lookup_session(sid as u64)
    {
        if let Ok(mut guard) = session_slot.lock() {
            *guard = Arc::clone(&shared);
        }
        if let Ok(h) = handler_slot.lock()
            && let Some(handler) = h.as_ref()
        {
            shared.set_component_handler(handler.as_ptr());
        }
        return kResultOk;
    }

    let mut data_ptr: *const c_void = std::ptr::null();
    let mut size: uint32 = 0;
    if unsafe { attrs.getBinary(c"state".as_ptr(), &mut data_ptr, &mut size) } == kResultOk
        && !data_ptr.is_null()
        && size > 0
    {
        let bytes = unsafe { std::slice::from_raw_parts(data_ptr.cast::<u8>(), size as usize) };
        if let Ok(sess) = session_slot.lock() {
            let _ = sess.apply_restored_state(bytes);
        }
        return kResultOk;
    }

    kResultFalse
}

pub unsafe fn extract_transport(
    context: *const ProcessContext,
    fallback_sample_rate: f64,
) -> HostTransportSnapshot {
    if context.is_null() {
        return HostTransportSnapshot {
            sample_rate: fallback_sample_rate,
            ..Default::default()
        };
    }
    let ctx = unsafe { &*context };
    let flags = ctx.state;
    let sr = if ctx.sampleRate.is_finite() && ctx.sampleRate >= 8_000.0 {
        ctx.sampleRate
    } else {
        fallback_sample_rate
    };
    let playing = (flags & ProcessContext_::StatesAndFlags_::kPlaying as u32) != 0;
    let recording = (flags & ProcessContext_::StatesAndFlags_::kRecording as u32) != 0;
    let cycle_active = (flags & ProcessContext_::StatesAndFlags_::kCycleActive as u32) != 0;
    let project_time_music =
        ((flags & ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid as u32) != 0
            && ctx.projectTimeMusic.is_finite())
        .then_some(ctx.projectTimeMusic);
    let tempo_bpm = ((flags & ProcessContext_::StatesAndFlags_::kTempoValid as u32) != 0
        && ctx.tempo.is_finite()
        && ctx.tempo > 0.0)
        .then_some(ctx.tempo);
    let has_ts = (flags & ProcessContext_::StatesAndFlags_::kTimeSigValid as u32) != 0
        && ctx.timeSigNumerator > 0
        && ctx.timeSigDenominator > 0;
    let has_cycle = (flags & ProcessContext_::StatesAndFlags_::kCycleValid as u32) != 0
        && ctx.cycleStartMusic.is_finite()
        && ctx.cycleEndMusic.is_finite();

    HostTransportSnapshot {
        playing,
        recording,
        cycle_active,
        sample_rate: sr,
        project_time_samples: ctx.projectTimeSamples,
        project_time_seconds: (ctx.projectTimeSamples as f64) / sr.max(1.0),
        project_time_music,
        tempo_bpm,
        time_sig_numerator: has_ts.then_some(ctx.timeSigNumerator),
        time_sig_denominator: has_ts.then_some(ctx.timeSigDenominator),
        cycle_start_music: has_cycle.then_some(ctx.cycleStartMusic),
        cycle_end_music: has_cycle.then_some(ctx.cycleEndMusic),
        ara_tempo_map: Vec::new(),
        ara_meter_map: Vec::new(),
    }
}

pub unsafe fn ingest_input_events(events: *mut IEventList, queue: &VirtualMidiQueue) {
    let Some(list) = (unsafe { ComRef::from_raw(events) }) else {
        return;
    };
    let count = unsafe { list.getEventCount() };
    let mut ev: Event = unsafe { std::mem::zeroed() };
    for i in 0..count {
        if unsafe { list.getEvent(i, &mut ev) } != kResultOk {
            continue;
        }
        let sample_offset = ev.sampleOffset.max(0) as u32;
        match ev.r#type as u32 {
            x if x == EventTypes_::kNoteOnEvent as u32 => {
                let on = unsafe { ev.__field0.noteOn };
                let ch = on.channel.clamp(0, 15) as u8;
                let pitch = on.pitch.clamp(0, 127) as u8;
                if on.velocity <= 0.0 {
                    queue.push_rt_event(VirtualMidiEvent::note_off(sample_offset, ch, pitch, 0.0));
                } else {
                    queue.push_rt_event(VirtualMidiEvent::note_on(
                        sample_offset,
                        ch,
                        pitch,
                        on.velocity,
                    ));
                }
            }
            x if x == EventTypes_::kNoteOffEvent as u32 => {
                let off = unsafe { ev.__field0.noteOff };
                let ch = off.channel.clamp(0, 15) as u8;
                let pitch = off.pitch.clamp(0, 127) as u8;
                queue.push_rt_event(VirtualMidiEvent::note_off(
                    sample_offset,
                    ch,
                    pitch,
                    off.velocity,
                ));
            }
            x if x == EventTypes_::kPolyPressureEvent as u32 => {
                let poly = unsafe { ev.__field0.polyPressure };
                let ch = poly.channel.clamp(0, 15) as u8;
                let pitch = poly.pitch.clamp(0, 127) as u8;
                let val = (poly.pressure.clamp(0.0, 1.0) * 127.0).round() as u8;
                queue.push_rt_event(VirtualMidiEvent {
                    sample_offset,
                    status: 0xA0 | ch,
                    data1: pitch,
                    data2: val,
                    velocity: 0.0,
                });
            }
            x if x == EventTypes_::kLegacyMIDICCOutEvent as u32 => {
                let cc = unsafe { ev.__field0.midiCCOut };
                let ch = cc.channel.clamp(0, 15) as u8;
                queue.push_rt_event(VirtualMidiEvent::cc(
                    sample_offset,
                    ch,
                    cc.controlNumber,
                    cc.value.max(0) as u8,
                ));
            }
            _ => {}
        }
    }
}

pub unsafe fn ingest_parameter_changes(
    changes: *mut IParameterChanges,
    queue: &VirtualMidiQueue,
) {
    let Some(list) = (unsafe { ComRef::from_raw(changes) }) else {
        return;
    };
    let count = unsafe { list.getParameterCount() };
    for i in 0..count {
        let q_ptr = unsafe { list.getParameterData(i) };
        let Some(q) = (unsafe { ComRef::from_raw(q_ptr) }) else {
            continue;
        };
        let param_id = unsafe { q.getParameterId() };
        if param_id as usize >= TOTAL_MIDI_PARAMS {
            continue;
        }
        let points = unsafe { q.getPointCount() };
        for p in 0..points {
            let mut offset = 0_i32;
            let mut val = 0.0_f64;
            if unsafe { q.getPoint(p, &mut offset, &mut val) } == kResultOk {
                queue.push_cc_param(param_id, val);
                let idx = param_id as usize;
                let ch = (idx / MIDI_CONTROLLERS_PER_CHANNEL) as u8;
                let ctrl = idx % MIDI_CONTROLLERS_PER_CHANNEL;
                let sample_offset = offset.max(0) as u32;
                let norm = (val as f32).clamp(0.0, 1.0);
                if ctrl < 128 {
                    queue.push_rt_event(VirtualMidiEvent::cc(
                        sample_offset,
                        ch,
                        ctrl as u8,
                        (norm * 127.0).round() as u8,
                    ));
                } else if ctrl == 128 {
                    queue.push_rt_event(VirtualMidiEvent {
                        sample_offset,
                        status: 0xD0 | ch,
                        data1: (norm * 127.0).round() as u8,
                        data2: 0,
                        velocity: 0.0,
                    });
                } else if ctrl == 129 {
                    let raw14 = (norm * 16383.0).round() as u16;
                    queue.push_rt_event(VirtualMidiEvent {
                        sample_offset,
                        status: 0xE0 | ch,
                        data1: (raw14 & 0x7f) as u8,
                        data2: ((raw14 >> 7) & 0x7f) as u8,
                        velocity: 0.0,
                    });
                }
            }
        }
    }
}

pub unsafe fn with_audio_buffers<F>(
    inputs: *mut AudioBusBuffers,
    num_inputs: int32,
    outputs: *mut AudioBusBuffers,
    num_outputs: int32,
    num_samples: usize,
    mut f: F,
) where
    F: FnMut(&[&[f32]], &mut [&mut [f32]]),
{
    let mut in_ptrs: Vec<&[f32]> = Vec::with_capacity(16);
    if !inputs.is_null() && num_inputs > 0 && num_samples > 0 {
        let buses = unsafe { std::slice::from_raw_parts(inputs, num_inputs as usize) };
        for bus in buses {
            let n_ch = bus.numChannels.max(0) as usize;
            let ptrs = unsafe { bus.__field0.channelBuffers32 };
            if ptrs.is_null() {
                continue;
            }
            for c in 0..n_ch {
                let ch_ptr = unsafe { *ptrs.add(c) };
                if !ch_ptr.is_null() {
                    in_ptrs.push(unsafe { std::slice::from_raw_parts(ch_ptr, num_samples) });
                }
            }
        }
    }

    let mut out_ptrs: Vec<&mut [f32]> = Vec::with_capacity(32);
    if !outputs.is_null() && num_outputs > 0 && num_samples > 0 {
        let buses = unsafe { std::slice::from_raw_parts_mut(outputs, num_outputs as usize) };
        for bus in buses {
            let n_ch = bus.numChannels.max(0) as usize;
            let ptrs = unsafe { bus.__field0.channelBuffers32 };
            if ptrs.is_null() {
                continue;
            }
            for c in 0..n_ch {
                let ch_ptr = unsafe { *ptrs.add(c) };
                if !ch_ptr.is_null() {
                    out_ptrs.push(unsafe { std::slice::from_raw_parts_mut(ch_ptr, num_samples) });
                }
            }
            bus.silenceFlags = 0;
        }
    }

    f(&in_ptrs, &mut out_ptrs);
}

pub unsafe fn populate_midi_param_info(param_index: int32, info: *mut ParameterInfo) -> tresult {
    if info.is_null() || param_index < 0 || (param_index as usize) >= TOTAL_MIDI_PARAMS {
        return kInvalidArgument;
    }
    let idx = param_index as usize;
    let ch = (idx / MIDI_CONTROLLERS_PER_CHANNEL) + 1;
    let cc = idx % MIDI_CONTROLLERS_PER_CHANNEL;
    let (title, short_title, default_norm, step_count) = match cc {
        128 => (
            format!("MIDI Ch {ch} Aftertouch"),
            format!("Ch{ch} AT"),
            0.0,
            127,
        ),
        129 => (
            format!("MIDI Ch {ch} Pitch Bend"),
            format!("Ch{ch} PB"),
            0.5,
            0,
        ),
        _ => (
            format!("MIDI CC {ch} {cc}"),
            format!("Ch{ch} CC{cc}"),
            0.0,
            127,
        ),
    };
    let out = unsafe { &mut *info };
    out.id = param_index as ParamID;
    crate::copy_wstring(&title, &mut out.title);
    crate::copy_wstring(&short_title, &mut out.shortTitle);
    crate::copy_wstring("", &mut out.units);
    out.stepCount = step_count;
    out.defaultNormalizedValue = default_norm;
    out.unitId = kRootUnitId;
    out.flags = ParameterInfo_::ParameterFlags_::kCanAutomate;
    kResultOk
}

pub unsafe fn get_midi_cc_assignment(
    bus_index: int32,
    channel: int16,
    midi_controller_number: i16,
    id: *mut ParamID,
) -> tresult {
    if id.is_null() {
        return kInvalidArgument;
    }
    if bus_index != 0
        || !(0..16).contains(&channel)
        || !(0..MIDI_CONTROLLERS_PER_CHANNEL as i16).contains(&midi_controller_number)
    {
        return kResultFalse;
    }
    unsafe {
        *id = (channel as u32 * MIDI_CONTROLLERS_PER_CHANNEL as u32) + midi_controller_number as u32;
    }
    kResultTrue
}

pub unsafe fn populate_root_unit_info(unit_index: int32, info: *mut UnitInfo) -> tresult {
    if info.is_null() || unit_index != 0 {
        return kInvalidArgument;
    }
    let out = unsafe { &mut *info };
    out.id = kRootUnitId;
    out.parentUnitId = kNoParentUnitId;
    crate::copy_wstring("Root", &mut out.name);
    out.programListId = kNoProgramListId;
    kResultOk
}

pub fn normalized_to_midi_string(id: ParamID, value_normalized: ParamValue) -> String {
    let norm = value_normalized.clamp(0.0, 1.0);
    if (id as usize) % MIDI_CONTROLLERS_PER_CHANNEL == 129 {
        let centered = ((norm - 0.5) * 2.0) * 8192.0;
        format!("{:.0}", centered)
    } else {
        format!("{:.0}", norm * 127.0)
    }
}

pub fn midi_string_to_normalized(id: ParamID, s: &str) -> Option<ParamValue> {
    let val: f64 = s.trim().parse().ok()?;
    if (id as usize) % MIDI_CONTROLLERS_PER_CHANNEL == 129 {
        Some(((val / 8192.0) * 0.5 + 0.5).clamp(0.0, 1.0))
    } else {
        Some((val / 127.0).clamp(0.0, 1.0))
    }
}

pub fn is_audio_media(r#type: MediaType) -> bool {
    r#type == MediaTypes_::kAudio as MediaType
}

pub fn is_event_media(r#type: MediaType) -> bool {
    r#type == MediaTypes_::kEvent as MediaType
}

pub fn is_input_dir(dir: BusDirection) -> bool {
    dir == BusDirections_::kInput as BusDirection
}

pub fn is_output_dir(dir: BusDirection) -> bool {
    dir == BusDirections_::kOutput as BusDirection
}

pub const INVALID_PROGRAM_LIST_ID: ProgramListID = kNoProgramListId;
pub const ROOT_UNIT_ID: UnitID = kRootUnitId;
pub const TRUE_BOOL: TBool = 1;
pub const FALSE_BOOL: TBool = 0;
