//! iBasso devices.

pub mod hid64;
pub mod hid8;

use crate::model::{DeviceModel, UnsupportedModel};

/// iBasso's USB vendor id.
pub const VENDOR_ID: u16 = 0x2FC6;

/// USB vendor id of iBasso's report-0x4B models (DC04 Ultra, Macchiato, D18).
pub const VENDOR_ID_HID64: u16 = 0x0661;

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
    &hid64::DC04_ULTRA,
    &hid64::MACCHIATO,
    &hid64::D18,
];

/// Why the register-protocol models are not supported (official web app, see `docs/protocols/README.md`),
/// and the same as a label.
const REGISTERS: &str =
    "Its official app writes raw DAC registers and never reads settings back. DACctl sends no register commands.";
const REGISTERS_SUMMARY: &str = "Writes DAC registers";

/// iBasso models dacctl does not support, with the reason, in the order the web app lists them. Product
/// strings are those of the official web app's name map.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    &UnsupportedModel { id: "ibasso.dc04-pro", vendor: "iBasso", name: "DC04 Pro", summary: REGISTERS_SUMMARY, reason: REGISTERS, product_names: &["ibasso-dc04-pro"] },
    &UnsupportedModel { id: "ibasso.macaron", vendor: "iBasso", name: "Macaron", summary: REGISTERS_SUMMARY, reason: REGISTERS, product_names: &["macaron"] },
];
