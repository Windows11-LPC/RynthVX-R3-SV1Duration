use rynthvx::plugin::{HostCapabilities, HostTempoPoint};
use std::ffi::{CString, c_char, c_void};
use vst3::{
    ComRef, Interface,
    Steinberg::{
        FUnknown, FUnknownVtbl, TUID, Vst::{IHostApplication, IHostApplicationTrait, String128},
        kResultOk,
    },
    uid,
};

/// REAPER `IReaperHostApplication` IID `{79655E36-77EE-4267-A573-FEF74912C27C}`.
pub const REAPER_HOST_IID: TUID = uid(0x79655E36, 0x77EE4267, 0xA573FEF7, 0x4912C27C);

/// FL Studio / Image-Line VST3 host extension IIDs.
pub const FL_HOST_IID_1: TUID = uid(0x0012CD4B, 0x4BC94A56, 0x8DDCAC2A, 0x6D6A3B87);
pub const FL_HOST_IID_2: TUID = uid(0x252EBF63, 0x559E403D, 0x94B1097D, 0x344E3B7F);
pub const PRESONUS_HOST_IID: TUID = uid(0x4A5DCADF, 0x176C4404, 0xB56232CD, 0x8915B606);

#[repr(C)]
struct IReaperHostVtbl {
    base: FUnknownVtbl,
    get_reaper_api:
        unsafe extern "system" fn(this: *mut IReaperHost, funcname: *const c_char) -> *mut c_void,
}

#[repr(C)]
struct IReaperHost {
    vtbl: *const IReaperHostVtbl,
}

struct ComUnknown(*mut FUnknown);

unsafe impl Send for ComUnknown {}
unsafe impl Sync for ComUnknown {}

impl ComUnknown {
    unsafe fn from_raw(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr.cast()))
        }
    }

    unsafe fn vtbl_slot(&self, slot: usize) -> *const c_void {
        let slots = unsafe { *self.0.cast::<*const *const c_void>() };
        if slots.is_null() {
            std::ptr::null()
        } else {
            unsafe { *slots.add(slot) }
        }
    }
}

impl Clone for ComUnknown {
    fn clone(&self) -> Self {
        unsafe { ((*(*self.0).vtbl).addRef)(self.0) };
        Self(self.0)
    }
}

impl Drop for ComUnknown {
    fn drop(&mut self) {
        unsafe { ((*(*self.0).vtbl).release)(self.0) };
    }
}

unsafe fn query_raw_unknown(context: *mut FUnknown, iid: &TUID) -> Option<ComUnknown> {
    let mut ptr = std::ptr::null_mut();
    let query_fn = unsafe { (*(*context).vtbl).queryInterface };
    if unsafe { query_fn(context, iid, &mut ptr) } == kResultOk && !ptr.is_null() {
        unsafe { ComUnknown::from_raw(ptr) }
    } else {
        None
    }
}

#[cfg(windows)]
fn host_exe_is_fl_studio() -> bool {
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buf = [0_u16; 520];
    let len = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    if len == 0 || len >= buf.len() {
        return false;
    }
    let full = String::from_utf16_lossy(&buf[..len]);
    let file = full
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    file == "fl.exe"
        || file.starts_with("fl64")
        || file.starts_with("fl (")
        || file.starts_with("flstudio")
        || file.starts_with("ilbridge.")
}

#[cfg(not(windows))]
fn host_exe_is_fl_studio() -> bool {
    false
}

#[derive(Clone, Default)]
pub struct HostExtensionHandles {
    pub capabilities: HostCapabilities,
    reaper_play: Option<unsafe extern "C" fn()>,
    reaper_stop: Option<unsafe extern "C" fn()>,
    reaper_set_cur_pos: Option<unsafe extern "C" fn(f64, bool, bool)>,
    reaper_get_set_repeat: Option<unsafe extern "C" fn(i32) -> i32>,
    reaper_count_tempo_markers: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    reaper_get_tempo_marker: Option<
        unsafe extern "C" fn(
            *mut c_void,
            i32,
            *mut f64,
            *mut i32,
            *mut f64,
            *mut f64,
            *mut i32,
            *mut i32,
            *mut bool,
        ) -> bool,
    >,
    reaper_time_to_qn: Option<unsafe extern "C" fn(*mut c_void, f64) -> f64>,
    fl_ppq: Option<ComUnknown>,
    fl_transport: Option<ComUnknown>,
    fl_tempo: Option<ComUnknown>,
}

unsafe impl Send for HostExtensionHandles {}
unsafe impl Sync for HostExtensionHandles {}

