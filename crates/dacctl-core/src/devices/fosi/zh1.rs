//! Fosi Audio ZH1.
//!
//! Spec: `docs/protocols/fosi/zh1.md`. The driver is [`super::zh`].

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::zh::{BANDS, Family, ZhDriver, ZhProfile};

/// The ZH1 in USB audio class 1.0 mode (official app: `ZH1_UAC1`).
pub const PRODUCT_ID_UAC1: u16 = 0x8988;
/// The ZH1 in USB audio class 2.0 mode (official app: `ZH1_UAC2`).
pub const PRODUCT_ID_UAC2: u16 = 0x8989;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

/// The official page's RCA gain buttons, "L" and "H".
const RCA_GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// The official page's output buttons "PO", "RCA", "ALL" and "LO". PO is the headphone output and LO a line
/// output: in LO the RCA output is at maximum volume (the page's note).
const OUTPUTS: &[Choice] = &[
    choice(0, "po", "PO (headphones)"),
    choice(1, "rca", "RCA"),
    choice(2, "all", "ALL"),
    choice(3, "lo", "LO (line out)"),
];

/// The official page's filter buttons in their order, which is the value sent, with its English labels.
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

/// The official page's screen timeout steps. The device takes their index.
const SCREEN_TIMEOUT: &[Choice] = &[
    choice(0, "5s", "5 seconds"),
    choice(1, "15s", "15 seconds"),
    choice(2, "30s", "30 seconds"),
    choice(3, "60s", "60 seconds"),
    choice(4, "2min", "2 minutes"),
    choice(5, "30min", "30 minutes"),
    choice(6, "60min", "60 minutes"),
];

/// The custom modes after the six built-in ones. The PEQ mode parameter reaches mode 8 at most.
const CUSTOM: [u8; 3] = [6, 7, 8];

/// EQ modes by number. The device names them itself (it sends the names with `GET_EQ_MODE`) and no public
/// source lists them, so they are numbered here; the official page names its export of a custom mode
/// "peq<n>".
const EQ_MODES: &[Choice] = &[
    choice(0, "preset1", "Preset 1"),
    choice(1, "preset2", "Preset 2"),
    choice(2, "preset3", "Preset 3"),
    choice(3, "preset4", "Preset 4"),
    choice(4, "preset5", "Preset 5"),
    choice(5, "preset6", "Preset 6"),
    choice(6, "peq1", "PEQ 1"),
    choice(7, "peq2", "PEQ 2"),
    choice(8, "peq3", "PEQ 3"),
];

const SETTINGS: &[SettingSpec] = &[
    // The official page's knob and slider: 0 to 99.
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 99, step: 1 }),
    spec(SettingId::Gain, "RCA Gain", SettingKind::Choice(RCA_GAIN)),
    spec(SettingId::Output, "Output", SettingKind::Choice(OUTPUTS)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTERS)),
    // The official page's slider: 25 to 100 % in steps of 25. The device takes the step's index (`zh::Param`).
    SettingSpec {
        id: SettingId::ScreenBrightness,
        label: "Screen Brightness",
        kind: SettingKind::Range { min: 25, max: 100, step: 25 },
        unit: Unit { symbol: "%", decimals: 0 },
    },
    spec(SettingId::ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
    spec(SettingId::EqEnabled, "EQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "EQ Preset", SettingKind::Choice(EQ_MODES)),
];

/// Frequencies of the official reset of a custom mode.
const DEFAULT_FREQS: [f64; BANDS] = [32.0, 125.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// Q of the official reset.
const DEFAULT_Q: f64 = 0.71;

const fn reset_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, DEFAULT_Q, 0.0)
}

/// The official reset: eight peaking bands at 0 dB.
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

/// The official page's band editor. Its gain rail goes from −12 to +12 dB, but the gain is written as a whole
/// number of dB from −50 to 0, so dacctl offers −12 to 0.
static ZH1_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 12.0, step: 0.1 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 1.0 },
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
    device_presets: Some(DevicePresets { editable: &CUSTOM }),
};

pub(super) static ZH1_PROFILE: ZhProfile = ZhProfile {
    family: Family::Zh1,
    built_in_modes: 6,
    total_modes: (7, 9),
    custom_modes: &CUSTOM,
    default_freqs: DEFAULT_FREQS,
    default_q: DEFAULT_Q,
};

fn open() -> Box<dyn Driver> {
    Box::new(ZhDriver::new(&ZH1, &ZH1_PROFILE))
}

/// Fosi Audio ZH1 (`docs/protocols/fosi/zh1.md`), by its two PIDs.
pub static ZH1: DeviceModel = DeviceModel {
    id: "fosi.zh1",
    vendor: "Fosi Audio",
    name: "ZH1",
    verified: false,
    hid_ids: &[
        HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_UAC1 },
        HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_UAC2 },
    ],
    product_names: &["Fosi Audio ZH1", "Fosi ZH1", "ZH1"],
    name_filters: &[],
    settings: SETTINGS,
    eq: Some(&ZH1_EQ),
    open,
};
