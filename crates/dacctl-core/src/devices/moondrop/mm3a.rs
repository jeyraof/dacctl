//! MOONDROP MM3A active desktop speakers.
//!
//! Spec: `docs/protocols/moondrop/mm3a.md`. The protocol is in [`super::param_hid`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqSpec};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::param_hid::{BASE_EQ, ParamHidDriver, Profile};

/// The official web app's product id for "MM3A" (302).
pub const PRODUCT_ID_MM3A: u16 = 0x012E;

/// EQ index of the PEQ slot (the official app's `peqIndex` 63).
const PEQ_INDEX: u8 = 63;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The MM3A's on-device presets by EQ index, named as in the official app's English text, and the PEQ slot
/// ("Custom").
const MM3A_PRESETS: &[Choice] = &[
    choice(0, "monitor", "Monitor"),
    choice(1, "music", "Music"),
    choice(2, "movie", "Movie"),
    choice(3, "game", "Game"),
    choice(PEQ_INDEX as i32, "custom", "Custom"),
];

const MM3A_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(MM3A_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's defaults: 8 bands, no global gain; only the PEQ slot can be edited.
static MM3A_EQ: EqSpec = EqSpec { device_presets: Some(DevicePresets { editable: &[PEQ_INDEX] }), ..BASE_EQ };

/// The speaker class (Bluetrum chip): EQ only from firmware 1.2.3 on, the pre-gain lowered to its minimum
/// before the band writes, a flash save of `01 01` alone.
pub(super) static MM3A_PROFILE: Profile = Profile {
    model: &MM3A,
    peq_index: PEQ_INDEX,
    min_firmware: Some("1.2.3"),
    reachability_check: false,
    duck_pre_gain: true,
    after_bands_ms: 0,
    save_offsets: false,
};

fn open_mm3a() -> Box<dyn Driver> {
    Box::new(ParamHidDriver::new(&MM3A_PROFILE))
}

/// MOONDROP MM3A (`docs/protocols/moondrop/mm3a.md`). moondroplab.com does not list it; named as in the
/// official web app.
pub static MM3A: DeviceModel = DeviceModel {
    id: "moondrop.mm3a",
    vendor: "MOONDROP",
    name: "MM3A",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_MM3A }],
    product_names: &[],
    name_filters: &[],
    settings: MM3A_SETTINGS,
    eq: Some(&MM3A_EQ),
    open: open_mm3a,
};
