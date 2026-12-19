#![allow(non_snake_case)]

use ara2_sys::*;
use rynthv_plugin_test::locate_plugin_binary;
use rynthv_vst3_common::{
    bridge::AraBridgeClient,
    copy_wstring, read_cstr, vst3_util::LocalVst3Message,
};
use rynthvx::{
    model::Project,
    plugin::{AraBridgeUiStatus, HostMode, PluginHostBridge, PluginSavedState, midi::TOTAL_MIDI_PARAMS},
    storage,
};
use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use vst3::{
    Class, ComPtr, ComWrapper, Interface,
    Steinberg::{
        FIDString, FUnknown, IBStream, IBStreamTrait, IBStream_::IStreamSeekMode_,
        IPlugViewContentScaleSupport, IPlugViewContentScaleSupportTrait, IPlugViewTrait,
        IPluginBaseTrait, IPluginCompatibility, IPluginCompatibilityTrait, IPluginFactory,
        IPluginFactory2Trait, IPluginFactory3, IPluginFactory3Trait, IPluginFactoryTrait,
        PClassInfo2, PClassInfoW, PFactoryInfo, TBool, TUID, ViewRect,
        Vst::{
            AudioBusBuffers, AudioBusBuffers__type0, BusDirections_, Event, Event__type0,
            Event_::EventTypes_, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentTrait,
            IComponentHandler, IComponentHandler2, IComponentHandler2Trait, IComponentHandlerTrait,
            IConnectionPoint, IConnectionPointTrait, IEditController, IEditControllerTrait,
            IEventList, IEventListTrait, IHostApplication, IHostApplicationTrait, IMidiMapping,
            IMidiMappingTrait, IParamValueQueue, IParamValueQueueTrait, IParameterChanges,
            IParameterChangesTrait, IProcessContextRequirements, IProcessContextRequirementsTrait,
            IUnitInfo, IUnitInfoTrait, MediaTypes_, NoteOnEvent, ParamID, ParamValue,
            ParameterInfo, ProcessContext, ProcessContext_::StatesAndFlags_, ProcessData,
            ProcessSetup, SpeakerArr, String128, SymbolicSampleSizes_,
        },
        int32, int64, kInvalidArgument, kNoInterface, kResultFalse, kResultOk, kResultTrue, tresult,
    },
};
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW},
    },
    core::{PCWSTR, s, w},
};

struct LoadedVst3Dll {
    module: HMODULE,
    exit_fn: unsafe extern "system" fn() -> bool,
}

impl LoadedVst3Dll {
    fn load(stem: &str) -> (Self, ComPtr<IPluginFactory3>) {
        let path = locate_plugin_binary(stem);
        assert!(path.exists(), "Built plugin missing: {}", path.display());
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let module = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.expect("LoadLibraryW failed");
        unsafe {
            let init: unsafe extern "system" fn() -> bool =
                std::mem::transmute(GetProcAddress(module, s!("InitDll")).expect("InitDll"));
            let exit: unsafe extern "system" fn() -> bool =
                std::mem::transmute(GetProcAddress(module, s!("ExitDll")).expect("ExitDll"));
            let get_factory: unsafe extern "system" fn() -> *mut c_void = std::mem::transmute(
                GetProcAddress(module, s!("GetPluginFactory")).expect("GetPluginFactory"),
            );
            assert!(init(), "InitDll must succeed");
            let factory_raw = get_factory();
            assert!(!factory_raw.is_null(), "GetPluginFactory returned null");
            let f1 = ComPtr::from_raw(factory_raw.cast::<IPluginFactory>()).expect("IPluginFactory");
            let f3 = f1.cast::<IPluginFactory3>().expect("IPluginFactory3");
            (Self { module, exit_fn: exit }, f3)
        }
    }
}

impl Drop for LoadedVst3Dll {
    fn drop(&mut self) {
        unsafe {
            assert!((self.exit_fn)(), "ExitDll must return true");
            let _ = FreeLibrary(self.module);
        }
    }
}

struct MemoryStream {
    data: Mutex<(Vec<u8>, usize)>,
}

impl Class for MemoryStream {
    type Interfaces = (IBStream,);
}

impl MemoryStream {
    fn new(initial: Vec<u8>) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            data: Mutex::new((initial, 0)),
        })
    }

    fn take_bytes(&self) -> Vec<u8> {
        self.data.lock().unwrap().0.clone()
    }
}

impl IBStreamTrait for MemoryStream {
    unsafe fn read(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_read: *mut int32,
    ) -> tresult {
        if buffer.is_null() || num_bytes < 0 {
            return kInvalidArgument;
        }
        let mut g = self.data.lock().unwrap();
        let avail = g.0.len().saturating_sub(g.1);
        let n = avail.min(num_bytes as usize);
        if n > 0 {
            unsafe {
                std::ptr::copy_nonoverlapping(g.0[g.1..].as_ptr(), buffer.cast::<u8>(), n);
            }
            g.1 += n;
        }
        if !num_bytes_read.is_null() {
            unsafe { *num_bytes_read = n as int32 };
        }
        kResultOk
    }

    unsafe fn write(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_written: *mut int32,
    ) -> tresult {
        if buffer.is_null() || num_bytes < 0 {
            return kInvalidArgument;
        }
        let mut g = self.data.lock().unwrap();
        let n = num_bytes as usize;
        let end = g.1 + n;
        if end > g.0.len() {
            g.0.resize(end, 0);
        }
        let slice = unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), n) };
        let pos = g.1;
        g.0[pos..pos + n].copy_from_slice(slice);
        g.1 += n;
        if !num_bytes_written.is_null() {
            unsafe { *num_bytes_written = n as int32 };
        }
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let mut g = self.data.lock().unwrap();
        let new_pos = match mode {
            x if x == IStreamSeekMode_::kIBSeekSet => pos,
            x if x == IStreamSeekMode_::kIBSeekCur => g.1 as int64 + pos,
            x if x == IStreamSeekMode_::kIBSeekEnd => g.0.len() as int64 + pos,
            _ => return kInvalidArgument,
        };
        if new_pos < 0 {
            return kInvalidArgument;
        }
        g.1 = (new_pos as usize).min(g.0.len());
        if !result.is_null() {
            unsafe { *result = g.1 as int64 };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        unsafe { *pos = self.data.lock().unwrap().1 as int64 };
        kResultOk
    }
}

struct MockHostApplication {
    name: &'static str,
}