impl HostExtensionHandles {
    pub unsafe fn probe(context: *mut FUnknown) -> Self {
        let mut handles = Self::default();
        if context.is_null() {
            return handles;
        }
        let mut host_name = String::new();
        let mut host_ptr = std::ptr::null_mut();
        let host_guid = <IHostApplication as Interface>::IID;
        let query_fn = unsafe { (*(*context).vtbl).queryInterface };
        if unsafe { query_fn(context, host_guid.as_ptr() as *const TUID, &mut host_ptr) }
            == kResultOk
            && !host_ptr.is_null()
        {
            if let Some(host_app) =
                unsafe { ComRef::from_raw(host_ptr.cast::<IHostApplication>()) }
            {
                let mut name_buf: String128 = [0; 128];
                if unsafe { host_app.getName(&mut name_buf) } == kResultOk {
                    host_name = unsafe { crate::read_wstring(name_buf.as_ptr(), name_buf.len()) };
                }
            }
            unsafe { ((*(*host_ptr.cast::<FUnknown>()).vtbl).release)(host_ptr.cast()) };
        }

        // Probe REAPER extension API.
        let mut reaper_ptr = std::ptr::null_mut();
        let has_reaper =
            unsafe { query_fn(context, &REAPER_HOST_IID, &mut reaper_ptr) } == kResultOk
                && !reaper_ptr.is_null();
        if has_reaper {
            let reaper = reaper_ptr.cast::<IReaperHost>();
            let resolve = |sym: &str| -> *mut c_void {
                let c_name = CString::new(sym).unwrap_or_default();
                unsafe { ((*(*reaper).vtbl).get_reaper_api)(reaper, c_name.as_ptr()) }
            };
            let play = resolve("CSurf_OnPlay");
            let stop = resolve("CSurf_OnStop");
            let pos = resolve("SetEditCurPos");
            let rep = resolve("GetSetRepeat");
            let count_tempo = resolve("CountTempoTimeSigMarkers");
            let get_tempo = resolve("GetTempoTimeSigMarker");
            let time_to_qn = resolve("TimeMap2_timeToQN");
            if !play.is_null() {
                handles.reaper_play = Some(unsafe { std::mem::transmute(play) });
            }
            if !stop.is_null() {
                handles.reaper_stop = Some(unsafe { std::mem::transmute(stop) });
            }
            if !pos.is_null() {
                handles.reaper_set_cur_pos = Some(unsafe { std::mem::transmute(pos) });
            }
            if !rep.is_null() {
                handles.reaper_get_set_repeat = Some(unsafe { std::mem::transmute(rep) });
            }
            if !count_tempo.is_null() && !get_tempo.is_null() && !time_to_qn.is_null() {
                handles.reaper_count_tempo_markers = Some(unsafe { std::mem::transmute(count_tempo) });
                handles.reaper_get_tempo_marker = Some(unsafe { std::mem::transmute(get_tempo) });
                handles.reaper_time_to_qn = Some(unsafe { std::mem::transmute(time_to_qn) });
            }
            unsafe { ((*(*reaper_ptr.cast::<FUnknown>()).vtbl).release)(reaper_ptr.cast()) };
        }

        // Retain FL Studio extension interfaces for native FL Studio Link transport/tempo sync.
        let fl_ppq = unsafe { query_raw_unknown(context, &FL_HOST_IID_1) };
        let fl_transport = unsafe { query_raw_unknown(context, &FL_HOST_IID_2) };
        let fl_tempo = unsafe { query_raw_unknown(context, &PRESONUS_HOST_IID) };
        let has_fl_ext = fl_ppq.is_some() || fl_transport.is_some();

        let is_fl = has_fl_ext
            || host_name.to_ascii_lowercase().contains("fl studio")
            || host_exe_is_fl_studio();

        handles.fl_ppq = fl_ppq;
        handles.fl_transport = fl_transport;
        handles.fl_tempo = if is_fl { fl_tempo } else { None };
        handles.capabilities = HostCapabilities {
            has_reaper_api: has_reaper,
            has_fl_studio_host: is_fl,
            ara_enabled: false,
            host_name,
        };
        handles
    }

    pub fn fl_ppq(&self) -> f64 {
        let Some(iface) = self.fl_ppq.as_ref() else {
            return 96.0;
        };
        let slot = unsafe { iface.vtbl_slot(3) };
        if slot.is_null() {
            return 96.0;
        }
        let f: unsafe extern "system" fn(*mut FUnknown) -> i32 =
            unsafe { std::mem::transmute(slot) };
        let ppq = unsafe { f(iface.0) };
        if ppq > 0 { f64::from(ppq) } else { 96.0 }
    }

    pub fn request_playback(&self, playing: bool) -> bool {
        if playing {
            if let Some(f) = self.reaper_play {
                unsafe { f() };
                return true;
            }
        } else if let Some(f) = self.reaper_stop {
            unsafe { f() };
            return true;
        }
        if let Some(fl) = self.fl_transport.as_ref() {
            let slot_idx = if playing { 5 } else { 8 }; // +0x28 play, +0x40 pause/stop
            let slot = unsafe { fl.vtbl_slot(slot_idx) };
            if !slot.is_null() {
                let f: unsafe extern "system" fn(*mut FUnknown) =
                    unsafe { std::mem::transmute(slot) };
                unsafe { f(fl.0) };
                return true;
            }
        }
        false
    }

