//! FiiO K13 R2R (desktop R2R DAC and headphone amplifier).
//!
//! Spec: `docs/protocols/fiio/k13-r2r.md`. The protocol is in [`super::hid`]; what the four desktop models
//! share is in [`super::desktop`]. From the official FiiO Control web app 4.5.2, not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{DeviceModel, SettingSpec};

use super::desktop;
use super::hid::{FiioDriver, Profile};

/// Every filter (the official app has no filter list of its own for the K13 R2R).
static K13_R2R_EQ: EqSpec = desktop::eq_spec(&FilterType::ALL);

const K13_R2R_SETTINGS: &[SettingSpec] = &desktop::settings(desktop::BYPASS_FIRST_PRESETS);

/// The official app's legacy path, 200 ms between commands ([`desktop::PROFILE`]; changelog 2.0.5
/// "K13 R2R command interval 200 ms").
pub(super) static K13_R2R_PROFILE: Profile = desktop::PROFILE;

fn open_k13_r2r() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&K13_R2R, &K13_R2R_PROFILE))
}

/// FiiO K13 R2R (`docs/protocols/fiio/k13-r2r.md`). Its USB product id is not known: the official app finds
/// it by product string, and so does dacctl.
pub static K13_R2R: DeviceModel = DeviceModel {
    id: "fiio.k13-r2r",
    vendor: "FiiO",
    name: "K13 R2R",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO K13 R2R"],
    name_filters: super::APP_FILTERS,
    settings: K13_R2R_SETTINGS,
    eq: Some(&K13_R2R_EQ),
    open: open_k13_r2r,
};