impl Class for MockHostApplication {
    type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for MockHostApplication {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        if name.is_null() {
            return kInvalidArgument;
        }
        let out = unsafe { &mut *name };
        copy_wstring(self.name, out);
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        _cid: *mut TUID,
        iid: *mut TUID,
        obj: *mut *mut c_void,
    ) -> tresult {
        if obj.is_null() {
            return kInvalidArgument;
        }
        let msg = LocalVst3Message::new("host");
        if let Some(unk) = msg.to_com_ptr::<FUnknown>() {
            let raw = unk.into_raw();
            let res = unsafe { ((*(*raw).vtbl).queryInterface)(raw, iid, obj) };
            unsafe { ((*(*raw).vtbl).release)(raw) };
            res
        } else {
            kNoInterface
        }
    }
}

struct MockComponentHandler {
    dirty: AtomicBool,
    restart_flags: AtomicI32,
}

impl Class for MockComponentHandler {
    type Interfaces = (IComponentHandler, IComponentHandler2);
}

impl IComponentHandlerTrait for MockComponentHandler {
    unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn performEdit(&self, _id: ParamID, _value_normalized: ParamValue) -> tresult {
        kResultOk
    }
    unsafe fn endEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn restartComponent(&self, flags: int32) -> tresult {
        self.restart_flags.fetch_or(flags, Ordering::AcqRel);
        kResultOk
    }
}

impl IComponentHandler2Trait for MockComponentHandler {
    unsafe fn setDirty(&self, state: TBool) -> tresult {
        self.dirty.store(state != 0, Ordering::Release);
        kResultOk
    }
    unsafe fn requestOpenEditor(&self, _name: FIDString) -> tresult {
        kResultOk
    }
    unsafe fn startGroupEdit(&self) -> tresult {
        kResultOk
    }
    unsafe fn finishGroupEdit(&self) -> tresult {
        kResultOk
    }
}

struct MockEventList {
    events: Mutex<Vec<Event>>,
}

impl Class for MockEventList {
    type Interfaces = (IEventList,);
}

impl IEventListTrait for MockEventList {
    unsafe fn getEventCount(&self) -> int32 {
        self.events.lock().unwrap().len() as int32
    }
    unsafe fn getEvent(&self, index: int32, e: *mut Event) -> tresult {
        let g = self.events.lock().unwrap();
        if let Some(ev) = g.get(index as usize)
            && !e.is_null()
        {
            unsafe { *e = *ev };
            kResultOk
        } else {
            kInvalidArgument
        }
    }
    unsafe fn addEvent(&self, e: *mut Event) -> tresult {
        if !e.is_null() {
            self.events.lock().unwrap().push(unsafe { *e });
            kResultOk
        } else {
            kInvalidArgument
        }
    }
}

struct MockParamValueQueue {
    id: ParamID,
    points: Vec<(int32, ParamValue)>,
}

impl Class for MockParamValueQueue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for MockParamValueQueue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id
    }
    unsafe fn getPointCount(&self) -> int32 {
        self.points.len() as int32
    }
    unsafe fn getPoint(
        &self,
        index: int32,
        sample_offset: *mut int32,
        value: *mut ParamValue,
    ) -> tresult {
        if let Some(&(off, val)) = self.points.get(index as usize)
            && !sample_offset.is_null()
            && !value.is_null()
        {
            unsafe {
                *sample_offset = off;
                *value = val;
            }
            kResultOk
        } else {
            kInvalidArgument
        }
    }
    unsafe fn addPoint(
        &self,
        _sample_offset: int32,
        _value: ParamValue,
        _index: *mut int32,
    ) -> tresult {
        kResultFalse
    }
}

struct MockParameterChanges {
    queues: Mutex<Vec<ComPtr<IParamValueQueue>>>,
}

impl Class for MockParameterChanges {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for MockParameterChanges {
    unsafe fn getParameterCount(&self) -> int32 {
        self.queues.lock().unwrap().len() as int32
    }
    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        self.queues
            .lock()
            .unwrap()
            .get(index as usize)
            .map_or(std::ptr::null_mut(), |q| q.as_ptr())
    }
    unsafe fn addParameterData(
        &self,
        _id: *const ParamID,
        _index: *mut int32,
    ) -> *mut IParamValueQueue {
        std::ptr::null_mut()
    }
}

unsafe fn create_instance_checked<I: Interface>(
    factory: &ComPtr<IPluginFactory3>,
    cid: &TUID,
) -> ComPtr<I> {
    let mut obj: *mut c_void = std::ptr::null_mut();
    let iid_tuid: TUID = unsafe { std::mem::transmute(I::IID) };
    let res = unsafe {
        factory.createInstance(cid.as_ptr(), iid_tuid.as_ptr(), &mut obj)
    };
    assert_eq!(res, kResultOk, "createInstance failed for requested interface");
    assert!(!obj.is_null());
    unsafe { ComPtr::from_raw(obj.cast::<I>()) }.expect("valid COM ptr")
}

