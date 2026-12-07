//! MOONDROP GM01 Pro wireless gaming headset (Gaming Maestro series), through its 2.4 GHz receiver.
//!
//! Spec: `docs/protocols/moondrop/gm01-pro.md`. The protocol is in [`super::param_hid`].

use crate::driver::Driver;
use crate::eq::EqSpec;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::param_hid::{BASE_EQ, DEFAULT_BANDS_10, ParamHidDriver, Profile};

/// The official web app's product id for "GM01 Pro" (307).
pub const PRODUCT_ID_GM01_PRO: u16 = 0x0133;

/// EQ index of the PEQ slot of the Gaming Maestro headsets (the official app's `peqIndex` 99).
pub(super) const HEADSET_PEQ_INDEX: u8 = 99;

/// The Gaming Maestro headsets' EQ: the official app's defaults with 10 bands, no presets of the device's
/// own (always the PEQ), no global gain.
pub(super) static HEADSET_EQ: EqSpec = EqSpec { bands: 10, default_bands: DEFAULT_BANDS_10, ..BASE_EQ };

/// The headset class: a link status read before every call, 50 ms after the band writes, a flash save of
/// `01 01` then `01 04`.
pub(super) static GM01_PRO_PROFILE: Profile = Profile {
    model: &GM01_PRO,
    peq_index: HEADSET_PEQ_INDEX,
    min_firmware: None,
    reachability_check: true,
    duck_pre_gain: false,
    after_bands_ms: 50,
    save_offsets: true,
};

fn open_gm01_pro() -> Box<dyn Driver> {
    Box::new(ParamHidDriver::new(&GM01_PRO_PROFILE))
}

/// MOONDROP GM01 Pro (`docs/protocols/moondrop/gm01-pro.md`). moondroplab.com does not list it; named as in
/// the official web app.
pub static GM01_PRO: DeviceModel = DeviceModel {
    id: "moondrop.gm01-pro",
    vendor: "MOONDROP",
    name: "GM01 Pro",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_GM01_PRO }],
    product_names: &[],
    name_filters: &[],
    settings: &[],
    eq: Some(&HEADSET_EQ),
    open: open_gm01_pro,
};
