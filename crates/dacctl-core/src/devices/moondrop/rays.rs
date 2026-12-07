//! MOONDROP RAYS (MOONDROP GRAVITY gaming IEM with a USB-C DSP sound card).
//!
//! Spec: `docs/protocols/moondrop/rays.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqSpec, FilterType};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile, STANDARD_EQ};

/// The official web app's product id for "Rays" (283).
pub const PRODUCT_ID_RAYS: u16 = 0x011B;

/// EQ index of the PEQ slot.
const PEQ_INDEX: u8 = 7;

/// The filter shapes of the official editor for the gaming IEMs (RAYS, Marigold, POSITION, E.S. combo): their
/// model settings leave out both shelves (`disabledFilterType`).
pub(super) const NO_SHELF_FILTER_TYPES: &[FilterType] =
    &[FilterType::Peaking, FilterType::LowPass, FilterType::HighPass];

/// The official app's defaults without the shelves, with on-device presets; only the PEQ slot (7) can be
/// edited. Shared by the gaming IEMs whose PEQ slot is 7.
pub(super) static GAMING_IEM_EQ: EqSpec = EqSpec {
    filter_types: NO_SHELF_FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[PEQ_INDEX] }),
    ..STANDARD_EQ
};

pub(super) const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The on-device presets by EQ index, named as in the official app's English text and in its listing order
/// (not the index order), and the PEQ slot ("Custom").
const RAYS_PRESETS: &[Choice] = &[
    choice(0, "default", "Default"),
    choice(3, "fps_1", "FPS1"),
    choice(4, "fps_2", "FPS2"),
    choice(1, "music_game", "Music game"),
    choice(2, "triple_a_game", "Triple A game"),
    choice(PEQ_INDEX as i32, "custom", "Custom"),
];

const RAYS_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(RAYS_PRESETS),
    unit: Unit::NONE,
}];

/// Presets by EQ index, and a pre-gain only from firmware 0.2 on (official app).
pub(super) static RAYS_PROFILE: Profile = Profile {
    model: &RAYS,
    peq_index: PEQ_INDEX,
    eq_index: true,
    pre_gain: PreGain::FromFirmware { min: "0.2" },
    global_gain: true,
};

fn open_rays() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&RAYS_PROFILE))
}

/// MOONDROP RAYS (`docs/protocols/moondrop/rays.md`). Named as on moondroplab.com; the official web app
/// calls it "Rays".
pub static RAYS: DeviceModel = DeviceModel {
    id: "moondrop.rays",
    vendor: "MOONDROP",
    name: "RAYS",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_RAYS }],
    product_names: &[],
    name_filters: &[],
    settings: RAYS_SETTINGS,
    eq: Some(&GAMING_IEM_EQ),
    open: open_rays,
};
