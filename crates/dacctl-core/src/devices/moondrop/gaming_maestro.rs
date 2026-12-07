//! MOONDROP Gaming Maestro: the official web app's name for the GM01, the standard (non-Pro) wireless gaming
//! headset of the Gaming Maestro series, through its 2.4 GHz receiver.
//!
//! Spec: `docs/protocols/moondrop/gaming-maestro.md`. The protocol is in [`super::param_hid`].

use crate::driver::Driver;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::gm01_pro::{HEADSET_EQ, HEADSET_PEQ_INDEX};
use super::param_hid::{ParamHidDriver, Profile};

/// The official web app's product id for "Gaming Maestro" (301).
pub const PRODUCT_ID_GAMING_MAESTRO: u16 = 0x012D;

/// The headset class, as the GM01 Pro (official app: the same class and settings).
pub(super) static GAMING_MAESTRO_PROFILE: Profile = Profile {
    model: &GAMING_MAESTRO,
    peq_index: HEADSET_PEQ_INDEX,
    min_firmware: None,
    reachability_check: true,
    duck_pre_gain: false,
    after_bands_ms: 50,
    save_offsets: true,
};

fn open_gaming_maestro() -> Box<dyn Driver> {
    Box::new(ParamHidDriver::new(&GAMING_MAESTRO_PROFILE))
}

/// MOONDROP Gaming Maestro, the GM01 (`docs/protocols/moondrop/gaming-maestro.md`). moondroplab.com does not
/// list it; named as in the official web app.
pub static GAMING_MAESTRO: DeviceModel = DeviceModel {
    id: "moondrop.gaming-maestro",
    vendor: "MOONDROP",
    name: "Gaming Maestro",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_GAMING_MAESTRO }],
    product_names: &[],
    name_filters: &[],
    settings: &[],
    eq: Some(&HEADSET_EQ),
    open: open_gaming_maestro,
};
