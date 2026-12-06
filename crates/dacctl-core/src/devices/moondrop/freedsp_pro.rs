//! MOONDROP FREEDSP PRO.
//!
//! Spec: `docs/protocols/moondrop/freedsp-pro.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqSpec};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{MoondropDriver, PreGain, Profile, STANDARD_EQ};

/// The official web app's product id for "FreeDSP Pro" (39123).
pub const PRODUCT_ID_FREEDSP_PRO: u16 = 0x98D3;

/// EQ index of the PEQ slot.
const PEQ_INDEX: u8 = 7;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The on-device presets of the FREEDSP PRO and FreeDSP Mini by EQ index, named as in the official app's
/// English text, and the PEQ slot ("Custom").
pub(super) const FREEDSP_PRESETS: &[Choice] = &[
    choice(0, "default", "Default"),
    choice(1, "low_bass_enhancement", "Low-bass Enhancement"),
    choice(2, "low_bass_super_enhancement", "Low-bass Super Enhancement"),
    choice(3, "space_atmosphere_enhancement", "Space Atmosphere Enhancement"),
    choice(4, "high_frequency_enhancement", "High-frequency Enhancement"),
    choice(PEQ_INDEX as i32, "custom", "Custom"),
];

pub(super) const FREEDSP_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(FREEDSP_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's defaults; only the PEQ slot can be edited.
pub(super) static FREEDSP_EQ: EqSpec =
    EqSpec { device_presets: Some(DevicePresets { editable: &[PEQ_INDEX] }), ..STANDARD_EQ };

/// Presets by EQ index, and a pre-gain only from firmware 0.6 on (official app).
pub(super) static FREEDSP_PRO_PROFILE: Profile = Profile {
    model: &FREEDSP_PRO,
    peq_index: PEQ_INDEX,
    eq_index: true,
    pre_gain: PreGain::FromFirmware { min: "0.6" },
    global_gain: true,
};

fn open_freedsp_pro() -> Box<dyn Driver> {
    Box::new(MoondropDriver::new(&FREEDSP_PRO_PROFILE))
}

/// MOONDROP FREEDSP PRO (`docs/protocols/moondrop/freedsp-pro.md`). Named as on moondroplab.com.
pub static FREEDSP_PRO: DeviceModel = DeviceModel {
    id: "moondrop.freedsp-pro",
    vendor: "MOONDROP",
    name: "FREEDSP PRO",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_FREEDSP_PRO }],
    product_names: &[],
    name_filters: &[],
    settings: FREEDSP_SETTINGS,
    eq: Some(&FREEDSP_EQ),
    open: open_freedsp_pro,
};
