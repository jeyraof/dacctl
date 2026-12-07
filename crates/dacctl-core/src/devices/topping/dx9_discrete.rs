//! TOPPING DX9 Discrete.
//!
//! Spec: `docs/protocols/topping/dx9-discrete.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app's `dx9d` profile and its DX9 Discrete store: announce the PC session
//! (value 2) and send `agreementConfig` (which also makes the device send its PEQ configs), then read the
//! 56-word settings block and the sample rate, and ask for the PEQ configs again unless they are already
//! coming. Like the official app, dacctl sends each of these without waiting for an answer and takes every
//! value from whatever frame brings it ([`hid::Sequence`]): a device that first sends its state and answers
//! reads only afterwards, as a real DX1 II does, then costs time and nothing else. Until a settings block the
//! official parser accepts has arrived nothing is written (the official app's compatibility check), and the
//! settings read goes out again every second heartbeat (the official app: every 8 s). A heartbeat goes out
//! every 5 s, and `shutdownState` when the device is closed ([`Driver::close_requests`]).
//!
//! Everything the official home screen offers is here, in its order and tabs ([`Driver::sections`]): power
//! (standby, and the official settings reads after waking, with a reconnect watch as the DX1 II needs), mute, the volume in the device's 0.5 or 1 dB
//! steps, the sample rate, crossfeed, gain, input and output with their option masks, input switching, UAC
//! (with an expected reconnect), Bluetooth and aptX, the IIS options, polarity, balance, volume step,
//! conversion mode, the display settings, power trigger, DSD bypass, the memories, the remote and knob
//! functions, scenes (recall with the official reconnect watch, save), and the PEQ: its switch, the config in
//! use, its first 10 bands with every filter type as the official editor shows them (written on Apply, the
//! official way), renaming and creating configs. Left out: factory reset, firmware update, the PEQ preview,
//! real-time PEQ writes, separate left and right channels and deleting configs.

use std::cell::Cell;
use std::collections::BTreeMap;

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{
    ActionId, ActionSpec, AfterAction, Choice, Confirm, DeviceModel, Reconnect, Section, SectionItem, SettingId,
    SettingKind, SettingSpec, Status, Unit,
};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Sequence, cmd, send};
use super::peq::{self, PeqConfig, RawBand};

const LAYOUT: Layout = Layout::Shifted;

// DX9 Discrete commands (official constant table, module 11010). The 0x71xx numbers are this model's own: the
// DX5 II and the D900 use several of them for other things.
const CMD_POWER: u16 = 0x7101;
const CMD_VOLUME: u16 = 0x7102;
const CMD_MUTE: u16 = 0x7103;
const CMD_INPUT: u16 = 0x7104;
const CMD_OUTPUT: u16 = 0x7105;
/// Official `audioBluetooth`: the Bluetooth receiver, 0 off, 1 on.
const CMD_BLUETOOTH: u16 = 0x7106;
const CMD_APTX: u16 = 0x7107;
const CMD_REMOTE: u16 = 0x7108;
const CMD_UAC: u16 = 0x7109;
const CMD_SCREEN_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as 56 frames.
const CMD_GET_SETTINGS: u16 = 0x710C;
/// Official `lineMode`, the "Conversion mode": 0 preamp, 1 DAC.
const CMD_LINE_MODE: u16 = 0x710E;
/// The sample rate; the official app sends this read as a write frame.
const CMD_GET_SAMPLING: u16 = 0x710F;
const CMD_CALL_C1: u16 = 0x7111;
const CMD_CALL_C2: u16 = 0x7112;
const CMD_HOME_PAGE: u16 = 0x7113;
const CMD_THEME: u16 = 0x7114;
const CMD_POWER_TRIGGER: u16 = 0x7115;
const CMD_BALANCE: u16 = 0x7116;
const CMD_HEADPHONE_GAIN: u16 = 0x7117;
/// Official `multifunctionKey`: what a short press of the knob does.
const CMD_KNOB: u16 = 0x7118;
const CMD_LANGUAGE: u16 = 0x7119;
/// Official `inputMode`: 0 auto, 1 manual input switching.
const CMD_INPUT_MODE: u16 = 0x711A;
/// Bit mask of the inputs the device switches between (official "Input options").
const CMD_INPUT_OPTION: u16 = 0x711B;
/// Bit mask of the outputs (official "Output options").
const CMD_OUTPUT_OPTION: u16 = 0x711C;
const CMD_POLARITY: u16 = 0x711D;
const CMD_VOLUME_STEP: u16 = 0x711E;
/// Official `vuMeterLevel`: the classic VU meter's 0 dB, +4 or +10 dBu.
const CMD_VU_LEVEL: u16 = 0x711F;
/// Official `vuMode`: the "VU Bar" (level meter).
const CMD_VU_MODE: u16 = 0x7120;
const CMD_VOLUME_MEMORY: u16 = 0x7121;
const CMD_PEQ_MEMORY: u16 = 0x7122;
const CMD_REMOTE_A: u16 = 0x7123;
const CMD_REMOTE_B: u16 = 0x7124;
/// The ambient light under the glass top (official `ledBrightness`; "LED" on the device's screen).
const CMD_LED_BRIGHTNESS: u16 = 0x7127;
const CMD_IIS_PHASE: u16 = 0x7128;
const CMD_IIS_DSD_CHANNEL: u16 = 0x7129;
/// Official `dsdMute`: the IIS input's DSD mute signal, 0 off, 1 active high, 2 active low.
const CMD_DSD_MUTE: u16 = 0x712A;
/// Crossfeed kind: 0 convolution, 1 simple, 2 off.
const CMD_CROSSFEED_TYPE: u16 = 0x712B;
/// Convolution crossfeed: 0 small room (C1), 1 studio room (C2).
const CMD_CROSSFEED_CONVOLUTION: u16 = 0x712C;
/// Simple crossfeed: 0 Improved (S1), 1 Default (S2), 2 ChuMoy (S3), 3 JanMeier (S4).
const CMD_CROSSFEED_SIMPLE: u16 = 0x712D;
const CMD_PEQ_STATE: u16 = 0x7132;
const CMD_HEARTBEAT: u16 = 0x7134;
const CMD_SAVE_C1: u16 = 0x7135;
const CMD_SAVE_C2: u16 = 0x7136;
const CMD_VU_STYLE: u16 = 0x713A;
const CMD_SCREEN_MODE: u16 = 0x713B;
const CMD_DSD_BYPASS: u16 = 0x713F;

/// Words of the settings block (official parser).
const SETTINGS_WORDS: u8 = 56;
const W_POWERED: usize = 0;
const W_VOLUME: usize = 9;
const W_MUTE: usize = 10;
const W_SAMPLE_RATE: usize = 27;
const W_VOLUME_STEP: usize = 32;
const W_CROSSFEED: [usize; 3] = [42, 43, 44];
const W_MCU_VERSION: usize = 46;
const W_PEQ_ON: usize = 54;
const W_PEQ_SLOT: usize = 55;
/// The official heartbeat period.
const HEARTBEAT_MS: u32 = 5000;
/// Waits of the official connect sequence.
const CONNECT_SETTLE_MS: u32 = 100;
/// The official app reads the config in use and the PEQ switch 240 ms after selecting a config, and
/// waits 120 ms after that.
const SELECT_SETTLE_MS: u32 = 240;
/// The official app checks the PEQ switch with a settings read 250 ms after writing it.
const PEQ_STATE_CHECK_MS: u32 = 250;
/// The official app sends volume frames one at a time, the next 50 ms after the last one went out.
const VOLUME_SETTLE_MS: u32 = 50;
/// After waking the device the official app reads the settings 250, 800, 1600 and 3000 ms later, until a
/// settings block says it is on: the wait after the power frame, then after each read.
const WAKE_SETTLES: [u32; 5] = [250, 550, 800, 1400, 0];
/// Heartbeats between the settings reads while no settings block has come (official: 8 s).
const RECHECK_TICKS: u32 = 2;
/// Heartbeats during which the settings read waits while settings frames keep coming (official: up to 30 s).
const RECHECK_EXTEND_TICKS: u32 = 6;
/// Heartbeats a scene recall keeps the scenes and the PEQ locked without a settings block (official: 6 s).
const SCENE_TICKS: u32 = 2;
/// Words of a config the official app writes when it creates one (`downloadSingleConfig`).
const STORED_CONFIG_WORDS: usize = 74;
/// The configs a DX9 Discrete keeps (official limit).
const MAX_CONFIGS: usize = 10;
/// Bands the official PEQ editor shows and edits (`tL`: at most 10, for every model). A config keeps 11; the
/// 11th is written back as read.
const EDIT_BANDS: usize = 10;
/// Highest Q the official DX9 Discrete writer sends.
const MAX_Q: f64 = 15.0;
/// Longest config name the official app writes (module 41719 `l`): 14 bytes of printable ASCII.
const NAME_MAX: usize = 14;

/// The official app's scene recall watch (`callScene`): the device may drop off USB within 5 s and come back
/// within 45 s.
const SCENE_RECONNECT: Reconnect = Reconnect { watch_ms: 5_000, timeout_ms: 45_000 };
/// A UAC switch re-enumerates the USB device. The official app watches for it on the D900 only (10 s, then up to
/// 60 s); dacctl uses those times for the DX9 Discrete too.
const UAC_RECONNECT: Reconnect = Reconnect { watch_ms: 10_000, timeout_ms: 60_000 };
/// dacctl's precaution when it wakes the device: a real DX1 II drops off USB and comes back then (2026-12-08), so the
/// DX9 Discrete is watched for the same, as long as the DX1 II (3 s, then up to 30 s). The official app expects
/// nothing for the DX9 Discrete; a device that stays connected just ends the watch.
const WAKE_RECONNECT: Reconnect = Reconnect { watch_ms: 3_000, timeout_ms: 30_000 };

// Lock reasons, the official app's words where it has them.
/// Official `firmwareCompatibilityCheckingMessage`, shown until a settings block arrives.
const CHECKING: &str =
    "Reading the device communication capabilities. No control commands will be sent until this check finishes.";
/// Official `runtimeDx5iiStandbyLocked`, which the DX9 Discrete's PEQ actions throw in standby.
const STANDBY: &str = "Wake the device before changing settings";
/// Official `loading`, which the PEQ actions throw while the power changes or a scene is recalled.
const LOADING: &str = "Loading...";
const VOLUME_FIXED: &str = "The volume is fixed: the conversion mode is DAC and a line output is selected";
const APTX_OFF: &str = "Turn Bluetooth mode on first";
const REMOTE_OFF: &str = "Turn Remote on first";

/// How a setting's word and reports read (official parser, module 45998).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// Two values: the settings block reads any value but 0 as 1, a report must be 0 or 1.
    Flag,
    /// A list of `n` values: the settings block reads any other value as `default`, a report must be in the
    /// list.
    List { n: u32, default: i32 },
    /// Balance: signed, cut to ±95 and rounded to steps of 5. A report must already be within ±95.
    Balance,
    /// A bit mask of `n` items: a report must be below `2^n`; no item set reads as the first.
    Mask { n: u32 },
}

/// A setting written with its own command and read from one word of the settings block.
struct Field {
    id: SettingId,
    cmd: u16,
    word: usize,
    read: Read,
}

const fn list(n: u32, default: i32) -> Read {
    Read::List { n, default }
}

/// The settings block words and commands of the plain settings (official parser and writers). Power, mute,
/// volume, volume step, sample rate, crossfeed and the PEQ are handled apart.
const FIELDS: &[Field] = &[
    Field { id: SettingId::Input, cmd: CMD_INPUT, word: 11, read: list(8, 0) },
    Field { id: SettingId::Output, cmd: CMD_OUTPUT, word: 12, read: list(11, 0) },
    Field { id: SettingId::Gain, cmd: CMD_HEADPHONE_GAIN, word: 13, read: Read::Flag },
    Field { id: SettingId::HomeScreen, cmd: CMD_HOME_PAGE, word: 14, read: list(3, 0) },
    Field { id: SettingId::ThemeColor, cmd: CMD_THEME, word: 15, read: list(9, 0) },
    Field { id: SettingId::PowerTrigger, cmd: CMD_POWER_TRIGGER, word: 16, read: list(3, 0) },
    Field { id: SettingId::Balance, cmd: CMD_BALANCE, word: 17, read: Read::Balance },
    Field { id: SettingId::LineOutMode, cmd: CMD_LINE_MODE, word: 19, read: Read::Flag },
    Field { id: SettingId::BluetoothMode, cmd: CMD_BLUETOOTH, word: 20, read: Read::Flag },
    Field { id: SettingId::BluetoothAptx, cmd: CMD_APTX, word: 21, read: Read::Flag },
    Field { id: SettingId::RemoteControl, cmd: CMD_REMOTE, word: 22, read: Read::Flag },
    Field { id: SettingId::KnobFunction, cmd: CMD_KNOB, word: 23, read: list(12, 1) },
    Field { id: SettingId::UacMode, cmd: CMD_UAC, word: 24, read: Read::Flag },
    Field { id: SettingId::ScreenBrightness, cmd: CMD_SCREEN_BRIGHTNESS, word: 25, read: list(4, 1) },
    Field { id: SettingId::DeviceLanguage, cmd: CMD_LANGUAGE, word: 26, read: list(2, 0) },
    Field { id: SettingId::InputSwitchMode, cmd: CMD_INPUT_MODE, word: 28, read: Read::Flag },
    Field { id: SettingId::I2sPhase, cmd: CMD_IIS_PHASE, word: 29, read: Read::Flag },
    Field { id: SettingId::InputOptions, cmd: CMD_INPUT_OPTION, word: 30, read: Read::Mask { n: 8 } },
    Field { id: SettingId::OutputOptions, cmd: CMD_OUTPUT_OPTION, word: 31, read: Read::Mask { n: 11 } },
    Field { id: SettingId::Polarity, cmd: CMD_POLARITY, word: 33, read: Read::Flag },
    Field { id: SettingId::VolumeMemory, cmd: CMD_VOLUME_MEMORY, word: 34, read: list(3, 1) },
    Field { id: SettingId::EqMemory, cmd: CMD_PEQ_MEMORY, word: 35, read: list(3, 1) },
    Field { id: SettingId::I2sDsdChannel, cmd: CMD_IIS_DSD_CHANNEL, word: 36, read: Read::Flag },
    Field { id: SettingId::I2sDsdMute, cmd: CMD_DSD_MUTE, word: 37, read: list(3, 0) },
    Field { id: SettingId::VuMeterReference, cmd: CMD_VU_LEVEL, word: 38, read: list(2, 0) },
    Field { id: SettingId::LevelMeter, cmd: CMD_VU_MODE, word: 39, read: list(4, 1) },
    Field { id: SettingId::RemoteButtonA, cmd: CMD_REMOTE_A, word: 40, read: list(12, 2) },
    Field { id: SettingId::RemoteButtonB, cmd: CMD_REMOTE_B, word: 41, read: list(12, 7) },
    Field { id: SettingId::VuMeterStyle, cmd: CMD_VU_STYLE, word: 48, read: list(2, 0) },
    Field { id: SettingId::ScreenMode, cmd: CMD_SCREEN_MODE, word: 49, read: Read::Flag },
    Field { id: SettingId::AmbientLight, cmd: CMD_LED_BRIGHTNESS, word: 51, read: list(4, 1) },
    Field { id: SettingId::DsdBypass, cmd: CMD_DSD_BYPASS, word: 53, read: Read::Flag },
];

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The inputs as the official app names them (English; the same keys as the D900's, which has the same
/// inputs). The bit of an input in the input options mask is its value.
const INPUTS: &[Choice] = &[
    choice(0, "usb", "USB"),
    choice(1, "optical_1", "Optical 1"),
    choice(2, "optical_2", "Optical 2"),
    choice(3, "coaxial_1", "Coaxial 1"),
    choice(4, "coaxial_2", "Coaxial 2"),
    choice(5, "aes", "AES"),
    choice(6, "iis", "IIS"),
    choice(7, "bluetooth", "Bluetooth"),
];

const INPUT_BITS: &[Choice] = &[
    choice(1, "usb", "USB"),
    choice(1 << 1, "optical_1", "Optical 1"),
    choice(1 << 2, "optical_2", "Optical 2"),
    choice(1 << 3, "coaxial_1", "Coaxial 1"),
    choice(1 << 4, "coaxial_2", "Coaxial 2"),
    choice(1 << 5, "aes", "AES"),
    choice(1 << 6, "iis", "IIS"),
    choice(1 << 7, "bluetooth", "Bluetooth"),
];

/// The outputs (official `homeDx9dOutput*`).
const OUTPUTS: &[Choice] = &[
    choice(0, "all_outputs", "All"),
    choice(1, "line_all", "All line outputs"),
    choice(2, "pre_all", "All preamp outputs"),
    choice(3, "hp_all", "All headphone outputs"),
    choice(4, "line_rca", "Line RCA"),
    choice(5, "line_xlr", "Line XLR"),
    choice(6, "pre_rca", "Preamp RCA"),
    choice(7, "pre_xlr", "Preamp XLR"),
    choice(8, "hp_635", "Headphone 6.35"),
    choice(9, "hp_44", "Headphone 4.4"),
    choice(10, "hp_xlr4", "Headphone XLR-4"),
];

const OUTPUT_BITS: &[Choice] = &[
    choice(1, "all_outputs", "All"),
    choice(1 << 1, "line_all", "All line outputs"),
    choice(1 << 2, "pre_all", "All preamp outputs"),
    choice(1 << 3, "hp_all", "All headphone outputs"),
    choice(1 << 4, "line_rca", "Line RCA"),
    choice(1 << 5, "line_xlr", "Line XLR"),
    choice(1 << 6, "pre_rca", "Preamp RCA"),
    choice(1 << 7, "pre_xlr", "Preamp XLR"),
    choice(1 << 8, "hp_635", "Headphone 6.35"),
    choice(1 << 9, "hp_44", "Headphone 4.4"),
    choice(1 << 10, "hp_xlr4", "Headphone XLR-4"),
];

/// The line outputs, which play at full level while the conversion mode is DAC (the official app locks the
/// volume then).
const LINE_OUTPUTS: [i32; 3] = [1, 4, 5];

const GAINS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

const POLARITIES: &[Choice] = &[choice(0, "normal", "Standard"), choice(1, "inverted", "Inverted")];

/// dacctl's single crossfeed choice for the official list, which writes two commands (see [`crossfeed`]).
const CROSSFEEDS: &[Choice] = &[
    choice(0, "off", "Off"),
    choice(1, "c1", "C1 · Small Room"),
    choice(2, "c2", "C2 · Studio Room"),
    choice(3, "s1", "S1 · Improved"),
    choice(4, "s2", "S2 · Default"),
    choice(5, "s3", "S3 · ChuMoy"),
    choice(6, "s4", "S4 · JanMeier"),
];

/// Official order: Manual, then Auto.
const INPUT_SWITCH_MODES: &[Choice] = &[choice(1, "manual", "Manual"), choice(0, "auto", "Auto")];

const UAC_MODES: &[Choice] = &[choice(0, "uac1", "UAC 1.0"), choice(1, "uac2", "UAC 2.0")];

const BLUETOOTH_MODES: &[Choice] = &[choice(0, "off", "Off"), choice(1, "on", "On")];

const IIS_PHASES: &[Choice] = &[choice(0, "standard", "Standard"), choice(1, "inverted", "Inverted")];

const IIS_DSD_CHANNELS: &[Choice] = &[choice(0, "standard", "Standard"), choice(1, "swap", "Swap")];

const DSD_MUTES: &[Choice] =
    &[choice(0, "off", "Off"), choice(1, "active_high", "Active high"), choice(2, "active_low", "Active low")];

const VOLUME_STEPS: &[Choice] = &[choice(0, "half_db", "0.5 dB"), choice(1, "one_db", "1 dB")];

const LINE_MODES: &[Choice] = &[choice(0, "preamp", "Preamp"), choice(1, "dac", "DAC")];

/// The official app's names for the DX9 Discrete's themes.
const THEMES: &[Choice] = &[
    choice(0, "aurora", "Aurora"),
    choice(1, "orange", "Orange"),
    choice(2, "peru", "Peru"),
    choice(3, "bean_green", "Bean Green"),
    choice(4, "dark_khaki", "Dark Khaki"),
    choice(5, "rose_brown", "Rose Brown"),
    choice(6, "blue", "Blue"),
    choice(7, "fantasy_purple", "Fantasy Purple"),
    choice(8, "white", "White"),
];

/// "Spectrum" for the FFT view, short enough for the segmented control (shared by the TOPPING models).
const HOME_SCREENS: &[Choice] =
    &[choice(0, "normal", "Normal"), choice(1, "vu", "VU Meter"), choice(2, "fft", "Spectrum")];

/// Official order: Chinese, then English.
const LANGUAGES: &[Choice] = &[choice(1, "chinese", "Chinese"), choice(0, "english", "English")];

const BRIGHTNESS: &[Choice] =
    &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High"), choice(3, "auto", "Auto")];

const VU_STYLES: &[Choice] = &[choice(0, "classic", "Classic"), choice(1, "blue", "Blue")];

const VU_LEVELS: &[Choice] = &[choice(0, "plus4", "+4 dBu"), choice(1, "plus10", "+10 dBu")];

const LEVEL_METERS: &[Choice] =
    &[choice(0, "off", "Off"), choice(1, "all_on", "All on"), choice(2, "normal", "Normal"), choice(3, "fft", "FFT")];

const SCREEN_MODES: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "inverted", "Inverted")];

