use vst3::{Steinberg::TUID, uid};

/// RynthVX ARA2 FX Processor CID `{52594E54-4856-4131-9E2B-5C3DA0010001}`.
pub const PROCESSOR_CID: TUID = uid(0x5259_4E54, 0x4856_4131, 0x9E2B_5C3D, 0xA001_0001);

/// RynthVX ARA2 FX Controller CID `{52594E54-4856-4132-9E2B-5C3DA0010002}`.
pub const CONTROLLER_CID: TUID = uid(0x5259_4E54, 0x4856_4132, 0x9E2B_5C3D, 0xA001_0002);

/// RynthVX ARA Main Factory Class CID `{52594E54-4856-4133-9E2B-5C3DA0010003}`.
pub const ARA_MAIN_FACTORY_CID: TUID = uid(0x5259_4E54, 0x4856_4133, 0x9E2B_5C3D, 0xA001_0003);

/// RynthVX ARA Compatibility Class CID `{52594E54-4856-4134-9E2B-5C3DA0010004}`.
pub const COMPATIBILITY_CID: TUID = uid(0x5259_4E54, 0x4856_4134, 0x9E2B_5C3D, 0xA001_0004);

pub const PLUGIN_NAME: &str = "RynthVX ARA";
pub const CONTROLLER_NAME: &str = "RynthVX ARA Controller";
pub const ARA_FACTORY_CLASS_NAME: &str = "RynthVX ARA Main Factory";
pub const COMPATIBILITY_NAME: &str = "RynthVX ARA Compatibility";
pub const VENDOR_NAME: &str = "RynthV";
pub const VENDOR_URL: &str = "https://github.com/rynthv";
pub const VENDOR_EMAIL: &str = "support@rynthv.local";
pub const VERSION_STR: &str = "1.0.0";
pub const SDK_VERSION_STR: &str = "VST 3.7.9";
