//! FiiO BR15 R2R (desktop Bluetooth receiver and R2R DAC).
//!
//! Spec: `docs/protocols/fiio/br15-r2r.md`. The protocol is in [`super::hid`]; what the four desktop models
//! share is in [`super::desktop`]. From the official FiiO Control web app 4.5.2, not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{DeviceModel, SettingSpec};

use super::desktop;
use super::hid::{FiioDriver, Profile};

/// The official app's filter list for the BR15 R2R: no band pass (changelog "BR15 BandPass blocked").
const BR15_R2R_FILTERS: &[FilterType] = &[
    FilterType::Peaking,
    FilterType::LowShelf,
    FilterType::HighShelf,
    FilterType::LowPass,
    FilterType::HighPass,
    FilterType::AllPass,
];

static BR15_R2R_EQ: EqSpec = desktop::eq_spec(BR15_R2R_FILTERS);

const BR15_R2R_SETTINGS: &[SettingSpec] = &desktop::settings(desktop::BYPASS_FIRST_PRESETS);

/// The official app's legacy path, 200 ms between commands ([`desktop::PROFILE`]; changelog 2.2.0
/// "BR15 R2R added delay").
pub(super) static BR15_R2R_PROFILE: Profile = desktop::PROFILE;

fn open_br15_r2r() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BR15_R2R, &BR15_R2R_PROFILE))
}

/// FiiO BR15 R2R (`docs/protocols/fiio/br15-r2r.md`). Its USB product id is not known: the official app
/// finds it by product string, and so does dacctl.
pub static BR15_R2R: DeviceModel = DeviceModel {
    id: "fiio.br15-r2r",
    vendor: "FiiO",
    name: "BR15 R2R",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO BR15 R2R"],
    name_filters: super::APP_FILTERS,
    settings: BR15_R2R_SETTINGS,
    eq: Some(&BR15_R2R_EQ),
    open: open_br15_r2r,
};
