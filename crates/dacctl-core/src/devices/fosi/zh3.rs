//! Fosi Audio ZH3.
//!
//! Spec: `docs/protocols/fosi/zh3.md`. The driver is [`super::zh`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidFilter;

use super::zh::{BANDS, Family, ZhDriver, ZhProfile};
use super::{PRODUCT_ID_SHARED, VENDOR_ID};

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

/// The device's slot for custom EQs (official `J`): the official page keeps its six custom presets in the
/// browser and writes the chosen one into this mode.
const CUSTOM: u8 = 6;

/// EQ modes by number: the official page's names for the six built-in ones, and the custom slot.
const EQ_MODES: &[Choice] = &[
    choice(0, "rock", "ROCK"),
    choice(1, "vocal", "VOCAL"),
    choice(2, "bass", "BASS"),
    choice(3, "treble", "TREBLE"),
    choice(4, "clear", "CLEAR"),
    choice(5, "soft", "SOFT"),
    choice(CUSTOM as i32, "custom", "Custom"),
];

/// The official page shows the EQ only (no volume or filter control, though it reads both at connect).
const SETTINGS: &[SettingSpec] = &[
    spec(SettingId::EqEnabled, "EQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "EQ Preset", SettingKind::Choice(EQ_MODES)),
];

/// Frequencies of the official page's reset of a custom preset.
const DEFAULT_FREQS: [f64; BANDS] = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 4000.0, 16000.0];
/// Q of the official page's reset.
const DEFAULT_Q: f64 = 0.7;

const fn reset_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, DEFAULT_Q, 0.0)
}

/// The official page's reset: eight peaking bands at 0 dB.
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

/// The official page's band editor and gain rail. The device computes its own filters; the sample rate is the
/// one the page draws with when it knows no other.
static ZH3_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 12.0, step: 0.1 },
    preamp_db: Limits { min: -50.0, max: 0.0, step: 1.0 },
    sample_rate_hz: 48_000.0,
    default_bands: FLAT,
    presets: &[],
    // The page's filter menu, without Bypass.
    filter_types: &[
        FilterType::Peaking,
        FilterType::LowShelf,
        FilterType::HighShelf,
        FilterType::LowPass,
        FilterType::HighPass,
    ],
    device_presets: Some(DevicePresets { editable: &[CUSTOM] }),
};

pub(super) static ZH3_PROFILE: ZhProfile = ZhProfile {
    family: Family::Zh3,
    built_in_modes: 6,
    // The page needs the custom slot (mode 6) to be a custom mode, and takes at most nine.
    total_modes: (7, 9),
    custom_modes: &[CUSTOM],
    default_freqs: DEFAULT_FREQS,
    default_q: DEFAULT_Q,
};

fn open() -> Box<dyn Driver> {
    Box::new(ZhDriver::new(&ZH3, &ZH3_PROFILE))
}

/// Fosi Audio ZH3 (`docs/protocols/fosi/zh3.md`). Identified by its product string only: it uses the PID of
/// the DS3 in UAC 2.0 mode, and the official app tells them apart by name.
pub static ZH3: DeviceModel = DeviceModel {
    id: "fosi.zh3",
    vendor: "Fosi Audio",
    name: "ZH3",
    verified: false,
    hid_ids: &[],
    product_names: &["Fosi Audio ZH3", "Fosi ZH3", "ZH3"],
    name_filters: &[HidFilter::product(VENDOR_ID, PRODUCT_ID_SHARED)],
    settings: SETTINGS,
    eq: Some(&ZH3_EQ),
    open,
};
