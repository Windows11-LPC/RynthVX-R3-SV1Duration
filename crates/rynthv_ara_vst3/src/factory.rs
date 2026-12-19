use crate::{
    ara_doc::ara_factory,
    component::RynthAraProcessor,
    controller::RynthAraController,
    ids::{
        ARA_FACTORY_CLASS_NAME, ARA_MAIN_FACTORY_CID, COMPATIBILITY_CID, COMPATIBILITY_NAME,
        CONTROLLER_CID, CONTROLLER_NAME, PLUGIN_NAME, PROCESSOR_CID, SDK_VERSION_STR,
        VENDOR_EMAIL, VENDOR_NAME, VENDOR_URL, VERSION_STR,
    },
};
use ara2_sys::{ARAFactory, IMainFactory, IMainFactoryTrait, kARAMainFactoryClass};
use rynthv_vst3_common::{
    copy_cstring, copy_wstring, stream::write_stream_all, vst3_util::compare_cid,
};
use std::ffi::c_void;
use vst3::{
    Class, ComWrapper,
    Steinberg::{
        FIDString, FUnknown, IBStream, IPluginCompatibility, IPluginCompatibilityTrait,
        IPluginFactory, IPluginFactory2, IPluginFactory2Trait, IPluginFactory3,
        IPluginFactory3Trait, IPluginFactoryTrait, PClassInfo, PClassInfo2, PClassInfoW,
        PClassInfo_, PFactoryInfo, PFactoryInfo_, TUID, int32, kInvalidArgument, kNoInterface,
        kResultFalse, kResultOk, tresult, uint32,
    },
};

struct RynthAraMainFactory;

impl Class for RynthAraMainFactory {
    type Interfaces = (IMainFactory,);
}

impl IMainFactoryTrait for RynthAraMainFactory {
    unsafe fn getFactory(&self) -> *const ARAFactory {
        ara_factory()
    }
}

struct RynthAraCompatibility;

impl Class for RynthAraCompatibility {
    type Interfaces = (IPluginCompatibility,);
}

impl IPluginCompatibilityTrait for RynthAraCompatibility {
    unsafe fn getCompatibilityJSON(&self, stream: *mut IBStream) -> tresult {
        if unsafe { write_stream_all(stream, b"[]") } {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

pub struct RynthAraFactory;

impl Class for RynthAraFactory {
    type Interfaces = (IPluginFactory, IPluginFactory2, IPluginFactory3);
}

impl RynthAraFactory {
    pub fn new() -> Self {
        Self
    }

    fn class_meta(index: int32) -> Option<(TUID, &'static str, &'static str, &'static str)> {
        match index {
            0 => Some((PROCESSOR_CID, "Audio Module Class", PLUGIN_NAME, "Fx|Tools")),
            1 => Some((
                CONTROLLER_CID,
                "Component Controller Class",
                CONTROLLER_NAME,
                "",
            )),
            2 => Some((
                ARA_MAIN_FACTORY_CID,
                kARAMainFactoryClass,
                ARA_FACTORY_CLASS_NAME,
                "",
            )),
            3 => Some((
                COMPATIBILITY_CID,
                "Plugin Compatibility Class",
                COMPATIBILITY_NAME,
                "",
            )),
            _ => None,
        }
    }
}

impl IPluginFactoryTrait for RynthAraFactory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        let out = unsafe { &mut *info };
        copy_cstring(VENDOR_NAME, &mut out.vendor);
        copy_cstring(VENDOR_URL, &mut out.url);
        copy_cstring(VENDOR_EMAIL, &mut out.email);
        out.flags = PFactoryInfo_::FactoryFlags_::kUnicode;
        kResultOk
    }

    unsafe fn countClasses(&self) -> int32 {
        4
    }

    unsafe fn getClassInfo(&self, index: int32, info: *mut PClassInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        let Some((cid, category, name, _)) = Self::class_meta(index) else {
            return kInvalidArgument;
        };
        let out = unsafe { &mut *info };
        out.cid = cid;
        out.cardinality = PClassInfo_::ClassCardinality_::kManyInstances;
        copy_cstring(category, &mut out.category);
        copy_cstring(name, &mut out.name);
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        if cid.is_null() || iid.is_null() || obj.is_null() {
            return kInvalidArgument;
        }
        unsafe { *obj = std::ptr::null_mut() };

        let unknown: Option<vst3::ComPtr<FUnknown>> = if compare_cid(cid, &PROCESSOR_CID) {
            ComWrapper::new(RynthAraProcessor::new()).to_com_ptr()
        } else if compare_cid(cid, &CONTROLLER_CID) {
            ComWrapper::new(RynthAraController::new()).to_com_ptr()
        } else if compare_cid(cid, &ARA_MAIN_FACTORY_CID) {
            ComWrapper::new(RynthAraMainFactory).to_com_ptr()
        } else if compare_cid(cid, &COMPATIBILITY_CID) {
            ComWrapper::new(RynthAraCompatibility).to_com_ptr()
        } else {
            return kInvalidArgument;
        };

        let Some(unk) = unknown else {
            return kNoInterface;
        };
        let raw_unk = unk.into_raw();
        let res = unsafe { ((*(*raw_unk).vtbl).queryInterface)(raw_unk, iid.cast::<TUID>(), obj) };
        unsafe { ((*(*raw_unk).vtbl).release)(raw_unk) };
        res
    }
}

impl IPluginFactory2Trait for RynthAraFactory {
    unsafe fn getClassInfo2(&self, index: int32, info: *mut PClassInfo2) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        let Some((cid, category, name, sub)) = Self::class_meta(index) else {
            return kInvalidArgument;
        };
        let out = unsafe { &mut *info };
        out.cid = cid;
        out.cardinality = PClassInfo_::ClassCardinality_::kManyInstances;
        copy_cstring(category, &mut out.category);
        copy_cstring(name, &mut out.name);
        out.classFlags = if index == 0 { 1 } else { 0 } as uint32;
        copy_cstring(sub, &mut out.subCategories);
        copy_cstring(VENDOR_NAME, &mut out.vendor);
        copy_cstring(VERSION_STR, &mut out.version);
        copy_cstring(SDK_VERSION_STR, &mut out.sdkVersion);
        kResultOk
    }
}

impl IPluginFactory3Trait for RynthAraFactory {
    unsafe fn getClassInfoUnicode(&self, index: int32, info: *mut PClassInfoW) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        let Some((cid, category, name, sub)) = Self::class_meta(index) else {
            return kInvalidArgument;
        };
        let out = unsafe { &mut *info };
        out.cid = cid;
        out.cardinality = PClassInfo_::ClassCardinality_::kManyInstances;
        copy_cstring(category, &mut out.category);
        copy_wstring(name, &mut out.name);
        out.classFlags = if index == 0 { 1 } else { 0 } as uint32;
        copy_cstring(sub, &mut out.subCategories);
        copy_wstring(VENDOR_NAME, &mut out.vendor);
        copy_wstring(VERSION_STR, &mut out.version);
        copy_wstring(SDK_VERSION_STR, &mut out.sdkVersion);
        kResultOk
    }

    unsafe fn setHostContext(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
}