#[test]
fn vst3_instrument_plugin_full_lifecycle() {
    let (_dll, factory) = LoadedVst3Dll::load("rynthv_plugin_vst3");
    let mut finfo: PFactoryInfo = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { factory.getFactoryInfo(&mut finfo) }, kResultOk);
    assert_eq!(unsafe { factory.countClasses() }, 3);

    let mut c0: PClassInfo2 = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { factory.getClassInfo2(0, &mut c0) }, kResultOk);
    assert_eq!(unsafe { read_cstr(c0.category.as_ptr()) }, "Audio Module Class");
    assert_eq!(unsafe { read_cstr(c0.name.as_ptr()) }, "RynthVX Plugin");
    assert_eq!(unsafe { read_cstr(c0.subCategories.as_ptr()) }, "Instrument|Synth");

    let mut c2: PClassInfoW = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { factory.getClassInfoUnicode(2, &mut c2) }, kResultOk);
    assert_eq!(
        unsafe { read_cstr(c2.category.as_ptr()) },
        "Plugin Compatibility Class"
    );

    let mut c1: PClassInfo2 = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { factory.getClassInfo2(1, &mut c1) }, kResultOk);

    // Check IPluginCompatibility JSON
    let compat: ComPtr<IPluginCompatibility> =
        unsafe { create_instance_checked(&factory, &c2.cid) };
    let compat_stream = MemoryStream::new(Vec::new());
    assert_eq!(
        unsafe { compat.getCompatibilityJSON(compat_stream.as_com_ref::<IBStream>().unwrap().as_ptr()) },
        kResultOk
    );
    let json_text = String::from_utf8(compat_stream.take_bytes()).expect("valid utf8");
    assert!(serde_json::from_str::<serde_json::Value>(&json_text).is_ok());

    // Instantiate processor & controller
    let comp: ComPtr<IComponent> = unsafe { create_instance_checked(&factory, &c0.cid) };
    let proc_if = comp.cast::<IAudioProcessor>().expect("IAudioProcessor");
    let reqs = comp
        .cast::<IProcessContextRequirements>()
        .expect("IProcessContextRequirements");
    let proc_conn = comp.cast::<IConnectionPoint>().expect("IConnectionPoint");

    let ctrl: ComPtr<IEditController> = unsafe { create_instance_checked(&factory, &c1.cid) };
    let midi_map = ctrl.cast::<IMidiMapping>().expect("IMidiMapping");
    let unit_info = ctrl.cast::<IUnitInfo>().expect("IUnitInfo");
    let ctrl_conn = ctrl.cast::<IConnectionPoint>().expect("IConnectionPoint");

    let host_app = ComWrapper::new(MockHostApplication { name: "REAPER" });
    let host_unk = host_app.as_com_ref::<FUnknown>().unwrap().as_ptr();
    assert_eq!(unsafe { comp.initialize(host_unk) }, kResultOk);
    assert_eq!(unsafe { ctrl.initialize(host_unk) }, kResultOk);

    let handler = ComWrapper::new(MockComponentHandler {
        dirty: AtomicBool::new(false),
        restart_flags: AtomicI32::new(0),
    });
    assert_eq!(
        unsafe { ctrl.setComponentHandler(handler.as_com_ref::<IComponentHandler>().unwrap().as_ptr()) },
        kResultOk
    );
    assert_eq!(
        unsafe { proc_conn.connect(ctrl_conn.as_ptr()) },
        kResultOk
    );
    assert_eq!(
        unsafe { ctrl_conn.connect(proc_conn.as_ptr()) },
        kResultOk
    );

    // Check buses and IMidiMapping + IUnitInfo
    assert_eq!(
        unsafe { comp.getBusCount(MediaTypes_::kAudio, BusDirections_::kOutput) },
        16
    );
    assert_eq!(
        unsafe { comp.getBusCount(MediaTypes_::kEvent, BusDirections_::kInput) },
        1
    );
    assert_eq!(unsafe { unit_info.getUnitCount() }, 1);
    assert_eq!(unsafe { ctrl.getParameterCount() }, TOTAL_MIDI_PARAMS as i32);

    let mut mapped_id: ParamID = 0;
    assert_eq!(
        unsafe { midi_map.getMidiControllerAssignment(0, 15, 74, &mut mapped_id) },
        kResultTrue
    );
    assert_eq!(mapped_id, 15 * 130 + 74);

    let mut pinfo: ParameterInfo = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { ctrl.getParameterInfo(129, &mut pinfo) }, kResultOk);
    assert_eq!(pinfo.stepCount, 0);

    // ProcessContextRequirements
    assert_ne!(unsafe { reqs.getProcessContextRequirements() }, 0);

    // Bus arrangements & processing setup
    let mut outs = [SpeakerArr::kStereo; 16];
    assert_eq!(
        unsafe { proc_if.setBusArrangements(std::ptr::null_mut(), 0, outs.as_mut_ptr(), 16) },
        kResultOk
    );
    for b in 0..16 {
        assert_eq!(
            unsafe { comp.activateBus(MediaTypes_::kAudio, BusDirections_::kOutput, b, 1) },
            kResultOk
        );
    }
    assert_eq!(
        unsafe { proc_if.canProcessSampleSize(SymbolicSampleSizes_::kSample32) },
        kResultTrue
    );
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32,
        maxSamplesPerBlock: 512,
        sampleRate: 48_000.0,
    };
    assert_eq!(unsafe { proc_if.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { comp.setActive(1) }, kResultOk);
    assert_eq!(unsafe { proc_if.setProcessing(1) }, kResultOk);

    // Trigger MIDI Note On (pitch 60, velocity 0.9) and render 4 blocks of 512 samples
    let mut out_l = vec![0.0_f32; 512];
    let mut out_r = vec![0.0_f32; 512];
    let mut peak = 0.0_f32;

    for block in 0..4 {
        let ev_list = ComWrapper::new(MockEventList {
            events: Mutex::new(if block == 0 {
                vec![Event {
                    busIndex: 0,
                    sampleOffset: 0,
                    ppqPosition: 0.0,
                    flags: 0,
                    r#type: EventTypes_::kNoteOnEvent as u16,
                    __field0: Event__type0 {
                        noteOn: NoteOnEvent {
                            channel: 0,
                            pitch: 60,
                            tuning: 0.0,
                            velocity: 0.9,
                            length: 0,
                            noteId: 1,
                        },
                    },
                }]
            } else {
                Vec::new()
            }),
        });

        let mut ch_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let mut bus_buf = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: ch_ptrs.as_mut_ptr(),
            },
        };
        let mut ctx: ProcessContext = unsafe { std::mem::zeroed() };
        ctx.state = (StatesAndFlags_::kPlaying
            | StatesAndFlags_::kTempoValid
            | StatesAndFlags_::kTimeSigValid
            | StatesAndFlags_::kProjectTimeMusicValid) as u32;
        ctx.sampleRate = 48_000.0;
        ctx.projectTimeSamples = (block * 512) as i64;
        ctx.projectTimeMusic = (block as f64 * 512.0 / 48_000.0) * 2.0;
        ctx.tempo = 120.0;
        ctx.timeSigNumerator = 4;
        ctx.timeSigDenominator = 4;

        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32,
            numSamples: 512,
            numInputs: 0,
            numOutputs: 1,
            inputs: std::ptr::null_mut(),
            outputs: &mut bus_buf,
            inputParameterChanges: std::ptr::null_mut(),
            outputParameterChanges: std::ptr::null_mut(),
            inputEvents: ev_list.as_com_ref::<IEventList>().unwrap().as_ptr(),
            outputEvents: std::ptr::null_mut(),
            processContext: &mut ctx,
        };
        assert_eq!(unsafe { proc_if.process(&mut data) }, kResultOk);
        for &s in out_l.iter().chain(out_r.iter()) {
            assert!(s.is_finite(), "non-finite audio output");
            peak = peak.max(s.abs());
        }
    }
    assert!(peak > 0.005, "MIDI note synth must produce audible signal (peak={peak})");

    // Feed VST3 IParameterChanges CC automation (CC 74 = 0.75) and verify paired Controller sync
    let q_cc = ComWrapper::new(MockParamValueQueue {
        id: 74,
        points: vec![(0, 0.75)],
    })
    .to_com_ptr::<IParamValueQueue>()
    .unwrap();
    let param_changes = ComWrapper::new(MockParameterChanges {
        queues: Mutex::new(vec![q_cc]),
    });
    let mut dummy_l = vec![0.0_f32; 128];
    let mut dummy_r = vec![0.0_f32; 128];
    let mut dummy_ptrs = [dummy_l.as_mut_ptr(), dummy_r.as_mut_ptr()];
    let mut dummy_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: dummy_ptrs.as_mut_ptr(),
        },
    };
    let mut pdata = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32,
        numSamples: 128,
        numInputs: 0,
        numOutputs: 1,
        inputs: std::ptr::null_mut(),
        outputs: &mut dummy_bus,
        inputParameterChanges: param_changes
            .as_com_ref::<IParameterChanges>()
            .unwrap()
            .as_ptr(),
        outputParameterChanges: std::ptr::null_mut(),
        inputEvents: std::ptr::null_mut(),
        outputEvents: std::ptr::null_mut(),
        processContext: std::ptr::null_mut(),
    };
    assert_eq!(unsafe { proc_if.process(&mut pdata) }, kResultOk);
    assert!((unsafe { ctrl.getParamNormalized(74) } - 0.75).abs() < 0.01);

    // Save/Restore JSON state roundtrip (with TrackAspirationIsolated & Condensed Menu Bar)
    let mut proj = Project::default();
    proj.tracks[0].name = "Saved Lead Vocal".into();
    let proj_json = String::from_utf8(storage::encode_rvp_bytes(&proj).unwrap()).unwrap();
    let mut saved = PluginSavedState::default();
    saved.session_configuration.channel_layout = rynthvx::plugin::PluginChannelLayout::TrackAspirationIsolated;
    saved.session_configuration.condensed_menu_bar = true;
    saved.project_content = Some(proj_json);
    saved.set_window_size(1280, 720);
    let in_stream = MemoryStream::new(serde_json::to_vec(&saved).unwrap());
    assert_eq!(
        unsafe { comp.setState(in_stream.as_com_ref::<IBStream>().unwrap().as_ptr()) },
        kResultOk
    );

    // Multi-bus 16-stereo process() verification in TrackAspirationIsolated layout
    let mut multi_l = vec![vec![0.0_f32; 128]; 16];
    let mut multi_r = vec![vec![0.0_f32; 128]; 16];
    let mut pairs: Vec<[*mut f32; 2]> = multi_l
        .iter_mut()
        .zip(multi_r.iter_mut())
        .map(|(l, r)| [l.as_mut_ptr(), r.as_mut_ptr()])
        .collect();
    let mut buses: Vec<AudioBusBuffers> = pairs
        .iter_mut()
        .map(|p| AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: p.as_mut_ptr(),
            },
        })
        .collect();
    let mut mdata = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32,
        numSamples: 128,
        numInputs: 0,
        numOutputs: 16,
        inputs: std::ptr::null_mut(),
        outputs: buses.as_mut_ptr(),
        inputParameterChanges: std::ptr::null_mut(),
        outputParameterChanges: std::ptr::null_mut(),
        inputEvents: std::ptr::null_mut(),
        outputEvents: std::ptr::null_mut(),
        processContext: std::ptr::null_mut(),
    };
    assert_eq!(unsafe { proc_if.process(&mut mdata) }, kResultOk);

    let out_stream = MemoryStream::new(Vec::new());
    assert_eq!(
        unsafe { comp.getState(out_stream.as_com_ref::<IBStream>().unwrap().as_ptr()) },
        kResultOk
    );
    let restored: PluginSavedState = serde_json::from_slice(&out_stream.take_bytes()).unwrap();
    assert_eq!(
        restored.session_configuration.channel_layout,
        rynthvx::plugin::PluginChannelLayout::TrackAspirationIsolated
    );
    assert!(restored.session_configuration.condensed_menu_bar);
    assert!(restored.project_content.unwrap().contains("Saved Lead Vocal"));

    // Verify IPlugView + IPlugViewContentScaleSupport + Condensed MinHeight + Reopen Lifecycle
    let view_raw = unsafe { ctrl.createView(c"editor".as_ptr()) };
    assert!(!view_raw.is_null(), "createView('editor') returned null");
    let view = unsafe { ComPtr::from_raw(view_raw) }.unwrap();
    assert_eq!(unsafe { view.isPlatformTypeSupported(c"HWND".as_ptr()) }, kResultTrue);
    assert_eq!(unsafe { view.isPlatformTypeSupported(c"NSView".as_ptr()) }, kResultFalse);
    assert_eq!(unsafe { view.canResize() }, kResultTrue);

    let mut rect = ViewRect {
        left: 0,
        top: 0,
        right: 300,
        bottom: 200,
    };
    assert_eq!(unsafe { view.checkSizeConstraint(&mut rect) }, kResultOk);
    assert!(rect.right >= 600 && rect.bottom == 300, "condensed mode must allow min height 300 (got {})", rect.bottom);

    let scale_if = view
        .cast::<IPlugViewContentScaleSupport>()
        .expect("IPlugViewContentScaleSupport");

    let parent_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("RynthVTestParent"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            1366,
            720,
            None,
            None,
            None,
            None,
        )
    }
    .expect("CreateWindowExW parent");

    assert_eq!(
        unsafe { view.attached(parent_hwnd.0, c"HWND".as_ptr()) },
        kResultOk
    );
    assert_eq!(unsafe { scale_if.setContentScaleFactor(1.25) }, kResultOk);
    let mut resized = ViewRect {
        left: 0,
        top: 0,
        right: 1280,
        bottom: 720,
    };
    assert_eq!(unsafe { view.onSize(&mut resized) }, kResultOk);
    assert_eq!(unsafe { view.onWheel(1.0) }, kResultOk);
    assert_eq!(unsafe { view.onKeyDown(u16::from(b'a'), 0, 0) }, kResultOk);
    assert_eq!(unsafe { view.onKeyUp(u16::from(b'a'), 0, 0) }, kResultOk);
    assert_eq!(unsafe { view.onFocus(1) }, kResultOk);
    assert_eq!(unsafe { view.removed() }, kResultOk);
    // Reattach onto parent HWND to verify close/reopen UI preservation
    assert_eq!(
        unsafe { view.attached(parent_hwnd.0, c"HWND".as_ptr()) },
        kResultOk
    );
    assert_eq!(unsafe { view.removed() }, kResultOk);
    let _ = unsafe { DestroyWindow(parent_hwnd) };
    drop(view);
    drop(scale_if);

    unsafe {
        let _ = ctrl.terminate();
        let _ = proc_if.setProcessing(0);
        let _ = comp.setActive(0);
        let _ = comp.terminate();
    }
    drop(handler);
    drop(host_app);
    drop(compat_stream);
    drop(compat);
    drop(unit_info);
    drop(midi_map);
    drop(ctrl_conn);
    drop(ctrl);
    drop(reqs);
    drop(proc_conn);
    drop(proc_if);
    drop(comp);
    drop(factory);
    drop(_dll);
}

