//! MOONDROP DAWN PRO 2.
//!
//! Spec: `docs/protocols/moondrop/dawn-pro-2.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::EqSpec;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile, STANDARD_EQ};

/// The official web app's product id for "DAWN PRO2" (285).
pub const PRODUCT_ID_DAWN_PRO_2: u16 = 0x011D;

/// The official app's defaults: 8 bands, no presets of its own.
static DAWN_PRO_2_EQ: EqSpec = STANDARD_EQ;

/// An EQ index (the PEQ is slot 7) without named presets, a pre-gain and a global gain (official app).
pub(super) static DAWN_PRO_2_PROFILE: Profile =
    Profile { model: &DAWN_PRO_2, peq_index: 7, eq_index: true, pre_gain: PreGain::ReadWrite, global_gain: true };

fn open_dawn_pro_2() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&DAWN_PRO_2_PROFILE))
}

/// MOONDROP DAWN PRO 2 (`docs/protocols/moondrop/dawn-pro-2.md`). Named as on moondroplab.com.
pub static DAWN_PRO_2: DeviceModel = DeviceModel {
    id: "moondrop.dawn-pro-2",
    vendor: "MOONDROP",
    name: "DAWN PRO 2",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DAWN_PRO_2 }],
    product_names: &[],
    name_filters: &[],
    settings: &[],
    eq: Some(&DAWN_PRO_2_EQ),
    open: open_dawn_pro_2,
};
