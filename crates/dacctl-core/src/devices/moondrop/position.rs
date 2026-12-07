//! MOONDROP POSITION (MOONDROP GRAVITY gaming IEM with a USB-C DSP sound card).
//!
//! Spec: `docs/protocols/moondrop/position.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile};
use super::rays::{GAMING_IEM_EQ, choice};

/// The official web app's product id for "POSITION" (291).
pub const PRODUCT_ID_POSITION: u16 = 0x0123;

/// EQ index of the PEQ slot.
const PEQ_INDEX: u8 = 7;

/// The one on-device preset the official app names, and the PEQ slot ("Custom").
const POSITION_PRESETS: &[Choice] = &[choice(0, "default", "Default"), choice(PEQ_INDEX as i32, "custom", "Custom")];

const POSITION_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(POSITION_PRESETS),
    unit: Unit::NONE,
}];

/// Presets by EQ index, a pre-gain and a global gain (official app).
pub(super) static POSITION_PROFILE: Profile =
    Profile { model: &POSITION, peq_index: PEQ_INDEX, eq_index: true, pre_gain: PreGain::ReadWrite, global_gain: true };

fn open_position() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&POSITION_PROFILE))
}

/// MOONDROP POSITION (`docs/protocols/moondrop/position.md`). moondroplab.com does not list it; named as in
/// the official web app.
pub static POSITION: DeviceModel = DeviceModel {
    id: "moondrop.position",
    vendor: "MOONDROP",
    name: "POSITION",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_POSITION }],
    product_names: &[],
    name_filters: &[],
    settings: POSITION_SETTINGS,
    eq: Some(&GAMING_IEM_EQ),
    open: open_position,
};