struct MockAraHostState {
    pcm_l: Vec<f32>,
    pcm_r: Vec<f32>,
    archive_bytes: Mutex<Vec<u8>>,
    analysis_completed: AtomicUsize,
    content_changed: AtomicUsize,
    pb_starts: AtomicUsize,
    pb_stops: AtomicUsize,
    pb_pos_bits: std::sync::atomic::AtomicU64,
    pb_loop_enabled: AtomicBool,
    pb_cycle_range: Mutex<(f64, f64)>,
}

unsafe extern "C" fn mock_create_audio_reader(
    host_ref: ARAAudioAccessControllerHostRef,
    _src_ref: ARAAudioSourceHostRef,
    use64: ARABool,
) -> ARAAudioReaderHostRef {
    assert_eq!(use64, kARAFalse);
    host_ref as ARAAudioReaderHostRef
}

unsafe extern "C" fn mock_read_audio_samples(
    host_ref: ARAAudioAccessControllerHostRef,
    _reader: ARAAudioReaderHostRef,
    pos: ARASamplePosition,
    count: ARASampleCount,
    buffers: *const *mut c_void,
) -> ARABool {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    let start = pos.max(0) as usize;
    let n = count.max(0) as usize;
    let l_ptr = unsafe { *buffers.add(0) } as *mut f32;
    let r_ptr = unsafe { *buffers.add(1) } as *mut f32;
    for i in 0..n {
        let idx = start + i;
        unsafe {
            *l_ptr.add(i) = *st.pcm_l.get(idx).unwrap_or(&0.0);
            *r_ptr.add(i) = *st.pcm_r.get(idx).unwrap_or(&0.0);
        }
    }
    kARATrue
}

