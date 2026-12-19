#![allow(non_snake_case)]
#![allow(clippy::missing_safety_doc)]

mod ara_doc;
mod ara_model;
mod component;
mod controller;
mod factory;
mod ids;

use factory::RynthAraFactory;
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
    ComWrapper::new(RynthAraFactory::new())
        .to_com_ptr::<IPluginFactory>()
        .map_or(std::ptr::null_mut(), |p| p.into_raw().cast())
}
