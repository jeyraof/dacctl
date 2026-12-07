//! MOONDROP Marigold (USB-C IEM with a DSP sound card).
//!
//! Spec: `docs/protocols/moondrop/marigold.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile};
use super::rays::{GAMING_IEM_EQ, choice};

/// The official web app's product id for "Marigold" (284).
pub const PRODUCT_ID_MARIGOLD: u16 = 0x011C;

/// EQ index of the PEQ slot.
const PEQ_INDEX: u8 = 7;

/// The on-device presets by EQ index, named as in the official app's English text, and the PEQ slot
/// ("Custom").
const MARIGOLD_PRESETS: &[Choice] = &[
    choice(0, "default", "Default"),
    choice(1, "triple_a_game", "Triple A game"),
    choice(2, "fps", "FPS"),
    choice(PEQ_INDEX as i32, "custom", "Custom"),
];

const MARIGOLD_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(MARIGOLD_PRESETS),
    unit: Unit::NONE,
}];

/// Presets by EQ index, a pre-gain and a global gain (official app).
pub(super) static MARIGOLD_PROFILE: Profile =
    Profile { model: &MARIGOLD, peq_index: PEQ_INDEX, eq_index: true, pre_gain: PreGain::ReadWrite, global_gain: true };

fn open_marigold() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&MARIGOLD_PROFILE))
}

/// MOONDROP Marigold (`docs/protocols/moondrop/marigold.md`). moondroplab.com does not list it; named as in
/// the official web app.
pub static MARIGOLD: DeviceModel = DeviceModel {
    id: "moondrop.marigold",
    vendor: "MOONDROP",
    name: "Marigold",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_MARIGOLD }],
    product_names: &[],
    name_filters: &[],
    settings: MARIGOLD_SETTINGS,
    eq: Some(&GAMING_IEM_EQ),
    open: open_marigold,
};