unsafe extern "C" fn mock_destroy_audio_reader(
    _host_ref: ARAAudioAccessControllerHostRef,
    _reader: ARAAudioReaderHostRef,
) {
}

unsafe extern "C" fn mock_get_archive_size(
    host_ref: ARAArchivingControllerHostRef,
    _reader: ARAArchiveReaderHostRef,
) -> ARASize {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    st.archive_bytes.lock().unwrap().len()
}

unsafe extern "C" fn mock_read_archive(
    host_ref: ARAArchivingControllerHostRef,
    _reader: ARAArchiveReaderHostRef,
    offset: ARASize,
    len: ARASize,
    dst: *mut ARAByte,
) -> ARABool {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    let g = st.archive_bytes.lock().unwrap();
    if offset + len > g.len() {
        return kARAFalse;
    }
    unsafe { std::ptr::copy_nonoverlapping(g[offset..].as_ptr(), dst, len) };
    kARATrue
}

unsafe extern "C" fn mock_write_archive(
    host_ref: ARAArchivingControllerHostRef,
    _writer: ARAArchiveWriterHostRef,
    offset: ARASize,
    len: ARASize,
    src: *const ARAByte,
) -> ARABool {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    let mut g = st.archive_bytes.lock().unwrap();
    if offset + len > g.len() {
        g.resize(offset + len, 0);
    }
    let slice = unsafe { std::slice::from_raw_parts(src, len) };
    g[offset..offset + len].copy_from_slice(slice);
    kARATrue
}

unsafe extern "C" fn mock_ctx_content_avail(
    _host: ARAContentAccessControllerHostRef,
    _ctx: ARAMusicalContextHostRef,
    content_type: ARAContentType,
) -> ARABool {
    if content_type == kARAContentTypeTempoEntries || content_type == kARAContentTypeBarSignatures
    {
        kARATrue
    } else {
        kARAFalse
    }
}

unsafe extern "C" fn mock_ctx_content_grade(
    _host: ARAContentAccessControllerHostRef,
    _ctx: ARAMusicalContextHostRef,
    _content_type: ARAContentType,
) -> ARAContentGrade {
    kARAContentGradeApproved
}

unsafe extern "C" fn mock_ctx_create_reader(
    _host: ARAContentAccessControllerHostRef,
    _ctx: ARAMusicalContextHostRef,
    content_type: ARAContentType,
    _range: *const ARAContentTimeRange,
) -> ARAContentReaderHostRef {
    content_type as ARAContentReaderHostRef
}

unsafe extern "C" fn mock_ctx_reader_count(
    _host: ARAContentAccessControllerHostRef,
    reader: ARAContentReaderHostRef,
) -> ARAInt32 {
    let ct = reader as ARAContentType;
    if ct == kARAContentTypeTempoEntries {
        2
    } else if ct == kARAContentTypeBarSignatures {
        1
    } else {
        0
    }
}

static MOCK_TEMPOS: [ARAContentTempoEntry; 2] = [
    ARAContentTempoEntry {
        timePosition: 0.0,
        quarterPosition: 0.0,
    },
    ARAContentTempoEntry {
        timePosition: 60.0 / 128.0,
        quarterPosition: 1.0,
    },
];

static MOCK_BARS: [ARAContentBarSignature; 1] = [ARAContentBarSignature {
    numerator: 3,
    denominator: 4,
    position: 0.0,
}];

unsafe extern "C" fn mock_ctx_reader_data(
    _host: ARAContentAccessControllerHostRef,
    reader: ARAContentReaderHostRef,
    idx: ARAInt32,
) -> *const c_void {
    let ct = reader as ARAContentType;
    if ct == kARAContentTypeTempoEntries {
        MOCK_TEMPOS
            .get(idx as usize)
            .map_or(std::ptr::null(), |x| (x as *const ARAContentTempoEntry).cast())
    } else if ct == kARAContentTypeBarSignatures {
        MOCK_BARS
            .get(idx as usize)
            .map_or(std::ptr::null(), |x| (x as *const ARAContentBarSignature).cast())
    } else {
        std::ptr::null()
    }
}

unsafe extern "C" fn mock_ctx_destroy_reader(
    _host: ARAContentAccessControllerHostRef,
    _reader: ARAContentReaderHostRef,
) {
}

unsafe extern "C" fn mock_notify_analysis_progress(
    host_ref: ARAModelUpdateControllerHostRef,
    _src: ARAAudioSourceHostRef,
    state: ARAAnalysisProgressState,
    _value: f32,
) {
    if state == kARAAnalysisProgressCompleted {
        let st = unsafe { &*(host_ref as *const MockAraHostState) };
        st.analysis_completed.fetch_add(1, Ordering::AcqRel);
    }
}

