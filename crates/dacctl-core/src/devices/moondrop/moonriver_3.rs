//! MOONDROP MOONRIVER3.
//!
//! Spec: `docs/protocols/moondrop/moonriver-3.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::EqSpec;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile, STANDARD_EQ};

/// The official web app's product id for "MOONRIVER 3" (17370).
pub const PRODUCT_ID_MOONRIVER_3: u16 = 0x43DA;

/// The official app's defaults: 8 bands, no presets of its own.
static MOONRIVER_3_EQ: EqSpec = STANDARD_EQ;

/// An EQ index (the PEQ is slot 7) without named presets, a pre-gain and a global gain (official app).
pub(super) static MOONRIVER_3_PROFILE: Profile =
    Profile { model: &MOONRIVER_3, peq_index: 7, eq_index: true, pre_gain: PreGain::ReadWrite, global_gain: true };

fn open_moonriver_3() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&MOONRIVER_3_PROFILE))
}

/// MOONDROP MOONRIVER3 (`docs/protocols/moondrop/moonriver-3.md`). Named as on moondroplab.com.
pub static MOONRIVER_3: DeviceModel = DeviceModel {
    id: "moondrop.moonriver-3",
    vendor: "MOONDROP",
    name: "MOONRIVER3",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_MOONRIVER_3 }],
    product_names: &[],
    name_filters: &[],
    settings: &[],
    eq: Some(&MOONRIVER_3_EQ),
    open: open_moonriver_3,
};
