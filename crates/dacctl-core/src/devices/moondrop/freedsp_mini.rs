//! MOONDROP FreeDSP Mini.
//!
//! Spec: `docs/protocols/moondrop/freedsp-mini.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::freedsp_pro::{FREEDSP_EQ, FREEDSP_SETTINGS};
use super::hid::{MoondropDriver, PreGain, Profile};

/// The official web app's product id for "FreeDSP Mini" (39124).
pub const PRODUCT_ID_FREEDSP_MINI: u16 = 0x98D4;

/// The FREEDSP PRO's presets, with a pre-gain on every firmware (official app).
pub(super) static FREEDSP_MINI_PROFILE: Profile =
    Profile { model: &FREEDSP_MINI, peq_index: 7, eq_index: true, pre_gain: PreGain::ReadWrite, global_gain: true };

fn open_freedsp_mini() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&FREEDSP_MINI_PROFILE))
}

/// MOONDROP FreeDSP Mini (`docs/protocols/moondrop/freedsp-mini.md`). moondroplab.com does not list it; named
/// as in the official web app.
pub static FREEDSP_MINI: DeviceModel = DeviceModel {
    id: "moondrop.freedsp-mini",
    vendor: "MOONDROP",
    name: "FreeDSP Mini",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_FREEDSP_MINI }],
    product_names: &[],
    name_filters: &[],
    settings: FREEDSP_SETTINGS,
    eq: Some(&FREEDSP_EQ),
    open: open_freedsp_mini,
};