const AMBIENT_LIGHT: &[Choice] =
    &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High"), choice(3, "off", "Off")];

const POWER_TRIGGERS: &[Choice] = &[choice(0, "signal", "Signal"), choice(1, "v12", "12V"), choice(2, "off", "Off")];

const MEMORIES: &[Choice] =
    &[choice(0, "follow_input", "Follow Input"), choice(1, "follow_output", "Follow Output"), choice(2, "off", "Off")];

/// What the knob's short press and the remote's buttons A and B do (official list, module 45998 `tY`).
const BUTTON_FUNCTIONS: &[Choice] = &[
    choice(0, "mute", "Mute"),
    choice(1, "input_select", "Input select"),
    choice(2, "output_select", "Output select"),
    choice(3, "gain_select", "Gain"),
    choice(4, "home_select", "Home select"),
    choice(5, "brightness_select", "Brightness"),
    choice(6, "dim_screen", "Dim screen"),
    choice(7, "trigger_toggle", "On/Off trigger"),
    choice(8, "peq", "PEQ"),
    choice(9, "peq_config", "PEQ configuration"),
    choice(10, "crossfeed_type", "Crossfeed type"),
    choice(11, "crossfeed_config", "Crossfeed configuration"),
];

/// PEQ config slots, as the official app's quick selector names them (EQ1…). A device has up to 10.
const CONFIGS: &[Choice] = &[
    choice(0, "eq1", "EQ1"),
    choice(1, "eq2", "EQ2"),
    choice(2, "eq3", "EQ3"),
    choice(3, "eq4", "EQ4"),
    choice(4, "eq5", "EQ5"),
    choice(5, "eq6", "EQ6"),
    choice(6, "eq7", "EQ7"),
    choice(7, "eq8", "EQ8"),
    choice(8, "eq9", "EQ9"),
    choice(9, "eq10", "EQ10"),
];

const SCENES: &[Choice] = &[choice(0, "c1", "C1"), choice(1, "c2", "C2")];

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const fn pick(id: SettingId, label: &'static str, choices: &'static [Choice]) -> SettingSpec {
    spec(id, label, SettingKind::Choice(choices))
}

const fn mask(id: SettingId, label: &'static str, bits: &'static [Choice]) -> SettingSpec {
    spec(id, label, SettingKind::Mask { bits, min_set: 1 })
}

/// The official app's labels (English), in the order of its DX9 Discrete home screen: the volume panel, the
/// PEQ (in the EQ panel), then the four settings tabs.
const DX9_DISCRETE_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Power, "Power", SettingKind::Toggle),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    // Tenths of a dB, −99 to 0 dB; the device stores 0.5 or 1 dB steps (its volume step).
    SettingSpec {
        id: SettingId::Volume,
        label: "Volume",
        kind: SettingKind::Range { min: -990, max: 0, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::SampleRate, "Sample Rate", SettingKind::Status(Status::SampleRate)),
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    pick(SettingId::EqPreset, "PEQ Config", CONFIGS),
    pick(SettingId::Crossfeed, "Crossfeed", CROSSFEEDS),
    pick(SettingId::Gain, "Gain", GAINS),
    pick(SettingId::Input, "Input Source", INPUTS),
    pick(SettingId::InputSwitchMode, "Input Switching Mode", INPUT_SWITCH_MODES),
    mask(SettingId::InputOptions, "Input Options", INPUT_BITS),
    pick(SettingId::UacMode, "UAC", UAC_MODES),
    pick(SettingId::BluetoothMode, "Bluetooth Mode", BLUETOOTH_MODES),
    spec(SettingId::BluetoothAptx, "Bluetooth aptX", SettingKind::Toggle),
    pick(SettingId::I2sPhase, "IIS Phase", IIS_PHASES),
    pick(SettingId::I2sDsdChannel, "IIS DSD Channel", IIS_DSD_CHANNELS),
    pick(SettingId::I2sDsdMute, "DSD MUTE", DSD_MUTES),
    pick(SettingId::Output, "Output", OUTPUTS),
    mask(SettingId::OutputOptions, "Output Options", OUTPUT_BITS),
    pick(SettingId::Polarity, "Polarity", POLARITIES),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5dB" … "R 9.5dB").
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    pick(SettingId::VolumeStep, "Volume Step", VOLUME_STEPS),
    pick(SettingId::LineOutMode, "Conversion Mode", LINE_MODES),
    pick(SettingId::ThemeColor, "Theme", THEMES),
    pick(SettingId::HomeScreen, "Home Screen", HOME_SCREENS),
    pick(SettingId::DeviceLanguage, "Language", LANGUAGES),
    pick(SettingId::ScreenBrightness, "Screen Brightness", BRIGHTNESS),
    pick(SettingId::VuMeterStyle, "VU Style", VU_STYLES),
    pick(SettingId::VuMeterReference, "Classic VU 0dB Level", VU_LEVELS),
    pick(SettingId::LevelMeter, "VU Bar", LEVEL_METERS),
    pick(SettingId::ScreenMode, "Screen", SCREEN_MODES),
    pick(SettingId::AmbientLight, "Ambient Light", AMBIENT_LIGHT),
    pick(SettingId::PowerTrigger, "Power Trigger", POWER_TRIGGERS),
    spec(SettingId::DsdBypass, "DSD Bypass", SettingKind::Toggle),
    pick(SettingId::VolumeMemory, "Volume Memory", MEMORIES),
    pick(SettingId::EqMemory, "PEQ Memory", MEMORIES),
    spec(SettingId::RemoteControl, "Remote", SettingKind::Toggle),
    pick(SettingId::KnobFunction, "Knob Short-Press Function", BUTTON_FUNCTIONS),
    pick(SettingId::RemoteButtonA, "Button A", BUTTON_FUNCTIONS),
    pick(SettingId::RemoteButtonB, "Button B", BUTTON_FUNCTIONS),
];

/// The official scene save confirmation (`homeDx1NextSceneSaveConfirmTitle`, `homeDx9dSceneSaveDescription`,
/// `homeDx1NextConfirmSave`); `{choice}` is the scene.
const SCENE_SAVE: Confirm = Confirm {
    title: "Save to {choice}",
    body: "Current device settings will be saved to the selected scene. Power and mute state are not saved.",
    button: "Save",
};

/// Before a UAC switch: the official app's wording for the same switch on the D10 III (`d10iiiUac_confirm`); the
/// DX9 Discrete's screen asks nothing.
const UAC_SWITCH: Confirm = Confirm {
    title: "UAC",
    body: "Switching to {choice} will re-enumerate USB and interrupt playback. You may need to select the computer's playback device again and resume playback afterward. Switch now?",
    button: "Switch",
};

/// Before the conversion mode goes to DAC (dacctl's words: the official app asks nothing).
const DAC_MODE: Confirm = Confirm {
    title: "Conversion mode: DAC",
    body: "In DAC mode the line outputs play at full level and the volume no longer controls them. Lower the volume of the equipment after the DX9 Discrete before confirming.",
    button: "Switch",
};

/// Before a line output is chosen in DAC mode (dacctl's words).
const LINE_OUTPUT_FIXED: Confirm = Confirm {
    title: "{choice} at full level",
    body: "The conversion mode is DAC, so this output plays at full level and the volume does not control it. Lower the volume of the equipment after the DX9 Discrete before confirming.",
    button: "Switch",
};

/// Before the power trigger changes (dacctl's words: the official app asks nothing).
const POWER_TRIGGER: Confirm = Confirm {
    title: "Power Trigger: {choice}",
    body: "The 12 V trigger turns the equipment connected to it on and off. Check what is connected before changing it.",
    button: "Change",
};

const DX9_DISCRETE_ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::SceneRecall,
        label: "Recall Scene",
        choices: SCENES,
        confirm: None,
        after: AfterAction::Reconnect(SCENE_RECONNECT),
    },
    ActionSpec {
        id: ActionId::SceneSave,
        label: "Save Scene",
        choices: SCENES,
        confirm: Some(SCENE_SAVE),
        after: AfterAction::Nothing,
    },
];

const fn s(id: SettingId) -> SectionItem {
    SectionItem::Setting(id)
}

/// The official DX9 Discrete home screen in its order: the volume panel (with its quick crossfeed and gain;
/// the PEQ switch and config are in the EQ panel), the scenes, then the settings tabs. The input and output
/// overview panels repeat the first settings of their tabs.
const DX9_DISCRETE_SECTIONS: &[Section] = &[
    Section {
        key: "volume",
        label: "Volume",
        note: "",
        items: &[
            s(SettingId::Power),
            s(SettingId::Mute),
            s(SettingId::Volume),
            s(SettingId::SampleRate),
            s(SettingId::Crossfeed),
            s(SettingId::Gain),
        ],
    },
    Section {
        key: "scenes",
        label: "Scenes",
        note: "",
        items: &[SectionItem::Action(ActionId::SceneRecall), SectionItem::Action(ActionId::SceneSave)],
    },
    Section {
        key: "input_settings",
        label: "Input Settings",
        note: "",
        items: &[
            s(SettingId::Input),
            s(SettingId::InputSwitchMode),
            s(SettingId::InputOptions),
            s(SettingId::UacMode),
            s(SettingId::BluetoothMode),
            s(SettingId::BluetoothAptx),
            s(SettingId::I2sPhase),
            s(SettingId::I2sDsdChannel),
            s(SettingId::I2sDsdMute),
        ],
    },
    Section {
        key: "output_settings",
        label: "Output Settings",
        note: "",
        items: &[
            s(SettingId::Output),
            s(SettingId::OutputOptions),
            s(SettingId::Polarity),
            s(SettingId::Balance),
            s(SettingId::VolumeStep),
            s(SettingId::LineOutMode),
        ],
    },
    Section {
        key: "display_settings",
        label: "Display Settings",
        note: "",
        items: &[
            s(SettingId::ThemeColor),
            s(SettingId::HomeScreen),
            s(SettingId::DeviceLanguage),
            s(SettingId::ScreenBrightness),
            s(SettingId::VuMeterStyle),
            s(SettingId::VuMeterReference),
            s(SettingId::LevelMeter),
            s(SettingId::ScreenMode),
            s(SettingId::AmbientLight),
        ],
    },
    Section {
        key: "advanced_settings",
        label: "Advanced Settings",
        note: "",
        items: &[
            s(SettingId::PowerTrigger),
            s(SettingId::DsdBypass),
            s(SettingId::VolumeMemory),
            s(SettingId::EqMemory),
            s(SettingId::RemoteControl),
            s(SettingId::KnobFunction),
            s(SettingId::RemoteButtonA),
            s(SettingId::RemoteButtonB),
        ],
    },
];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official DX9 Discrete writer clamps them (Q up to 15), with the 10 bands of the official PEQ
/// editor and every filter type it offers (as numbered in [`peq::FILTER_CODES`]). No positive preamp, as for
/// every TOPPING model in dacctl. The device computes its own coefficients; the sample rate is for drawing only.
static DX9_DISCRETE_EQ: EqSpec = EqSpec {
    bands: EDIT_BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: MAX_Q, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; EDIT_BANDS],
    presets: &[],
    filter_types: &peq::FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] }),
};

fn open_dx9_discrete() -> Box<dyn Driver> {
    Box::new(Dx9DiscreteDriver::new())
}

/// TOPPING DX9 Discrete (`docs/protocols/topping/dx9-discrete.md`).
pub static DX9_DISCRETE: DeviceModel = DeviceModel {
    id: "topping.dx9-discrete",
    vendor: "TOPPING",
    name: "DX9 Discrete",
    verified: false,
    hid_ids: &[],
    product_names: &["DX9D", "DX9DISCRETE"],
    name_filters: &[APP_FILTER],
    settings: DX9_DISCRETE_SETTINGS,
    eq: Some(&DX9_DISCRETE_EQ),
    open: open_dx9_discrete,
};

fn write(cmd: u16, data: u32, settle_ms: u32) -> Request {
    send(Frame::write(cmd, data), LAYOUT, settle_ms)
}

/// A read as the official app sends every one: without waiting for the answer.
fn read(cmd: u16) -> Request {
    send(Frame::read(cmd), LAYOUT, 0)
}

/// The crossfeed choice of the three crossfeed words (kind, convolution room, simple variant), or `None`
/// for values outside the official lists.
fn crossfeed(kind: u32, convolution: u32, simple: u32) -> Option<i32> {
    match kind {
        0 if convolution < 2 => Some(1 + convolution as i32),
        1 if simple < 4 => Some(3 + simple as i32),
        2 => Some(0),
        _ => None,
    }
}

/// The frames the official app sends for a crossfeed choice: the kind, then the room or variant (its fixed
/// order of settings; the D900's goes the other way).
fn crossfeed_frames(value: i32) -> Vec<(u16, u32)> {
    match value {
        0 => vec![(CMD_CROSSFEED_TYPE, 2)],
        1 | 2 => vec![(CMD_CROSSFEED_TYPE, 0), (CMD_CROSSFEED_CONVOLUTION, (value - 1) as u32)],
        _ => vec![(CMD_CROSSFEED_TYPE, 1), (CMD_CROSSFEED_SIMPLE, (value - 3) as u32)],
    }
}

/// Whether the official parser accepts a settings block (it ignores one that fails these checks).
fn valid_settings(w: &[u32]) -> bool {
    w.len() == usize::from(SETTINGS_WORDS)
        && w[W_POWERED] <= 1
        && w[W_MUTE] <= 1
        && w[11] < 8
        && w[12] < 11
        && w[W_VOLUME] <= 198
        && w[W_VOLUME_STEP] <= 1
        && w[W_PEQ_ON] <= 1
        && w[W_PEQ_SLOT] <= 9
}

/// A version as the official app reads the DX9 Discrete's: the hexadecimal digits read as a decimal
/// number of hundredths (`0x46` → "0.46"). `None` for 0 or a value with a digit above 9.
fn decimal_version(data: u32) -> Option<String> {
    let digits = format!("{data:x}");
    if data == 0 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u64 = digits.parse().ok()?;
    Some(format!("{}.{:02}", n / 100, n % 100))
}

/// The sample rates by the device's number (official `t9`), `None` for 0 (no signal) and unknown numbers.
fn sample_rate(code: u32) -> Option<i32> {
    const RATES: [i32; 17] = [
        0, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000, 2_822_400, 5_644_800,
        11_289_600, 22_579_200, 45_158_400, 49_152_000,
    ];
    RATES.get(code as usize).copied().filter(|&hz| hz > 0)
}

// The volume. The official app keeps it as `raw`, 0.5 dB units from −99 dB (0) to 0 dB (198); the device as the
// number of its own steps (0.5 or 1 dB) below 0 dB. dacctl's value is in tenths of a dB.

/// Official `t3`: a raw volume within 0–198, one 0.5 dB up when the steps are 1 dB and it falls between two.
fn whole_steps(raw: i32, one_db: bool) -> i32 {
    let raw = raw.clamp(0, 198);
    if one_db && raw % 2 != 0 { (raw + 1).min(198) } else { raw }
}

