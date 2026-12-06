//! FiiO AIR AMP (desktop streaming amplifier).
//!
//! Spec: `docs/protocols/fiio/air-amp.md`. The protocol is in [`super::hid`]; what the four desktop models
//! share is in [`super::desktop`]. From the official FiiO Control web app 4.5.2, not checked on a device.

use crate::driver::Driver;
use crate::eq::{EqSpec, FilterType};
use crate::model::{Choice, DeviceModel, SettingSpec};

use super::desktop::{self, choice};
use super::hid::{FiioDriver, Profile};

/// The official app's preset table for the AIR AMP, in its order: Bypass last, and no preset 7 (devicePEQ
/// lists a "Monitor" there; the official table does not). Only the USER presets can be edited.
const AIR_AMP_PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    choice(0x06, "hip_hop", "Hip-Hop"),
    choice(0x08, "retro", "Retro"),
    choice(0x09, "de_essing_1", "De-essing 1"),
    choice(0x0A, "de_essing_2", "De-essing 2"),
    choice(0xA0, "user1", "USER1"),
    choice(0xA1, "user2", "USER2"),
    choice(0xA2, "user3", "USER3"),
    choice(0xA3, "user4", "USER4"),
    choice(0xA4, "user5", "USER5"),
    choice(0xA5, "user6", "USER6"),
    choice(0xA6, "user7", "USER7"),
    choice(0xA7, "user8", "USER8"),
    choice(0xA8, "user9", "USER9"),
    choice(0xA9, "user10", "USER10"),
    choice(0xF0, "bypass", "Bypass"),
];

/// Every filter (the official app has no filter list of its own for the AIR AMP).
static AIR_AMP_EQ: EqSpec = desktop::eq_spec(&FilterType::ALL);

const AIR_AMP_SETTINGS: &[SettingSpec] = &desktop::settings(AIR_AMP_PRESETS);

/// The official app's legacy path, 200 ms between commands ([`desktop::PROFILE`]).
pub(super) static AIR_AMP_PROFILE: Profile = desktop::PROFILE;

fn open_air_amp() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&AIR_AMP, &AIR_AMP_PROFILE))
}

/// FiiO AIR AMP (`docs/protocols/fiio/air-amp.md`). Its USB product id is not known: the official app finds
/// it by product string, and so does dacctl.
pub static AIR_AMP: DeviceModel = DeviceModel {
    id: "fiio.air-amp",
    vendor: "FiiO",
    name: "AIR AMP",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO AIR AMP"],
    name_filters: super::APP_FILTERS,
    settings: AIR_AMP_SETTINGS,
    eq: Some(&AIR_AMP_EQ),
    open: open_air_amp,
};
