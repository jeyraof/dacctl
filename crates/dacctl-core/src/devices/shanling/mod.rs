//! SHANLING devices. The official control software is the "USB Control" screen of SHANLING's Eddict Player
//! for Android (`docs/protocols/shanling/overview.md`).
//!
//! SHANLING's USB DACs use XMOS's vendor id, which many other brands share, and several of them share a
//! PID, so no model lists the vendor id in `hid_ids`: each is found by the PIDs the official app accepts
//! for it (`name_filters`) and its USB product string.

pub mod aa55;
#[cfg(test)]
mod aa55_testing;
pub mod c7a3;
pub mod eh3;
pub mod eh50;
pub mod h0;
pub mod h7;
pub mod ua1_ii;
pub mod ua6;
pub mod ua7;

use crate::model::{DeviceModel, UnsupportedModel};

/// XMOS's USB vendor id, which SHANLING's USB DACs use (`Config.USB_SHANLING_VID` in the official app).
pub const VENDOR_ID: u16 = 0x20B1;

/// The two PIDs the official app accepts for both the UA6 and the UA6 II, which it tells apart by the
/// product string. Which PID each model has is not known.
pub const PRODUCT_ID_UA6_A: u16 = 0x3039;
pub const PRODUCT_ID_UA6_B: u16 = 0x303A;
/// The PIDs the official app opens for the UA7 and the UA1 II.
pub const PRODUCT_ID_UA7: u16 = 0x3021;
pub const PRODUCT_ID_UA1_II: u16 = 0x3033;

/// The PID the official app opens for the H7, H5, H2, H0 and EH3 (and the EH50 and UA1s), which it tells
/// apart by the product string.
pub const PRODUCT_ID_H_SERIES: u16 = 0x301F;

/// SHANLING models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &ua6::UA6,
    &ua6::UA6_II,
    &ua7::UA7,
    &ua1_ii::UA1_II,
    &h7::H7,
    &h7::H5,
    &h7::H2,
    &h0::H0,
    &eh3::EH3,
    &eh50::EH50,
];

/// Why the vendor-request models are not supported (official app, see `docs/protocols/README.md`), and the
/// same as a label.
const VENDOR_REQUESTS: &str =
    "Its official app controls it with USB vendor requests, not HID reports. DACctl's web app speaks WebHID only.";
const VENDOR_REQUESTS_SUMMARY: &str = "Vendor requests, not HID";

/// Why the UA Mini is not supported, and the same as a label.
const REGISTERS: &str =
    "Its official app writes raw codec registers and USB-chip EEPROM over I2C. DACctl sends no register commands.";
const REGISTERS_SUMMARY: &str = "Writes codec registers";

/// SHANLING models dacctl does not support, with the reason, in the order the web app lists them. Product
/// strings are those the official app matches.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    &UnsupportedModel { id: "shanling.ua1", vendor: "SHANLING", name: "UA1", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA1"] },
    &UnsupportedModel { id: "shanling.ua1-pro", vendor: "SHANLING", name: "UA1 Pro", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA1 Pro"] },
    &UnsupportedModel { id: "shanling.ua2", vendor: "SHANLING", name: "UA2", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA2"] },
    &UnsupportedModel { id: "shanling.ua3", vendor: "SHANLING", name: "UA3", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA3"] },
    &UnsupportedModel { id: "shanling.ua1s", vendor: "SHANLING", name: "UA1s", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA1s"] },
    &UnsupportedModel { id: "shanling.ua1-plus", vendor: "SHANLING", name: "UA1 Plus", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA1 Plus"] },
    &UnsupportedModel { id: "shanling.ua2-plus", vendor: "SHANLING", name: "UA2 Plus", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA2 Plus"] },
    &UnsupportedModel { id: "shanling.ua4", vendor: "SHANLING", name: "UA4", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA4"] },
    &UnsupportedModel { id: "shanling.ua5", vendor: "SHANLING", name: "UA5", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["Shanling UA5"] },
    &UnsupportedModel { id: "shanling.ua-mini", vendor: "SHANLING", name: "UA Mini", summary: REGISTERS_SUMMARY, reason: REGISTERS, product_names: &["Shanling UA Mini"] },
];
