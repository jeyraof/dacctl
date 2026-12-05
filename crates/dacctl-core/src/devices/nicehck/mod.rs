//! NiceHCK devices. They speak the WalkPlay protocol ([`super::walkplay`]); each model is a profile
//! for it.

pub mod octave;

use crate::model::DeviceModel;

/// USB vendor id of NiceHCK's devices (WalkPlay's; other brands' WalkPlay devices share it).
pub const VENDOR_ID: u16 = 0x3302;

/// NiceHCK models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &octave::OCTAVE,
];
