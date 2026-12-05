//! NiceHCK devices.
//!
//! Spec: `docs/protocols/nicehck/octave.md`. The protocol is in [`super::walkplay`].

use crate::devices::walkplay::{Profile, Query, WalkplayDriver};
use crate::driver::Driver;
use crate::eq::{EqBand, EqSpec, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec};
use crate::transport::HidId;

pub const VENDOR_ID: u16 = 0x3302;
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
    SettingSpec { id: SettingId::DigitalFilter, label: "Digital Filter", kind: SettingKind::Choice(DIGITAL_FILTERS) },
    // dB of attenuation on the opposite channel. The official tool allows ±50, but the device
    // mishandles 48 dB and more (octave.md), and 47 dB already silences that channel.
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -47, max: 47, step: 1 },
    },
];

const fn band(freq_hz: f64) -> EqBand {
    EqBand { freq_hz, q: 0.75, gain_db: 0.0 }
}

/// From the official web tool's settings for PID 14787. The default bands match a real device.
static OCTAVE_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 1.0 / 256.0 },
    q: Limits { min: 0.2, max: 12.0, step: 1.0 / 256.0 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 1.0 },
    sample_rate_hz: 96_000.0,
    default_bands: &[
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
    ],
};

static OCTAVE_PROFILE: Profile = Profile {
    model: &OCTAVE,
    // Same order as the official tool. Mic gain is queried so its reply shows up in the log; it is not
    // exposed until its encoding is confirmed.
    queries: &[Query::GlobalGain, Query::DigitalFilter, Query::MicGain, Query::ChannelBalance],
};

fn open_octave() -> Box<dyn Driver> {
    Box::new(WalkplayDriver::new(&OCTAVE_PROFILE))
}

pub static OCTAVE: DeviceModel = DeviceModel {
    id: "nicehck.octave",
    vendor: "NiceHCK",
    name: "Octave",
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_OCTAVE }],
    product_names: &["Octave"],
    settings: OCTAVE_SETTINGS,
    eq: Some(&OCTAVE_EQ),
    open: open_octave,
};
