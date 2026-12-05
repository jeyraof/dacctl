//! SNOWSKY Melody (FiiO's SNOWSKY brand).
//!
//! Spec: `docs/protocols/fiio/snowsky-melody.md`. The protocol is in [`super::hid`]; what it shares with the
//! other SNOWSKY and JadeAudio models is in [`super::snowsky_jade`]. Not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{DeviceModel, SettingSpec};

use super::hid::{FiioDriver, Profile};
use super::snowsky_jade::{FLAT_BANDS, LEGACY_NO_SWITCH, SNOWSKY_PRESETS, USER_PRESETS, eq_spec, preset_setting};

/// 10 bands (product page), −24 to +12 dB (the official app's default range; it has no Melody value), all
/// seven filters.
static MELODY_EQ: EqSpec = eq_spec(FLAT_BANDS, -24.0, &FilterType::ALL, USER_PRESETS);

const MELODY_SETTINGS: &[SettingSpec] = &[preset_setting(SNOWSKY_PRESETS)];

/// The official app's legacy path, report `0x07`, no EQ switch.
pub(super) static MELODY_PROFILE: Profile = LEGACY_NO_SWITCH;

fn open_melody() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&MELODY, &MELODY_PROFILE))
}

/// SNOWSKY Melody (`docs/protocols/fiio/snowsky-melody.md`).
pub static MELODY: DeviceModel = DeviceModel {
    id: "fiio.snowsky-melody",
    vendor: "FiiO",
    name: "SNOWSKY Melody",
    verified: false,
    hid_ids: &[],
    product_names: &["SNOWSKY Melody"],
    name_filters: super::APP_FILTERS,
    settings: MELODY_SETTINGS,
    eq: Some(&MELODY_EQ),
    open: open_melody,
};
