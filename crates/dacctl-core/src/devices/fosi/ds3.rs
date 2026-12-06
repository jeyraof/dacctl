//! Fosi Audio DS3.
//!
//! Spec: `docs/protocols/fosi/ds3.md`. The protocol is in [`super::hid`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidFilter, HidId};

use super::hid::{BandCount, ByteSetting, FosiDriver, Gate, Profile, Step, cmd};
use super::{PRODUCT_ID_SHARED, VENDOR_ID};

/// The DS3 in USB audio class 1.0 mode (official app: `DS3_UAC1`). In UAC 2.0 mode it uses
/// [`PRODUCT_ID_SHARED`], which the ZH3 also uses.
pub const PRODUCT_ID_UAC1: u16 = 0x80D5;

/// `GET_CURRENT_UAC_MODE` value of UAC 2.0, the mode in which the official app offers the digital filter
/// and upsampling. UAC 1.0 is 1.
const UAC2: u8 = 0;
/// Firmware from which the official app offers upsampling.
const UPSAMPLE_FIRMWARE: [u8; 3] = [1, 4, 9];
/// Firmware from which custom EQ modes have 32 bands (official app: `n7`).
const BANDS_32_FIRMWARE: [u8; 3] = [1, 4, 15];
/// The LED the official app reads and switches.
const LED: u8 = 0;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

/// The official app's gain buttons, "L" and "H".
const GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// The official app's filter buttons in their order, which is the value sent, with its English labels.
const FILTERS: &[Choice] = &[
    choice(0, "min_phase", "Min Phase"),
    choice(1, "apodizing", "Apodizing"),
    choice(2, "fast_linear", "Fast Linear"),
    choice(3, "fast_linear_lr", "Fast Linear LR"),
    choice(4, "slow_linear", "Slow Linear"),
    choice(5, "fast_min", "Fast Min"),
    choice(6, "slow_min", "Slow Min"),
    choice(7, "low_dispersion", "Low Dispersion"),
];

/// EQ modes by number. The device names the seven built-in ones itself (it sends the names with
/// `GET_EQ_MODE`) and no public source lists them, so they are numbered here. The official app calls the
/// custom modes 7 to 9 Custom1 to Custom3.
const EQ_MODES: &[Choice] = &[
    choice(0, "preset1", "Preset 1"),
    choice(1, "preset2", "Preset 2"),
    choice(2, "preset3", "Preset 3"),
    choice(3, "preset4", "Preset 4"),
    choice(4, "preset5", "Preset 5"),
    choice(5, "preset6", "Preset 6"),
    choice(6, "preset7", "Preset 7"),
    choice(7, "custom1", "Custom1"),
    choice(8, "custom2", "Custom2"),
    choice(9, "custom3", "Custom3"),
];

const SETTINGS: &[SettingSpec] = &[
    // The official app's slider and knob: 0 to 60.
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 60, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTERS)),
    spec(SettingId::Upsampling, "Upsampling", SettingKind::Toggle),
    spec(SettingId::Led, "LED", SettingKind::Toggle),
    spec(SettingId::EqEnabled, "EQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "EQ Preset", SettingKind::Choice(EQ_MODES)),
];

/// Frequencies of the official app's 8-band reset.
const DEFAULT_FREQS: [f64; 8] = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0];

const fn reset_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.71, 0.0)
}

/// The official app's 8-band reset: peaking, Q 0.71, 0 dB (and bandwidth 1).
const FLAT: &[EqBand] = &[
    reset_band(DEFAULT_FREQS[0]),
    reset_band(DEFAULT_FREQS[1]),
    reset_band(DEFAULT_FREQS[2]),
    reset_band(DEFAULT_FREQS[3]),
    reset_band(DEFAULT_FREQS[4]),
    reset_band(DEFAULT_FREQS[5]),
    reset_band(DEFAULT_FREQS[6]),
    reset_band(DEFAULT_FREQS[7]),
];

/// Ranges of the official app's band editor and its pre-gain slider. The device computes its own filters;
/// the sample rate is the one the official app draws with when it knows no other. Eight bands: firmware
/// from 1.4.15 has 32 in custom modes, of which dacctl edits the first eight while the others are flat
/// (`docs/protocols/fosi/ds3.md`).
static DS3_EQ: EqSpec = EqSpec {
    bands: 8,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 0.1 },
    gain_db: Limits { min: -30.0, max: 30.0, step: 0.01 },
    q: Limits { min: 0.1, max: 20.0, step: 0.01 },
    preamp_db: Limits { min: -24.0, max: 0.0, step: 1.0 },
    sample_rate_hz: 48_000.0,
    default_bands: FLAT,
    presets: &[],
    filter_types: &[
        FilterType::Peaking,
        FilterType::LowShelf,
        FilterType::HighShelf,
        FilterType::LowPass,
        FilterType::HighPass,
        FilterType::BandPass,
        FilterType::AllPass,
    ],
    device_presets: Some(DevicePresets { editable: &[7, 8, 9] }),
};

