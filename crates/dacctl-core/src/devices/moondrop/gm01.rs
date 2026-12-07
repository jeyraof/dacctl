//! MOONDROP GM01, the standard (non-Pro) wireless gaming headset of the Gaming Maestro series, through its
//! 2.4 GHz receiver. The official web app calls it "Gaming Maestro".
//!
//! Spec: `docs/protocols/moondrop/gm01.md`. The protocol is in [`super::param_hid`].

use crate::driver::Driver;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::gm01_pro::{HEADSET_EQ, HEADSET_PEQ_INDEX};
use super::param_hid::{ParamHidDriver, Profile};

/// The official web app's product id for "Gaming Maestro", the GM01 (301).
pub const PRODUCT_ID_GM01: u16 = 0x012D;

/// The headset class, as the GM01 Pro (official app: the same class and settings).
pub(super) static GM01_PROFILE: Profile = Profile {
    model: &GM01,
    peq_index: HEADSET_PEQ_INDEX,
    min_firmware: None,
    reachability_check: true,
    duck_pre_gain: false,
    after_bands_ms: 50,
    save_offsets: true,
};

fn open_gm01() -> Box<dyn Driver> {
    Box::new(ParamHidDriver::new(&GM01_PROFILE))
}

/// MOONDROP GM01 (`docs/protocols/moondrop/gm01.md`). moondroplab.com does not list it, and the official web
/// app names it after its series ("Gaming Maestro"); named as the product is sold and announced.
pub static GM01: DeviceModel = DeviceModel {
    id: "moondrop.gm01",
    vendor: "MOONDROP",
    name: "GM01",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_GM01 }],
    product_names: &[],
    name_filters: &[],
    settings: &[],
    eq: Some(&HEADSET_EQ),
    open: open_gm01,
};
