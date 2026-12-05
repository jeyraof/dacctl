//! SNOWSKY TINY A (FiiO's SNOWSKY brand).
//!
//! Spec: `docs/protocols/fiio/snowsky-tiny-a.md`. The protocol is in [`super::hid`]; what it shares with the
//! other SNOWSKY and JadeAudio models is in [`super::snowsky_jade`]. Not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{DeviceModel, SettingSpec};

use super::hid::{FiioDriver, Profile};
use super::snowsky_jade::{FLAT_BANDS, LEGACY_NO_SWITCH, SNOWSKY_PRESETS, USER_PRESETS, eq_spec, preset_setting};

/// 10 bands (product page), −12 to +12 dB (official app), all seven filters.
static TINY_A_EQ: EqSpec = eq_spec(FLAT_BANDS, -12.0, &FilterType::ALL, USER_PRESETS);

const TINY_A_SETTINGS: &[SettingSpec] = &[preset_setting(SNOWSKY_PRESETS)];

/// The official app's legacy path, report `0x07`, no EQ switch.
pub(super) static TINY_A_PROFILE: Profile = LEGACY_NO_SWITCH;

fn open_tiny_a() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&TINY_A, &TINY_A_PROFILE))
}

/// SNOWSKY TINY A (`docs/protocols/fiio/snowsky-tiny-a.md`).
pub static TINY_A: DeviceModel = DeviceModel {
    id: "fiio.snowsky-tiny-a",
    vendor: "FiiO",
    name: "SNOWSKY TINY A",
    verified: false,
    hid_ids: &[],
    product_names: &["SNOWSKY TINY A"],
    name_filters: super::APP_FILTERS,
    settings: TINY_A_SETTINGS,
    eq: Some(&TINY_A_EQ),
    open: open_tiny_a,
};
