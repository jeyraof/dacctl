//! MOONDROP DHA15 (MOONDROP x S.M.S.L).
//!
//! Spec: `docs/protocols/moondrop/dha15.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::EqSpec;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile, STANDARD_EQ};

/// The official web app's product id for "DHA15" (288).
pub const PRODUCT_ID_DHA15: u16 = 0x0120;

/// The official app's defaults: 8 bands, no presets of its own.
static DHA15_EQ: EqSpec = STANDARD_EQ;

/// No EQ index (always the PEQ, slot 7 in band frames), a pre-gain the official app writes but never reads
/// (it takes it as 0), and a global gain.
pub(super) static DHA15_PROFILE: Profile =
    Profile { model: &DHA15, peq_index: 7, eq_index: false, pre_gain: PreGain::WriteOnly, global_gain: true };

fn open_dha15() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&DHA15_PROFILE))
}

/// MOONDROP DHA15 (`docs/protocols/moondrop/dha15.md`). Named as on moondroplab.com.
pub static DHA15: DeviceModel = DeviceModel {
    id: "moondrop.dha15",
    vendor: "MOONDROP",
    name: "DHA15",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DHA15 }],
    product_names: &[],
    name_filters: &[],
    settings: &[],
    eq: Some(&DHA15_EQ),
    open: open_dha15,
};
