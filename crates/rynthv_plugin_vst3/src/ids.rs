use vst3::{Steinberg::TUID, uid};

/// RynthVX VST3 Instrument Processor CID `{52594E54-4856-5031-8F1A-4B2C90010001}`.
pub const PROCESSOR_CID: TUID = uid(0x5259_4E54, 0x4856_5031, 0x8F1A_4B2C, 0x9001_0001);

/// RynthVX VST3 Instrument Controller CID `{52594E54-4856-4331-8F1A-4B2C90010002}`.
pub const CONTROLLER_CID: TUID = uid(0x5259_4E54, 0x4856_4331, 0x8F1A_4B2C, 0x9001_0002);

/// RynthVX VST3 Instrument Compatibility CID `{52594E54-4856-4D31-8F1A-4B2C90010003}`.
pub const COMPATIBILITY_CID: TUID = uid(0x5259_4E54, 0x4856_4D31, 0x8F1A_4B2C, 0x9001_0003);

pub const PLUGIN_NAME: &str = "RynthVX Plugin";
pub const CONTROLLER_NAME: &str = "RynthVX Plugin Controller";
pub const COMPATIBILITY_NAME: &str = "RynthVX Plugin Compatibility";
pub const VENDOR_NAME: &str = "RynthV";
pub const VENDOR_URL: &str = "https://github.com/rynthv";
pub const VENDOR_EMAIL: &str = "support@rynthv.local";
pub const VERSION_STR: &str = "1.0.0";
pub const SDK_VERSION_STR: &str = "VST 3.7.9";