unsafe extern "C" fn mock_notify_src_changed(
    host_ref: ARAModelUpdateControllerHostRef,
    _src: ARAAudioSourceHostRef,
    _range: *const ARAContentTimeRange,
    _flags: ARAContentUpdateFlags,
) {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    st.content_changed.fetch_add(1, Ordering::AcqRel);
}

unsafe extern "C" fn mock_notify_req_start(host_ref: ARAPlaybackControllerHostRef) {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    st.pb_starts.fetch_add(1, Ordering::AcqRel);
}

unsafe extern "C" fn mock_notify_req_stop(host_ref: ARAPlaybackControllerHostRef) {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    st.pb_stops.fetch_add(1, Ordering::AcqRel);
}

unsafe extern "C" fn mock_notify_req_pos(host_ref: ARAPlaybackControllerHostRef, secs: ARATimePosition) {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    st.pb_pos_bits.store(secs.to_bits(), Ordering::Release);
}

unsafe extern "C" fn mock_notify_req_cycle(
    host_ref: ARAPlaybackControllerHostRef,
    start: ARATimePosition,
    duration: ARATimeDuration,
) {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    *st.pb_cycle_range.lock().unwrap() = (start, duration);
}

unsafe extern "C" fn mock_notify_req_enable_cycle(
    host_ref: ARAPlaybackControllerHostRef,
    enable: ARABool,
) {
    let st = unsafe { &*(host_ref as *const MockAraHostState) };
    st.pb_loop_enabled.store(enable != kARAFalse, Ordering::Release);
}

