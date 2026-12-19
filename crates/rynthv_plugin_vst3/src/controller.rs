use rynthv_vst3_common::{
    copy_wstring,
    host_ext::HostExtensionHandles,
    read_cstr, read_wstring,
    session::PluginSession,
    stream::{read_stream_all, write_stream_all},
    view::PluginPlugView,
    vst3_util::{
        INVALID_PROGRAM_LIST_ID, ROOT_UNIT_ID, get_midi_cc_assignment, handle_controller_notify,
        midi_string_to_normalized, normalized_to_midi_string, populate_midi_param_info,
        populate_root_unit_info,
    },
};
use rynthvx::plugin::{HostMode, midi::TOTAL_MIDI_PARAMS};
use std::sync::{Arc, Mutex};
use vst3::{
    Class, ComPtr, ComRef,
    Steinberg::{
        FIDString, FUnknown, IBStream, IPlugView, IPluginBaseTrait, TBool,
        Vst::{
            BusDirection, CString, IComponentHandler, IConnectionPoint, IConnectionPointTrait,
            IEditController, IEditController2, IEditController2Trait, IEditControllerTrait,
            IMessage, IMidiMapping, IMidiMappingTrait, IUnitInfo, IUnitInfoTrait, KnobMode,
            MediaType, ParamID, ParamValue, ParameterInfo, ProgramListID, ProgramListInfo,
            String128, TChar, UnitID, UnitInfo,
        },
        int16, int32, kInvalidArgument, kNotImplemented, kResultFalse, kResultOk, tresult,
    },
};

pub struct RynthPluginController {
    session: Mutex<Arc<PluginSession>>,
    handler: Mutex<Option<ComPtr<IComponentHandler>>>,
    peer: Mutex<Option<ComPtr<IConnectionPoint>>>,
}

impl Class for RynthPluginController {
    type Interfaces = (
        IEditController,
        IEditController2,
        IMidiMapping,
        IUnitInfo,
        IConnectionPoint,
    );
}

impl RynthPluginController {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(PluginSession::new(HostMode::Vst3Instrument)),
            handler: Mutex::new(None),
            peer: Mutex::new(None),
        }
    }

    fn current_session(&self) -> Arc<PluginSession> {
        self.session
            .lock()
            .expect("session lock poisoned")
            .clone()
    }
}

impl IPluginBaseTrait for RynthPluginController {
    unsafe fn initialize(&self, context: *mut FUnknown) -> tresult {
        let ext = unsafe { HostExtensionHandles::probe(context) };
        let sess = self.current_session();
        if let Ok(mut slot) = sess.host_ext.lock() {
            *slot = ext.clone();
        }
        if let Ok(mut caps) = sess.host.capabilities.write() {
            *caps = ext.capabilities;
        }
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        if let Ok(mut h) = self.handler.lock() {
            h.take();
        }
        if let Ok(mut p) = self.peer.lock() {
            p.take();
        }
        kResultOk
    }
}

impl IEditControllerTrait for RynthPluginController {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        if state.is_null() {
            return kInvalidArgument;
        }
        let bytes = unsafe { read_stream_all(state) };
        let sess = self.current_session();
        if sess.apply_restored_state(&bytes).is_err() {
            return kResultFalse;
        }
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        if state.is_null() {
            return kInvalidArgument;
        }
        let bytes = unsafe { read_stream_all(state) };
        let sess = self.current_session();
        if sess.apply_restored_state(&bytes).is_err() {
            return kResultFalse;
        }
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let sess = self.current_session();
        let Ok(bytes) = sess.serialize_state() else {
            return kResultFalse;
        };
        if unsafe { write_stream_all(state, &bytes) } {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getParameterCount(&self) -> int32 {
        TOTAL_MIDI_PARAMS as int32
    }

    unsafe fn getParameterInfo(&self, param_index: int32, info: *mut ParameterInfo) -> tresult {
        unsafe { populate_midi_param_info(param_index, info) }
    }

    unsafe fn getParamStringByValue(
        &self,
        id: ParamID,
        value_normalized: ParamValue,
        string: *mut String128,
    ) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        let text = normalized_to_midi_string(id, value_normalized);
        let out = unsafe { &mut *string };
        copy_wstring(&text, out);
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        id: ParamID,
        string: *mut TChar,
        value_normalized: *mut ParamValue,
    ) -> tresult {
        if string.is_null() || value_normalized.is_null() {
            return kInvalidArgument;
        }
        let text = unsafe { read_wstring(string, 128) };
        match midi_string_to_normalized(id, &text) {
            Some(norm) => {
                unsafe { *value_normalized = norm };
                kResultOk
            }
            None => kInvalidArgument,
        }
    }

