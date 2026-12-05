//! iBasso devices.

pub mod hid8;

use crate::model::DeviceModel;

/// iBasso's USB vendor id.
pub const VENDOR_ID: u16 = 0x2FC6;

/// iBasso models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &hid8::DC_TONFA,
    &hid8::DC_ELITE,
    &hid8::DC07_PRO,
    &hid8::DC07_ULTRA,
    &hid8::DC_NUNCHAKU,
    // HID8 models above this line, report-0x4B protocol (hid64.rs) models below it.
];
