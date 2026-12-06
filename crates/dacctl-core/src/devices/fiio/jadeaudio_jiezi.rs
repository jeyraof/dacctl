//! JadeAudio JIEZI (FiiO's JadeAudio brand).
//!
//! Spec: `docs/protocols/fiio/jadeaudio-jiezi.md`. The protocol is in [`super::hid`]; what it shares with the
//! other SNOWSKY and JadeAudio models is in [`super::snowsky_jade`]. Not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{DeviceModel, SettingSpec};

use super::hid::{FiioDriver, Profile};
use super::snowsky_jade::{FLAT_BANDS, LEGACY_NO_SWITCH, SNOWSKY_PRESETS, USER_PRESETS, eq_spec, preset_setting};

/// 10 bands (FiiO's announcement), −12 to +12 dB (official app), all seven filters.
static JIEZI_EQ: EqSpec = eq_spec(FLAT_BANDS, -12.0, &FilterType::ALL, USER_PRESETS);

const JIEZI_SETTINGS: &[SettingSpec] = &[preset_setting(SNOWSKY_PRESETS)];

/// The official app's legacy path, report `0x07` (devicePEQ's report 2 is the JA11's), no EQ switch.
pub(super) static JIEZI_PROFILE: Profile = LEGACY_NO_SWITCH;

fn open_jiezi() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&JIEZI, &JIEZI_PROFILE))
}

/// JadeAudio JIEZI (`docs/protocols/fiio/jadeaudio-jiezi.md`).
pub static JIEZI: DeviceModel = DeviceModel {
    id: "fiio.jadeaudio-jiezi",
    vendor: "FiiO",
    name: "JadeAudio JIEZI",
    verified: false,
    hid_ids: &[],
    product_names: &["JadeAudio JIEZI"],
    name_filters: super::APP_FILTERS,
    settings: JIEZI_SETTINGS,
    eq: Some(&JIEZI_EQ),
    open: open_jiezi,
};