    unsafe fn normalizedParamToPlain(&self, _id: ParamID, value_normalized: ParamValue) -> ParamValue {
        value_normalized
    }

    unsafe fn plainParamToNormalized(&self, _id: ParamID, plain_value: ParamValue) -> ParamValue {
        plain_value.clamp(0.0, 1.0)
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        self.current_session().host.midi.cc_param_normalized(id)
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        if id as usize >= TOTAL_MIDI_PARAMS {
            return kInvalidArgument;
        }
        self.current_session().host.midi.push_cc_param(id, value);
        kResultOk
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        if let Ok(mut slot) = self.handler.lock() {
            *slot = unsafe { ComRef::from_raw(handler) }.map(|h| h.to_com_ptr());
        }
        self.current_session().set_component_handler(handler);
        kResultOk
    }

    unsafe fn createView(&self, name: FIDString) -> *mut IPlugView {
        if name.is_null() {
            return std::ptr::null_mut();
        }
        if unsafe { read_cstr(name) } != "editor" {
            return std::ptr::null_mut();
        }
        PluginPlugView::new(self.current_session())
            .to_com_ptr::<IPlugView>()
            .map_or(std::ptr::null_mut(), |p| p.into_raw())
    }
}

impl IEditController2Trait for RynthPluginController {
    unsafe fn setKnobMode(&self, _mode: KnobMode) -> tresult {
        kNotImplemented
    }

    unsafe fn openHelp(&self, _only_check: TBool) -> tresult {
        kResultFalse
    }

    unsafe fn openAboutBox(&self, _only_check: TBool) -> tresult {
        kResultFalse
    }
}

impl IMidiMappingTrait for RynthPluginController {
    unsafe fn getMidiControllerAssignment(
        &self,
        bus_index: int32,
        channel: int16,
        midi_controller_number: i16,
        id: *mut ParamID,
    ) -> tresult {
        unsafe { get_midi_cc_assignment(bus_index, channel, midi_controller_number, id) }
    }
}

impl IUnitInfoTrait for RynthPluginController {
    unsafe fn getUnitCount(&self) -> int32 {
        1
    }

    unsafe fn getUnitInfo(&self, unit_index: int32, info: *mut UnitInfo) -> tresult {
        unsafe { populate_root_unit_info(unit_index, info) }
    }

    unsafe fn getProgramListCount(&self) -> int32 {
        0
    }

    unsafe fn getProgramListInfo(&self, _list_index: int32, _info: *mut ProgramListInfo) -> tresult {
        kResultFalse
    }

    unsafe fn getProgramName(
        &self,
        _list_id: ProgramListID,
        _program_index: int32,
        _name: *mut String128,
    ) -> tresult {
        kResultFalse
    }

    unsafe fn getProgramInfo(
        &self,
        _list_id: ProgramListID,
        _program_index: int32,
        _attribute_id: CString,
        _attribute_value: *mut String128,
    ) -> tresult {
        kResultFalse
    }

    unsafe fn hasProgramPitchNames(&self, _list_id: ProgramListID, _program_index: int32) -> tresult {
        kResultFalse
    }

    unsafe fn getProgramPitchName(
        &self,
        _list_id: ProgramListID,
        _program_index: int32,
        _midi_pitch: int16,
        _name: *mut String128,
    ) -> tresult {
        kResultFalse
    }

    unsafe fn getSelectedUnit(&self) -> UnitID {
        ROOT_UNIT_ID
    }

    unsafe fn selectUnit(&self, unit_id: UnitID) -> tresult {
        if unit_id == ROOT_UNIT_ID {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn getUnitByBus(
        &self,
        _type: MediaType,
        _dir: BusDirection,
        _bus_index: int32,
        _channel: int32,
        unit_id: *mut UnitID,
    ) -> tresult {
        if unit_id.is_null() {
            return kInvalidArgument;
        }
        let _ = INVALID_PROGRAM_LIST_ID;
        unsafe { *unit_id = ROOT_UNIT_ID };
        kResultOk
    }

    unsafe fn setUnitProgramData(
        &self,
        _list_or_unit_id: int32,
        _program_index: int32,
        _data: *mut IBStream,
    ) -> tresult {
        kResultFalse
    }
}

impl IConnectionPointTrait for RynthPluginController {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        if other.is_null() {
            return kInvalidArgument;
        }
        if let Ok(mut p) = self.peer.lock() {
            *p = unsafe { ComRef::from_raw(other) }.map(|r| r.to_com_ptr());
        }
        kResultOk
    }

    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        if let Ok(mut p) = self.peer.lock() {
            p.take();
        }
        kResultOk
    }

    unsafe fn notify(&self, message: *mut IMessage) -> tresult {
        unsafe { handle_controller_notify(message, &self.session, &self.handler) }
    }
}
