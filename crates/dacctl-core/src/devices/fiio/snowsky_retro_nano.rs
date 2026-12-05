//! SNOWSKY RETRO NANO (FiiO's SNOWSKY brand; its USB product string is `RETRO NANO`).
//!
//! Spec: `docs/protocols/fiio/snowsky-retro-nano.md`. The protocol is in [`super::hid`]; what it shares with
//! the other SNOWSKY and JadeAudio models is in [`super::snowsky_jade`]. Not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{Choice, DeviceModel, SettingSpec};

use super::hid::{FiioDriver, Profile};
use super::snowsky_jade::{FLAT_BANDS, LEGACY_NO_SWITCH, USER_PRESETS, choice, eq_spec, preset_setting};

/// The official app's RETRO NANO presets, in its order. Its Close EQ is 11, not 240, and there is no 7.
const RETRO_NANO_PRESETS: &[Choice] = &[
    choice(0, "jazz", "Jazz"),
    choice(1, "pop", "Pop"),
    choice(2, "rock", "Rock"),
    choice(3, "dance", "Dance"),
    choice(4, "rnb", "R&B"),
    choice(5, "classic", "Classic"),
    choice(6, "hip_hop", "Hip-Hop"),
    choice(8, "retro", "Retro"),
    choice(9, "de_essing_1", "De-essing 1"),
    choice(10, "de_essing_2", "De-essing 2"),
    choice(0xA0, "user1", "USER1"),
    choice(0xA1, "user2", "USER2"),
    choice(0xA2, "user3", "USER3"),
    choice(11, "close_eq", "Close EQ"),
];

/// 10 bands (a guess: no maker source gives the count; the driver leaves the EQ alone if the device reports
/// another), −12 to +12 dB (official app), all seven filters.
static RETRO_NANO_EQ: EqSpec = eq_spec(FLAT_BANDS, -12.0, &FilterType::ALL, USER_PRESETS);

const RETRO_NANO_SETTINGS: &[SettingSpec] = &[preset_setting(RETRO_NANO_PRESETS)];

/// The official app's legacy path, report `0x07`, no EQ switch.
pub(super) static RETRO_NANO_PROFILE: Profile = LEGACY_NO_SWITCH;

fn open_retro_nano() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&RETRO_NANO, &RETRO_NANO_PROFILE))
}

/// SNOWSKY RETRO NANO (`docs/protocols/fiio/snowsky-retro-nano.md`).
pub static RETRO_NANO: DeviceModel = DeviceModel {
    id: "fiio.snowsky-retro-nano",
    vendor: "FiiO",
    name: "RETRO NANO",
    verified: false,
    hid_ids: &[],
    product_names: &["RETRO NANO"],
    name_filters: super::APP_FILTERS,
    settings: RETRO_NANO_SETTINGS,
    eq: Some(&RETRO_NANO_EQ),
    open: open_retro_nano,
};
