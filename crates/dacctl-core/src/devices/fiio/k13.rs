//! FiiO K13 (desktop DAC and headphone amplifier).
//!
//! Spec: `docs/protocols/fiio/k13.md`. The protocol is in [`super::hid`]; what the four desktop models
//! share is in [`super::desktop`]. From the official FiiO Control web app 4.5.2, not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{DeviceModel, SettingSpec};

use super::desktop;
use super::hid::{FiioDriver, Profile};

/// Every filter (the official app has no filter list of its own for the K13).
static K13_EQ: EqSpec = desktop::eq_spec(&FilterType::ALL);

const K13_SETTINGS: &[SettingSpec] = &desktop::settings(desktop::BYPASS_FIRST_PRESETS);

/// The official app's legacy path, 200 ms between commands ([`desktop::PROFILE`]).
pub(super) static K13_PROFILE: Profile = desktop::PROFILE;

fn open_k13() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&K13, &K13_PROFILE))
}

/// FiiO K13 (`docs/protocols/fiio/k13.md`). Its USB product id is not known: the official app finds it by
/// product string, and so does dacctl ("FIIO K13", which must not match the K13 R2R's "FIIO K13 R2R").
pub static K13: DeviceModel = DeviceModel {
    id: "fiio.k13",
    vendor: "FiiO",
    name: "K13",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO K13"],
    name_filters: super::APP_FILTERS,
    settings: K13_SETTINGS,
    eq: Some(&K13_EQ),
    open: open_k13,
};
