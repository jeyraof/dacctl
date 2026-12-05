//! FiiO devices. They speak the FiiO HID protocol ([`hid`]); each model is a [`DeviceModel`] for its
//! driver.

pub mod btr25;
pub mod hid;

use crate::model::DeviceModel;

/// FiiO's USB vendor id.
pub const VENDOR_ID: u16 = 0x2972;

/// FiiO models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &btr25::BTR25,
];