const fn byte_setting(id: SettingId, get: u8, set: u8, after_set: &'static [Step], gate: Gate) -> ByteSetting {
    ByteSetting { id, get, set, index: None, set_reply_has_value: true, after_set, gate }
}

pub(super) static DS3_PROFILE: Profile = Profile {
    // The official app's connect sequence (`Ds3View`), in its order.
    init: &[
        Step::Read(cmd::GET_FIRMWARE_VERSION),
        Step::Read(cmd::GET_EQ_MODE_COUNT),
        Step::Read(cmd::GET_EQ_ENABLE),
        Step::AllModes,
        Step::CurrentMode,
        Step::Bands,
        Step::Read(cmd::GET_CURRENT_UAC_MODE),
        Step::ReadAt(cmd::GET_LED_SWITCH, LED),
        Step::ReadAt(cmd::GET_LED_STATUS, LED),
        Step::Read(cmd::GET_VOLUME),
        Step::Read(cmd::GET_SAMPLE_FORMAT),
        Step::Read(cmd::GET_GAIN_MODE),
        Step::Read(cmd::GET_GAME_MODE),
        Step::Read(cmd::GET_FILTER_MODE),
        Step::Read(cmd::GET_UPSAMPLE),
    ],
    settings: &[
        // The volume write's reply has the volume; the official app reads nothing after it.
        byte_setting(SettingId::Volume, cmd::GET_VOLUME, cmd::SET_VOLUME, &[], Gate::Always),
        byte_setting(
            SettingId::Gain,
            cmd::GET_GAIN_MODE,
            cmd::SET_GAIN_MODE,
            &[Step::ReadAt(cmd::GET_LED_STATUS, LED), Step::Read(cmd::GET_GAIN_MODE)],
            Gate::Always,
        ),
        byte_setting(
            SettingId::DigitalFilter,
            cmd::GET_FILTER_MODE,
            cmd::SET_FILTER_MODE,
            &[Step::Read(cmd::GET_FILTER_MODE)],
            Gate::UacMode(UAC2),
        ),
        byte_setting(
            SettingId::Upsampling,
            cmd::GET_UPSAMPLE,
            cmd::SET_UPSAMPLE,
            &[Step::Read(cmd::GET_EQ_ENABLE), Step::Read(cmd::GET_UPSAMPLE)],
            Gate::UacModeFrom(UAC2, UPSAMPLE_FIRMWARE),
        ),
        // The official app does not read the switch write's reply.
        ByteSetting {
            id: SettingId::Led,
            get: cmd::GET_LED_SWITCH,
            set: cmd::SET_LED_SWITCH,
            index: Some(LED),
            set_reply_has_value: false,
            after_set: &[Step::ReadAt(cmd::GET_LED_SWITCH, LED)],
            gate: Gate::Always,
        },
    ],
    eq_switch_after: &[Step::Read(cmd::GET_UPSAMPLE), Step::Read(cmd::GET_EQ_ENABLE)],
    excludes_eq: Some(SettingId::Upsampling),
    eq_modes: (10, 7),
    custom_modes: &[7, 8, 9],
    bands: BandCount { base: 8, extended: Some((32, BANDS_32_FIRMWARE)) },
    default_freqs: &DEFAULT_FREQS,
    volume_warning_above: Some(50),
};

fn open() -> Box<dyn Driver> {
    Box::new(FosiDriver::new(&DS3, &DS3_PROFILE))
}

/// Fosi Audio DS3 (`docs/protocols/fosi/ds3.md`). Identified by its UAC 1.0 PID, and in UAC 2.0 mode by
/// its product string only: the ZH3 shares that PID, and the official app tells them apart by name.
pub static DS3: DeviceModel = DeviceModel {
    id: "fosi.ds3",
    vendor: "Fosi Audio",
    name: "DS3",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_UAC1 }],
    product_names: &["Fosi Audio DS3", "Fosi DS3", "DS3"],
    name_filters: &[HidFilter::product(VENDOR_ID, PRODUCT_ID_SHARED)],
    settings: SETTINGS,
    eq: Some(&DS3_EQ),
    open,
};