/// The device's volume value for a volume in tenths of a dB (official `S`).
fn volume_value(tenths: i32, one_db: bool) -> u32 {
    let raw = whole_steps(198 + tenths / 5, one_db);
    let steps = 198 - raw;
    (if one_db { steps / 2 } else { steps }) as u32
}

/// A device volume value in tenths of a dB (official `q`): cut to its range and read in the volume step.
fn volume_tenths(data: u32, one_db: bool) -> i32 {
    let (max, k) = if one_db { (99, 2) } else { (198, 1) };
    let steps = i64::from(data).min(max) as i32;
    (whole_steps(198 - steps * k, one_db) - 198) * 5
}

/// A config name cleaned up as the official app does (module 41719 `nt`): trimmed, without control characters
/// and anything outside printable ASCII, cut to `max` bytes.
fn clean_name(name: &str, max: usize) -> String {
    name.trim().chars().filter(|c| (' '..='~').contains(c)).take(max).collect()
}

/// A name no other config has, as the official app makes one (module 18873 `eE`): `name` cleaned up, or
/// `fallback`; on a clash (letter case and spaces around aside, `exclude` not counted) the name without a trailing
/// "(n)", cut to fit "(1)", "(2)" …
fn unique_name(name: &str, names: &[&str], exclude: Option<&str>, fallback: &str) -> String {
    let key = |n: &str| n.trim().to_lowercase();
    let excluded = exclude.map(key).unwrap_or_default();
    let taken = |n: &str| names.iter().map(|o| key(o)).any(|o| !o.is_empty() && o != excluded && o == key(n));
    let fallback = Some(clean_name(fallback, NAME_MAX)).filter(|f| !f.is_empty()).unwrap_or_else(|| "Config".into());
    let name = Some(clean_name(name, NAME_MAX)).filter(|n| !n.is_empty()).unwrap_or_else(|| fallback.clone());
    if !taken(&name) {
        return name;
    }
    let stripped = match name.rfind('(') {
        Some(at) if name.ends_with(')') && name[at + 1..name.len() - 1].chars().all(|c| c.is_ascii_digit()) => {
            name[..at].trim().to_owned()
        }
        _ => name.trim().to_owned(),
    };
    let base = if stripped.is_empty() { fallback.clone() } else { stripped };
    for n in 1..10_000 {
        let suffix = format!("({n})");
        let room = NAME_MAX.saturating_sub(suffix.len()).max(1);
        let cut = Some(clean_name(&base, room))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| fallback[..room.min(fallback.len())].to_owned());
        let candidate = format!("{cut}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    name
}

/// A name in the 4 words of `0x110D` (official `nn`): bytes least significant first in each word, zeros after.
fn name_words(name: &str) -> [u32; 4] {
    let mut bytes = [0u8; 16];
    for (slot, b) in bytes.iter_mut().zip(name.bytes().take(NAME_MAX)) {
        *slot = b;
    }
    std::array::from_fn(|i| u32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]))
}

/// The official preamp values for 0.0, +0.1, … +12.1 dB (module 24729 `n`). Like the negative ones
/// ([`peq::PREAMP_TABLE`]), close to `round(2^25 · 10^(dB/20))` but not equal; +7.7 dB repeats at +7.8 dB. Used only
/// to copy a config as the official app does ([`official_copy`]): dacctl writes no positive preamp.
const PREAMP_POSITIVE: [u32; 122] = [
    0x2000000, 0x205EDAE, 0x20BECED, 0x211FE21, 0x2182129, 0x21E5668, 0x2249E23, 0x22AF859, //
    0x2316590, 0x237E5A7, 0x23E7924, 0x2452007, 0x24BDAB5, 0x252A94F, 0x2598C19, 0x2608355, //
    0x2678F25, 0x26EAFEE, 0x275E5AF, 0x27D30F0, 0x28491F2, 0x28C0895, 0x293955F, 0x29B3892, //
    0x2A2F273, 0x2ABA12B, 0x2B2AB25, 0x2BAAA9F, 0x2C2C1B1, 0x2CAF0BF, 0x2D3380C, 0x2DB97DD, //
    0x2E41094, 0x2ECA276, 0x2F54DA4, 0x2FC1615, 0x306F177, 0x30FEAA2, 0x318FE69, 0x3222D2F, //
    0x32B7718, 0x334DC87, 0x33E5DE1, 0x347FB48, 0x351B541, 0x35B8C32, 0x365801B, 0x36F91A3, //
    0x379C0EB, 0x3840E7B, 0x38E7A95, 0x399057D, 0x3A3AFB7, 0x3AE79AA, 0x3B96377, 0x3C46DA4, //
    0x3CF9873, 0x3DAE46C, 0x3E651F3, 0x3F1E14B, 0x3FD92FB, 0x4096744, 0x4155E8D, 0x421797C, //
    0x42DB834, 0x43A1B3A, 0x446A2F4, 0x4534FC6, 0x4602235, 0x46D1AA8, 0x47A39A3, 0x4877F6B, //
    0x494EC84, 0x4A28177, 0x4B03EA7, 0x4BE249A, 0x4CC33B5, 0x4DA6CA0, 0x4DA6CA0, 0x4E8CF7C, //
    0x4F75D35, 0x50615EB, 0x514FA48, 0x5240AD0, 0x533480A, 0x542B25B, 0x5524A8C, 0x56210BE, //
    0x57205DD, 0x5822A2C, 0x5927E73, 0x5A302F7, 0x5B3B8A1, 0x5C49FB6, 0x5D5B8FD, 0x5E704DD, //
    0x5F883FD, 0x60A3704, 0x61C1E9A, 0x62E3B25, 0x6408D6D, 0x65315F8, 0x665D590, 0x678CC9A, //
    0x68BFBDF, 0x69F6427, 0x6B305D9, 0x6C6E1BD, 0x6DAF87A, 0x6EF4ADB, 0x703D966, 0x718A4E3, //
    0x72DAE1C, 0x742F598, 0x7587C41, 0x76E429E, 0x7844998, 0x79A91B8, 0x7B11C08, 0x7C7E931, //
    0x7DEF9DB, 0x7F64EF0,
];

/// A preamp value in tenths of a dB exactly as the official parser reads it (module 24729 `i`): a table value is
/// its place, a value between two the place nearer 0 dB, the formula's −3 dB is −3 dB, and anything else 0 dB.
fn official_preamp_tenths(value: u32) -> i32 {
    const MINUS_3_DB: u32 = 0x016A_77E5;
    let neg = &peq::PREAMP_TABLE;
    if value == MINUS_3_DB {
        return -30;
    }
    if value < peq::PREAMP_UNITY {
        if let Some(n) = (1..neg.len()).find(|&n| neg[n] == value) {
            return -(n as i32);
        }
        return (1..neg.len() - 1).find(|&n| value > neg[n + 1] && value < neg[n]).map_or(0, |n| -(n as i32));
    }
    let pos = &PREAMP_POSITIVE;
    if let Some(n) = (0..pos.len()).find(|&n| pos[n] == value) {
        return n as i32;
    }
    (0..pos.len() - 1).find(|&n| value > pos[n] && value < pos[n + 1]).map_or(0, |n| n as i32)
}

/// The value the official app writes for a preamp in tenths of a dB (module 24729 `r`): cut to ±12 dB, from its
/// tables.
fn official_preamp_value(tenths: i32) -> u32 {
    let at = tenths.clamp(-120, 120).unsigned_abs() as usize;
    if tenths >= 0 { PREAMP_POSITIVE[at.min(121)] } else { peq::PREAMP_TABLE[at.min(121)] }
}

/// A band as the official app copies one (module 79381 `af`, then `w`): filter type 1–5, gain within ±12 dB,
/// frequency 20–20000 Hz, Q 0.1–20.
fn official_band(b: &RawBand) -> RawBand {
    RawBand {
        enabled: b.enabled,
        filter: b.filter.clamp(1, 5),
        gain: b.gain.clamp(-120, 120),
        freq_hz: b.freq_hz.clamp(20, 20_000),
        q: b.q.clamp(1000, 200_000),
    }
}

/// A config as the official app copies one for a new config (`createPeqConfig`: `am`, then `w`): named `name`,
/// with 11 bands (the band count becomes 11, as its copies always have 11 bands per channel), the preamps read and
/// written back through its tables and the bands within its ranges. `None` copies its empty config (`aD`): both
/// channels on, 0 dB, 11 empty bands.
fn official_copy(source: Option<&PeqConfig>, name: &str) -> PeqConfig {
    let Some(source) = source else {
        return PeqConfig {
            name: name.to_owned(),
            filter_num: peq::BANDS as u8,
            enabled_l: true,
            enabled_r: true,
            preamp_l: peq::PREAMP_UNITY,
            preamp_r: peq::PREAMP_UNITY,
            bands_l: [RawBand::OFF; peq::BANDS],
            bands_r: [RawBand::OFF; peq::BANDS],
        };
    };
    PeqConfig {
        name: name.to_owned(),
        filter_num: peq::BANDS as u8,
        enabled_l: source.enabled_l,
        enabled_r: source.enabled_r,
        preamp_l: official_preamp_value(official_preamp_tenths(source.preamp_l)),
        preamp_r: official_preamp_value(official_preamp_tenths(source.preamp_r)),
        bands_l: source.bands_l.map(|b| official_band(&b)),
        bands_r: source.bands_r.map(|b| official_band(&b)),
    }
}

/// The bands of a config the official PEQ editor shows (`tL`): its band count, 1–10.
fn shown_bands(config: &PeqConfig) -> usize {
    usize::from(config.filter_num.clamp(1, EDIT_BANDS as u8))
}

/// A config as the 10-band EQ dacctl edits, as the official PEQ editor shows it: its first bands (up to its band
/// count, at most 10) and empty bands after them. `None` when dacctl cannot show it as one EQ: a channel off, or
/// the channels differ within those bands (official `tQ`), or a band of a filter type dacctl does not know.
fn shown_eq(config: &PeqConfig, slot: u8) -> Option<Eq> {
    let n = shown_bands(config);
    let linked = config.enabled_l
        && config.enabled_r
        && config.preamp_l == config.preamp_r
        && config.bands_l[..n] == config.bands_r[..n];
    if !linked {
        return None;
    }
    let bands = (0..EDIT_BANDS)
        .map(|i| if i < n { config.bands_l[i].eq_band_within(peq::MAX_FREQ_HZ, MAX_Q) } else { Some(EMPTY) })
        .collect::<Option<Vec<_>>>()?;
    Some(Eq { preamp_db: peq::preamp_db(config.preamp_l), bands, preset: Some(slot) })
}

/// Whether a config uses its 11th band, which neither the official editor nor dacctl shows.
fn uses_eleventh(config: &PeqConfig) -> bool {
    usize::from(config.filter_num) > EDIT_BANDS
        && (config.bands_l[EDIT_BANDS].enabled || config.bands_r[EDIT_BANDS].enabled)
}

/// `old` holding `eq` on both channels, as the official editor saves an edited config (`t7`, both channels
/// alike): the shown bands from `eq`, an off band left alone as stored; the bands after them as stored, unless one
/// of them was added (then the others become empty, as the editor pads its list); the 11th band as stored. The
/// right channel becomes a copy of the left, the band count and the channel switches stay. Check `eq` against
/// [`DX9_DISCRETE_EQ`] first.
fn edited(old: &PeqConfig, eq: &Eq) -> Result<PeqConfig, String> {
    let n = shown_bands(old);
    let preamp = peq::preamp_value((eq.preamp_db * 10.0).round() / 10.0).ok_or("the preamp must be −12 to 0 dB")?;
    let mut bands = old.bands_l;
    let new = eq
        .bands
        .iter()
        .take(EDIT_BANDS)
        .map(|band| RawBand::from_eq_band_within(band, peq::MAX_FREQ_HZ, MAX_Q).ok_or("the device has no such filter"))
        .collect::<Result<Vec<_>, _>>()?;
    let added = new.iter().skip(n).any(|b| *b != RawBand::OFF);
    for (i, raw) in new.into_iter().enumerate() {
        let old_band = old.bands_l[i];
        bands[i] = if i < n {
            if !raw.enabled && !old_band.enabled && (old_band.freq_hz, old_band.q) == (raw.freq_hz, raw.q) {
                old_band
            } else {
                raw
            }
        } else if added {
            raw
        } else {
            old_band
        };
    }
    Ok(PeqConfig { preamp_l: preamp, preamp_r: preamp, bands_l: bands, bands_r: bands, ..old.clone() })
}

/// The frames of the official DX9 Discrete writer for a whole config (module 26162 `e`, `savePeqConfigToDevice`):
/// the preamps and channel switches (`0x9C01`–`0x9C04`), then for each of the 11 bands the left channel's type,
/// frequency, gain, Q and switch and the right's (`0x9n01`–`0x9n0A`), clamped as it clamps them (type 1–5,
/// 20–20000 Hz, ±12 dB, Q 0.1–15). It waits 10 ms after every 20 band values, then 20 ms, and its caller 30 ms and
/// 35 ms. No frame is acknowledged.
fn save_frames(config: &PeqConfig) -> Vec<Request> {
    let mut frames = vec![
        (peq::CMD_PREAMP_L, config.preamp_l),
        (peq::CMD_ENABLE_L, u32::from(config.enabled_l)),
        (peq::CMD_PREAMP_R, config.preamp_r),
        (peq::CMD_ENABLE_R, u32::from(config.enabled_r)),
    ];
    for band in 0..peq::BANDS {
        for (channel, bands) in [&config.bands_l, &config.bands_r].into_iter().enumerate() {
            let b = bands[band];
            let values = [
                u32::from(b.filter.clamp(1, 5)),
                b.freq_hz.clamp(20, 20_000),
                i32::from(b.gain.clamp(-120, 120)) as u32,
                b.q.clamp(1000, (MAX_Q * 10_000.0) as u32),
                u32::from(b.enabled),
            ];
            for (p, data) in values.into_iter().enumerate() {
                frames.push((peq::band_cmd(band as u8 + 1, (5 * channel + p + 1) as u8), data));
            }
        }
    }
    let last = frames.len() - 1;
    frames
        .into_iter()
        .enumerate()
        .map(|(i, (cmd, data))| {
            let settle = if i == last {
                20 + 30 + 35
            } else if i >= 4 && (i - 3) % 20 == 0 {
                10
            } else {
                0
            };
            write(cmd, data, settle)
        })
        .collect()
}

/// The official rename (`renamePeqConfig`, module 26162 `T`): the slot (`0x110C`), 50 ms, the name in 4 frames
/// (`0x110D`, `total 4`, `cur` 0–3), 80 ms, then the configs asked for again (`agreementConfig`), which shows the
/// new name.
fn rename_requests(slot: u8, name: &str) -> Vec<Request> {
    let mut out = vec![write(cmd::RENAME_CONFIG_INDEX, u32::from(slot), 50)];
    let words = name_words(name);
    out.extend(words.iter().enumerate().map(|(i, &w)| {
        let settle = if i + 1 == words.len() { 80 } else { 0 };
        send(Frame::write(cmd::RENAME_CONFIG_NAME, w).at(4, i as u8), LAYOUT, settle)
    }));
    out.push(write(cmd::AGREEMENT_CONFIG, 1, 0));
    out
}

/// Collects a PEQ config upload as the official DX9 Discrete collector does (module 24729 `applyDx9dFrame`): a
/// count frame (`total` 2, `cur` 0, 0–10 configs) starts over, the second header frame (`total` 2, `cur` 1) must
/// follow, then each config's 78 frames numbered 0–77 in order. Anything out of order drops the whole upload.
#[derive(Debug, Default, Clone)]
struct Upload {
    count: Option<usize>,
    header: bool,
    words: Vec<u32>,
}

impl Upload {
    fn in_progress(&self) -> bool {
        self.count.is_some()
    }

    /// Takes one `UPLOAD` frame. Returns the configs once all have arrived.
    fn push(&mut self, f: &Frame) -> Option<Vec<PeqConfig>> {
        if (f.total, f.cur) == (2, 0) {
            *self = Upload::default();
            self.count = Some(f.data as usize).filter(|&n| n <= MAX_CONFIGS);
            return None;
        }
        let count = self.count?;
        if (f.total, f.cur) == (2, 1) && !self.header && self.words.is_empty() {
            self.header = true;
            if count != 0 {
                return None;
            }
        } else if !self.header || f.total != 78 || usize::from(f.cur) != self.words.len() % 78 {
            *self = Upload::default();
            return None;
        } else {
            self.words.push(f.data);
            if self.words.len() < 78 * count {
                return None;
            }
        }
        let configs = self.words.chunks(78).map(PeqConfig::parse).collect::<Option<Vec<_>>>();
        *self = Upload::default();
        configs
    }
}

/// The official checks before an upload replaces the configs (module 79381 `tY`): not one that repeats its first
/// name three times or more (an upload that started over within itself), and not fewer configs than before.
fn upload_accepted(new: &[PeqConfig], before: Option<usize>) -> bool {
    let names: Vec<String> = new.iter().map(|c| c.name.trim().to_lowercase()).filter(|n| !n.is_empty()).collect();
    if let Some(first) = names.first()
        && names.len() >= 3
        && names.iter().filter(|n| *n == first).count() >= 3
    {
        return false;
    }
    new.len() >= before.unwrap_or(0)
}

/// What one connect has seen and done so far.
#[derive(Debug, Default)]
struct Round {
    /// A connect began ([`Driver::init_requests`]).
    connected: bool,
    /// An upload frame came, so the PEQ configs are on their way.
    upload_seen: bool,
    /// The official app's "ask for the PEQ configs unless they are already coming" is decided.
    configs_checked: bool,
}