    pub fn request_playhead(&self, seconds: f64, beats: Option<f64>) -> bool {
        if let Some(f) = self.reaper_set_cur_pos {
            unsafe { f(seconds.max(0.0), false, false) };
            return true;
        }
        if let (Some(fl), Some(q)) = (self.fl_transport.as_ref(), beats) {
            let slot = unsafe { fl.vtbl_slot(4) }; // +0x20 setPlayhead(ticks_f64)
            if !slot.is_null() {
                let ticks = (q.max(0.0) * self.fl_ppq()).floor();
                let f: unsafe extern "system" fn(*mut FUnknown, f64) =
                    unsafe { std::mem::transmute(slot) };
                unsafe { f(fl.0, ticks) };
                return true;
            }
        }
        false
    }

    pub fn request_loop(&self, enabled: bool) -> bool {
        if let Some(f) = self.reaper_get_set_repeat {
            unsafe { f(if enabled { 1 } else { 0 }) };
            true
        } else {
            false
        }
    }

    pub fn request_loop_range(&self, start_beats: f64, end_beats: f64) -> bool {
        let Some(fl) = self.fl_transport.as_ref() else {
            return false;
        };
        let slot = unsafe { fl.vtbl_slot(9) }; // +0x48 setLoopRange(start_ticks, end_ticks)
        if slot.is_null() {
            return false;
        }
        let ppq = self.fl_ppq();
        let s = (start_beats.max(0.0) * ppq).floor();
        let e = (end_beats.max(start_beats) * ppq).floor();
        let f: unsafe extern "system" fn(*mut FUnknown, f64, f64) =
            unsafe { std::mem::transmute(slot) };
        unsafe { f(fl.0, s, e) };
        true
    }

    pub fn read_fl_tempo_map(&self) -> Vec<HostTempoPoint> {
        let (Some(_), Some(tempo_iface)) = (self.fl_ppq.as_ref(), self.fl_tempo.as_ref()) else {
            return Vec::new();
        };
        let count_slot = unsafe { tempo_iface.vtbl_slot(3) };
        let point_slot = unsafe { tempo_iface.vtbl_slot(4) };
        if count_slot.is_null() || point_slot.is_null() {
            return Vec::new();
        }
        let get_count: unsafe extern "system" fn(*mut FUnknown) -> i32 =
            unsafe { std::mem::transmute(count_slot) };
        let get_point: unsafe extern "system" fn(*mut FUnknown, usize, *mut [f64; 2]) =
            unsafe { std::mem::transmute(point_slot) };

        let count = unsafe { get_count(tempo_iface.0) }.clamp(0, 262_144) as usize;
        if count == 0 {
            return Vec::new();
        }
        let ppq = self.fl_ppq().max(1.0);
        let mut points = Vec::new();
        let min_bpm_step = if count > 1024 { 0.05 } else { 0.0005 };
        let mut last_bpm: Option<f64> = None;
        for idx in 0..count {
            let mut raw = [0.0_f64; 2];
            unsafe { get_point(tempo_iface.0, idx, &mut raw) };
            if raw[0].is_finite() && raw[1].is_finite() && raw[1] > 0.0 {
                let bpm = raw[1].clamp(20.0, 999.0);
                if idx + 1 < count && last_bpm.is_some_and(|prev| (prev - bpm).abs() < min_bpm_step) {
                    continue;
                }
                last_bpm = Some(bpm);
                points.push(HostTempoPoint {
                    position_quarters: (raw[0].max(0.0)) / ppq,
                    bpm,
                });
            }
        }
        points
    }

    pub fn read_reaper_tempo_map(&self) -> Vec<HostTempoPoint> {
        let (Some(count_fn), Some(get_fn), Some(time_to_qn)) = (
            self.reaper_count_tempo_markers,
            self.reaper_get_tempo_marker,
            self.reaper_time_to_qn,
        ) else {
            return Vec::new();
        };
        let count = unsafe { count_fn(std::ptr::null_mut()) }.clamp(0, 16_384);
        if count <= 0 {
            return Vec::new();
        }
        let mut points = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let mut timepos = 0.0_f64;
            let mut measure = 0_i32;
            let mut beat = 0.0_f64;
            let mut bpm = 0.0_f64;
            let mut ts_num = 0_i32;
            let mut ts_den = 0_i32;
            let mut linear = false;
            let ok = unsafe {
                get_fn(
                    std::ptr::null_mut(),
                    idx,
                    &mut timepos,
                    &mut measure,
                    &mut beat,
                    &mut bpm,
                    &mut ts_num,
                    &mut ts_den,
                    &mut linear,
                )
            };
            if ok && timepos.is_finite() && bpm.is_finite() && bpm > 0.0 {
                let q = unsafe { time_to_qn(std::ptr::null_mut(), timepos) };
                if q.is_finite() {
                    points.push(HostTempoPoint {
                        position_quarters: q.max(0.0),
                        bpm: bpm.clamp(20.0, 999.0),
                    });
                }
            }
        }
        points
    }
}
