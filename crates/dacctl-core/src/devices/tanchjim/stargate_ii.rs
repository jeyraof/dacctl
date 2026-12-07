//! TANCHJIM STARGATE II, a USB-C DAC dongle with a microphone input.
//!
//! Spec: `docs/protocols/tanchjim/stargate-ii.md`. The protocol is in [`super::ttgk`].

use crate::driver::Driver;
use crate::eq::{EqBand, EqSpec, FilterType, Limits};
use crate::model::{DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::ttgk::{Profile, Query, TtgkDriver};

/// PID seen on a real STARGATE II (devicePEQ capture).
pub const PRODUCT_ID_STARGATE_II: u16 = 0x43D4;
/// The other PID the official app maps to the STARGATE II (when it identifies a device in firmware
/// recovery by the PID stored in it).
pub const PRODUCT_ID_STARGATE_II_ALT: u16 = 0xF3D4;

const SETTINGS: &[SettingSpec] = &[
    // Whole dB, -15 to +15, as the official app's microphone screen offers it. Written when the slider is
    // released (each write also saves to flash).
    SettingSpec {
        id: SettingId::MicGain,
        label: "Microphone Gain",
        kind: SettingKind::Range { min: -15, max: 15, step: 1 },
        unit: Unit::DB,
    },
];

const fn band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.75, 0.0)
}

/// dacctl's flat setting: the official app has no default EQ for the STARGATE II. The frequencies start
/// like the app's placeholder band list (31 Hz to 1 kHz, Q 0.75) and spread to 16 kHz.
const FLAT: &[EqBand] =
    &[band(31.0), band(62.0), band(125.0), band(250.0), band(500.0), band(1000.0), band(4000.0), band(16_000.0)];

/// Limits of the official app's EQ editor for TTGK devices. It edits gain in tenths of a dB and Q in
/// hundredths, and reads the device's values rounded to those steps.
static STARGATE_II_EQ: EqSpec = EqSpec {
    bands: 8,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -10.0, max: 10.0, step: 0.1 },
    q: Limits { min: 0.1, max: 5.0, step: 0.01 },
    // The app's Preamp setting, whole dB.
    preamp_db: Limits { min: -8.0, max: 4.0, step: 1.0 },
    // The app computes the coefficients for 96 kHz.
    sample_rate_hz: 96_000.0,
    default_bands: FLAT,
    // Official and community presets come from TANCHJIM's server; none ship in the app for this model.
    presets: &[],
    // The app writes peaking coefficients only.
    filter_types: &[FilterType::Peaking],
    device_presets: None,
};

static STARGATE_II_PROFILE: Profile = Profile {
    model: &STARGATE_II,
    // The official app reads the version and the EQ when the device opens, and the microphone gain when
    // its microphone screen opens.
    queries: &[Query::Version, Query::Eq, Query::MicGain],
};

fn open_stargate_ii() -> Box<dyn Driver> {
    Box::new(TtgkDriver::new(&STARGATE_II_PROFILE))
}

pub static STARGATE_II: DeviceModel = DeviceModel {
    id: "tanchjim.stargate-ii",
    vendor: "TANCHJIM",
    name: "STARGATE II",
    verified: false,
    hid_ids: &[
        HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_STARGATE_II },
        HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_STARGATE_II_ALT },
    ],
    product_names: &["TANCHJIM-STARGATE II"],
    name_filters: &[],
    settings: SETTINGS,
    eq: Some(&STARGATE_II_EQ),
    open: open_stargate_ii,
};
