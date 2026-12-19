#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc)]

mod controller;
mod factory;
mod ids;
mod processor;

use factory::RynthPluginFactory;
use std::ffi::c_void;
use vst3::{ComWrapper, Steinberg::IPluginFactory};

#[unsafe(no_mangle)]
pub unsafe extern "system" fn InitDll() -> bool {
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn ExitDll() -> bool {
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn GetPluginFactory() -> *mut c_void {
    ComWrapper::new(RynthPluginFactory::new())
        .to_com_ptr::<IPluginFactory>()
        .map_or(std::ptr::null_mut(), |p| p.into_raw().cast())
}