#[test]
fn ara2_fx_plugin_and_bridge_full_lifecycle() {
    let (_dll, factory) = LoadedVst3Dll::load("rynthv_ara_vst3");
    assert_eq!(unsafe { factory.countClasses() }, 4);

    let mut c0: PClassInfo2 = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { factory.getClassInfo2(0, &mut c0) }, kResultOk);
    assert_eq!(unsafe { read_cstr(c0.name.as_ptr()) }, "RynthVX ARA");
    assert_eq!(unsafe { read_cstr(c0.subCategories.as_ptr()) }, "Fx|Tools");

    let mut c2: PClassInfo2 = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { factory.getClassInfo2(2, &mut c2) }, kResultOk);
    assert_eq!(unsafe { read_cstr(c2.category.as_ptr()) }, kARAMainFactoryClass);

    let main_factory: ComPtr<IMainFactory> = unsafe { create_instance_checked(&factory, &c2.cid) };
    let ara_fac_ptr = unsafe { main_factory.getFactory() };
    assert!(!ara_fac_ptr.is_null());
    let ara_fac = unsafe { &*ara_fac_ptr };
    let lowest_gen = ara_fac.lowestSupportedApiGeneration;
    let content_count = ara_fac.analyzeableContentTypesCount;
    assert_eq!(lowest_gen, kARAAPIGeneration_2_0_Final);
    assert_eq!(content_count, 5);
    assert_eq!(
        unsafe { read_cstr(ara_fac.documentArchiveID) },
        "com.rynthv.ara.archive.v2"
    );

    // Prepare 1.5s @ 48kHz 440Hz stereo PCM
    let sr = 48_000_usize;
    let total_frames = (sr * 3) / 2;
    let mut pcm_l = vec![0.0_f32; total_frames];
    let mut pcm_r = vec![0.0_f32; total_frames];
    for i in 0..total_frames {
        let t = i as f64 / sr as f64;
        let val = (0.3 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as f32;
        pcm_l[i] = val;
        pcm_r[i] = val;
    }

    let host_state = Box::new(MockAraHostState {
        pcm_l,
        pcm_r,
        archive_bytes: Mutex::new(Vec::new()),
        analysis_completed: AtomicUsize::new(0),
        content_changed: AtomicUsize::new(0),
        pb_starts: AtomicUsize::new(0),
        pb_stops: AtomicUsize::new(0),
        pb_pos_bits: std::sync::atomic::AtomicU64::new(0.0_f64.to_bits()),
        pb_loop_enabled: AtomicBool::new(false),
        pb_cycle_range: Mutex::new((0.0, 0.0)),
    });
    let host_ptr = &*host_state as *const MockAraHostState as *mut c_void;

    let audio_iface = ARAAudioAccessControllerInterface {
        structSize: std::mem::size_of::<ARAAudioAccessControllerInterface>(),
        createAudioReaderForSource: Some(mock_create_audio_reader),
        readAudioSamples: Some(mock_read_audio_samples),
        destroyAudioReader: Some(mock_destroy_audio_reader),
    };
    let arch_iface = ARAArchivingControllerInterface {
        structSize: std::mem::size_of::<ARAArchivingControllerInterface>(),
        getArchiveSize: Some(mock_get_archive_size),
        readBytesFromArchive: Some(mock_read_archive),
        writeBytesToArchive: Some(mock_write_archive),
        notifyDocumentArchivingProgress: None,
        notifyDocumentUnarchivingProgress: None,
        getDocumentArchiveID: None,
    };
    let content_iface = ARAContentAccessControllerInterface {
        structSize: std::mem::size_of::<ARAContentAccessControllerInterface>(),
        isMusicalContextContentAvailable: Some(mock_ctx_content_avail),
        getMusicalContextContentGrade: Some(mock_ctx_content_grade),
        createMusicalContextContentReader: Some(mock_ctx_create_reader),
        isAudioSourceContentAvailable: None,
        getAudioSourceContentGrade: None,
        createAudioSourceContentReader: None,
        getContentReaderEventCount: Some(mock_ctx_reader_count),
        getContentReaderDataForEvent: Some(mock_ctx_reader_data),
        destroyContentReader: Some(mock_ctx_destroy_reader),
    };
    let update_iface = ARAModelUpdateControllerInterface {
        structSize: std::mem::size_of::<ARAModelUpdateControllerInterface>(),
        notifyAudioSourceAnalysisProgress: Some(mock_notify_analysis_progress),
        notifyAudioSourceContentChanged: Some(mock_notify_src_changed),
        notifyAudioModificationContentChanged: None,
        notifyPlaybackRegionContentChanged: None,
        notifyDocumentDataChanged: None,
    };
    let playback_iface = ARAPlaybackControllerInterface {
        structSize: std::mem::size_of::<ARAPlaybackControllerInterface>(),
        requestStartPlayback: Some(mock_notify_req_start),
        requestStopPlayback: Some(mock_notify_req_stop),
        requestSetPlaybackPosition: Some(mock_notify_req_pos),
        requestSetCycleRange: Some(mock_notify_req_cycle),
        requestEnableCycle: Some(mock_notify_req_enable_cycle),
    };

    let host_inst = ARADocumentControllerHostInstance {
        structSize: std::mem::size_of::<ARADocumentControllerHostInstance>(),
        audioAccessControllerHostRef: host_ptr.cast(),
        audioAccessControllerInterface: &audio_iface,
        archivingControllerHostRef: host_ptr.cast(),
        archivingControllerInterface: &arch_iface,
        contentAccessControllerHostRef: host_ptr.cast(),
        contentAccessControllerInterface: &content_iface,
        modelUpdateControllerHostRef: host_ptr.cast(),
        modelUpdateControllerInterface: &update_iface,
        playbackControllerHostRef: host_ptr.cast(),
        playbackControllerInterface: &playback_iface,
    };

    let doc_props = ARADocumentProperties {
        structSize: std::mem::size_of::<ARADocumentProperties>(),
        name: c"ARA Integration Doc".as_ptr(),
    };
    let doc_inst_ptr = unsafe {
        ara_fac
            .createDocumentControllerWithDocument
            .expect("createDocumentControllerWithDocument")(&host_inst, &doc_props)
    };
    assert!(!doc_inst_ptr.is_null());
    let doc_inst = unsafe { *doc_inst_ptr };
    let dref = doc_inst.documentControllerRef;
    let dif = unsafe { &*doc_inst.documentControllerInterface };

    // Instantiate FX component and bind to ARA document controller
    let comp: ComPtr<IComponent> = unsafe { create_instance_checked(&factory, &c0.cid) };
    let proc_if = comp.cast::<IAudioProcessor>().unwrap();
    let entry2 = comp.cast::<IPlugInEntryPoint2>().unwrap();
    assert_eq!(unsafe { comp.initialize(std::ptr::null_mut()) }, kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32,
        maxSamplesPerBlock: 512,
        sampleRate: 48_000.0,
    };
    assert_eq!(unsafe { proc_if.setupProcessing(&mut setup) }, kResultOk);

    let ext_ptr = unsafe {
        entry2.bindToDocumentControllerWithRoles(
            dref,
            kARAPlaybackRendererRole | kARAEditorRendererRole | kARAEditorViewRole,
            kARAPlaybackRendererRole | kARAEditorRendererRole | kARAEditorViewRole,
        )
    };
    assert!(!ext_ptr.is_null());
    let ext = unsafe { *ext_ptr };
    assert!(!ext.playbackRendererInterface.is_null());
    assert!(!ext.editorViewInterface.is_null());

    // Populate ARA document model
    unsafe { (dif.beginEditing.unwrap())(dref) };
    let mctx_props = ARAMusicalContextProperties {
        structSize: std::mem::size_of::<ARAMusicalContextProperties>(),
        name: c"Song Timeline".as_ptr(),
        orderIndex: 0,
        color: std::ptr::null(),
    };
    let mctx = unsafe { (dif.createMusicalContext.unwrap())(dref, 1usize as _, &mctx_props) };
    assert!(!mctx.is_null());

    let seq_props = ARARegionSequenceProperties {
        structSize: std::mem::size_of::<ARARegionSequenceProperties>(),
        name: c"ARA Lead Track".as_ptr(),
        orderIndex: 0,
        musicalContextRef: mctx,
        color: std::ptr::null(),
    };
    let rseq = unsafe { (dif.createRegionSequence.unwrap())(dref, 2usize as _, &seq_props) };
    assert!(!rseq.is_null());

    let src_props = ARAAudioSourceProperties {
        structSize: std::mem::size_of::<ARAAudioSourceProperties>(),
        name: c"Vocal 440Hz".as_ptr(),
        persistentID: c"ara-src-440".as_ptr(),
        sampleCount: total_frames as i64,
        sampleRate: 48_000.0,
        channelCount: 2,
        merits64BitSamples: kARAFalse,
        channelArrangementDataType: kARAChannelArrangementUndefined,
        channelArrangement: std::ptr::null(),
    };
    let src = unsafe { (dif.createAudioSource.unwrap())(dref, 3usize as _, &src_props) };
    assert!(!src.is_null());
    unsafe { (dif.enableAudioSourceSamplesAccess.unwrap())(dref, src, kARATrue) };

    let mod_props = ARAAudioModificationProperties {
        structSize: std::mem::size_of::<ARAAudioModificationProperties>(),
        name: c"Vocal Mod".as_ptr(),
        persistentID: c"ara-mod-440".as_ptr(),
    };
    let amod = unsafe { (dif.createAudioModification.unwrap())(dref, src, 4usize as _, &mod_props) };
    assert!(!amod.is_null());

    let reg_props = ARAPlaybackRegionProperties {
        structSize: std::mem::size_of::<ARAPlaybackRegionProperties>(),
        transformationFlags: kARAPlaybackTransformationNoChanges,
        startInModificationTime: 0.0,
        durationInModificationTime: 1.5,
        startInPlaybackTime: 0.0,
        durationInPlaybackTime: 1.5,
        musicalContextRef: mctx,
        regionSequenceRef: rseq,
        name: c"Phrase 1".as_ptr(),
        color: std::ptr::null(),
    };
    let reg = unsafe { (dif.createPlaybackRegion.unwrap())(dref, amod, 5usize as _, &reg_props) };
    assert!(!reg.is_null());

    let pb_iface = unsafe { &*ext.playbackRendererInterface };
    unsafe { (pb_iface.addPlaybackRegion.unwrap())(ext.playbackRendererRef, reg) };

    let content_req = [kARAContentTypeNotes, kARAContentTypeTempoEntries];
    unsafe {
        (dif.requestAudioSourceContentAnalysis.unwrap())(
            dref,
            src,
            content_req.len(),
            content_req.as_ptr(),
        );
        (dif.endEditing.unwrap())(dref);
    }

    assert!(host_state.analysis_completed.load(Ordering::Acquire) >= 1);
    assert!(host_state.content_changed.load(Ordering::Acquire) >= 1);
    assert_eq!(
        unsafe { (dif.isAudioSourceContentAvailable.unwrap())(dref, src, kARAContentTypeNotes) },
        kARATrue
    );

    // Read extracted ARA notes via ARAContentReader
    let reader = unsafe {
        (dif.createAudioSourceContentReader.unwrap())(
            dref,
            src,
            kARAContentTypeNotes,
            std::ptr::null(),
        )
    };
    assert!(!reader.is_null());
    let note_count = unsafe { (dif.getContentReaderEventCount.unwrap())(dref, reader) };
    assert!(note_count >= 1, "expected extracted notes for 440Hz buffer");
    let first_note =
        unsafe { &*(dif.getContentReaderDataForEvent.unwrap())(dref, reader, 0).cast::<ARAContentNote>() };
    let note_pitch = first_note.pitchNumber;
    assert!((67..=71).contains(&note_pitch), "got pitch {note_pitch}");
    unsafe { (dif.destroyContentReader.unwrap())(dref, reader) };

    // Process ARA audio playback through FX processor
    let in_l = vec![0.0_f32; 512];
    let in_r = vec![0.0_f32; 512];
    let mut out_l = vec![0.0_f32; 512];
    let mut out_r = vec![0.0_f32; 512];
    let mut in_ptrs = [in_l.as_ptr().cast_mut(), in_r.as_ptr().cast_mut()];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let mut in_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: in_ptrs.as_mut_ptr(),
        },
    };
    let mut out_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: out_ptrs.as_mut_ptr(),
        },
    };
    let mut ctx: ProcessContext = unsafe { std::mem::zeroed() };
    ctx.state = (StatesAndFlags_::kPlaying | StatesAndFlags_::kTempoValid) as u32;
    ctx.sampleRate = 48_000.0;
    ctx.projectTimeSamples = 4800; // 0.1s into 440Hz region
    ctx.tempo = 128.0;
    let mut data = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32,
        numSamples: 512,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut in_bus,
        outputs: &mut out_bus,
        inputParameterChanges: std::ptr::null_mut(),
        outputParameterChanges: std::ptr::null_mut(),
        inputEvents: std::ptr::null_mut(),
        outputEvents: std::ptr::null_mut(),
        processContext: &mut ctx,
    };
    assert_eq!(unsafe { proc_if.process(&mut data) }, kResultOk);
    let ara_peak = out_l
        .iter()
        .chain(out_r.iter())
        .fold(0.0_f32, |m, s| m.max(s.abs()));
    assert!(ara_peak > 0.05, "ARA playback renderer output peak={ara_peak}");

    // Notify selection via ARAEditorViewInterface
    let ed_view = unsafe { &*ext.editorViewInterface };
    let regs = [reg];
    let sel_range = ARAContentTimeRange {
        start: 0.25,
        duration: 0.5,
    };
    let view_sel = ARAViewSelection {
        structSize: std::mem::size_of::<ARAViewSelection>(),
        playbackRegionRefsCount: 1,
        playbackRegionRefs: regs.as_ptr(),
        regionSequenceRefsCount: 0,
        regionSequenceRefs: std::ptr::null(),
        timeRange: &sel_range,
    };
    unsafe { (ed_view.notifySelection.unwrap())(ext.editorViewRef, &view_sel) };

    // Store & restore ARA objects archive roundtrip
    let store_filter = ARAStoreObjectsFilter {
        structSize: std::mem::size_of::<ARAStoreObjectsFilter>(),
        documentData: kARATrue,
        audioSourceRefsCount: 1,
        audioSourceRefs: &src,
        audioModificationRefsCount: 0,
        audioModificationRefs: std::ptr::null(),
    };
    assert_eq!(
        unsafe { (dif.storeObjectsToArchive.unwrap())(dref, 1usize as _, &store_filter) },
        kARATrue
    );
    assert!(!host_state.archive_bytes.lock().unwrap().is_empty());

    let restore_filter = ARARestoreObjectsFilter {
        structSize: std::mem::size_of::<ARARestoreObjectsFilter>(),
        documentData: kARATrue,
        audioSourceIDsCount: 0,
        audioSourceArchiveIDs: std::ptr::null(),
        audioSourceCurrentIDs: std::ptr::null(),
        audioModificationIDsCount: 0,
        audioModificationArchiveIDs: std::ptr::null(),
        audioModificationCurrentIDs: std::ptr::null(),
    };
    assert_eq!(
        unsafe { (dif.restoreObjectsFromArchive.unwrap())(dref, 1usize as _, &restore_filter) },
        kARATrue
    );

    // Live AraBridgeServer <-> AraBridgeClient TCP IPC verification
    let client_host = PluginHostBridge::new(HostMode::Vst3Instrument);
    let bridge_client = AraBridgeClient::start(Arc::clone(&client_host));
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut connected_attached = false;
    while Instant::now() < deadline {
        if let Ok(st) = client_host.ara_bridge_status.read()
            && matches!(
                *st,
                AraBridgeUiStatus::Connected {
                    document_attached: true,
                    ..
                }
            )
            && client_host
                .transport
                .read()
                .is_ok_and(|t| !t.ara_tempo_map.is_empty())
        {
            connected_attached = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        connected_attached,
        "Instrument AraBridgeClient failed to connect and receive time axis from ARA Bridge Server"
    );

    let synced_bpm = client_host.transport.read().unwrap().ara_tempo_map[0].bpm;
    assert!((synced_bpm - 128.0).abs() < 0.1, "got synced bpm={synced_bpm}");

    // Verify UI transport command dispatched back over TCP into ARAPlaybackControllerInterface
    bridge_client.request_playback(true);
    bridge_client.request_playhead(2.5);
    bridge_client.request_loop_enabled(true);
    bridge_client.request_loop_range(1.0, 2.0);
    let rpc_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < rpc_deadline {
        let starts = host_state.pb_starts.load(Ordering::Acquire);
        let pos = f64::from_bits(host_state.pb_pos_bits.load(Ordering::Acquire));
        let loop_on = host_state.pb_loop_enabled.load(Ordering::Acquire);
        let cycle = *host_state.pb_cycle_range.lock().unwrap();
        if starts >= 1
            && (pos - 2.5).abs() < 1e-3
            && loop_on
            && (cycle.0 - 1.0).abs() < 1e-3
            && (cycle.1 - 2.0).abs() < 1e-3
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(host_state.pb_starts.load(Ordering::Acquire) >= 1);
    assert!(
        (f64::from_bits(host_state.pb_pos_bits.load(Ordering::Acquire)) - 2.5).abs() < 1e-3
    );
    assert!(host_state.pb_loop_enabled.load(Ordering::Acquire));
    assert_eq!(*host_state.pb_cycle_range.lock().unwrap(), (1.0, 2.0));

    drop(bridge_client);

    // Tear down in spec order
    unsafe {
        (pb_iface.removePlaybackRegion.unwrap())(ext.playbackRendererRef, reg);
        (dif.destroyPlaybackRegion.unwrap())(dref, reg);
        (dif.destroyAudioModification.unwrap())(dref, amod);
        (dif.destroyAudioSource.unwrap())(dref, src);
        (dif.destroyRegionSequence.unwrap())(dref, rseq);
        (dif.destroyMusicalContext.unwrap())(dref, mctx);
        (dif.destroyDocumentController.unwrap())(dref);
        let _ = comp.terminate();
    }
    drop(proc_if);
    drop(entry2);
    drop(comp);
    drop(main_factory);
    drop(factory);
    drop(_dll);
}
