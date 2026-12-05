//! FiiO BTR25.
//!
//! Spec: `docs/protocols/fiio/btr25.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, REPORT_LEN, WriteConfirm};

pub const PRODUCT_ID_BTR25: u16 = 0x0095;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the BTR25. Only the USER presets can be edited.
const BTR25_PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    choice(0x06, "hip_hop", "Hip-Hop"),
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

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.71, 0.0)
}

/// A real BTR25's user preset before any change: 10 peaking bands, Q 0.71, 0 dB.
pub(super) const BTR25_FLAT: &[EqBand] = &[
    flat_band(32.0),
    flat_band(64.0),
    flat_band(125.0),
    flat_band(250.0),
    flat_band(500.0),
    flat_band(1000.0),
    flat_band(2000.0),
    flat_band(4000.0),
    flat_band(8000.0),
    flat_band(16_000.0),
];

/// Ranges as the official app allows them (its defaults; it has no BTR25 values of its own). The device
/// computes its own coefficients; the sample rate is only for drawing the response.
static BTR25_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: BTR25_FLAT,
    presets: &[],
    filter_types: &FilterType::ALL,
    device_presets: Some(DevicePresets { editable: &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9] }),
};

const BTR25_SETTINGS: &[SettingSpec] = &[
    SettingSpec { id: SettingId::EqEnabled, label: "EQ", kind: SettingKind::Toggle, unit: Unit::NONE },
    SettingSpec {
        id: SettingId::EqPreset,
        label: "EQ Preset",
        kind: SettingKind::Choice(BTR25_PRESETS),
        unit: Unit::NONE,
    },
];

/// The official app's adapter path (frames padded to the 63-byte report), with writes confirmed by the
/// echo a real BTR25 sends. A BTR25 keeps band writes through a power cycle, so it does not save (`0x19`).
pub(super) static BTR25_PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::Fixed(REPORT_LEN),
    write_confirm: WriteConfirm::Echo,
    frame_gap_ms: 100,
    eq_switch: EqSwitch::Toggle,
    reread_on_enable: false,
    filter_read_as_peaking: false,
    save_after_apply: false,
    preset_settle_ms: 1000,
};

fn open_btr25() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BTR25, &BTR25_PROFILE))
}

/// FiiO BTR25 (`docs/protocols/fiio/btr25.md`).
pub static BTR25: DeviceModel = DeviceModel {
    id: "fiio.btr25",
    vendor: "FiiO",
    name: "BTR25",
    verified: true,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_BTR25 }],
    product_names: &["FIIO BTR25"],
    name_filters: &[],
    settings: BTR25_SETTINGS,
    eq: Some(&BTR25_EQ),
    open: open_btr25,
};
