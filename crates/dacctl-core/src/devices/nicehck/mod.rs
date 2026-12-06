//! NiceHCK devices. They speak the WalkPlay protocol ([`super::walkplay`]); each model is a profile
//! for it.

pub mod octave;

use crate::model::{DeviceModel, UnsupportedModel};

/// USB vendor id of NiceHCK's devices (WalkPlay's; other brands' WalkPlay devices share it).
pub const VENDOR_ID: u16 = 0x3302;

/// NiceHCK models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &octave::OCTAVE,
];

/// Why the models below are not supported (official web tool, see `docs/protocols/README.md`), and the same
/// as a label.
const SERVER_ONLY: &str =
    "Its USB ids, features and EQ limits exist only in NiceHCK's online service, which DACctl doesn't use.";
const SERVER_ONLY_SUMMARY: &str = "Needs NiceHCK's server";

/// NiceHCK models dacctl does not support, with the reason, in the order the web app lists them. Their
/// product strings are unknown.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    &UnsupportedModel { id: "nicehck.stringsnow", vendor: "NiceHCK", name: "StringSnow", summary: SERVER_ONLY_SUMMARY, reason: SERVER_ONLY, product_names: &[] },
    &UnsupportedModel { id: "nicehck.tears", vendor: "NiceHCK", name: "Tears", summary: SERVER_ONLY_SUMMARY, reason: SERVER_ONLY, product_names: &[] },
    &UnsupportedModel { id: "nicehck.yuandao-10th", vendor: "NiceHCK", name: "Yuandao 10th Anniversary Edition", summary: SERVER_ONLY_SUMMARY, reason: SERVER_ONLY, product_names: &[] },
];
