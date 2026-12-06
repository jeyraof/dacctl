//! JadeAudio JA11 (FiiO's JadeAudio brand).
//!
//! Spec: `docs/protocols/fiio/jadeaudio-ja11.md`. The protocol is in [`super::hid`]; what it shares with the
//! other SNOWSKY and JadeAudio models is in [`super::snowsky_jade`]. Not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{Choice, DeviceModel, SettingSpec};

use super::hid::{FiioDriver, Profile};
use super::snowsky_jade::{FLAT_BANDS, LEGACY_NO_SWITCH, choice, eq_spec, preset_setting};

/// The official app's JA11 presets, in its order. Only USER1 (3) can be edited.
const JA11_PRESETS: &[Choice] = &[
    choice(0, "vocal", "Vocal"),
    choice(1, "classic", "Classic"),
    choice(2, "bass", "Bass"),
    choice(3, "user1", "USER1"),
    choice(4, "close_eq", "Close EQ"),
];

/// 5 bands (FiiO support article), −12 to +12 dB, and only peaking and shelf filters (official app).
static JA11_EQ: EqSpec =
    eq_spec(FLAT_BANDS.split_at(5).0, -12.0, &[FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf], &[3]);

const JA11_SETTINGS: &[SettingSpec] = &[preset_setting(JA11_PRESETS)];

/// The official app's legacy path on report `0x02` (the official app uses it for the JA11 only), no EQ
/// switch. The save (`0x19`) stays the last frame of an Apply: devicePEQ notes that a JA11 may reconnect
/// after saving.
pub(super) static JA11_PROFILE: Profile = Profile { report_id: 0x02, ..LEGACY_NO_SWITCH };

fn open_ja11() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&JA11, &JA11_PROFILE))
}

/// JadeAudio JA11 (`docs/protocols/fiio/jadeaudio-ja11.md`).
pub static JA11: DeviceModel = DeviceModel {
    id: "fiio.jadeaudio-ja11",
    vendor: "FiiO",
    name: "JadeAudio JA11",
    verified: false,
    hid_ids: &[],
    product_names: &["JadeAudio JA11"],
    name_filters: super::APP_FILTERS,
    settings: JA11_SETTINGS,
    eq: Some(&JA11_EQ),
    open: open_ja11,
};
