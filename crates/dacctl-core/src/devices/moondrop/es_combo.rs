//! MOONDROP E.S. combo (MOONDROP GRAVITY gaming kit for 0.78 mm 2-pin IEMs, with a USB-C DSP sound card).
//!
//! Spec: `docs/protocols/moondrop/es-combo.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqSpec};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile, STANDARD_EQ};
use super::rays::{NO_SHELF_FILTER_TYPES, choice};

/// The official web app's product id for "E.S. combo" (39125).
pub const PRODUCT_ID_ES_COMBO: u16 = 0x98D5;

/// EQ index of the PEQ slot: 4, after the four presets (the other models of the protocol use 7). It goes in
/// byte 35 of every band frame and in the Apply's `01 0F 01 04`.
const PEQ_INDEX: u8 = 4;

/// The on-device presets by EQ index, named as in the official app's English text, and the PEQ slot
/// ("Custom").
const ES_COMBO_PRESETS: &[Choice] = &[
    choice(0, "fps_1", "FPS1"),
    choice(1, "fps_2", "FPS2"),
    choice(2, "movie_and_3a_game", "Movie and 3A game"),
    choice(3, "music_game", "Music game"),
    choice(PEQ_INDEX as i32, "custom", "Custom"),
];

const ES_COMBO_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(ES_COMBO_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's defaults without the shelves; only the PEQ slot (4) can be edited.
static ES_COMBO_EQ: EqSpec = EqSpec {
    filter_types: NO_SHELF_FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[PEQ_INDEX] }),
    ..STANDARD_EQ
};

/// Presets by EQ index with the PEQ in slot 4, a pre-gain and a global gain (official app).
pub(super) static ES_COMBO_PROFILE: Profile =
    Profile { model: &ES_COMBO, peq_index: PEQ_INDEX, eq_index: true, pre_gain: PreGain::ReadWrite, global_gain: true };

fn open_es_combo() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&ES_COMBO_PROFILE))
}

/// MOONDROP E.S. combo (`docs/protocols/moondrop/es-combo.md`). moondroplab.com does not list it; named as in
/// the official web app.
pub static ES_COMBO: DeviceModel = DeviceModel {
    id: "moondrop.es-combo",
    vendor: "MOONDROP",
    name: "E.S. combo",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_ES_COMBO }],
    product_names: &[],
    name_filters: &[],
    settings: ES_COMBO_SETTINGS,
    eq: Some(&ES_COMBO_EQ),
    open: open_es_combo,
};