/// Driver for the DX9 Discrete.
#[derive(Debug, Default)]
pub struct Dx9DiscreteDriver {
    /// Set by [`Driver::init_requests`], which sends `0x1101`: a new connect starts with whatever comes next.
    init_pending: Cell<bool>,
    /// The rest of the connect and later reads, handed out one request at a time.
    sequence: Sequence,
    round: Round,
    /// Requests returned by `set`, `act` and the EQ calls that the platform has not sent yet: the calls to
    /// [`Driver::take_requests`] after them are not heartbeats.
    own: usize,
    /// Heartbeats since the connect: dacctl's clock for the official app's timers.
    ticks: u32,
    firmware: Option<String>,
    /// Whether a settings block the official parser accepts has arrived. Nothing is written before.
    settings_read: bool,
    /// Whether settings frames came since the last heartbeat (the official app waits longer for them then).
    settings_coming: bool,
    /// Whether a rejected settings block was already reported.
    warned_settings: bool,
    /// `false` in standby (settings block word 0, power reports).
    powered: Option<bool>,
    /// dacctl woke the device: the settings reads that follow, and standby reports are not believed.
    waking: bool,
    /// Settings reads still to send after waking.
    wake_reads: usize,
    /// The device was just woken: standby reports are not believed until the next heartbeat (official: 2 s).
    woken: bool,
    /// The volume step is 1 dB (`0x711E` = 1).
    one_db: Option<bool>,
    /// The device's last volume value, read again in a new volume step (official `ns`).
    volume_word: Option<u32>,
    /// A volume dacctl wrote: the device's other volumes are dropped until it reports this one or a heartbeat
    /// goes by (official: 1.8 s).
    volume_guard: Option<i32>,
    values: BTreeMap<SettingId, i32>,
    /// Crossfeed kind, convolution room and simple variant, as last read.
    crossfeed: [Option<u32>; 3],
    settings: hid::Words,
    upload: Upload,
    configs: Option<Vec<PeqConfig>>,
    current: Option<u8>,
    /// The config last reported as one dacctl cannot show (or one with an 11th band), so that the warning comes
    /// once.
    warned_config: Option<u8>,
    /// A recalled scene: the scenes and the PEQ stay locked until a settings block comes, or for a while (the
    /// heartbeat count then).
    scene_pending: Option<u32>,
    /// A config dacctl created, by slot and name: selected once an upload shows it.
    created: Option<(u8, String)>,
}

impl Dx9DiscreteDriver {
    pub fn new() -> Dx9DiscreteDriver {
        Dx9DiscreteDriver { settings: hid::Words::new(hid::Start::Either, Some(SETTINGS_WORDS)), ..Default::default() }
    }

    /// Starts a new connect once [`Driver::init_requests`] has handed out `0x1101`: queues the rest of the
    /// official connect, and the reads that follow it.
    fn begin_round_if_pending(&mut self) {
        if self.init_pending.replace(false) {
            self.round = Round { connected: true, ..Round::default() };
            self.own = 0;
            self.ticks = 0;
            self.settings_coming = false;
            self.sequence.restart([
                write(cmd::AGREEMENT_CONFIG, 1, CONNECT_SETTLE_MS),
                read(CMD_GET_SETTINGS),
                write(CMD_GET_SAMPLING, 0, 0),
            ]);
        }
    }

    /// A heartbeat went out: the official app's timers, counted in heartbeats.
    fn tick(&mut self) {
        self.ticks += 1;
        self.volume_guard = None;
        self.woken = false;
        if self.waking && self.wake_reads == 0 {
            self.waking = false;
        }
        if self.scene_pending.is_some_and(|at| self.ticks >= at + SCENE_TICKS) {
            self.scene_pending = None;
        }
        // The official compatibility check reads the settings again every 8 s until a block comes, and waits
        // longer while settings frames keep coming (up to 30 s).
        if !self.settings_read && self.ticks.is_multiple_of(RECHECK_TICKS) {
            let waiting = self.settings_coming && self.ticks < RECHECK_EXTEND_TICKS;
            if !waiting {
                self.sequence.extend([read(CMD_GET_SETTINGS)]);
            }
        }
        self.settings_coming = false;
    }

    /// The request whose turn has come once the queue is empty: the official configs check of the connect, or the
    /// next settings read after waking.
    fn queue_next(&mut self) {
        if self.round.connected && !self.round.configs_checked {
            self.round.configs_checked = true;
            if !self.round.upload_seen && !self.upload.in_progress() {
                self.sequence.extend([write(cmd::AGREEMENT_CONFIG, 1, 0)]);
            }
        } else if self.waking && self.wake_reads > 0 {
            let settle = WAKE_SETTLES[WAKE_SETTLES.len() - self.wake_reads];
            self.wake_reads -= 1;
            self.sequence.extend([send(Frame::read(CMD_GET_SETTINGS), LAYOUT, settle)]);
        }
    }

    /// Requests the platform will send, counted so that the calls after them are not taken for heartbeats.
    fn own(&mut self, requests: Vec<Request>) -> Vec<Request> {
        self.own += requests.len();
        requests
    }

    fn set_value(&mut self, id: SettingId, value: i32, updates: &mut Vec<Update>) {
        if self.values.insert(id, value) != Some(value) {
            updates.push(Update::Setting { id, value });
        }
    }

    fn value_of(&self, id: SettingId) -> Option<i32> {
        self.values.get(&id).copied()
    }

    /// A field's value from the settings block (`block`) or a report, `None` when the official app would ignore
    /// it (module 45998: the block's `a`, the reports' `d`).
    fn field_value(read: Read, data: u32, block: bool) -> Option<i32> {
        match read {
            Read::Flag if block => Some(i32::from(data != 0)),
            Read::Flag => (data <= 1).then_some(data as i32),
            Read::List { n, default } if block => Some(if data < n { data as i32 } else { default }),
            Read::List { n, .. } => (data < n).then_some(data as i32),
            Read::Balance => {
                let signed = data as i32;
                (block || (-95..=95).contains(&signed))
                    .then(|| (f64::from(signed.clamp(-95, 95)) / 5.0).round() as i32 * 5)
            }
            Read::Mask { n } => {
                let all = (1u32 << n) - 1;
                if !block && data > all {
                    return None;
                }
                let bits = data & all;
                Some(if bits == 0 { 1 } else { bits as i32 })
            }
        }
    }

    fn set_crossfeed_part(&mut self, part: usize, data: u32, updates: &mut Vec<Update>) {
        self.crossfeed[part] = Some(data);
        if let [Some(kind), Some(convolution), Some(simple)] = self.crossfeed
            && let Some(value) = crossfeed(kind, convolution, simple)
        {
            self.set_value(SettingId::Crossfeed, value, updates);
        }
    }

    /// A volume the device reported (its value), unless dacctl's last write is still being waited for.
    fn device_volume(&mut self, data: u32, updates: &mut Vec<Update>) {
        self.volume_word = Some(data);
        let tenths = volume_tenths(data, self.one_db.unwrap_or(false));
        if let Some(target) = self.volume_guard {
            if tenths != target {
                return;
            }
            self.volume_guard = None;
        }
        self.set_value(SettingId::Volume, tenths, updates);
    }

    fn settings_block(&mut self, words: &[u32]) -> Vec<Update> {
        let mut updates = Vec::new();
        if !valid_settings(words) {
            if !self.warned_settings {
                self.warned_settings = true;
                updates.push(Update::Warning(
                    "The DX9 Discrete sent settings dacctl does not recognise, so it changes nothing. Its official app needs firmware V0.46 or later."
                        .into(),
                ));
            }
            return updates;
        }
        let on = words[W_POWERED] == 1;
        // The official app ignores a standby block while it wakes the device.
        if !on && self.waking {
            return updates;
        }
        if on && self.waking {
            self.waking = false;
            self.wake_reads = 0;
            self.woken = true;
        }
        self.settings_read = true;
        self.scene_pending = None;
        self.powered = Some(on);
        self.set_value(SettingId::Power, i32::from(on), &mut updates);
        self.set_value(SettingId::Mute, i32::from(words[W_MUTE] != 0), &mut updates);
        if let Some(version) = decimal_version(words[W_MCU_VERSION])
            && self.firmware.as_deref() != Some(&version)
        {
            self.firmware = Some(version.clone());
            updates.push(Update::Firmware(version));
        }
        let one_db = words[W_VOLUME_STEP] == 1;
        self.one_db = Some(one_db);
        self.set_value(SettingId::VolumeStep, i32::from(one_db), &mut updates);
        self.device_volume(words[W_VOLUME], &mut updates);
        if let Some(hz) = sample_rate(words[W_SAMPLE_RATE]) {
            self.set_value(SettingId::SampleRate, hz, &mut updates);
        }
        for field in FIELDS {
            if let Some(value) = Self::field_value(field.read, words[field.word], true) {
                self.set_value(field.id, value, &mut updates);
            }
        }
        // Values outside the official lists read as their defaults: off, small room, Improved.
        let [kind, convolution, simple] = W_CROSSFEED.map(|w| words[w]);
        let parts = [
            if kind < 3 { kind } else { 2 },
            if convolution < 2 { convolution } else { 0 },
            if simple < 4 { simple } else { 0 },
        ];
        self.crossfeed = parts.map(Some);
        if let Some(value) = crossfeed(parts[0], parts[1], parts[2]) {
            self.set_value(SettingId::Crossfeed, value, &mut updates);
        }
        self.set_value(SettingId::EqEnabled, i32::from(words[W_PEQ_ON] == 1), &mut updates);
        let slot = words[W_PEQ_SLOT] as u8;
        if self.current != Some(slot) {
            self.current = Some(slot);
            self.eq_changed(&mut updates);
        }
        updates
    }

    /// A power report (`0x7101`). While dacctl wakes the device (and just after) standby reports are not
    /// believed, as in the official app.
    fn power_report(&mut self, on: bool, updates: &mut Vec<Update>) {
        if !on && (self.waking || self.woken) {
            return;
        }
        self.powered = Some(on);
        self.set_value(SettingId::Power, i32::from(on), updates);
    }

    /// The EQ updates after the configs or the selected config changed, with a warning when the selected
    /// config is one dacctl cannot show (or uses an 11th band).
    fn eq_changed(&mut self, updates: &mut Vec<Update>) {
        if let Some(current) = self.current {
            self.set_value(SettingId::EqPreset, i32::from(current), updates);
        }
        updates.push(Update::Eq);
        let (Some(configs), Some(current)) = (&self.configs, self.current) else { return };
        let Some(config) = configs.get(usize::from(current)) else { return };
        let n = current + 1;
        let warning = if shown_eq(config, current).is_none() {
            Some(format!(
                "The DX9 Discrete's PEQ config EQ{n} has separate left and right channels or a band dacctl cannot show, so dacctl only shows its name. Edit it in the official app."
            ))
        } else if uses_eleventh(config) {
            Some(format!(
                "The DX9 Discrete's PEQ config EQ{n} uses an 11th band. dacctl, like the official editor, shows the first 10 and keeps the 11th as it is."
            ))
        } else {
            None
        };
        match warning {
            Some(text) if self.warned_config != Some(current) => {
                self.warned_config = Some(current);
                updates.push(Update::Warning(text));
            }
            Some(_) => {}
            None => self.warned_config = None,
        }
    }

    /// The configs of an upload the official checks accept. The config in use comes from the settings block
    /// (word 55) and the device's reports, not from the upload header, whose second word the official DX9 Discrete
    /// code does not read. A config dacctl created is selected once the upload shows it (`createPeqConfig`).
    fn uploaded(&mut self, configs: Vec<PeqConfig>) -> Vec<Update> {
        let mut updates = Vec::new();
        if !upload_accepted(&configs, self.configs.as_ref().map(Vec::len)) {
            return updates;
        }
        if let Some((slot, name)) = self.created.take() {
            if configs.len() == usize::from(slot) + 1 && configs[usize::from(slot)].name == name {
                self.sequence.extend([write(cmd::SWITCH_MCU_CONFIG, u32::from(slot), 120)]);
                self.current = Some(slot);
            } else {
                updates.push(Update::Warning(format!(
                    "The DX9 Discrete did not report the new PEQ config {name}, so dacctl did not select it. Re-read to check."
                )));
            }
        }
        self.configs = Some(configs);
        self.eq_changed(&mut updates);
        updates
    }

    /// The config in use the device reported (`0x1206`), kept within the configs it has (official `ik`).
    fn reported_config(&mut self, data: u32) -> Vec<Update> {
        let last = self.configs.as_ref().map_or(MAX_CONFIGS, Vec::len).max(1) - 1;
        let slot = (data as i32).clamp(0, last as i32) as u8;
        self.current = Some(slot);
        let mut updates = Vec::new();
        self.eq_changed(&mut updates);
        updates
    }

    /// The volume is fixed (official `Y`): in standby, or in DAC mode with a line output selected.
    fn volume_fixed(&self) -> bool {
        self.powered == Some(false)
            || (self.value_of(SettingId::LineOutMode) == Some(1)
                && self.value_of(SettingId::Output).is_some_and(|o| LINE_OUTPUTS.contains(&o)))
    }

    /// Why a setting cannot be changed now (the official app greys it out), or `None`.
    fn lock(&self, id: SettingId) -> Option<&'static str> {
        if id == SettingId::SampleRate {
            return None;
        }
        if !self.settings_read {
            return Some(CHECKING);
        }
        if self.waking {
            return Some(LOADING);
        }
        if self.powered == Some(false) && id != SettingId::Power {
            return Some(STANDBY);
        }
        match id {
            SettingId::Volume if self.volume_fixed() => Some(VOLUME_FIXED),
            SettingId::BluetoothAptx if self.value_of(SettingId::BluetoothMode) == Some(0) => Some(APTX_OFF),
            SettingId::RemoteButtonA | SettingId::RemoteButtonB
                if self.value_of(SettingId::RemoteControl) == Some(0) =>
            {
                Some(REMOTE_OFF)
            }
            SettingId::EqEnabled | SettingId::EqPreset if self.scene_pending.is_some() => Some(LOADING),
            _ => None,
        }
    }

    /// The official PEQ actions' check (`nB`): connected, read, on, and no power change or scene recall going on.
    fn peq_lock(&self) -> Option<&'static str> {
        self.lock(SettingId::EqPreset)
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        match self.lock(id) {
            None => Ok(()),
            Some(_) if !self.settings_read => Err(Error::NotReady(id)),
            Some(reason) => Err(Error::NotAllowed { id, reason }),
        }
    }

    fn check_peq(&self) -> Result<(), Error> {
        if !self.settings_read {
            return Err(Error::NotReady(SettingId::EqPreset));
        }
        match self.peq_lock() {
            None => Ok(()),
            Some(reason) => Err(Error::NotAllowed { id: SettingId::EqPreset, reason }),
        }
    }

    fn config_count(&self) -> Option<usize> {
        self.configs.as_ref().map(Vec::len)
    }

    fn setting_requests(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        Ok(match id {
            SettingId::Power => {
                if self.powered == Some(value == 1) {
                    return Ok(Vec::new());
                }
                if value == 1 {
                    self.waking = true;
                    self.wake_reads = WAKE_SETTLES.len() - 1;
                } else {
                    self.powered = Some(false);
                }
                vec![write(CMD_POWER, value as u32, if value == 1 { WAKE_SETTLES[0] } else { 0 })]
            }
            SettingId::Volume => {
                let one_db = self.one_db.ok_or(Error::NotReady(id))?;
                let target = (whole_steps(198 + value / 5, one_db) - 198) * 5;
                self.volume_guard = Some(target);
                self.values.insert(id, target);
                return Ok(vec![write(CMD_VOLUME, volume_value(value, one_db), VOLUME_SETTLE_MS)]);
            }
            SettingId::Mute => vec![write(CMD_MUTE, value as u32, 0)],
            SettingId::VolumeStep => {
                self.one_db = Some(value == 1);
                vec![write(CMD_VOLUME_STEP, value as u32, 0)]
            }
            SettingId::EqEnabled => vec![
                write(CMD_PEQ_STATE, value as u32, PEQ_STATE_CHECK_MS),
                send(Frame::read(CMD_GET_SETTINGS), LAYOUT, 0),
            ],
            SettingId::EqPreset => {
                if self.config_count().is_some_and(|count| value as usize >= count) {
                    return Err(Error::NotAllowed { id, reason: "the DX9 Discrete has no PEQ config in that slot" });
                }
                self.current = Some(value as u8);
                vec![
                    write(cmd::SWITCH_MCU_CONFIG, value as u32, SELECT_SETTLE_MS),
                    read(cmd::MCU_EQ_CURRENT_CONFIG),
                    send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, 120),
                ]
            }
            SettingId::Crossfeed => {
                let frames = crossfeed_frames(value);
                for &(cmd, data) in &frames {
                    let part = [CMD_CROSSFEED_TYPE, CMD_CROSSFEED_CONVOLUTION, CMD_CROSSFEED_SIMPLE]
                        .iter()
                        .position(|&c| c == cmd)
                        .unwrap_or(0);
                    self.crossfeed[part] = Some(data);
                }
                frames.into_iter().map(|(cmd, data)| write(cmd, data, 0)).collect()
            }
            _ => {
                let field = FIELDS.iter().find(|f| f.id == id).ok_or(Error::Unsupported(id))?;
                vec![write(field.cmd, value as u32, 0)]
            }
        })
    }
}

