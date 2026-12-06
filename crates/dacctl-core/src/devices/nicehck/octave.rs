//! NiceHCK Octave.
//!
//! Spec: `docs/protocols/nicehck/octave.md`. The protocol is in [`crate::devices::walkplay`].

use crate::devices::walkplay::{Profile, Query, WalkplayDriver};
use crate::driver::Driver;
use crate::eq::{EqBand, EqPreset, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;

pub const PRODUCT_ID_OCTAVE: u16 = 0x39C3;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// Names as in the official web tool.
const DIGITAL_FILTERS: &[Choice] = &[
    choice(1, "fast_ll", "FAST-LL"),
    choice(2, "fast_pc", "FAST-PC"),
    choice(3, "slow_ll", "SLOW-LL"),
    choice(4, "slow_pc", "SLOW-PC"),
    choice(5, "non_os", "NON-OS"),
];

const OCTAVE_SETTINGS: &[SettingSpec] = &[
    SettingSpec {
        id: SettingId::DigitalFilter,
        label: "Digital Filter",
        kind: SettingKind::Choice(DIGITAL_FILTERS),
        unit: Unit::NONE,
    },
    // dB of attenuation on the opposite channel. The official tool allows ±50, but the device
    // mishandles 48 dB and more (octave.md), and 47 dB already silences that channel.
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -47, max: 47, step: 1 },
        unit: Unit::DB,
    },
    // In tenths of a dB. The device stores the nearest 1.5 dB step (octave.md), so only those are
    // offered. Range as in the official web tool.
    SettingSpec {
        id: SettingId::MicGain,
        label: "Microphone Gain",
        kind: SettingKind::Range { min: -120, max: 120, step: 15 },
        unit: Unit::DB_TENTHS,
    },
];

const fn band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.75, 0.0)
}

const FLAT: &[EqBand] = &[
    band(20.0),
    band(50.0),
    band(100.0),
    band(200.0),
    band(4500.0),
    band(7000.0),
    band(8000.0),
    band(12_500.0),
    band(15_000.0),
    band(18_000.0),
];

/// From the official web tool's settings for PID 14787. The default bands match a real device.
static OCTAVE_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 1.0 / 256.0 },
    q: Limits { min: 0.2, max: 12.0, step: 1.0 / 256.0 },
    // The official tool's Global Gain slider (the server overrides the bundle's -12..0).
    preamp_db: Limits { min: -12.0, max: 8.0, step: 1.0 },
    sample_rate_hz: 96_000.0,
    default_bands: FLAT,
    // Official presets come from NiceHCK's server with the device configuration. Values and numbers
    // were read from a real device after choosing each preset in the official tool (octave.md).
    presets: &[
        EqPreset { key: "balanced", name: "Balanced", device_index: 1, preamp_db: 0.0, bands: FLAT },
        EqPreset { key: "rock", name: "Rock", device_index: 2, preamp_db: 0.0, bands: ROCK },
        EqPreset { key: "instrumental", name: "Instrumental", device_index: 3, preamp_db: 0.0, bands: INSTRUMENTAL },
        EqPreset { key: "vocal", name: "Vocal", device_index: 4, preamp_db: 0.0, bands: VOCAL },
    ],
    filter_types: &[FilterType::Peaking],
    device_presets: None,
};

const fn pk(freq_hz: f64, q: f64, gain_db: f64) -> EqBand {
    EqBand::peaking(freq_hz, q, gain_db)
}

const ROCK: &[EqBand] = &[
    pk(30.0, 0.5, 2.0),
    pk(100.0, 0.5, 1.5),
    pk(200.0, 0.5, 1.5),
    pk(500.0, 0.75, 0.5),
    pk(900.0, 0.75, -1.0),
    pk(2500.0, 1.5, 1.5),
    pk(3800.0, 0.75, 2.0),
    pk(7500.0, 1.5, -2.0),
    pk(10_000.0, 0.75, 0.5),
    pk(13_000.0, 0.6, 1.5),
];

const INSTRUMENTAL: &[EqBand] = &[
    pk(20.0, 0.5, 2.0),
    pk(50.0, 0.5, 2.0),
    pk(200.0, 0.75, 1.0),
    pk(500.0, 0.75, -0.5),
    pk(800.0, 1.0, -1.5),
    pk(1700.0, 0.5, -0.5),
    pk(2700.0, 0.75, 0.5),
    pk(4500.0, 0.75, 2.5),
    pk(6500.0, 0.75, 2.5),
    pk(18_000.0, 0.6, -1.0),
];

const VOCAL: &[EqBand] = &[
    pk(20.0, 0.5, 1.5),
    pk(50.0, 0.5, 1.0),
    pk(200.0, 0.75, 0.5),
    pk(500.0, 0.75, -0.5),
    pk(800.0, 1.0, -1.5),
    pk(1700.0, 0.75, -2.0),
    pk(2700.0, 0.75, 1.5),
    pk(4500.0, 0.75, 2.0),
    pk(6500.0, 1.5, -3.0),
    pk(18_000.0, 0.6, -1.5),
];

static OCTAVE_PROFILE: Profile = Profile {
    model: &OCTAVE,
    // Same order as the official tool.
    queries: &[Query::GlobalGain, Query::DigitalFilter, Query::MicGain, Query::ChannelBalance],
};

fn open_octave() -> Box<dyn Driver> {
    Box::new(WalkplayDriver::new(&OCTAVE_PROFILE))
}

pub static OCTAVE: DeviceModel = DeviceModel {
    id: "nicehck.octave",
    vendor: "NiceHCK",
    name: "Octave",
    verified: true,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_OCTAVE }],
    product_names: &["Octave"],
    name_filters: &[],
    settings: OCTAVE_SETTINGS,
    eq: Some(&OCTAVE_EQ),
    open: open_octave,
};