impl Driver for Dx9DiscreteDriver {
    fn model(&self) -> &'static DeviceModel {
        &DX9_DISCRETE
    }

    /// `0x1101` = 2, the first frame of the official connect sequence (`dx9d`). The rest follows one request at a
    /// time from [`Driver::take_requests`], each sent without waiting for an answer.
    fn init_requests(&self) -> Vec<Request> {
        self.init_pending.set(true);
        vec![write(cmd::CONNECT_STATE, 2, CONNECT_SETTLE_MS)]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        self.begin_round_if_pending();
        let mut updates = Vec::new();
        let Some(frame) = hid::parse(report) else { return updates };
        match frame.cmd {
            CMD_GET_SETTINGS => {
                self.settings_coming = true;
                if let Some(words) = self.settings.push(&frame) {
                    updates.extend(self.settings_block(&words));
                }
            }
            CMD_GET_SAMPLING => {
                let hz = sample_rate(frame.data).unwrap_or(0);
                self.set_value(SettingId::SampleRate, hz, &mut updates);
            }
            CMD_VOLUME => self.device_volume(frame.data, &mut updates),
            CMD_VOLUME_STEP => {
                let one_db = frame.data != 0;
                let changed = self.one_db != Some(one_db);
                self.one_db = Some(one_db);
                self.set_value(SettingId::VolumeStep, i32::from(one_db), &mut updates);
                // The official app reads the device's last volume value again in the new step.
                if changed && let Some(data) = self.volume_word {
                    self.device_volume(data, &mut updates);
                }
            }
            CMD_POWER => self.power_report(frame.data != 0, &mut updates),
            CMD_MUTE => self.set_value(SettingId::Mute, i32::from(frame.data != 0), &mut updates),
            CMD_PEQ_STATE => self.set_value(SettingId::EqEnabled, i32::from(frame.data != 0), &mut updates),
            // The official app reads this after selecting a config; bit 0 is the PEQ switch.
            cmd::MCU_EQ_ENABLE_STATE => self.set_value(SettingId::EqEnabled, (frame.data & 1) as i32, &mut updates),
            cmd::MCU_EQ_CURRENT_CONFIG => updates.extend(self.reported_config(frame.data)),
            cmd::UPLOAD => {
                self.round.upload_seen = true;
                if let Some(configs) = self.upload.push(&frame) {
                    updates.extend(self.uploaded(configs));
                }
            }
            CMD_CROSSFEED_TYPE if frame.data < 3 => self.set_crossfeed_part(0, frame.data, &mut updates),
            CMD_CROSSFEED_CONVOLUTION if frame.data < 2 => self.set_crossfeed_part(1, frame.data, &mut updates),
            CMD_CROSSFEED_SIMPLE if frame.data < 4 => self.set_crossfeed_part(2, frame.data, &mut updates),
            other => {
                if let Some(field) = FIELDS.iter().find(|f| f.cmd == other)
                    && let Some(value) = Self::field_value(field.read, frame.data, false)
                {
                    self.set_value(field.id, value, &mut updates);
                }
            }
        }
        updates
    }

    /// The connect, one request at a time; then what the official app's timers send, counted in heartbeats: the
    /// settings read again while none came, the reads after waking, the selection of a created config.
    fn take_requests(&mut self) -> Vec<Request> {
        self.begin_round_if_pending();
        if self.sequence.note_call() {
            if self.own > 0 {
                self.own -= 1;
            } else {
                self.tick();
            }
        }
        if self.sequence.is_empty() {
            self.queue_next();
        }
        self.sequence.hand_out()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = DX9_DISCRETE.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        if self.choice_unavailable(id, value) {
            return Err(Error::NotAllowed { id, reason: "that choice is not available now" });
        }
        let requests = self.setting_requests(id, value)?;
        // The new value is assumed to apply (the volume as the device will store it, set above).
        if id != SettingId::Volume {
            self.values.insert(id, value);
        }
        Ok(self.own(requests))
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.value_of(id)
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        let current = self.current?;
        shown_eq(self.configs.as_ref()?.get(usize::from(current))?, current)
    }

    /// Writes the selected config the way the official app saves one: every value with its own frame, both
    /// channels alike. The selected config needs no switch first. No frame is acknowledged.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        DX9_DISCRETE_EQ.validate(eq).map_err(Error::InvalidEq)?;
        self.check_peq()?;
        let current = self.current.ok_or(Error::EqNotReady)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let slot = configs.get_mut(usize::from(current)).ok_or(Error::EqNotReady)?;
        if shown_eq(slot, current).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels or a band dacctl cannot show; edit it in the official app"
                    .into(),
            ));
        }
        let config = edited(slot, &DX9_DISCRETE_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        let requests = save_frames(&config);
        *slot = config;
        Ok(self.own(requests))
    }

    fn keepalive(&self) -> Option<Keepalive> {
        Some(Keepalive { interval_ms: HEARTBEAT_MS, requests: vec![write(CMD_HEARTBEAT, 1, 0)] })
    }

    /// The official app's disconnect command for the `dx9d` profile (`shutdownState` = 1).
    fn close_requests(&self) -> Vec<Request> {
        vec![write(cmd::SHUTDOWN_STATE, 1, 0)]
    }

    fn eq_preset_name(&self, preset: u8) -> Option<String> {
        Some(self.configs.as_ref()?.get(usize::from(preset))?.name.clone())
    }

    fn eq_preset_name_max(&self) -> Option<usize> {
        Some(NAME_MAX)
    }

    /// The official rename: the name cleaned up and made unique among the configs (an empty one becomes
    /// "devconfigN"), then `0x110C`, `0x110D` and the configs asked for again.
    fn rename_eq_preset(&mut self, preset: u8, name: &str) -> Result<Vec<Request>, Error> {
        self.check_peq()?;
        if self.upload.in_progress() {
            return Err(Error::NotAllowed {
                id: SettingId::EqPreset,
                reason: "the DX9 Discrete is still sending its PEQ configs",
            });
        }
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let names: Vec<String> = configs.iter().map(|c| c.name.clone()).collect();
        let config = configs.get_mut(usize::from(preset)).ok_or(Error::EqNotReady)?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let name = unique_name(name, &names, Some(&config.name), &format!("devconfig{}", preset + 1));
        config.name = name.clone();
        let requests = rename_requests(preset, &name);
        Ok(self.own(requests))
    }

    fn creates_eq_presets(&self) -> bool {
        true
    }

    fn create_eq_preset_unavailable(&self) -> Option<&'static str> {
        if let Some(reason) = self.peq_lock() {
            return Some(reason);
        }
        match &self.configs {
            None => Some("the DX9 Discrete's PEQ configs have not arrived yet"),
            Some(c) if c.len() >= MAX_CONFIGS => Some("the DX9 Discrete keeps up to 10 PEQ configs"),
            Some(_) if self.upload.in_progress() || self.created.is_some() => {
                Some("the DX9 Discrete is still sending its PEQ configs")
            }
            Some(_) => None,
        }
    }

    /// The official create (`createPeqConfig`): a copy of the selected config named "devconfigN" (made unique),
    /// its 74 words (`0x110B`, `total 74`, 20 ms after every tenth, 120 ms at the end), then the configs asked
    /// for again (`agreementConfig`). Once they show the new config it is selected (`0x110E`, 120 ms).
    fn create_eq_preset(&mut self) -> Result<Vec<Request>, Error> {
        if !self.settings_read {
            return Err(Error::NotReady(SettingId::EqPreset));
        }
        if let Some(reason) = self.create_eq_preset_unavailable() {
            return Err(Error::NotAllowed { id: SettingId::EqPreset, reason });
        }
        let configs = self.configs.as_ref().ok_or(Error::EqNotReady)?;
        let count = configs.len();
        let names: Vec<&str> = configs.iter().map(|c| c.name.as_str()).collect();
        let name = unique_name(&format!("devconfig{}", count + 1), &names, None, "devconfig");
        let source = self.current.map_or(count.saturating_sub(1), usize::from).min(count.saturating_sub(1));
        let config = official_copy(configs.get(source), &name);
        let words = config.words();
        let words = &words[..STORED_CONFIG_WORDS];
        let mut out: Vec<Request> = words
            .iter()
            .enumerate()
            .map(|(i, &w)| {
                let settle = if i + 1 == words.len() {
                    120
                } else if i % 10 == 9 {
                    20
                } else {
                    0
                };
                send(Frame::write(cmd::DOWNLOAD_SINGLE_CONFIG, w).at(words.len() as u8, i as u8), LAYOUT, settle)
            })
            .collect();
        out.push(write(cmd::AGREEMENT_CONFIG, 1, 0));
        self.created = Some((count as u8, name));
        Ok(self.own(out))
    }

    fn actions(&self) -> &'static [ActionSpec] {
        DX9_DISCRETE_ACTIONS
    }

    /// Scenes (official `callScene`, `saveScene`): `0x7111`/`0x7112` = 0 recalls C1/C2, `0x7135`/`0x7136` = 0
    /// saves the current settings to them. A recall locks the scenes and the PEQ until a settings block comes.
    fn act(&mut self, id: ActionId, value: i32) -> Result<Vec<Request>, Error> {
        if !DX9_DISCRETE_ACTIONS.iter().any(|a| a.id == id) {
            return Err(Error::UnsupportedAction(id));
        }
        if let Some(reason) = self.action_unavailable(id) {
            return Err(Error::ActionNotAllowed { id, reason });
        }
        if !(0..2).contains(&value) {
            return Err(Error::ActionNotAllowed { id, reason: "the DX9 Discrete has scenes C1 and C2 only" });
        }
        let request = match id {
            ActionId::SceneRecall => {
                self.scene_pending = Some(self.ticks);
                write(if value == 0 { CMD_CALL_C1 } else { CMD_CALL_C2 }, 0, 0)
            }
            _ => write(if value == 0 { CMD_SAVE_C1 } else { CMD_SAVE_C2 }, 0, 0),
        };
        Ok(self.own(vec![request]))
    }

    fn sections(&self) -> &'static [Section] {
        DX9_DISCRETE_SECTIONS
    }

    /// A UAC switch makes the device present itself again on USB. The official app expects it only on the D900;
    /// dacctl expects it here too, so that the page waits for the device instead of reporting it lost. Waking the
    /// device is watched as the real DX1 II needs ([`WAKE_RECONNECT`]); the official reads after it still go out.
    fn reconnect_after(&self, id: SettingId, value: i32) -> Option<Reconnect> {
        match id {
            SettingId::UacMode if self.value_of(id).is_some_and(|v| v != value) => Some(UAC_RECONNECT),
            SettingId::Power if value == 1 && self.powered == Some(false) => Some(WAKE_RECONNECT),
            _ => None,
        }
    }

    fn confirmation(&self, id: SettingId, value: i32) -> Option<&'static Confirm> {
        let now = self.value_of(id);
        match id {
            SettingId::UacMode if now != Some(value) => Some(&UAC_SWITCH),
            SettingId::LineOutMode if value == 1 && now != Some(1) => Some(&DAC_MODE),
            SettingId::Output
                if LINE_OUTPUTS.contains(&value)
                    && now != Some(value)
                    && self.value_of(SettingId::LineOutMode) == Some(1) =>
            {
                Some(&LINE_OUTPUT_FIXED)
            }
            SettingId::PowerTrigger if now != Some(value) => Some(&POWER_TRIGGER),
            _ => None,
        }
    }

    fn unavailable(&self, id: SettingId) -> Option<&'static str> {
        self.lock(id)
    }

    /// The configs the device does not have. Inputs and outputs outside their option masks stay available, as in
    /// the official settings tabs (only its overview panels and top bar leave them out): the masks are what the
    /// device's buttons cycle through.
    fn choice_unavailable(&self, id: SettingId, value: i32) -> bool {
        id == SettingId::EqPreset && self.config_count().is_some_and(|count| value as usize >= count)
    }

    fn action_unavailable(&self, _id: ActionId) -> Option<&'static str> {
        if !self.settings_read {
            return Some(CHECKING);
        }
        if self.waking || self.scene_pending.is_some() {
            return Some(LOADING);
        }
        if self.powered == Some(false) {
            return Some(STANDBY);
        }
        None
    }

    /// The device's own volume steps (official `setVolumeRaw` with one step of 0.5 or 1 dB; 0.5 dB, the official
    /// app's default, until the device has said).
    fn step(&self, id: SettingId, value: i32, up: bool) -> Option<i32> {
        if id != SettingId::Volume {
            return None;
        }
        let one_db = self.one_db.unwrap_or(false);
        let raw = whole_steps(198 + value / 5, one_db);
        let k = if one_db { 2 } else { 1 };
        let next = whole_steps(if up { raw + k } else { raw - k }, one_db);
        Some((next - 198) * 5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::topping::testing::{
        Device, Exchange, Wire, device_frame, device_words, hex, run, run_init, sent,
    };
    use crate::eq::FilterType;

    /// A write frame exactly as the official app sends it to this model (`sendRawCommand` with writeNack, frame
    /// 1 of 1, no CRC, shifted layout), spelled out byte by byte rather than built with [`Frame`].
    fn official(cmd: u16, data: u32) -> Vec<u8> {
        let [c1, c2] = cmd.to_be_bytes();
        let [d1, d2, d3, d4] = data.to_be_bytes();
        vec![0x22, 0x33, 0x20, 0x01, 0x01, c1, c2, d1, d2, d3, d4, 0x00, 0x00, 0x66, 0x77, 0x00]
    }

    /// The same for a read (readNack).
    fn official_read(cmd: u16) -> Vec<u8> {
        let mut out = official(cmd, 0);
        out[2] = 0x10;
        out
    }

    fn config(name: &str, gain: i8) -> PeqConfig {
        let mut bands = [RawBand::OFF; peq::BANDS];
        bands[0] = RawBand { enabled: gain != 0, filter: 1, gain, freq_hz: 1000, q: 14100 };
        PeqConfig {
            name: name.into(),
            filter_num: 11,
            enabled_l: true,
            enabled_r: true,
            preamp_l: peq::PREAMP_UNITY,
            preamp_r: peq::PREAMP_UNITY,
            bands_l: bands,
            bands_r: bands,
        }
    }

    /// A simulated DX9 Discrete for flow tests. Its state is invented; replies follow the official parser's
    /// layouts (docs/protocols/topping/dx9-discrete.md). It applies the writes the official app sends.
    struct Sim {
        words: Vec<u32>,
        configs: Vec<PeqConfig>,
        /// Numbering of the settings block frames (0 or 1).
        base: u8,
        /// Sends the PEQ configs in answer to the connect sequence's `agreementConfig`.
        upload_on_connect: bool,
        /// Answers the settings read.
        answers_settings: bool,
        agreements: usize,
        created: Vec<u32>,
        rename: (u8, Vec<u32>),
    }

    impl Sim {
        fn new() -> Sim {
            let mut words = vec![0u32; 56];
            words[0] = 1; // on
            words[9] = 60; // volume −30 dB in 0.5 dB steps
            words[11] = 3; // input COAX1
            words[12] = 8; // output Headphone 6.35
            words[13] = 1; // high gain
            words[14] = 1; // home screen: VU
            words[15] = 7; // theme: Fantasy Purple
            words[16] = 1; // power trigger 12V
            words[17] = (-15i32) as u32; // balance L 1.5 dB
            words[19] = 0; // preamp mode
            words[20] = 1; // Bluetooth on
            words[21] = 1; // aptX
            words[22] = 1; // remote on
            words[23] = 9; // knob: PEQ configuration
            words[24] = 1; // UAC 2.0
            words[25] = 3; // brightness auto
            words[26] = 1; // Chinese
            words[27] = 2; // 48 kHz
            words[28] = 1; // manual input switching
            words[29] = 1; // IIS phase inverted
            words[30] = 0xFF; // every input in the rotation
            words[31] = 0x10F; // all, line all, pre all, hp all, Headphone 6.35
            words[33] = 1; // polarity inverted
            words[34] = 0; // volume memory follows input
            words[35] = 2; // PEQ memory off
            words[36] = 1; // IIS DSD channel swapped
            words[37] = 2; // DSD mute active low
            words[38] = 1; // +10 dBu
            words[39] = 3; // VU bar FFT
            words[40] = 4; // button A: home select
            words[41] = 11; // button B: crossfeed configuration
            words[42] = 1; // crossfeed simple …
            words[44] = 2; // … ChuMoy (S3)
            words[46] = 0x46; // MCU firmware 0.46
            words[48] = 1; // VU style blue
            words[49] = 1; // screen inverted
            words[51] = 2; // ambient light high
            words[53] = 1; // DSD bypass
            words[54] = 1; // PEQ on
            words[55] = 1; // EQ2
            Sim {
                words,
                configs: vec![config("devconfig1", 30), config("Bass", -20)],
                base: 0,
                upload_on_connect: true,
                answers_settings: true,
                agreements: 0,
                created: Vec::new(),
                rename: (0, Vec::new()),
            }
        }

        fn upload(&self) -> Vec<Vec<u8>> {
            let mut out =
                vec![device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32), device_frame(cmd::UPLOAD, 2, 1, 0)];
            for c in &self.configs {
                out.extend(device_words(cmd::UPLOAD, &c.words(), 0));
            }
            out
        }

        fn current(&self) -> usize {
            self.words[W_PEQ_SLOT] as usize
        }

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            match (f.cmd, f.protocol_type) {
                (CMD_GET_SETTINGS, hid::READ_NACK) if self.answers_settings => {
                    device_words(CMD_GET_SETTINGS, &self.words, self.base)
                }
                (CMD_GET_SAMPLING, _) => vec![device_frame(CMD_GET_SAMPLING, 1, 0, self.words[W_SAMPLE_RATE])],
                (cmd::AGREEMENT_CONFIG, _) if f.data == 1 => {
                    self.agreements += 1;
                    if self.agreements > 1 || self.upload_on_connect { self.upload() } else { Vec::new() }
                }
                (cmd::SWITCH_MCU_CONFIG, _) => {
                    self.words[W_PEQ_SLOT] = f.data;
                    Vec::new()
                }
                (cmd::MCU_EQ_CURRENT_CONFIG, hid::READ_NACK) => {
                    vec![device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 1, self.words[W_PEQ_SLOT])]
                }
                (cmd::MCU_EQ_ENABLE_STATE, hid::READ_NACK) => {
                    vec![device_frame(cmd::MCU_EQ_ENABLE_STATE, 1, 1, self.words[W_PEQ_ON])]
                }
                (cmd::DOWNLOAD_SINGLE_CONFIG, _) => {
                    self.created.push(f.data);
                    if f.cur == 73 {
                        let mut words = std::mem::take(&mut self.created);
                        words.extend([0; 4]);
                        self.configs.push(PeqConfig::parse(&words).unwrap());
                    }
                    Vec::new()
                }
                (cmd::RENAME_CONFIG_INDEX, _) => {
                    self.rename = (f.data as u8, Vec::new());
                    Vec::new()
                }
                (cmd::RENAME_CONFIG_NAME, _) => {
                    self.rename.1.push(f.data);
                    if f.cur == 3 {
                        let slot = usize::from(self.rename.0);
                        self.configs[slot].name = hid::text_from_words(&self.rename.1);
                    }
                    Vec::new()
                }
                (c, hid::WRITE_NACK) if (0x9101..=0x9B0A).contains(&c) => {
                    let (band, param) = (usize::from((c >> 8) as u8 & 0x0F) - 1, (c & 0xFF) as u8);
                    let current = self.current();
                    let config = &mut self.configs[current];
                    let bands = if param <= 5 { &mut config.bands_l } else { &mut config.bands_r };
                    let b = &mut bands[band];
                    match (param - 1) % 5 {
                        0 => b.filter = f.data as u8,
                        1 => b.freq_hz = f.data,
                        2 => b.gain = f.data as i32 as i8,
                        3 => b.q = f.data,
                        _ => b.enabled = f.data == 1,
                    }
                    Vec::new()
                }
                (0x9C01..=0x9C04, hid::WRITE_NACK) => {
                    let current = self.current();
                    let c = &mut self.configs[current];
                    match f.cmd {
                        0x9C01 => c.preamp_l = f.data,
                        0x9C02 => c.enabled_l = f.data == 1,
                        0x9C03 => c.preamp_r = f.data,
                        _ => c.enabled_r = f.data == 1,
                    }
                    Vec::new()
                }
                (c, hid::WRITE_NACK) => {
                    let word = match c {
                        CMD_POWER => Some(W_POWERED),
                        CMD_VOLUME => Some(W_VOLUME),
                        CMD_MUTE => Some(W_MUTE),
                        CMD_VOLUME_STEP => Some(W_VOLUME_STEP),
                        CMD_PEQ_STATE => Some(W_PEQ_ON),
                        CMD_CROSSFEED_TYPE => Some(42),
                        CMD_CROSSFEED_CONVOLUTION => Some(43),
                        CMD_CROSSFEED_SIMPLE => Some(44),
                        _ => FIELDS.iter().find(|x| x.cmd == c).map(|x| x.word),
                    };
                    if let Some(word) = word {
                        self.words[word] = f.data;
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            }
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = DX9_DISCRETE.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    /// One heartbeat as the runner sends it: the keepalive, then what the driver hands out after it.
    fn heartbeat(d: &mut Box<dyn Driver>, sim: &mut Sim) -> Exchange {
        let requests = d.keepalive().unwrap().requests;
        run(d.as_mut(), requests, |data| sim.answer(data))
    }

    /// Sends what the driver returns, as the runner does, letting the simulated device answer.
    fn apply(d: &mut Box<dyn Driver>, sim: &mut Sim, requests: Vec<Request>) -> Exchange {
        run(d.as_mut(), requests, |data| sim.answer(data))
    }

    fn packets(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    #[test]
    fn connects_in_the_official_order_without_waiting() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), [(0x1101, 2), (0x1120, 1), (0x710C, 0), (0x710F, 0)]);
        // Frames as the official app sends them (dx9d profile, then its store), shifted, none waiting for a reply.
        assert_eq!(ex.sent[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 02 00 00 66 77 00"));
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[2].packet.data(), hex("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[3].packet.data(), hex("22 33 20 01 01 71 0F 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [100, 100, 0, 0]);
        assert!(ex.sent.iter().all(|r| r.reply.is_none()));
        assert!(ex.updates.contains(&Update::Firmware("0.46".into())));
        assert_eq!(d.firmware(), Some("0.46"));
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db, eq.bands[0]), (Some(1), 0.0, EqBand::peaking(1000.0, 1.41, -2.0)));
        assert_eq!(eq.bands.len(), 10);
        assert!(ex.updates.contains(&Update::Eq));
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
    }

    /// Every value of the settings block, read as the official parser reads it.
    #[test]
    fn reads_every_setting_from_the_settings_block() {
        let mut sim = Sim::new();
        let (d, _) = connect(&mut sim);
        let values: Vec<_> = DX9_DISCRETE.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::Power, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::Volume, Some(-300)),
                (SettingId::SampleRate, Some(48_000)),
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::Crossfeed, Some(5)),
                (SettingId::Gain, Some(1)),
                (SettingId::Input, Some(3)),
                (SettingId::InputSwitchMode, Some(1)),
                (SettingId::InputOptions, Some(0xFF)),
                (SettingId::UacMode, Some(1)),
                (SettingId::BluetoothMode, Some(1)),
                (SettingId::BluetoothAptx, Some(1)),
                (SettingId::I2sPhase, Some(1)),
                (SettingId::I2sDsdChannel, Some(1)),
                (SettingId::I2sDsdMute, Some(2)),
                (SettingId::Output, Some(8)),
                (SettingId::OutputOptions, Some(0x10F)),
                (SettingId::Polarity, Some(1)),
                (SettingId::Balance, Some(-15)),
                (SettingId::VolumeStep, Some(0)),
                (SettingId::LineOutMode, Some(0)),
                (SettingId::ThemeColor, Some(7)),
                (SettingId::HomeScreen, Some(1)),
                (SettingId::DeviceLanguage, Some(1)),
                (SettingId::ScreenBrightness, Some(3)),
                (SettingId::VuMeterStyle, Some(1)),
                (SettingId::VuMeterReference, Some(1)),
                (SettingId::LevelMeter, Some(3)),
                (SettingId::ScreenMode, Some(1)),
                (SettingId::AmbientLight, Some(2)),
                (SettingId::PowerTrigger, Some(1)),
                (SettingId::DsdBypass, Some(1)),
                (SettingId::VolumeMemory, Some(0)),
                (SettingId::EqMemory, Some(2)),
                (SettingId::RemoteControl, Some(1)),
                (SettingId::KnobFunction, Some(9)),
                (SettingId::RemoteButtonA, Some(4)),
                (SettingId::RemoteButtonB, Some(11)),
            ]
        );
    }

    /// The settings block reads values outside the official lists as their defaults, and any value but 0 as on
    /// (official parser `a`); reports outside the lists are ignored (`d`).
    #[test]
    fn reads_values_outside_the_lists_as_the_official_parser_does() {
        let mut sim = Sim::new();
        sim.words[13] = 7; // gain: any value but 0 is high
        sim.words[15] = 9; // theme: Aurora
        sim.words[23] = 12; // knob: input select
        sim.words[17] = (-120i32) as u32; // balance: cut to L 9.5 dB
        sim.words[30] = 0; // input options: none reads as USB
        sim.words[42] = 5; // crossfeed: off
        sim.words[27] = 0; // no signal: the sample rate is not taken from the block
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::Gain), Some(1));
        assert_eq!(d.value(SettingId::ThemeColor), Some(0));
        assert_eq!(d.value(SettingId::KnobFunction), Some(1));
        assert_eq!(d.value(SettingId::Balance), Some(-95));
        assert_eq!(d.value(SettingId::InputOptions), Some(1));
        assert_eq!(d.value(SettingId::Crossfeed), Some(0));
        // The connect's sample rate read gets its answer, though: no signal.
        assert_eq!(d.value(SettingId::SampleRate), Some(0));
        // Reports must be in the list.
        assert_eq!(d.handle_input(0, &device_frame(CMD_THEME, 1, 0, 9)), vec![]);
        assert_eq!(d.handle_input(0, &device_frame(CMD_HEADPHONE_GAIN, 1, 0, 2)), vec![]);
        assert_eq!(d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, 100)), vec![]);
        assert_eq!(d.handle_input(0, &device_frame(CMD_INPUT_OPTION, 1, 0, 0x100)), vec![]);
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, (-40i32) as u32)),
            vec![Update::Setting { id: SettingId::Balance, value: -40 }]
        );
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_INPUT_OPTION, 1, 0, 0x81)),
            vec![Update::Setting { id: SettingId::InputOptions, value: 0x81 }]
        );
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_INPUT_OPTION, 1, 0, 0)),
            vec![Update::Setting { id: SettingId::InputOptions, value: 1 }]
        );
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_GET_SAMPLING, 1, 0, 11)),
            vec![Update::Setting { id: SettingId::SampleRate, value: 2_822_400 }]
        );
        // `0x710F` with no signal or an unknown number reads as 0 (official `t ?? 0`).
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_GET_SAMPLING, 1, 0, 17)),
            vec![Update::Setting { id: SettingId::SampleRate, value: 0 }]
        );
    }

    #[test]
    fn asks_for_the_configs_when_none_came_with_the_connect_sequence() {
        let mut sim = Sim { upload_on_connect: false, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x1101, 0x1120, 0x710C, 0x710F, 0x1120]);
        assert!(ex.sent[4].reply.is_none());
        assert_eq!(d.eq().unwrap().preset, Some(1));
    }

    /// The official app accepts the settings block numbered from 1 too.
    #[test]
    fn reads_a_settings_block_numbered_from_one() {
        let mut sim = Sim { base: 1, ..Sim::new() };
        let (d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::Gain), Some(1));
    }

    #[test]
    fn ignores_a_settings_block_the_official_parser_rejects() {
        let mut sim = Sim::new();
        sim.words[55] = 12;
        let (mut d, ex) = connect(&mut sim);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("V0.46"))));
        assert_eq!(d.value(SettingId::Gain), None);
        assert_eq!(d.set(SettingId::Gain, 0), Err(Error::NotReady(SettingId::Gain)));
        assert_eq!(d.unavailable(SettingId::Gain), Some(CHECKING));
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), Some(CHECKING));
        // A short block is not complete yet.
        let mut d = DX9_DISCRETE.open();
        for frame in device_words(CMD_GET_SETTINGS, &Sim::new().words[..52], 0) {
            assert!(!d.handle_input(0, &frame).iter().any(|u| matches!(u, Update::Setting { .. })));
        }
    }

    /// The official compatibility check reads the settings again every 8 s until a block comes: dacctl every
    /// second heartbeat, later while settings frames keep coming.
    #[test]
    fn reads_the_settings_again_every_second_heartbeat_until_they_come() {
        let mut sim = Sim { answers_settings: false, ..Sim::new() };
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x1101, 0x1120, 0x710C, 0x710F]);
        assert_eq!(heartbeat(&mut d, &mut sim).commands(), [0x7134]);
        let ex = heartbeat(&mut d, &mut sim);
        assert_eq!(ex.commands(), [0x7134, 0x710C]);
        assert_eq!(ex.sent[1].packet.data(), official_read(0x710C));
        assert_eq!(heartbeat(&mut d, &mut sim).commands(), [0x7134]);
        // Settings frames came since the last heartbeat: it waits longer.
        d.handle_input(0, &device_frame(CMD_GET_SETTINGS, 56, 0, 1));
        assert_eq!(heartbeat(&mut d, &mut sim).commands(), [0x7134]);
        sim.answers_settings = true;
        assert_eq!(heartbeat(&mut d, &mut sim).commands(), [0x7134]);
        assert_eq!(heartbeat(&mut d, &mut sim).commands(), [0x7134, 0x710C]);
        assert_eq!(d.value(SettingId::Gain), Some(1));
        // Read: no more.
        for _ in 0..4 {
            assert_eq!(heartbeat(&mut d, &mut sim).commands(), [0x7134]);
        }
    }

    #[test]
    fn keeps_a_heartbeat_and_ends_the_session_on_close() {
        let d = DX9_DISCRETE.open();
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 5000);
        assert_eq!(packets(&keepalive.requests), [official(0x7134, 1)]);
        assert!(keepalive.requests[0].reply.is_none());
        // Official `disconnectCommand` of the dx9d profile.
        let close = d.close_requests();
        assert_eq!(packets(&close), [hex("22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00")]);
        assert!(close[0].reply.is_none());
    }

    /// Writes as the official app's `updateSettings` sends them: one frame each, writeNack, `01 01`, no CRC.
    #[test]
    fn writes_settings_with_their_own_commands() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let cases: &[(SettingId, i32, u16, u32)] = &[
            (SettingId::Gain, 0, 0x7117, 0),
            (SettingId::Balance, -30, 0x7116, 0xFFFF_FFE2),
            (SettingId::Polarity, 0, 0x711D, 0),
            (SettingId::Input, 7, 0x7104, 7),
            (SettingId::InputSwitchMode, 0, 0x711A, 0),
            (SettingId::InputOptions, 0b1000_1001, 0x711B, 0x89),
            (SettingId::BluetoothAptx, 0, 0x7107, 0),
            (SettingId::BluetoothMode, 0, 0x7106, 0),
            (SettingId::I2sPhase, 0, 0x7128, 0),
            (SettingId::I2sDsdChannel, 0, 0x7129, 0),
            (SettingId::I2sDsdMute, 1, 0x712A, 1),
            (SettingId::OutputOptions, 0x7FF, 0x711C, 0x7FF),
            (SettingId::Output, 9, 0x7105, 9),
            (SettingId::VolumeStep, 1, 0x711E, 1),
            (SettingId::LineOutMode, 1, 0x710E, 1),
            (SettingId::ThemeColor, 8, 0x7114, 8),
            (SettingId::HomeScreen, 2, 0x7113, 2),
            (SettingId::DeviceLanguage, 0, 0x7119, 0),
            (SettingId::ScreenBrightness, 0, 0x710A, 0),
            (SettingId::VuMeterStyle, 0, 0x713A, 0),
            (SettingId::VuMeterReference, 0, 0x711F, 0),
            (SettingId::LevelMeter, 0, 0x7120, 0),
            (SettingId::ScreenMode, 0, 0x713B, 0),
            (SettingId::AmbientLight, 3, 0x7127, 3),
            (SettingId::PowerTrigger, 2, 0x7115, 2),
            (SettingId::DsdBypass, 0, 0x713F, 0),
            (SettingId::VolumeMemory, 1, 0x7121, 1),
            (SettingId::EqMemory, 0, 0x7122, 0),
            (SettingId::KnobFunction, 0, 0x7118, 0),
            (SettingId::RemoteButtonA, 7, 0x7123, 7),
            (SettingId::RemoteButtonB, 10, 0x7124, 10),
            (SettingId::RemoteControl, 0, 0x7108, 0),
            (SettingId::Mute, 1, 0x7103, 1),
            (SettingId::UacMode, 0, 0x7109, 0),
        ];
        for &(id, value, cmd, data) in cases {
            let requests = d.set(id, value).unwrap();
            assert_eq!(packets(&requests), [official(cmd, data)], "{id:?}");
            assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 0), "{id:?}");
            assert_eq!(d.value(id), Some(value), "{id:?}");
        }
        // The documented example: balance L 3.0 dB.
        assert_eq!(
            d.set(SettingId::Balance, -30).unwrap()[0].packet.data(),
            hex("22 33 20 01 01 71 16 FF FF FF E2 00 00 66 77 00")
        );
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(d.set(SettingId::Input, 8), Err(Error::OutOfRange { id: SettingId::Input, value: 8 }));
        assert_eq!(d.set(SettingId::InputOptions, 0), Err(Error::OutOfRange { id: SettingId::InputOptions, value: 0 }));
        assert_eq!(
            d.set(SettingId::OutputOptions, 0x800),
            Err(Error::OutOfRange { id: SettingId::OutputOptions, value: 0x800 })
        );
        assert_eq!(d.set(SettingId::SampleRate, 0), Err(Error::OutOfRange { id: SettingId::SampleRate, value: 0 }));
        assert_eq!(d.set(SettingId::DacMode, 0), Err(Error::Unsupported(SettingId::DacMode)));
    }

    /// The official list writes the crossfeed kind first, then the room or variant.
    #[test]
    fn writes_crossfeed_as_the_official_list_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(
            packets(&d.set(SettingId::Crossfeed, 0).unwrap()),
            [hex("22 33 20 01 01 71 2B 00 00 00 02 00 00 66 77 00")]
        );
        assert_eq!(packets(&d.set(SettingId::Crossfeed, 2).unwrap()), [official(0x712B, 0), official(0x712C, 1)]);
        assert_eq!(packets(&d.set(SettingId::Crossfeed, 6).unwrap()), [official(0x712B, 1), official(0x712D, 3)]);
        assert_eq!(d.value(SettingId::Crossfeed), Some(6));
        // The device's reports of either word move the choice; the room last written was the studio room.
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_CROSSFEED_TYPE, 1, 0, 0)),
            vec![Update::Setting { id: SettingId::Crossfeed, value: 2 }]
        );
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_CROSSFEED_CONVOLUTION, 1, 0, 0)),
            vec![Update::Setting { id: SettingId::Crossfeed, value: 1 }]
        );
        assert_eq!(d.handle_input(0, &device_frame(CMD_CROSSFEED_TYPE, 1, 0, 9)), vec![]);
        assert_eq!(d.value(SettingId::Crossfeed), Some(1));
    }

    /// The volume in the device's steps (official `S`, `q`, `t3`): 0.5 dB steps count from 0 dB, 1 dB steps too,
    /// and a volume between two whole dB goes 0.5 dB up.
    #[test]
    fn writes_the_volume_in_the_device_steps() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::Volume, -300).unwrap();
        // docs/protocols/topping/dx9-discrete.md: −30.0 dB in 0.5 dB steps.
        assert_eq!(packets(&requests), [hex("22 33 20 01 01 71 02 00 00 00 3C 00 00 66 77 00")]);
        assert_eq!(requests[0].settle_ms, 50);
        assert_eq!(packets(&d.set(SettingId::Volume, -305).unwrap()), [official(0x7102, 61)]);
        assert_eq!(packets(&d.set(SettingId::Volume, 0).unwrap()), [official(0x7102, 0)]);
        assert_eq!(packets(&d.set(SettingId::Volume, -990).unwrap()), [official(0x7102, 198)]);
        assert_eq!(d.step(SettingId::Volume, -300, true), Some(-295));
        assert_eq!(d.step(SettingId::Volume, -990, false), Some(-990));
        // 1 dB steps.
        let requests = d.set(SettingId::VolumeStep, 1).unwrap();
        apply(&mut d, &mut sim, requests);
        assert_eq!(packets(&d.set(SettingId::Volume, -300).unwrap()), [official(0x7102, 30)]);
        assert_eq!(packets(&d.set(SettingId::Volume, -305).unwrap()), [official(0x7102, 30)]);
        assert_eq!(d.value(SettingId::Volume), Some(-300));
        assert_eq!(d.step(SettingId::Volume, -305, false), Some(-310));
        assert_eq!(d.step(SettingId::Volume, 0, true), Some(0));
        assert_eq!(d.set(SettingId::Volume, -991), Err(Error::OutOfRange { id: SettingId::Volume, value: -991 }));
        assert_eq!(d.set(SettingId::Volume, 5), Err(Error::OutOfRange { id: SettingId::Volume, value: 5 }));
    }

    /// The device's volume reports read in its volume step; after a write, other values are dropped until it
    /// reports the one written or a heartbeat goes by (the official app: 1.8 s).
    #[test]
    fn follows_the_device_volume() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 40)),
            vec![Update::Setting { id: SettingId::Volume, value: -200 }]
        );
        // A new step reads the last value again (official), here 40 dB down.
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_VOLUME_STEP, 1, 0, 1)),
            vec![
                Update::Setting { id: SettingId::VolumeStep, value: 1 },
                Update::Setting { id: SettingId::Volume, value: -400 }
            ]
        );
        let requests = d.set(SettingId::Volume, -100).unwrap();
        assert_eq!(packets(&requests), [official(0x7102, 10)]);
        apply(&mut d, &mut sim, requests);
        assert_eq!(d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 40)), vec![]);
        assert_eq!(d.value(SettingId::Volume), Some(-100));
        assert_eq!(d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 10)), vec![]);
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 12)),
            vec![Update::Setting { id: SettingId::Volume, value: -120 }]
        );
        let requests = d.set(SettingId::Volume, -100).unwrap();
        apply(&mut d, &mut sim, requests);
        heartbeat(&mut d, &mut sim);
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 12)),
            vec![Update::Setting { id: SettingId::Volume, value: -120 }]
        );
    }

    /// The official volume lock: DAC conversion with a line output selected.
    #[test]
    fn fixes_the_volume_in_dac_mode_on_the_line_outputs() {
        let mut sim = Sim::new();
        sim.words[19] = 1; // DAC
        sim.words[12] = 4; // Line RCA
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.unavailable(SettingId::Volume), Some(VOLUME_FIXED));
        assert!(matches!(d.set(SettingId::Volume, -300), Err(Error::NotAllowed { id: SettingId::Volume, .. })));
        d.set(SettingId::Output, 0).unwrap();
        assert_eq!(d.unavailable(SettingId::Volume), None);
        // In DAC mode a line output asks first; so does DAC mode itself.
        assert_eq!(d.confirmation(SettingId::Output, 5), Some(&LINE_OUTPUT_FIXED));
        assert_eq!(d.confirmation(SettingId::Output, 8), None);
        d.set(SettingId::LineOutMode, 0).unwrap();
        assert_eq!(d.confirmation(SettingId::Output, 5), None);
        assert_eq!(d.confirmation(SettingId::LineOutMode, 1), Some(&DAC_MODE));
        assert_eq!(d.confirmation(SettingId::LineOutMode, 0), None);
    }

    #[test]
    fn standby_locks_everything_but_power() {
        let mut sim = Sim::new();
        sim.words[0] = 0;
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::Power), Some(0));
        assert_eq!(d.unavailable(SettingId::Gain), Some(STANDBY));
        assert_eq!(d.unavailable(SettingId::Power), None);
        assert_eq!(d.unavailable(SettingId::SampleRate), None);
        assert_eq!(d.action_unavailable(ActionId::SceneSave), Some(STANDBY));
        assert!(matches!(d.set(SettingId::Gain, 0), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.set_eq(&DX9_DISCRETE_EQ.default_eq()), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.rename_eq_preset(0, "x"), Err(Error::NotAllowed { .. })));
        assert_eq!(d.create_eq_preset_unavailable(), Some(STANDBY));
        // The device woke by itself: the official app reads nothing again for it.
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 1)),
            vec![Update::Setting { id: SettingId::Power, value: 1 }]
        );
        assert_eq!(heartbeat(&mut d, &mut sim).commands(), [0x7134]);
        assert!(d.set(SettingId::Gain, 0).is_ok());
    }

    /// Standby and waking as the official `setPowered` sends them: after waking, the settings are read 250, 800,
    /// 1600 and 3000 ms later until a block says the device is on.
    #[test]
    fn puts_the_device_in_standby_and_wakes_it_as_the_official_app_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::Power, 0).unwrap();
        assert_eq!(packets(&requests), [official(0x7101, 0)]);
        apply(&mut d, &mut sim, requests);
        assert_eq!(d.unavailable(SettingId::Mute), Some(STANDBY));
        assert_eq!(d.set(SettingId::Power, 0), Ok(Vec::new()));
        // dacctl's precaution, as for the real DX1 II: waking may make it drop off USB and come back.
        assert_eq!(d.reconnect_after(SettingId::Power, 1), Some(Reconnect { watch_ms: 3000, timeout_ms: 30_000 }));
        assert_eq!(d.reconnect_after(SettingId::Power, 0), None);
        // The device answers nothing to the reads while it wakes.
        sim.answers_settings = false;
        let requests = d.set(SettingId::Power, 1).unwrap();
        assert_eq!(packets(&requests), [hex("22 33 20 01 01 71 01 00 00 00 01 00 00 66 77 00")]);
        let ex = apply(&mut d, &mut sim, requests);
        assert_eq!(
            ex.sent.iter().map(|r| (sent(r).cmd, r.settle_ms)).collect::<Vec<_>>(),
            [(0x7101, 250), (0x710C, 550), (0x710C, 800), (0x710C, 1400), (0x710C, 0)]
        );
        assert_eq!(ex.sent[1].packet.data(), official_read(0x710C));
        assert_eq!(d.unavailable(SettingId::Gain), Some(LOADING));
        assert_eq!(d.unavailable(SettingId::Power), Some(LOADING));
        // A standby report while waking is not believed.
        assert_eq!(d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 0)), vec![]);
        // The next heartbeat ends the wait.
        heartbeat(&mut d, &mut sim);
        assert_eq!(d.unavailable(SettingId::Gain), Some(STANDBY));
        // The reads stop as soon as a block says it is on.
        sim.answers_settings = true;
        sim.words[0] = 0;
        let requests = d.set(SettingId::Power, 1).unwrap();
        let ex = apply(&mut d, &mut sim, requests);
        assert_eq!(ex.commands(), [0x7101, 0x710C]);
        assert_eq!((d.value(SettingId::Power), d.unavailable(SettingId::Gain)), (Some(1), None));
        // Just woken: a standby report is not believed until the next heartbeat (official: 2 s).
        assert_eq!(d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 0)), vec![]);
        heartbeat(&mut d, &mut sim);
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 0)),
            vec![Update::Setting { id: SettingId::Power, value: 0 }]
        );
    }

    #[test]
    fn greys_out_what_the_official_screen_greys_out() {
        let mut sim = Sim::new();
        sim.words[30] = 0b0000_1001; // USB and COAX1
        sim.words[31] = 0b1_0000_0000; // Headphone 6.35
        sim.words[20] = 0; // Bluetooth off
        sim.words[22] = 0; // remote off
        let (mut d, _) = connect(&mut sim);
        // Inputs and outputs outside their option masks stay available, as in the official settings tabs.
        assert!(!d.choice_unavailable(SettingId::Input, 7));
        assert_eq!(packets(&d.set(SettingId::Input, 7).unwrap()), [official(0x7104, 7)]);
        assert!(!d.choice_unavailable(SettingId::Output, 0));
        assert_eq!(packets(&d.set(SettingId::Output, 0).unwrap()), [official(0x7105, 0)]);
        assert!(d.choice_unavailable(SettingId::EqPreset, 2));
        assert!(!d.choice_unavailable(SettingId::EqPreset, 1));
        assert_eq!(d.unavailable(SettingId::BluetoothAptx), Some(APTX_OFF));
        assert_eq!(d.unavailable(SettingId::RemoteButtonA), Some(REMOTE_OFF));
        assert_eq!(d.unavailable(SettingId::RemoteButtonB), Some(REMOTE_OFF));
        assert_eq!(d.unavailable(SettingId::KnobFunction), None);
        d.handle_input(0, &device_frame(CMD_BLUETOOTH, 1, 0, 1));
        d.set(SettingId::RemoteControl, 1).unwrap();
        assert_eq!(d.unavailable(SettingId::BluetoothAptx), None);
        assert_eq!(d.unavailable(SettingId::RemoteButtonA), None);
    }

    /// UAC switches re-enumerate the device: dacctl asks first and expects it back.
    #[test]
    fn asks_before_a_uac_switch_and_expects_the_device_back() {
        let mut sim = Sim::new();
        let (d, _) = connect(&mut sim);
        assert_eq!(d.confirmation(SettingId::UacMode, 0), Some(&UAC_SWITCH));
        assert_eq!(d.reconnect_after(SettingId::UacMode, 0), Some(UAC_RECONNECT));
        assert_eq!((d.confirmation(SettingId::UacMode, 1), d.reconnect_after(SettingId::UacMode, 1)), (None, None));
        // Already on: waking is not expected.
        assert_eq!(d.reconnect_after(SettingId::Power, 1), None);
        assert_eq!(d.confirmation(SettingId::PowerTrigger, 0), Some(&POWER_TRIGGER));
        assert_eq!(d.confirmation(SettingId::PowerTrigger, 1), None);
        assert_eq!(d.confirmation(SettingId::Gain, 0), None);
    }

    /// Scenes as the official `callScene` and `saveScene` send them; a recall locks the scenes and the PEQ until a
    /// settings block comes, or two heartbeats go by.
    #[test]
    fn recalls_and_saves_scenes() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let actions = d.actions();
        assert_eq!(actions.iter().map(|a| a.id).collect::<Vec<_>>(), [ActionId::SceneRecall, ActionId::SceneSave]);
        assert_eq!(actions[0].after, AfterAction::Reconnect(Reconnect { watch_ms: 5000, timeout_ms: 45_000 }));
        assert_eq!(actions[0].confirm, None);
        assert_eq!(d.action_confirmation(ActionId::SceneSave, 0), Some(&SCENE_SAVE));
        let requests = d.act(ActionId::SceneSave, 0).unwrap();
        assert_eq!(packets(&requests), [official(0x7135, 0)]);
        apply(&mut d, &mut sim, requests);
        let requests = d.act(ActionId::SceneSave, 1).unwrap();
        assert_eq!(packets(&requests), [hex("22 33 20 01 01 71 36 00 00 00 00 00 00 66 77 00")]);
        apply(&mut d, &mut sim, requests);
        let requests = d.act(ActionId::SceneRecall, 1).unwrap();
        assert_eq!(packets(&requests), [official(0x7112, 0)]);
        apply(&mut d, &mut sim, requests);
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), Some(LOADING));
        assert_eq!(d.unavailable(SettingId::EqPreset), Some(LOADING));
        assert!(matches!(d.set_eq(&d.eq().unwrap()), Err(Error::NotAllowed { .. })));
        let requests = d.set(SettingId::Gain, 0).unwrap();
        apply(&mut d, &mut sim, requests);
        // The block the device sends after the recall ends it.
        for frame in device_words(CMD_GET_SETTINGS, &sim.words, 0) {
            d.handle_input(0, &frame);
        }
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), None);
        let requests = d.act(ActionId::SceneRecall, 0).unwrap();
        assert_eq!(packets(&requests), [official(0x7111, 0)]);
        apply(&mut d, &mut sim, requests);
        heartbeat(&mut d, &mut sim);
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), Some(LOADING));
        heartbeat(&mut d, &mut sim);
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), None);
        assert!(matches!(d.act(ActionId::SceneSave, 2), Err(Error::ActionNotAllowed { .. })));
    }

    #[test]
    fn switches_the_peq_and_its_config_as_the_official_app_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::EqPreset, 0).unwrap();
        assert_eq!(
            requests.iter().map(|r| (r.packet.data().to_vec(), r.settle_ms)).collect::<Vec<_>>(),
            [(official(0x110E, 0), 240), (official_read(0x1206), 0), (official_read(0x1204), 120)]
        );
        let ex = apply(&mut d, &mut sim, requests);
        assert!(ex.updates.contains(&Update::Eq));
        assert_eq!(sim.current(), 0);
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 3.0);
        assert!(matches!(d.set(SettingId::EqPreset, 2), Err(Error::NotAllowed { .. })));
        // The PEQ switch, then the settings read the official app checks it with.
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(packets(&requests), [hex("22 33 20 01 01 71 32 00 00 00 00 00 00 66 77 00"), official_read(0x710C)]);
        assert_eq!(requests[0].settle_ms, 250);
        apply(&mut d, &mut sim, requests);
        assert_eq!((sim.words[54], d.value(SettingId::EqEnabled)), (0, Some(0)));
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let updates = d.handle_input(0, &device_frame(CMD_HEADPHONE_GAIN, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Gain, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(CMD_DSD_MUTE, 1, 0, 1));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::I2sDsdMute, value: 1 }]);
        assert_eq!(d.handle_input(0, &device_frame(CMD_DSD_MUTE, 1, 0, 3)), vec![]);
        let updates = d.handle_input(0, &device_frame(CMD_MUTE, 1, 0, 1));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Mute, value: 1 }]);
        let updates = d.handle_input(0, &device_frame(CMD_PEQ_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 0));
        assert_eq!(updates[..2], [Update::Setting { id: SettingId::EqPreset, value: 0 }, Update::Eq]);
        // Kept within the configs the device has (official `ik`).
        d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 7));
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert_eq!(d.handle_input(1, &device_frame(CMD_HEADPHONE_GAIN, 1, 0, 1)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
    }

    /// The official DX9 Discrete writer (`savePeqConfigToDevice`): preamps and switches, then 11 bands, left and
    /// right, 10 ms after every 20 band values and 85 ms at the end; every filter type of its editor.
    #[test]
    fn applies_an_eq_to_the_selected_config_as_the_official_app_saves_it() {
        let mut sim = Sim::new();
        sim.configs[1].bands_l[0] = RawBand { enabled: true, filter: 4, gain: -10, freq_hz: 105, q: 7070 };
        sim.configs[1].bands_r[0] = sim.configs[1].bands_l[0];
        // An 11th band, off, written back as read.
        sim.configs[1].bands_l[10] = RawBand { enabled: false, filter: 2, gain: 5, freq_hz: 9000, q: 10000 };
        sim.configs[1].bands_r[10] = sim.configs[1].bands_l[10];
        let (mut d, _) = connect(&mut sim);
        let mut eq = d.eq().unwrap();
        assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
        eq.preamp_db = -3.5;
        eq.bands[0].gain_db = -2.5;
        eq.bands[1] = EqBand::peaking(1000.0, 1.41, 3.0);
        eq.bands[2] = EqBand { freq_hz: 8000.0, q: 0.7, gain_db: 4.0, filter: FilterType::HighShelf };
        eq.bands[3] = EqBand { freq_hz: 30.0, q: 0.707, gain_db: 0.0, filter: FilterType::HighPass };
        let requests = d.set_eq(&eq).unwrap();
        // No config switch: the selected config is written.
        assert_eq!(requests.len(), 4 + 10 * peq::BANDS);
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 9C 01 01 56 31 0D 00 00 66 77 00"));
        assert_eq!(
            packets(&requests[..4]),
            [official(0x9C01, 0x0156310D), official(0x9C02, 1), official(0x9C03, 0x0156310D), official(0x9C04, 1)]
        );
        let band = |n: usize| packets(&requests[4 + 10 * n..14 + 10 * n]);
        let expect = |n: u16, values: [u32; 5]| -> Vec<Vec<u8>> {
            (0..10u16).map(|p| official(0x9000 | n << 8 | (p + 1), values[usize::from(p % 5)])).collect()
        };
        assert_eq!(band(0), expect(1, [4, 105, (-25i32) as u32, 7070, 1]));
        assert_eq!(band(1), expect(2, [1, 1000, 30, 14100, 1]));
        assert_eq!(band(2), expect(3, [5, 8000, 40, 7000, 1]));
        assert_eq!(band(3), expect(4, [3, 30, 0, 7070, 1]));
        assert_eq!(band(4), expect(5, [1, 632, 0, 7070, 0]));
        assert_eq!(band(10), expect(11, [2, 9000, 5, 10000, 0]));
        let pauses: Vec<(usize, u32)> =
            requests.iter().enumerate().filter(|(_, r)| r.settle_ms > 0).map(|(i, r)| (i, r.settle_ms)).collect();
        assert_eq!(pauses, [(23, 10), (43, 10), (63, 10), (83, 10), (103, 10), (113, 85)]);
        assert!(requests.iter().all(|r| r.reply.is_none()));
        apply(&mut d, &mut sim, requests);
        let stored = &sim.configs[1];
        assert_eq!(stored.preamp_l, 0x0156310D);
        assert_eq!(stored.bands_l[0], RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
        assert_eq!(stored.bands_r[2], RawBand { enabled: true, filter: 5, gain: 40, freq_hz: 8000, q: 7000 });
        assert_eq!(stored.name, "Bass");
        let shown = d.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db, shown.bands[0].gain_db), (Some(1), -3.5, -2.5));
    }

    /// The official editor shows a config's first bands up to its band count, at most 10. Bands after them are
    /// written back as stored, unless one is added; then the others become empty bands, as the editor pads them.
    #[test]
    fn edits_configs_of_any_band_count() {
        let mut sim = Sim::new();
        let stored = RawBand { enabled: false, filter: 1, gain: 0, freq_hz: 3000, q: 20000 };
        sim.configs[1].filter_num = 5;
        sim.configs[1].bands_l[5..].fill(stored);
        sim.configs[1].bands_r = sim.configs[1].bands_l;
        // The right channel differs after the band count: that does not count (official `tQ`).
        sim.configs[1].bands_r[8].gain = 30;
        let (mut d, ex) = connect(&mut sim);
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
        let eq = d.eq().unwrap();
        assert_eq!((eq.bands.len(), eq.bands[0].gain_db, eq.bands[6]), (10, -2.0, EMPTY));
        let requests = d.set_eq(&eq).unwrap();
        let values = |requests: &[Request], band: usize| -> [u32; 5] {
            std::array::from_fn(|p| sent(&requests[4 + 10 * band + p]).data)
        };
        assert_eq!(values(&requests, 6), [1, 3000, 0, 20000, 0]);
        apply(&mut d, &mut sim, requests);
        // Both channels alike: the right one's eighth band becomes the left one's.
        assert_eq!(sim.configs[1].bands_r[8], stored);
        assert_eq!(sim.configs[1].filter_num, 5);
        // A band added after the band count: the others there become empty.
        let mut eq = d.eq().unwrap();
        eq.bands[7] = EqBand::peaking(2000.0, 2.0, -4.0);
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(values(&requests, 6), [1, 632, 0, 7070, 0]);
        assert_eq!(values(&requests, 7), [1, 2000, (-40i32) as u32, 20000, 1]);
        assert_eq!(values(&requests, 9), [1, 632, 0, 7070, 0]);
    }

    /// A config whose 11th band is on is shown and edited like in the official editor (first 10 bands), with a
    /// warning; one with different channels within its bands only by name.
    #[test]
    fn warns_about_configs_it_cannot_show_in_full() {
        let mut sim = Sim::new();
        sim.configs[1].bands_l[10] = RawBand { enabled: true, filter: 1, gain: 20, freq_hz: 16000, q: 7070 };
        sim.configs[1].bands_r[10] = sim.configs[1].bands_l[10];
        let (mut d, ex) = connect(&mut sim);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("EQ2 uses an 11th band"))));
        let requests = d.set_eq(&d.eq().unwrap()).unwrap();
        assert_eq!(sent(&requests[4 + 100]).cmd, 0x9B01);
        assert_eq!(sent(&requests[4 + 104]).data, 1);
        let mut sim = Sim::new();
        sim.configs[1].bands_r[0].gain = 10;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert!(
            ex.updates
                .iter()
                .any(|u| matches!(u, Update::Warning(w) if w.contains("EQ2 has separate left and right channels")))
        );
        assert!(matches!(d.set_eq(&DX9_DISCRETE_EQ.default_eq()), Err(Error::InvalidEq(_))));
        d.set(SettingId::EqPreset, 0).unwrap();
        assert!(d.eq().is_some());
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let eq = d.eq().unwrap();
        let mut loud = eq.clone();
        loud.preamp_db = 1.0;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        // The DX9 Discrete's official writer stops at Q 15.
        let mut wide = eq.clone();
        wide.bands[3].q = 16.0;
        assert!(matches!(d.set_eq(&wide), Err(Error::InvalidEq(_))));
        let mut eleven = eq.clone();
        eleven.bands.push(EMPTY);
        assert!(matches!(d.set_eq(&eleven), Err(Error::InvalidEq(_))));
        let mut all_pass = eq.clone();
        all_pass.bands[3].filter = FilterType::AllPass;
        assert!(matches!(d.set_eq(&all_pass), Err(Error::InvalidEq(_))));
    }

    /// The official rename: a unique, cleaned-up name, `0x110C`, 50 ms, `0x110D` in 4 frames, 80 ms, then the
    /// configs asked for again.
    #[test]
    fn renames_a_config_as_the_official_app_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.eq_preset_name_max(), Some(14));
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("Bass"));
        let requests = d.rename_eq_preset(1, "Rock").unwrap();
        assert_eq!(
            requests.iter().map(|r| (r.packet.data().to_vec(), r.settle_ms)).collect::<Vec<_>>(),
            [
                (official(0x110C, 1), 50),
                (hex("22 33 20 04 00 11 0D 6B 63 6F 52 00 00 66 77 00"), 0),
                (hex("22 33 20 04 01 11 0D 00 00 00 00 00 00 66 77 00"), 0),
                (hex("22 33 20 04 02 11 0D 00 00 00 00 00 00 66 77 00"), 0),
                (hex("22 33 20 04 03 11 0D 00 00 00 00 00 00 66 77 00"), 80),
                (official(0x1120, 1), 0),
            ]
        );
        let ex = apply(&mut d, &mut sim, requests);
        assert!(ex.updates.contains(&Update::Eq));
        assert_eq!((sim.configs[1].name.as_str(), d.eq_preset_name(1).as_deref()), ("Rock", Some("Rock")));
        // Names as the official `eE` makes them.
        let mut renamed = |slot, name: &str| {
            let requests = d.rename_eq_preset(slot, name).unwrap();
            apply(&mut d, &mut sim, requests);
            d.eq_preset_name(slot).unwrap()
        };
        assert_eq!(renamed(0, " rock "), "rock(1)");
        assert_eq!(renamed(1, "ROCK"), "ROCK");
        assert_eq!(renamed(1, ""), "devconfig2");
        assert_eq!(renamed(1, "Ünïcode Bass Boost 2024"), "ncode Bass Boo");
        // Cut to fit "(1)" before the clash is checked again (official `nt` keeps the space it cut at).
        assert_eq!(renamed(0, "ncode bass boo"), "ncode bass (1)");
    }

    /// The official create: a copy of the selected config named devconfigN (11 bands, the preamps through the
    /// official tables), 74 frames, the configs asked for again, and the new config selected once they show it.
    #[test]
    fn creates_a_config_as_the_official_app_does() {
        let mut sim = Sim::new();
        sim.configs[1].preamp_l = 0x016A_77E5; // the formula's −3 dB, read as −3 dB and written as the table's
        sim.configs[1].preamp_r = 0x016A_77E5;
        sim.configs[1].filter_num = 7;
        let (mut d, _) = connect(&mut sim);
        assert!(d.creates_eq_presets());
        assert_eq!(d.create_eq_preset_unavailable(), None);
        let requests = d.create_eq_preset().unwrap();
        assert_eq!(requests.len(), 75);
        // "devc", "onfi", "g3\0\0" with band count 11, then the left switch and preamp.
        assert_eq!(requests[0].packet.data(), hex("22 33 20 4A 00 11 0B 63 76 65 64 00 00 66 77 00"));
        assert_eq!(requests[2].packet.data(), hex("22 33 20 4A 02 11 0B 00 00 33 67 00 00 66 77 00"));
        assert_eq!(requests[3].packet.data(), hex("22 33 20 4A 03 11 0B 0B 00 00 00 00 00 66 77 00"));
        assert_eq!(requests[5].packet.data(), hex("22 33 20 4A 05 11 0B 01 6A 77 C4 00 00 66 77 00"));
        assert_eq!(requests[74].packet.data(), official(0x1120, 1));
        let settles: Vec<(usize, u32)> =
            requests.iter().enumerate().filter(|(_, r)| r.settle_ms > 0).map(|(i, r)| (i, r.settle_ms)).collect();
        assert_eq!(settles, [(9, 20), (19, 20), (29, 20), (39, 20), (49, 20), (59, 20), (69, 20), (73, 120)]);
        assert!(requests.iter().all(|r| r.reply.is_none()));
        let ex = apply(&mut d, &mut sim, requests);
        assert_eq!(ex.sent.last().map(|r| (r.packet.data().to_vec(), r.settle_ms)), Some((official(0x110E, 2), 120)));
        assert_eq!(sim.configs[2].name, "devconfig3");
        assert_eq!((sim.configs[2].filter_num, sim.configs[2].bands_l), (11, sim.configs[1].bands_l));
        assert_eq!((d.eq_preset_name(2).as_deref(), d.value(SettingId::EqPreset)), (Some("devconfig3"), Some(2)));
        // With ten, nothing is created.
        sim.configs.extend((3..10).map(|n| config(&format!("c{n}"), 0)));
        apply(&mut d, &mut sim, vec![write(cmd::AGREEMENT_CONFIG, 1, 0)]);
        assert_eq!(d.create_eq_preset_unavailable(), Some("the DX9 Discrete keeps up to 10 PEQ configs"));
        assert!(matches!(d.create_eq_preset(), Err(Error::NotAllowed { .. })));
    }

    /// When the configs read back do not show the new config, the official app selects nothing.
    #[test]
    fn selects_nothing_when_the_new_config_does_not_show() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.create_eq_preset().unwrap();
        let ex = run(d.as_mut(), requests, |data| {
            if hid::parse(data).unwrap().cmd == cmd::DOWNLOAD_SINGLE_CONFIG { Vec::new() } else { sim.answer(data) }
        });
        assert_eq!(ex.commands().last(), Some(&0x1120));
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("devconfig3"))));
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
    }

    /// The official DX9 Discrete upload collector: strict order, or nothing; and its checks before taking one.
    #[test]
    fn takes_uploads_as_the_official_collector_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        // Out of order: dropped whole.
        sim.configs[0].name = "Changed".into();
        let mut frames = sim.upload();
        frames.swap(10, 11);
        for frame in &frames {
            d.handle_input(0, frame);
        }
        assert_eq!(d.eq_preset_name(0).as_deref(), Some("devconfig1"));
        // Fewer configs than before: not taken.
        sim.configs.pop();
        for frame in sim.upload() {
            d.handle_input(0, &frame);
        }
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("Bass"));
        // The first name three times: an upload that started over within itself.
        sim.configs = vec![config("A", 0), config("a", 0), config("A ", 0)];
        for frame in sim.upload() {
            d.handle_input(0, &frame);
        }
        assert_eq!(d.eq_preset_name(2), None);
        // A good one.
        sim.configs = vec![config("A", 0), config("B", 0), config("A", 0)];
        for frame in sim.upload() {
            d.handle_input(0, &frame);
        }
        assert_eq!(d.eq_preset_name(2).as_deref(), Some("A"));
    }

    /// The config in use is the settings block's, not the upload header's second word.
    #[test]
    fn takes_the_config_in_use_from_the_settings_block() {
        let mut sim = Sim::new();
        sim.words[55] = 0;
        let (d, _) = connect(&mut sim);
        assert_eq!(d.eq().unwrap().preset, Some(0));
    }

    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let mut d = DX9_DISCRETE.open();
        assert_eq!(d.set(SettingId::Gain, 1), Err(Error::NotReady(SettingId::Gain)));
        assert_eq!(d.set_eq(&DX9_DISCRETE_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.create_eq_preset(), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.eq(), None);
        assert!(d.take_requests().is_empty());
    }

    #[test]
    fn versions_are_hex_digits_read_as_decimal() {
        assert_eq!(decimal_version(0x46).as_deref(), Some("0.46"));
        assert_eq!(decimal_version(0x102).as_deref(), Some("1.02"));
        assert_eq!(decimal_version(0x1234).as_deref(), Some("12.34"));
        assert_eq!(decimal_version(0x4A), None);
        assert_eq!(decimal_version(0), None);
    }

    /// The official parser's preamp reading and writing, which a created config goes through.
    #[test]
    fn reads_and_writes_preamps_as_the_official_tables_do() {
        assert_eq!(official_preamp_tenths(0x016A_77E5), -30);
        assert_eq!(official_preamp_tenths(0x016A_77C4), -30);
        assert_eq!(official_preamp_tenths(0x0126_9FF0), -48);
        assert_eq!(official_preamp_tenths(0x04DA_6CA0), 77);
        assert_eq!(official_preamp_tenths(0x01FF_FFFF), 0);
        assert_eq!(official_preamp_tenths(0x0080_0000), 0);
        assert_eq!(official_preamp_value(-49), 0x0126_9FF0);
        assert_eq!(official_preamp_value(78), 0x04DA_6CA0);
        assert_eq!(official_preamp_value(-200), 0x0082_1900);
    }

    /// The sections hold every setting but the PEQ switch and config (in the EQ panel), once each, in the official
    /// screen's order.
    #[test]
    fn groups_the_settings_as_the_official_screen() {
        let d = DX9_DISCRETE.open();
        let listed: Vec<SettingId> = d
            .sections()
            .iter()
            .flat_map(|s| s.items.iter())
            .filter_map(|i| match i {
                SectionItem::Setting(id) => Some(*id),
                SectionItem::Action(_) => None,
            })
            .collect();
        let expected: Vec<SettingId> = DX9_DISCRETE
            .settings
            .iter()
            .map(|s| s.id)
            .filter(|id| !matches!(id, SettingId::EqEnabled | SettingId::EqPreset))
            .collect();
        assert_eq!(listed, expected);
        assert_eq!(
            d.sections().iter().map(|s| s.key).collect::<Vec<_>>(),
            ["volume", "scenes", "input_settings", "output_settings", "display_settings", "advanced_settings"]
        );
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut sim = Sim::new();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in DX9_DISCRETE.settings {
            let values: Vec<i32> = match spec.kind {
                SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
                SettingKind::Mask { bits, .. } => (1..1 << bits.len()).step_by(37).collect(),
                SettingKind::Status(_) => vec![0, 48_000],
                SettingKind::Toggle => vec![0, 1],
                SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).collect(),
            };
            if spec.id == SettingId::Power {
                continue;
            }
            for v in values {
                if let Ok(r) = d.set(spec.id, v) {
                    ex.sent.extend(apply(&mut d, &mut sim, r).sent);
                }
            }
        }
        for id in [ActionId::SceneRecall, ActionId::SceneSave] {
            for v in 0..3 {
                if let Ok(r) = d.act(id, v) {
                    ex.sent.extend(apply(&mut d, &mut sim, r).sent);
                }
            }
            for frame in device_words(CMD_GET_SETTINGS, &sim.words, 0) {
                d.handle_input(0, &frame);
            }
        }
        let r = d.set(SettingId::EqPreset, 0).unwrap();
        ex.sent.extend(apply(&mut d, &mut sim, r).sent);
        let eq = d.eq().unwrap();
        ex.sent.extend(d.set_eq(&eq).unwrap());
        ex.sent.extend(d.rename_eq_preset(0, "x").unwrap());
        ex.sent.extend(d.create_eq_preset().unwrap());
        ex.sent.extend(d.keepalive().unwrap().requests);
        ex.sent.extend(d.set(SettingId::Power, 0).unwrap());
        // Firmware update, factory reset, Bluetooth pairing, PEQ preview, config delete, L/R mask, the commands the
        // DX9 Discrete's screen never sends, the USB serial read, other models' paths.
        let forbidden = [
            0x712E, 0x710B, 0x7139, 0x7138, 0x7137, 0x110A, 0x1112, 0x7110, 0x7125, 0x7126, 0x710D, 0x713C, 0x713D,
            0x713E, 0x7140, 0x7141, 0x7133, 0x9E01,
        ];
        for r in &ex.sent {
            let f = sent(r);
            assert!(!forbidden.contains(&f.cmd), "sent {:04X}", f.cmd);
            assert!(
                f.protocol_type == hid::READ_NACK || f.protocol_type == hid::WRITE_NACK,
                "{:02X?}",
                r.packet.data()
            );
            // Reads only, never written: the upload and the config in use.
            assert!(!(matches!(f.cmd, cmd::UPLOAD | cmd::MCU_EQ_CURRENT_CONFIG) && f.protocol_type == hid::WRITE_NACK));
        }
    }

    /// A simulated DX9 Discrete that, after `0x1101`, first sends its state for about 4.6 s and answers what it
    /// got meanwhile only afterwards, in order: what a real DX1 II does (docs/protocols/topping/dx1-ii.md).
    /// **Assumption:** whether the DX9 Discrete does the same is unknown; its dump here is every setting as its own
    /// report, then all-zero filler, 286 frames in all, as the DX1 II's.
    struct DumpSim {
        sim: Sim,
        /// Drops the reads that come while it dumps.
        drops_reads: bool,
        /// Requests received so far, and how many of them come while it dumps.
        received: usize,
    }

    impl DumpSim {
        fn dump(&self) -> Vec<Vec<u8>> {
            let mut out: Vec<Vec<u8>> =
                FIELDS.iter().map(|f| device_frame(f.cmd, 1, 0, self.sim.words[f.word])).collect();
            out.push(device_frame(CMD_VOLUME, 1, 0, self.sim.words[W_VOLUME]));
            out.resize(286, vec![0; 16]);
            out
        }
    }

    impl Device for DumpSim {
        fn receive(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            self.received += 1;
            let f = hid::parse(report).unwrap();
            if f.cmd == cmd::CONNECT_STATE {
                return self.dump();
            }
            // The rest of the connect comes within the dump (five requests in 0.3 s).
            if self.drops_reads && self.received <= 5 && f.protocol_type == hid::READ_NACK {
                return Vec::new();
            }
            self.sim.answer(report)
        }
    }

    fn dump_wire(drops_reads: bool) -> Wire<DumpSim> {
        Wire::new(DX9_DISCRETE.open(), DumpSim { sim: Sim::new(), drops_reads, received: 0 })
    }

    /// Against a device that sends its state before it answers (simulated, see [`DumpSim`]): the whole connect
    /// goes out at once without waiting, nothing counts as unanswered, and the values come from the dump and the
    /// answers that follow it.
    #[test]
    fn connects_to_a_device_that_sends_its_state_first() {
        let mut wire = dump_wire(false);
        assert_eq!(wire.init(), 0);
        assert!(wire.sent.iter().all(|(at, r)| *at < 300 && r.reply.is_none()));
        // The configs had not started coming: asked for again, as the official app does.
        let commands = |wire: &Wire<DumpSim>| wire.frames().iter().map(|f| f.cmd).collect::<Vec<_>>();
        assert_eq!(commands(&wire), [0x1101, 0x1120, 0x710C, 0x710F, 0x1120]);
        assert_eq!(wire.driver.unavailable(SettingId::Gain), Some(CHECKING));
        wire.heartbeats(3);
        assert!(wire.quiet());
        assert_eq!(wire.unanswered, 0);
        // The block came before the second heartbeat: no read went out again.
        assert_eq!(commands(&wire), [0x1101, 0x1120, 0x710C, 0x710F, 0x1120, 0x7134, 0x7134, 0x7134]);
        let d = &wire.driver;
        assert_eq!(
            (d.value(SettingId::Gain), d.value(SettingId::Volume), d.value(SettingId::SampleRate)),
            (Some(1), Some(-300), Some(48_000))
        );
        assert_eq!(d.eq().map(|eq| eq.preset), Some(Some(1)));
        assert!(!wire.updates.iter().any(|u| matches!(u, Update::Warning(_))));
        let requests = wire.driver.set(SettingId::Gain, 0).unwrap();
        assert_eq!(wire.run(requests), 0);
        assert_eq!(wire.device.sim.words[13], 0);
    }

    /// A device that drops the reads it gets while it dumps: the official app's repeated settings read brings the
    /// block, two heartbeats later.
    #[test]
    fn reads_again_when_a_device_dropped_the_read_while_it_sent_its_state() {
        let mut wire = dump_wire(true);
        assert_eq!(wire.init(), 0);
        wire.heartbeats(1);
        assert_eq!(wire.driver.value(SettingId::Gain), Some(1), "from the dump's reports");
        assert_eq!(wire.driver.unavailable(SettingId::Gain), Some(CHECKING));
        wire.heartbeats(1);
        wire.wait(2000);
        assert_eq!(wire.unanswered, 0);
        let commands: Vec<u16> = wire.frames().iter().map(|f| f.cmd).collect();
        assert_eq!(commands, [0x1101, 0x1120, 0x710C, 0x710F, 0x1120, 0x7134, 0x7134, 0x710C]);
        assert_eq!(wire.driver.unavailable(SettingId::Gain), None);
    }
}
