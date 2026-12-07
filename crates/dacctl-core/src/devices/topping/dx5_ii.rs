//! TOPPING DX5 II.
//!
//! Spec: `docs/protocols/topping/dx5-ii.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`]. Line
//! numbers in comments are those of the official app's chunks as `topping-base/pretty` formats them (build
//! `azkria2TtBhpB5E-6bgIZ`), as the model doc cites them.
//!
//! Connecting follows the official app's DX5 II session (`3er7:6443–6481`): announce the PC session (`0x1101` =
//! 2), read the firmware version at 700, 1600 and 2400 ms, and from 3 s on every 5 s until it comes. Every frame
//! goes out without waiting for an answer, as the official app sends them, and every value is taken from
//! whatever frame brings it: a device that sends its whole state on connect and answers reads only afterwards
//! (a real DX1 II does, 4.6 s) stalls nothing. As in the official app, nothing but the version counts until the
//! version is known to be one it controls (V2.37 on); the version starts the session once per connect: the
//! heartbeat (`0x7134` = 1, every 5 s, [`Driver::keepalive`]), the settings block, the sample rate, the PEQ
//! preview state, and, with the device on, the PEQ configs unless the device sends them by itself within 1.2 s.
//! The connect's order is fixed when connecting ([`hid::Sequence`] hands it out); frames the device sends add only
//! what the official app adds for them (the reads after waking, after a scene recall and after a volume memory
//! change, the sample rate after an input change).
//!
//! Everything the official DX5 II home screen offers (module 33235 `dx5ii`, `2xrl:28328`): power (standby),
//! volume, mute, sample rate, crossfeed, headphone gain, input, output, scenes C1–C2, and the four settings tabs
//! (input, output, display, advanced) with the V2.40 and V2.43 settings when the device has them; the PEQ switch,
//! choosing a config, writing its bands and preamp (both channels alike, the five filter types), renaming and
//! creating configs; `0x1111` when closing. Left out: factory reset, firmware update, the cloud preview, the
//! PEQ rewrite right after connecting (user decision), the official app's live VU and FFT display.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{
    ActionId, ActionSpec, AfterAction, Choice, Confirm, DeviceModel, Reconnect, Section, SectionItem, SettingId,
    SettingKind, SettingSpec, Status, Unit,
};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Sequence, cmd, send, send_crc};
use super::peq::{self, ConfigUpload, PeqConfig};

const LAYOUT: Layout = Layout::Shifted;

// DX5 II commands (official constant table, module 20323, `1h15:1749–1814`). The 0x71xx numbers are this
// model's own. Not here, never sent: 0x710B factory reset, 0x7110 disable controller, 0x7125/0x7126 remote key
// execution, 0x7127 device name, 0x712E firmware update, 0x7133 USB serial.
/// Power: 1 on, 0 standby. Written with a CRC and frame number 0 (`setDx5iiPower`, `3er7:9985–10031`).
const CMD_POWER: u16 = 0x7101;
const CMD_VOLUME: u16 = 0x7102;
const CMD_MUTE: u16 = 0x7103;
const CMD_INPUT: u16 = 0x7104;
const CMD_OUTPUT: u16 = 0x7105;
const CMD_BLUETOOTH: u16 = 0x7106;
const CMD_APTX: u16 = 0x7107;
const CMD_REMOTE: u16 = 0x7108;
const CMD_UAC: u16 = 0x7109;
const CMD_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as at least 45 frames (52 from V2.40).
const CMD_GET_SETTINGS: u16 = 0x710C;
const CMD_PCM_FILTER: u16 = 0x710D;
const CMD_LINE_MODE: u16 = 0x710E;
/// The sample rate; the official app sends this read as a write frame of value 0.
const CMD_GET_SAMPLING: u16 = 0x710F;
const CMD_CALL_C1: u16 = 0x7111;
const CMD_CALL_C2: u16 = 0x7112;
const CMD_HOME: u16 = 0x7113;
const CMD_THEME: u16 = 0x7114;
const CMD_POWER_TRIGGER: u16 = 0x7115;
const CMD_BALANCE: u16 = 0x7116;
const CMD_GAIN: u16 = 0x7117;
const CMD_KNOB: u16 = 0x7118;
const CMD_LANGUAGE: u16 = 0x7119;
const CMD_INPUT_MODE: u16 = 0x711A;
const CMD_INPUT_OPTIONS: u16 = 0x711B;
const CMD_OUTPUT_OPTIONS: u16 = 0x711C;
const CMD_POLARITY: u16 = 0x711D;
const CMD_VOLUME_STEP: u16 = 0x711E;
const CMD_VU_LEVEL: u16 = 0x711F;
const CMD_VU_MODE: u16 = 0x7120;
const CMD_VOLUME_MEMORY: u16 = 0x7121;
const CMD_PEQ_MEMORY: u16 = 0x7122;
const CMD_REMOTE_A: u16 = 0x7123;
const CMD_REMOTE_B: u16 = 0x7124;
const CMD_SPDIF: u16 = 0x7128;
const CMD_XFEED_MEMORY: u16 = 0x7129;
const CMD_DC_DETECT: u16 = 0x712A;
/// Crossfeed kind: 0 convolution, 1 simple, 2 off.
const CMD_XFEED_TYPE: u16 = 0x712B;
/// Convolution room: 0 C1, 1 C2.
const CMD_XFEED_CONV: u16 = 0x712C;
/// Simple crossfeed: 0–3 S1–S4.
const CMD_XFEED_SIMPLE: u16 = 0x712D;
const CMD_PEQ_STATE: u16 = 0x7132;
const CMD_HEARTBEAT: u16 = 0x7134;
const CMD_SAVE_C1: u16 = 0x7135;
const CMD_SAVE_C2: u16 = 0x7136;
/// The official app's PEQ preview from its cloud library, three frames. Read on connect, never written.
const CMD_PEQ_PREVIEW_STATE: u16 = 0x7137;
/// Reported by the device only: 1 while a Bluetooth source is connected (V2.40).
const CMD_BT_STATE: u16 = 0x7138;
const CMD_BT_CLEAR: u16 = 0x7139;
const CMD_SCREEN_TIMEOUT: u16 = 0x713A;
const CMD_SCREEN_OFF_DISPLAY: u16 = 0x713B;
const CMD_TRIGGER_OUT: u16 = 0x713C;
const CMD_KNOB_DOUBLE: u16 = 0x713D;
// V2.43: reported by the device only, never read; `0x7141` tells the official app the firmware has them.
const CMD_REMOTE_MUTE: u16 = 0x713E;
const CMD_PEQ_OPTIONS: u16 = 0x713F;
const CMD_PCM_OPTIONS: u16 = 0x7140;
const CMD_XFEED_OPTIONS: u16 = 0x7141;

/// The official app controls nothing below this firmware (`35691` `q`, `2zmg:1738–1747`; its download page asks
/// for V2.39).
const MIN_FIRMWARE: (u8, u8) = (2, 37);
/// The firmware of the V2.40 settings (`35691` `y`).
const V240: (u8, u8) = (2, 40);
/// The settings block has at least this many words (official collector `i8`, `3er7:5843`); from V2.40 on, 52.
const SETTINGS_WORDS: usize = 45;
const SETTINGS_WORDS_V240: usize = 52;
// Settings block words that are not one setting's own (official parser `ac`, `3er7:6066–6146`).
const W_POWERED: usize = 0;
/// Words 1–8: the device's name, 32 bytes.
const W_NAME: usize = 1;
const W_VOLUME: usize = 9;
const W_INPUT: usize = 11;
const W_SAMPLE_RATE: usize = 27;
const W_VOLUME_STEP: usize = 32;
const W_XFEED_TYPE: usize = 42;
/// A bit mask in the block (1 C1, 2 C2), unlike the report's index (`3er7:5800–5808`).
const W_XFEED_CONV_MASK: usize = 43;
/// A bit mask in the block (1, 2, 4, 8 = S1–S4).
const W_XFEED_SIMPLE_MASK: usize = 44;

/// The official heartbeat period, and the version reads' after 3 s (`99532` `dx5ii`, `1h15:626–667`; `t9`).
const HEARTBEAT_MS: u32 = 5000;
/// The official bootstrap reads the version at 700, 1600 and 2400 ms, then checks at 3 s (`t9`, `3er7:4885`):
/// what follows the announcement and each of the three reads.
const CONNECT_SETTLE_MS: u32 = 700;
const VERSION_SETTLES: [u32; 3] = [900, 800, 600];
/// The settings reads' waits (27215 `f`, `1h15:462–470`): 80 ms after a repeated announcement, 30 after the
/// block read, 20 after the sample rate read.
const ANNOUNCE_MS: u32 = 80;
const AFTER_BLOCK_READ_MS: u32 = 30;
const AFTER_SAMPLING_READ_MS: u32 = 20;
/// How long the official app waits for the PEQ configs to arrive by themselves before asking (passive refresh).
const PASSIVE_UPLOAD_MS: u32 = 1200;
/// The official app reads the settings again 700, 1800 and 3600 ms after a wake's reads (`t7`, `nS`).
const WAKE_RESYNC_MS: [u32; 3] = [700, 1800, 3600];
/// The official volume writer sends at most every 120 ms, the last value only (`nX`, `1h15:625` `Z`).
const VOLUME_MS: u32 = 120;
/// The official app reads the sample rate 400 ms after an input change (`nh`, `3er7:4922–4933`).
const SAMPLING_AFTER_INPUT_MS: u32 = 400;
/// dacctl's wait after a scene recall, so that the device's report of it (which makes the official app read the
/// settings again) is in before the runner asks for what to send next.
const SCENE_RECALL_MS: u32 = 100;
/// dacctl's wait after the 5 s version read, so that the answer (which starts the official session) is in before the
/// runner asks for what to send next; else the settings reads would wait for the next heartbeat.
const VERSION_ANSWER_MS: u32 = 100;
/// After a PEQ save: 30 ms, the official `0x1112` write (not sent by dacctl), 35 ms (`3er7:12367–12371`).
const AFTER_SAVE_MS: u32 = 30 + 35;
/// A UAC switch may make the device enumerate again. The official app has no reconnect handling for the DX5 II;
/// these are its E50 II UAC switch's 45 s (`2zmg:885–889`) with the 5 s its scene changes watch for the drop.
const UAC_RECONNECT: Reconnect = Reconnect { watch_ms: 5_000, timeout_ms: 45_000 };
/// The configs a DX5 II keeps (official limit).
const MAX_CONFIGS: usize = 10;
/// The longest config name the official app writes (module 41719 `l`).
const NAME_MAX: usize = 14;
/// A new config goes out as 74 words (`3er7:9474`, `PID 8750`).
const CREATE_WORDS: usize = 74;

/// Values the official app reads by these tables (module 60539, `3er7:15040–15340`).
const OUTPUT_LINE: [u32; 3] = [2, 5, 6];

/// How a setting's word or report reads (official parser and dispatcher, `3er7:7047–7330`, `5673–5842`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// The value as it is, when it is one of the setting's choices (the official tables drop the others).
    Raw,
    /// 1 for a value of 1, 0 for anything else.
    IsOne,
    /// Signed tenths of a dB, clamped to ±95 and rounded to steps of 5 (`i1`).
    Balance,
    /// A bit mask: the bits the official app keeps, and the bits it keeps on its own ("OFF" of the PEQ and
    /// crossfeed cycle ranges), which dacctl's value leaves out.
    Mask { keep: u32, fixed: u32 },
}

/// Which firmware has a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Since {
    Any,
    V240,
    V243,
}

/// A setting written with its own command and read from one word of the settings block or from the device's
/// reports of that command.
struct Field {
    id: SettingId,
    cmd: u16,
    word: Option<usize>,
    read: Read,
    since: Since,
}

const fn field(id: SettingId, cmd: u16, word: usize, read: Read) -> Field {
    Field { id, cmd, word: Some(word), read, since: Since::Any }
}

/// The settings with a command and a word of their own (official parser `ac` and setters, `3er7:10079–10630`).
const FIELDS: &[Field] = &[
    field(SettingId::Mute, CMD_MUTE, 10, Read::IsOne),
    field(SettingId::Input, CMD_INPUT, W_INPUT, Read::Raw),
    field(SettingId::Output, CMD_OUTPUT, 12, Read::Raw),
    field(SettingId::Gain, CMD_GAIN, 13, Read::IsOne),
    field(SettingId::HomeScreen, CMD_HOME, 14, Read::Raw),
    field(SettingId::ThemeColor, CMD_THEME, 15, Read::Raw),
    field(SettingId::PowerTrigger, CMD_POWER_TRIGGER, 16, Read::Raw),
    field(SettingId::Balance, CMD_BALANCE, 17, Read::Balance),
    field(SettingId::DigitalFilter, CMD_PCM_FILTER, 18, Read::Raw),
    field(SettingId::LineOutMode, CMD_LINE_MODE, 19, Read::Raw),
    field(SettingId::BluetoothMode, CMD_BLUETOOTH, 20, Read::Raw),
    field(SettingId::BluetoothAptx, CMD_APTX, 21, Read::IsOne),
    field(SettingId::RemoteControl, CMD_REMOTE, 22, Read::IsOne),
    field(SettingId::KnobFunction, CMD_KNOB, 23, Read::Raw),
    field(SettingId::UacMode, CMD_UAC, 24, Read::Raw),
    field(SettingId::ScreenBrightness, CMD_BRIGHTNESS, 25, Read::Raw),
    field(SettingId::DeviceLanguage, CMD_LANGUAGE, 26, Read::Raw),
    field(SettingId::InputSwitchMode, CMD_INPUT_MODE, 28, Read::Raw),
    field(SettingId::SpdifMode, CMD_SPDIF, 29, Read::Raw),
    field(SettingId::InputOptions, CMD_INPUT_OPTIONS, 30, Read::Mask { keep: 0x0F, fixed: 0 }),
    field(SettingId::OutputOptions, CMD_OUTPUT_OPTIONS, 31, Read::Mask { keep: 0x7F, fixed: 0 }),
    field(SettingId::VolumeStep, CMD_VOLUME_STEP, W_VOLUME_STEP, Read::Raw),
    field(SettingId::Polarity, CMD_POLARITY, 33, Read::Raw),
    field(SettingId::VolumeMemory, CMD_VOLUME_MEMORY, 34, Read::Raw),
    field(SettingId::EqMemory, CMD_PEQ_MEMORY, 35, Read::Raw),
    field(SettingId::CrossfeedMemory, CMD_XFEED_MEMORY, 36, Read::Raw),
    field(SettingId::DcDetectSensitivity, CMD_DC_DETECT, 37, Read::IsOne),
    field(SettingId::VuMeterReference, CMD_VU_LEVEL, 38, Read::Raw),
    field(SettingId::LevelMeter, CMD_VU_MODE, 39, Read::Raw),
    field(SettingId::RemoteButtonA, CMD_REMOTE_A, 40, Read::Raw),
    field(SettingId::RemoteButtonB, CMD_REMOTE_B, 41, Read::Raw),
    // V2.40: only in a block of 52 words.
    Field { since: Since::V240, ..field(SettingId::ScreenTimeout, CMD_SCREEN_TIMEOUT, 48, Read::Raw) },
    Field { since: Since::V240, ..field(SettingId::ScreenOffDisplay, CMD_SCREEN_OFF_DISPLAY, 49, Read::Raw) },
    Field { since: Since::V240, ..field(SettingId::TriggerOutput, CMD_TRIGGER_OUT, 50, Read::Raw) },
    Field { since: Since::V240, ..field(SettingId::KnobDoubleFunction, CMD_KNOB_DOUBLE, 51, Read::Raw) },
    // V2.43: not in the block, never read; only the device's reports bring them.
    Field { id: SettingId::RemoteMuteMode, cmd: CMD_REMOTE_MUTE, word: None, read: Read::Raw, since: Since::V243 },
    Field {
        id: SettingId::PeqOptions,
        cmd: CMD_PEQ_OPTIONS,
        word: None,
        read: Read::Mask { keep: 0x7FF, fixed: 1 },
        since: Since::V243,
    },
    Field {
        id: SettingId::PcmFilterOptions,
        cmd: CMD_PCM_OPTIONS,
        word: None,
        read: Read::Mask { keep: 0xFF, fixed: 0 },
        since: Since::V243,
    },
    Field {
        id: SettingId::CrossfeedOptions,
        cmd: CMD_XFEED_OPTIONS,
        word: None,
        read: Read::Mask { keep: 0x7F, fixed: 1 },
        since: Since::V243,
    },
];

fn field_of(id: SettingId) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.id == id)
}

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

// The official app's choices and English labels (module 33235 option tables, `2xrl:8760–9105`; its English
// catalog).
const INPUTS: &[Choice] =
    &[choice(0, "usb", "USB"), choice(1, "optical", "OPT"), choice(2, "coaxial", "COAX"), choice(3, "bluetooth", "BT")];
const INPUT_BITS: &[Choice] =
    &[choice(1, "usb", "USB"), choice(2, "optical", "OPT"), choice(4, "coaxial", "COAX"), choice(8, "bluetooth", "BT")];

/// In the official order (ALL, then the headphone outputs, then the line outputs); the value is the device's.
const OUTPUTS: &[Choice] = &[
    choice(0, "all", "ALL"),
    choice(1, "hp_all", "HP ALL"),
    choice(3, "hp_se", "HP SE"),
    choice(4, "hp_bal", "HP BAL"),
    choice(2, "line_all", "LINE ALL"),
    choice(5, "line_se", "LINE SE"),
    choice(6, "line_bal", "LINE BAL"),
];
/// Output options: bit n is output value n (`iT`).
const OUTPUT_BITS: &[Choice] = &[
    choice(1, "all", "ALL"),
    choice(1 << 1, "hp_all", "HP ALL"),
    choice(1 << 3, "hp_se", "HP SE"),
    choice(1 << 4, "hp_bal", "HP BAL"),
    choice(1 << 2, "line_all", "LINE ALL"),
    choice(1 << 5, "line_se", "LINE SE"),
    choice(1 << 6, "line_bal", "LINE BAL"),
];

const PCM_FILTERS: &[Choice] = &[
    choice(0, "f1", "F-1 · Minimum Phase"),
    choice(1, "f2", "F-2 · Linear Phase Fast Roll-off Apodizing"),
    choice(2, "f3", "F-3 · Linear Phase Fast Roll-off"),
    choice(3, "f4", "F-4 · Linear Phase Fast Roll-off Low Ripple"),
    choice(4, "f5", "F-5 · Linear Phase Slow Roll-off"),
    choice(5, "f6", "F-6 · Minimum Phase Fast Roll-off"),
    choice(6, "f7", "F-7 · Minimum Phase Slow Roll-off"),
    choice(7, "f8", "F-8 · Minimum Phase Slow Roll-off Low Dispersion"),
];
const PCM_FILTER_BITS: &[Choice] = &[
    choice(1, "f1", "F-1"),
    choice(1 << 1, "f2", "F-2"),
    choice(1 << 2, "f3", "F-3"),
    choice(1 << 3, "f4", "F-4"),
    choice(1 << 4, "f5", "F-5"),
    choice(1 << 5, "f6", "F-6"),
    choice(1 << 6, "f7", "F-7"),
    choice(1 << 7, "f8", "F-8"),
];

/// OFF and C1–S4 (`W6`, labels `homeDx5iiFeedback*Label`).
const CROSSFEEDS: &[Choice] = &[
    choice(0, "off", "OFF: Off"),
    choice(1, "c1", "C1: Small Room"),
    choice(2, "c2", "C2: Studio Room"),
    choice(3, "s1", "S1: Improved"),
    choice(4, "s2", "S2: bs2b-Default"),
    choice(5, "s3", "S3: bs2b-ChuMoy"),
    choice(6, "s4", "S4: bs2b-JanMeier"),
];
/// The crossfeed cycle range's choices: bit n is crossfeed n; bit 0 (OFF) the firmware keeps on its own.
const CROSSFEED_BITS: &[Choice] = &[
    choice(1 << 1, "c1", "C1: Small Room"),
    choice(1 << 2, "c2", "C2: Studio Room"),
    choice(1 << 3, "s1", "S1: Improved"),
    choice(1 << 4, "s2", "S2: bs2b-Default"),
    choice(1 << 5, "s3", "S3: bs2b-ChuMoy"),
    choice(1 << 6, "s4", "S4: bs2b-JanMeier"),
];

const GAINS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];
const SWITCH_MODES: &[Choice] = &[choice(0, "auto", "Auto Detect"), choice(1, "manual", "Manual")];
const UAC_MODES: &[Choice] = &[choice(0, "uac1", "1.0"), choice(1, "uac2", "2.0")];
const BLUETOOTH_MODES: &[Choice] =
    &[choice(0, "off", "Off"), choice(1, "on", "On"), choice(2, "input_only", "On for Bluetooth Input Only")];
const BLUETOOTH_STATES: &[Choice] = &[choice(0, "disconnected", "Disconnected"), choice(1, "connected", "Connected")];
const SPDIF_MODES: &[Choice] = &[choice(0, "mode_1", "1"), choice(1, "mode_2", "2")];
const VOLUME_STEPS: &[Choice] = &[choice(0, "half_db", "0.5dB"), choice(1, "one_db", "1dB")];
const POLARITIES: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "inverted", "Inverted")];
const LINE_MODES: &[Choice] = &[choice(0, "preamp", "Preamp"), choice(1, "dac", "DAC")];
const LANGUAGES: &[Choice] = &[
    choice(0, "english", "English"),
    choice(1, "simplified_chinese", "Simplified Chinese"),
    choice(2, "japanese", "Japanese"),
    choice(3, "traditional_chinese", "Traditional Chinese"),
];
const THEMES: &[Choice] = &[
    choice(0, "aurora", "Aurora"),
    choice(1, "orange", "Orange"),
    choice(2, "peru", "Peru"),
    choice(3, "pea_green", "Pea Green"),
    choice(4, "dark_khaki", "Dark Khaki"),
    choice(5, "rosy_brown", "Rosy Brown"),
    choice(6, "blue", "Blue"),
    choice(7, "purple_magic", "Purple Magic"),
    choice(8, "white", "White"),
];
const HOME_SCREENS: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "vu", "VU"), choice(2, "fft", "FFT")];
const BRIGHTNESS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];
/// Seconds, as the device stores them; in the official app's order.
const SCREEN_TIMEOUTS: &[Choice] = &[
    choice(10, "10s", "10 seconds"),
    choice(30, "30s", "30 seconds"),
    choice(60, "60s", "60 seconds"),
    choice(0, "never", "Never"),
];
const SCREEN_OFF_DISPLAYS: &[Choice] =
    &[choice(0, "input_only", "Show Input Only"), choice(1, "all_black", "Fully Off")];
const VU_LEVELS: &[Choice] = &[choice(0, "plus_4_dbu", "+4dBu"), choice(1, "plus_10_dbu", "+10dBu")];
const VU_BARS: &[Choice] = &[
    choice(0, "all_on", "All On"),
    choice(1, "normal", "Normal Page"),
    choice(2, "fft", "FFT Page"),
    choice(3, "all_off", "All Off"),
];
const POWER_TRIGGERS: &[Choice] =
    &[choice(0, "signal", "Signal"), choice(1, "trigger_12v", "12V"), choice(2, "off", "Off")];
const TRIGGER_OUTPUTS: &[Choice] =
    &[choice(0, "follow_power", "Power Sync"), choice(1, "follow_lineout", "Lineout Sync")];
const MEMORIES: &[Choice] = &[
    choice(0, "follow_input", "Follow Input"),
    choice(1, "follow_output", "Follow Output"),
    choice(2, "disabled", "Disabled"),
];
/// What the knob presses and the remote's A and B buttons do (`P5`/`MI`). Firmware with the V2.43 settings
/// offers 0–9, 11 and 13–15 (`i4`), the others 0–12 (`i3`, `2xrl:9018–9103`).
const KEY_FUNCTIONS: &[Choice] = &[
    choice(0, "input_select", "Input Select"),
    choice(1, "output_select", "Output Select"),
    choice(2, "home_select", "Home Select"),
    choice(3, "brightness", "Brightness"),
    choice(4, "screen_off", "Dim Screen"),
    choice(5, "mute", "Mute"),
    choice(6, "peq_select", "PEQ"),
    choice(7, "power_trigger", "On/Off Trigger"),
    choice(8, "pcm_filter", "PCM Filter"),
    choice(9, "headphone_gain", "Headphone Gain"),
    choice(10, "peq_toggle", "PEQ On/Off"),
    choice(11, "crossfeed_type", "Crossfeed"),
    choice(12, "crossfeed_config", "Crossfeed Cfg"),
    choice(13, "play_pause", "Play/Pause"),
    choice(14, "previous_track", "Previous"),
    choice(15, "next_track", "Next"),
];
const KEYS_BEFORE_V243: [i32; 3] = [13, 14, 15];
const KEYS_GONE_IN_V243: [i32; 2] = [10, 12];
const REMOTE_MUTES: &[Choice] =
    &[choice(0, "device_mute", "Device Mute"), choice(1, "input_adaptive", "Automatically Adapt to Input")];
const DC_SENSITIVITIES: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];
/// The PEQ cycle range's choices: bit n is EQn; bit 0 (OFF) the firmware keeps on its own.
const PEQ_BITS: &[Choice] = &[
    choice(1 << 1, "eq1", "EQ1"),
    choice(1 << 2, "eq2", "EQ2"),
    choice(1 << 3, "eq3", "EQ3"),
    choice(1 << 4, "eq4", "EQ4"),
    choice(1 << 5, "eq5", "EQ5"),
    choice(1 << 6, "eq6", "EQ6"),
    choice(1 << 7, "eq7", "EQ7"),
    choice(1 << 8, "eq8", "EQ8"),
    choice(1 << 9, "eq9", "EQ9"),
    choice(1 << 10, "eq10", "EQ10"),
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

const fn mask(id: SettingId, label: &'static str, bits: &'static [Choice]) -> SettingSpec {
    spec(id, label, SettingKind::Mask { bits, min_set: 1 })
}

/// The official home screen's settings, in its order: the volume card, the input and output cards, the four
/// settings tabs, the V2.43 cycle range (`2xrl:10220–10626`, `10628–10710`, `11156–11545`).
const DX5_II_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Power, "Power", SettingKind::Toggle),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    // Tenths of a dB, −99 to 0 dB; the device steps by its volume step ([`SettingId::VolumeStep`]).
    SettingSpec {
        id: SettingId::Volume,
        label: "Volume",
        kind: SettingKind::Range { min: -990, max: 0, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::SampleRate, "Sample Rate", SettingKind::Status(Status::SampleRate)),
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    spec(SettingId::Crossfeed, "Crossfeed", SettingKind::Choice(CROSSFEEDS)),
    spec(SettingId::Gain, "Headphone Gain", SettingKind::Choice(GAINS)),
    spec(SettingId::Input, "Input", SettingKind::Choice(INPUTS)),
    spec(SettingId::Output, "Output", SettingKind::Choice(OUTPUTS)),
    spec(SettingId::InputSwitchMode, "Switching Mode", SettingKind::Choice(SWITCH_MODES)),
    mask(SettingId::InputOptions, "Manual Cycle Range", INPUT_BITS),
    spec(SettingId::UacMode, "UAC", SettingKind::Choice(UAC_MODES)),
    spec(SettingId::BluetoothMode, "Bluetooth Switch", SettingKind::Choice(BLUETOOTH_MODES)),
    spec(SettingId::BluetoothConnected, "Bluetooth Status", SettingKind::Status(Status::Choices(BLUETOOTH_STATES))),
    spec(SettingId::BluetoothAptx, "Bluetooth aptX", SettingKind::Toggle),
    spec(SettingId::SpdifMode, "SPDIF Mode", SettingKind::Choice(SPDIF_MODES)),
    mask(SettingId::OutputOptions, "Output Options", OUTPUT_BITS),
    spec(SettingId::DigitalFilter, "PCM Filter", SettingKind::Choice(PCM_FILTERS)),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5dB" … "R 9.5dB").
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::VolumeStep, "Volume Step", SettingKind::Choice(VOLUME_STEPS)),
    spec(SettingId::Polarity, "Polarity", SettingKind::Choice(POLARITIES)),
    spec(SettingId::LineOutMode, "Line Mode", SettingKind::Choice(LINE_MODES)),
    spec(SettingId::DeviceLanguage, "Language", SettingKind::Choice(LANGUAGES)),
    spec(SettingId::ThemeColor, "Theme", SettingKind::Choice(THEMES)),
    spec(SettingId::HomeScreen, "Home Screen", SettingKind::Choice(HOME_SCREENS)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Choice(BRIGHTNESS)),
    spec(SettingId::ScreenTimeout, "Auto Screen-off Time", SettingKind::Choice(SCREEN_TIMEOUTS)),
    spec(SettingId::ScreenOffDisplay, "Screen-off Display", SettingKind::Choice(SCREEN_OFF_DISPLAYS)),
    spec(SettingId::VuMeterReference, "Classic VU 0dB Level", SettingKind::Choice(VU_LEVELS)),
    spec(SettingId::LevelMeter, "VU Bar", SettingKind::Choice(VU_BARS)),
    spec(SettingId::PowerTrigger, "Power Trigger", SettingKind::Choice(POWER_TRIGGERS)),
    spec(SettingId::TriggerOutput, "12V Trig Out", SettingKind::Choice(TRIGGER_OUTPUTS)),
    spec(SettingId::VolumeMemory, "Volume Memory", SettingKind::Choice(MEMORIES)),
    spec(SettingId::EqMemory, "PEQ Memory", SettingKind::Choice(MEMORIES)),
    spec(SettingId::CrossfeedMemory, "Xfeed Memory", SettingKind::Choice(MEMORIES)),
    spec(SettingId::RemoteControl, "Remote Control", SettingKind::Toggle),
    spec(SettingId::KnobFunction, "Knob Short-Press Function", SettingKind::Choice(KEY_FUNCTIONS)),
    spec(SettingId::KnobDoubleFunction, "Knob Double-Press Function", SettingKind::Choice(KEY_FUNCTIONS)),
    spec(SettingId::RemoteMuteMode, "Remote Mute Button", SettingKind::Choice(REMOTE_MUTES)),
    spec(SettingId::RemoteButtonA, "Button A", SettingKind::Choice(KEY_FUNCTIONS)),
    spec(SettingId::RemoteButtonB, "Button B", SettingKind::Choice(KEY_FUNCTIONS)),
    spec(SettingId::DcDetectSensitivity, "DC Detect Sens", SettingKind::Choice(DC_SENSITIVITIES)),
    mask(SettingId::PcmFilterOptions, "PCM Filter", PCM_FILTER_BITS),
    mask(SettingId::PeqOptions, "Local PEQ", PEQ_BITS),
    mask(SettingId::CrossfeedOptions, "Crossfeed", CROSSFEED_BITS),
];

/// Adapted from the official D10 III's UAC switch question (`d10iiiUac_confirm`); the official DX5 II screen
/// asks nothing.
const UAC_CONFIRM: Confirm = Confirm {
    title: "Switch to UAC {choice}?",
    body: "Switching to UAC {choice} will re-enumerate USB and interrupt playback. You may need to select the computer’s playback device again and resume playback afterward.",
    button: "Switch",
};
// dacctl's safety additions, not the official app's: plain warnings before changes that raise the line outputs to
// full level, switch other equipment, or weaken a protection. The official DX5 II screen asks nothing before these.
const LINE_DAC_CONFIRM: Confirm = Confirm {
    title: "Set the line mode to DAC?",
    body: "Warning: in DAC mode the LINE outputs (LINE ALL, LINE SE, LINE BAL) play at full level, and the DX5 II's volume no longer controls them. Turn down the amplifier or powered speakers on those outputs first.",
    button: "Set to DAC",
};
const LINE_OUTPUT_CONFIRM: Confirm = Confirm {
    title: "Select {choice}?",
    body: "Warning: the line mode is DAC, so this LINE output plays at full level, and the DX5 II's volume does not control it. Turn down the amplifier or powered speakers on it first.",
    button: "Select",
};
const POWER_TRIGGER_CONFIRM: Confirm = Confirm {
    title: "Change the power trigger to {choice}?",
    body: "Warning: this changes what switches the DX5 II on and off (an audio signal, a 12 V trigger input, or neither). Equipment switched together with it may turn on or off.",
    button: "Change",
};
const TRIGGER_OUTPUT_CONFIRM: Confirm = Confirm {
    title: "Change the 12V trigger output to {choice}?",
    body: "Warning: equipment wired to the 12V trigger output, such as a power amplifier, switches on and off with this setting. Check that this is safe for it.",
    button: "Change",
};
const DC_DETECT_CONFIRM: Confirm = Confirm {
    title: "Change the DC detection sensitivity to {choice}?",
    body: "Warning: DC detection protects the headphones and speakers on the DX5 II's outputs. At low sensitivity it reacts later to DC on an output.",
    button: "Change",
};
/// The official question (`homeDx5iiBluetoothClearConfirm*`, `2xrl:11584–11620`).
const BT_CLEAR_CONFIRM: Confirm = Confirm {
    title: "Clear Bluetooth pairing records?",
    body: "Paired devices will be removed and must be paired again.",
    button: "Confirm",
};
/// dacctl's safety addition, not the official app's: the official DX5 II screen saves without asking.
const SCENE_SAVE_CONFIRM: Confirm = Confirm {
    title: "Overwrite scene {choice}?",
    body: "Warning: the scene stored on the DX5 II is replaced with the current state. This cannot be undone.",
    button: "Overwrite",
};

const DX5_II_ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::SceneRecall,
        label: "Recall Scene",
        choices: SCENES,
        confirm: None,
        after: AfterAction::Nothing,
    },
    ActionSpec {
        id: ActionId::SceneSave,
        label: "Save Scene",
        choices: SCENES,
        confirm: Some(SCENE_SAVE_CONFIRM),
        after: AfterAction::Nothing,
    },
    ActionSpec {
        id: ActionId::BtPairingClear,
        label: "Clear Pairing Records",
        choices: &[],
        confirm: Some(BT_CLEAR_CONFIRM),
        after: AfterAction::Nothing,
    },
];

const fn s(id: SettingId) -> SectionItem {
    SectionItem::Setting(id)
}

/// The official home screen's cards and tabs, in its order. The EQ switch and config are in the EQ panel; the
/// model and firmware (device info card) are in the page's header.
const DX5_II_SECTIONS: &[Section] = &[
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
    Section { key: "input", label: "Input", note: "", items: &[s(SettingId::Input)] },
    Section { key: "output", label: "Output", note: "", items: &[s(SettingId::Output)] },
    Section {
        key: "scenes",
        label: "Scene",
        note: "",
        items: &[SectionItem::Action(ActionId::SceneRecall), SectionItem::Action(ActionId::SceneSave)],
    },
    Section {
        key: "input_settings",
        label: "Input Settings",
        note: "",
        items: &[
            s(SettingId::InputSwitchMode),
            s(SettingId::InputOptions),
            s(SettingId::UacMode),
            s(SettingId::BluetoothMode),
            s(SettingId::BluetoothConnected),
            s(SettingId::BluetoothAptx),
            SectionItem::Action(ActionId::BtPairingClear),
            s(SettingId::SpdifMode),
        ],
    },
    Section {
        key: "output_settings",
        label: "Output Settings",
        note: "",
        items: &[
            s(SettingId::OutputOptions),
            s(SettingId::DigitalFilter),
            s(SettingId::Balance),
            s(SettingId::VolumeStep),
            s(SettingId::Polarity),
            s(SettingId::LineOutMode),
        ],
    },
    Section {
        key: "display_settings",
        label: "Display Settings",
        note: "",
        items: &[
            s(SettingId::DeviceLanguage),
            s(SettingId::ThemeColor),
            s(SettingId::HomeScreen),
            s(SettingId::ScreenBrightness),
            s(SettingId::ScreenTimeout),
            s(SettingId::ScreenOffDisplay),
            s(SettingId::VuMeterReference),
            s(SettingId::LevelMeter),
        ],
    },
    Section {
        key: "advanced_settings",
        label: "Advanced Settings",
        note: "",
        items: &[
            s(SettingId::PowerTrigger),
            s(SettingId::TriggerOutput),
            s(SettingId::VolumeMemory),
            s(SettingId::EqMemory),
            s(SettingId::CrossfeedMemory),
            s(SettingId::RemoteControl),
            s(SettingId::KnobFunction),
            s(SettingId::KnobDoubleFunction),
            s(SettingId::RemoteMuteMode),
            s(SettingId::RemoteButtonA),
            s(SettingId::RemoteButtonB),
            s(SettingId::DcDetectSensitivity),
        ],
    },
    // The official cycle range dialog (V2.43) also holds the input and output ranges, which are in the tabs above.
    Section {
        key: "cycle_range",
        label: "Cycle Range",
        note: "Keep at least one cycle item in each group. Firmware always keeps OFF for PEQ and crossfeed.",
        items: &[s(SettingId::PcmFilterOptions), s(SettingId::PeqOptions), s(SettingId::CrossfeedOptions)],
    },
];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official app clamps them (27215 `l`, `u`, `c`, `s`, `1h15:445–460`). Every filter type of
/// [`peq::FILTER_CODES`], as the official PEQ editor numbers them. dacctl writes no positive preamp (the official
/// app allows up to +12 dB, where its value table is off by a step). The device computes its own coefficients;
/// the sample rate is the official curve's default, for drawing only.
static DX5_II_EQ: EqSpec = EqSpec {
    bands: peq::BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 20.0, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; peq::BANDS],
    presets: &[],
    filter_types: &peq::FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] }),
};

fn open_dx5_ii() -> Box<dyn Driver> {
    Box::new(Dx5IiDriver::new())
}

/// TOPPING DX5 II (`docs/protocols/topping/dx5-ii.md`).
pub static DX5_II: DeviceModel = DeviceModel {
    id: "topping.dx5-ii",
    vendor: "TOPPING",
    name: "DX5 II",
    verified: false,
    hid_ids: &[],
    product_names: &["DX52", "DX5II", "DX5"],
    name_filters: &[APP_FILTER],
    settings: DX5_II_SETTINGS,
    eq: Some(&DX5_II_EQ),
    open: open_dx5_ii,
};

fn write(cmd: u16, data: u32, settle_ms: u32) -> Request {
    send(Frame::write(cmd, data), LAYOUT, settle_ms)
}

/// A read as the official app sends every one: without waiting for the answer.
fn read(cmd: u16, settle_ms: u32) -> Request {
    send(Frame::read(cmd), LAYOUT, settle_ms)
}

/// The official power frame: frame number 0 and a CRC (`3er7:10016–10020`).
fn power_frame(on: bool) -> Request {
    send_crc(Frame::write(CMD_POWER, u32::from(on)).at(1, 0), LAYOUT, 0)
}

/// Why a queued step is there, so that standby can drop the reads waking queued (official `nv`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Connect,
    Resync,
    Other,
}

/// A queued step, decided when its turn comes.
#[derive(Debug)]
enum Step {
    /// One of the bootstrap's version reads, skipped once this connect's version is known (official `eb` check
    /// before each read); then `settle_ms`.
    Version {
        settle_ms: u32,
    },
    Send(Request, Why),
    /// The official passive refresh: ask for the PEQ configs (`0x1120` = 1) unless they began to come by themselves
    /// since the settings block arrived; `settle_ms` after it when sent.
    AskForConfigs {
        settle_ms: u32,
    },
    /// The sample rate read 400 ms after an input change. Until it goes out, the device's sample rate reports are
    /// dropped, as the official app drops them for 400 ms.
    Sampling,
}

/// The official settings reads (27215 `f`): the block, the sample rate (as a write of 0), the preview state; with
/// `announce`, the PC session is announced again first. The last read waits `last_settle_ms`.
fn settings_reads(announce: bool, last_settle_ms: u32, why: Why) -> Vec<Step> {
    let mut steps = Vec::new();
    if announce {
        steps.push(Step::Send(write(cmd::CONNECT_STATE, 2, ANNOUNCE_MS), why));
    }
    steps.extend([
        Step::Send(read(CMD_GET_SETTINGS, AFTER_BLOCK_READ_MS), why),
        Step::Send(write(CMD_GET_SAMPLING, 0, AFTER_SAMPLING_READ_MS), why),
        Step::Send(read(CMD_PEQ_PREVIEW_STATE, last_settle_ms), why),
    ]);
    steps
}

/// What one connect (one official session generation) has seen and done.
#[derive(Debug, Default)]
struct Round {
    /// The version started this connect's session (official `eh === n`): once per connect.
    started: bool,
    /// The settings block arrived with the device on and the official passive refresh is due: the configs are
    /// asked for unless upload frames come first.
    configs_due: bool,
    /// The passive refresh's wait is over: the next call decides.
    configs_wait_over: bool,
    /// Upload frames came since the connect or the last wake (the official refresh counts the frames of the upload it
    /// joins).
    upload_seen: bool,
}

/// Driver for the DX5 II.
#[derive(Debug, Default)]
pub struct Dx5IiDriver {
    firmware: Option<String>,
    version: Option<(u8, u8)>,
    /// Set by [`Driver::init_requests`], which announces the session: a new connect starts with what comes next.
    init_pending: Cell<bool>,
    /// A connect has begun: the keepalive runs from then on.
    connected: bool,
    /// Hands out the queued steps' requests one at a time and counts the heartbeats.
    sequence: Sequence,
    steps: VecDeque<Step>,
    /// Requests dacctl returned from a change and the runner has not followed with `take_requests` yet: those
    /// calls are no heartbeat.
    own_pending: usize,
    round: Round,
    /// Whether the firmware is one the official app controls, for this connect. Nothing but the version counts
    /// before (official, `3er7:8603–8610`).
    supported: Option<bool>,
    /// The warning about old firmware went out this connect.
    warned_firmware: bool,
    /// The settings block arrived (official `dx5iiSettingsReady`).
    settings_read: bool,
    /// `false` in standby (block word 0, power reports).
    powered: Option<bool>,
    /// dacctl woke the device and waits for it to say it is on (official `dx5iiWakePending`).
    wake_pending: bool,
    /// The PC session was announced since the device last went to standby (official `dx5iiWakeConnectAnnounced`).
    announced: bool,
    /// The PEQ configs were asked for since the device was last on (official `dx5iiWakePeqSnapshotRequested`).
    snapshot_requested: bool,
    /// The V2.40 settings: from the version, a 52-word block, or a report of one of them (`3er7:7256–7289`).
    v240: bool,
    /// The V2.43 settings: only once the device reports `0x7141` (`3er7:7302–7307`).
    v243: bool,
    /// The single-command settings' last values as the device sent them (or dacctl wrote them), by command.
    raw: BTreeMap<u16, u32>,
    /// Tenths of a dB, as the official app keeps the volume (in dB, not the device's value).
    volume: Option<i32>,
    /// The volume step the device last reported (official `tB`), which its volume reports are read with.
    device_step: Option<u32>,
    /// A volume dacctl wrote: the device's reports of another value are dropped until it reports this one, a
    /// settings block comes, or a heartbeat goes by (the official app drops them for 1.32 s).
    volume_guard: Option<i32>,
    /// A scene was recalled: a volume report on its own is dropped until a settings block comes or a heartbeat
    /// goes by (the official app drops them for 1.5 s).
    scene_guard: bool,
    /// Hz, `0` without a signal.
    sample_rate: Option<u32>,
    /// A sample rate report came (official `samplingSource` "dedicated"): the block's word no longer overrides it.
    sampling_reported: bool,
    /// The input changed: sample rate reports are dropped until the read after it goes out.
    sampling_hold: bool,
    device_name: Option<String>,
    settings: hid::Words,
    upload: ConfigUpload,
    configs: Option<Vec<Option<PeqConfig>>>,
    current: Option<u8>,
    eq_enabled: Option<bool>,
    /// A PEQ switch dacctl wrote: reports of the other state are dropped until it reports this one or a
    /// heartbeat goes by (the official app drops them for 1.6 s).
    peq_guard: Option<bool>,
    /// The config last reported as one dacctl cannot show, so that the warning comes once.
    warned_config: Option<u8>,
    /// A new config waits for the fresh list it is made from (official: read the list again, then create).
    create_pending: bool,
    /// The pairing records were cleared: the official app ignores another clear for 3 s; dacctl until a heartbeat.
    bt_clear_guard: bool,
    /// Values last reported to the platform, to report only changes.
    reported: BTreeMap<SettingId, i32>,
}

impl Dx5IiDriver {
    pub fn new() -> Dx5IiDriver {
        Dx5IiDriver::default()
    }

    /// Starts a new connect once [`Driver::init_requests`] has handed out the announcement: the version reads, and
    /// what the last connect learned about the session forgotten (official `resetBeforeConnectRuntime`).
    fn begin_round_if_pending(&mut self) {
        if !self.init_pending.replace(false) {
            return;
        }
        self.connected = true;
        self.round = Round::default();
        self.sequence.restart([]);
        self.steps = VERSION_SETTLES.iter().map(|&settle_ms| Step::Version { settle_ms }).collect();
        self.own_pending = 0;
        self.supported = None;
        self.warned_firmware = false;
        self.settings_read = false;
        self.wake_pending = false;
        self.announced = false;
        self.snapshot_requested = false;
        self.volume_guard = None;
        self.scene_guard = false;
        self.peq_guard = None;
        self.sampling_hold = false;
        self.sampling_reported = false;
        self.create_pending = false;
        self.bt_clear_guard = false;
        self.settings = hid::Words::default();
        self.upload = ConfigUpload::default();
    }

    fn ready(&self) -> bool {
        self.supported == Some(true) && self.settings_read
    }

    /// A heartbeat went out (about 5 s): the official app's timed guards are over, and a passive refresh whose
    /// settings block came late decides.
    fn tick(&mut self) {
        self.volume_guard = None;
        self.scene_guard = false;
        self.peq_guard = None;
        self.bt_clear_guard = false;
        if self.round.configs_due {
            self.round.configs_wait_over = true;
        }
    }

    /// The official passive refresh, once its wait is over: ask for the configs unless they began to come.
    fn configs_request(&mut self, settle_ms: u32) -> Option<Request> {
        if !(self.round.configs_due && self.round.configs_wait_over) {
            return None;
        }
        self.round.configs_due = false;
        let quiet = !self.round.upload_seen && !self.upload.in_progress();
        (quiet && self.powered == Some(true)).then(|| write(cmd::AGREEMENT_CONFIG, 1, settle_ms))
    }

    /// The request of a step whose turn came, or nothing when it is skipped.
    fn step_request(&mut self, step: Step) -> Option<Request> {
        match step {
            Step::Version { settle_ms } => (!self.round.started).then(|| read(cmd::SOFTWARE_VERSION, settle_ms)),
            Step::Send(request, _) => Some(request),
            Step::AskForConfigs { settle_ms } => {
                if self.round.configs_due {
                    self.round.configs_wait_over = true;
                }
                self.configs_request(settle_ms)
            }
            Step::Sampling => {
                self.sampling_hold = false;
                (self.powered == Some(true)).then(|| write(CMD_GET_SAMPLING, 0, 0))
            }
        }
    }

    /// `0x1202`: the firmware, and, once per connect, the start of the session (official `eb`, `3er7:6409–6442`).
    fn version(&mut self, data: u32, updates: &mut Vec<Update>) {
        let Some(version) = hid::nibble_version(data) else { return };
        let text = format!("{}.{:02}", version.0, version.1);
        if self.firmware.as_deref() != Some(&text) {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text.clone()));
        }
        self.version = Some(version);
        if version >= V240 {
            self.v240 = true;
        }
        if self.round.started {
            return;
        }
        if version < MIN_FIRMWARE {
            self.supported = Some(false);
            if !self.warned_firmware {
                self.warned_firmware = true;
                updates.push(Update::Warning(format!(
                    "This DX5 II runs firmware V{text}; its official app controls it from V2.37 on, so dacctl leaves it alone. Update the firmware first."
                )));
            }
            return;
        }
        self.supported = Some(true);
        self.round.started = true;
        // The session announced itself on this connect, so the reads go without announcing it again.
        self.announced = true;
        self.steps.extend(settings_reads(false, PASSIVE_UPLOAD_MS, Why::Connect));
        self.steps.push_back(Step::AskForConfigs { settle_ms: 0 });
    }

    /// Stores a value of a field, when the official app would take it.
    fn store(&mut self, field: &Field, data: u32) {
        let spec = DX5_II.setting(field.id).expect("every field is a setting");
        let accepted = match field.read {
            Read::Raw => spec.accepts(data.min(i32::MAX as u32) as i32),
            Read::IsOne | Read::Balance => true,
            Read::Mask { .. } => true,
        };
        if accepted {
            let data = match field.read {
                Read::Mask { keep, .. } => data & keep,
                _ => data,
            };
            self.raw.insert(field.cmd, data);
        }
        match field.since {
            Since::V240 => self.v240 = true,
            Since::V243 | Since::Any => {}
        }
    }

    fn field_value(&self, field: &Field) -> Option<i32> {
        let data = *self.raw.get(&field.cmd)?;
        Some(match field.read {
            Read::Raw => data as i32,
            Read::IsOne => i32::from(data == 1),
            Read::Balance => ((data as i32).clamp(-95, 95) as f64 / 5.0).round() as i32 * 5,
            Read::Mask { fixed, .. } => (data & !fixed) as i32,
        })
    }

    /// The block (official `ac`): every field, the volume with the block's own step, the crossfeed masks, the
    /// device's name, the sample rate unless a report brought one.
    fn apply_settings(&mut self, words: &[u32]) {
        if words.len() < SETTINGS_WORDS {
            return;
        }
        let v240_block = words.len() >= SETTINGS_WORDS_V240;
        if v240_block {
            self.v240 = true;
        }
        let powered = words[W_POWERED] == 1;
        // A new power state or input makes the block's sample rate count again (official `nw`, `nd`, `i3`).
        if self.powered != Some(powered) || self.raw.get(&CMD_INPUT) != Some(&words[W_INPUT]) {
            self.sampling_reported = false;
        }
        for field in FIELDS {
            let Some(word) = field.word else { continue };
            if field.since == Since::V240 && !v240_block {
                continue;
            }
            if let Some(&data) = words.get(word) {
                self.store(field, data);
            }
        }
        self.device_step = self.raw.get(&CMD_VOLUME_STEP).copied();
        // The official parser clears the display guard and reads the volume with the block's step.
        self.volume_guard = None;
        self.scene_guard = false;
        if let Some(step) = self.device_step {
            self.volume = Some(volume_tenths(words[W_VOLUME], step));
        }
        if words[W_XFEED_TYPE] <= 2 {
            self.raw.insert(CMD_XFEED_TYPE, words[W_XFEED_TYPE]);
        }
        match words[W_XFEED_CONV_MASK] {
            1 => _ = self.raw.insert(CMD_XFEED_CONV, 0),
            2 => _ = self.raw.insert(CMD_XFEED_CONV, 1),
            _ => {}
        }
        if let Some(i) = [1, 2, 4, 8].iter().position(|&m| m == words[W_XFEED_SIMPLE_MASK]) {
            self.raw.insert(CMD_XFEED_SIMPLE, i as u32);
        }
        let name = hid::text_from_words(&words[W_NAME..W_NAME + 8]).trim().to_owned();
        if !name.is_empty() {
            self.device_name = Some(name);
        }
        if !self.sampling_reported {
            self.sample_rate = Some(words[W_SAMPLE_RATE]);
        }
        self.powered = Some(powered);
        self.settings_read = true;
        self.wake_pending = false;
        if powered {
            if !self.snapshot_requested {
                self.snapshot_requested = true;
                self.round.configs_due = true;
                self.round.configs_wait_over = false;
            }
        } else {
            self.standby();
        }
    }

    /// The device is in standby: the wake reads are dropped and the session will be announced again on waking
    /// (official `nv` and the flags it clears, `3er7:6141–6145`, `7049–7056`).
    fn standby(&mut self) {
        self.steps.retain(|s| !matches!(s, Step::Send(_, Why::Resync)));
        self.wake_pending = false;
        self.announced = false;
        self.snapshot_requested = false;
        self.round.configs_due = false;
    }

    /// `0x7101`: on (1) or standby. Waking makes the official app announce the session again and read the settings,
    /// then read them again 700, 1800 and 3600 ms later (`3er7:7049–7072`, `nS`).
    fn power_report(&mut self, on: bool) {
        let was = self.powered;
        self.powered = Some(on);
        if !on {
            self.standby();
            return;
        }
        if (was == Some(true) && !self.wake_pending) || self.announced {
            self.wake_pending = false;
            return;
        }
        self.wake_pending = false;
        self.announced = true;
        self.snapshot_requested = false;
        self.round.upload_seen = false;
        self.settings_read = false;
        self.sampling_reported = false;
        let mut steps = settings_reads(true, WAKE_RESYNC_MS[0], Why::Resync);
        // The resyncs at 700, 1800 and 3600 ms; the passive refresh 1.2 s after the first block.
        let reads = |settle| settings_reads(false, settle, Why::Resync);
        let first = AFTER_BLOCK_READ_MS + AFTER_SAMPLING_READ_MS;
        steps.extend(reads(PASSIVE_UPLOAD_MS - WAKE_RESYNC_MS[0] - first));
        steps.push(Step::AskForConfigs { settle_ms: WAKE_RESYNC_MS[1] - PASSIVE_UPLOAD_MS });
        steps.extend(reads(WAKE_RESYNC_MS[2] - WAKE_RESYNC_MS[1] - first));
        steps.extend(reads(0));
        self.steps.extend(steps);
    }

    /// `0x7102` on its own: read with the device's last step (official `i3`), unless locked or guarded.
    fn volume_report(&mut self, data: u32) {
        let Some(step) = self.device_step else { return };
        if self.dac_locked() || self.scene_guard {
            return;
        }
        let tenths = volume_tenths(data, step);
        match self.volume_guard {
            Some(target) if target != tenths => return,
            Some(_) => self.volume_guard = None,
            None => {}
        }
        self.volume = Some(tenths);
    }

    /// The device's sample rate report (`0x710F`), as the official app reads it (`tP`, `3er7:4839–4856`).
    fn sampling_report(&mut self, data: u32) {
        if self.sampling_hold {
            return;
        }
        self.sampling_reported = true;
        self.sample_rate = Some(data);
    }

    /// The input changed: the official app clears the sample rate and reads it again 400 ms later (`nh`).
    fn input_changed(&mut self) {
        self.sample_rate = Some(0);
        self.sampling_reported = false;
        self.sampling_hold = true;
        self.steps.retain(|s| !matches!(s, Step::Sampling));
        self.steps.push_front(Step::Sampling);
    }

    fn line_output(&self) -> bool {
        self.raw.get(&CMD_OUTPUT).is_some_and(|o| OUTPUT_LINE.contains(o))
    }

    /// Line mode DAC with a line output: the volume is fixed (official `Wi`, `3er7:14732–14738`).
    fn dac_locked(&self) -> bool {
        self.raw.get(&CMD_LINE_MODE) == Some(&1) && self.line_output()
    }

    fn uac1(&self) -> bool {
        self.raw.get(&CMD_UAC) == Some(&0)
    }

    fn has(&self, since: Since) -> bool {
        match since {
            Since::Any => true,
            Since::V240 => self.v240,
            Since::V243 => self.v243,
        }
    }

    fn config_count(&self) -> Option<usize> {
        self.configs.as_ref().map(Vec::len)
    }

    /// The sample rate as the official screen shows it: none in standby, or on the Bluetooth input with
    /// Bluetooth off; codes 1–16 by the official table, rates from 8 kHz as they are (`3er7:5817–5830`).
    fn shown_sample_rate(&self) -> Option<i32> {
        let data = self.sample_rate?;
        let bt_off = self.raw.get(&CMD_INPUT) == Some(&3) && self.raw.get(&CMD_BLUETOOTH) == Some(&0);
        if self.powered == Some(false) || bt_off {
            return Some(0);
        }
        Some(sample_rate_hz(data) as i32)
    }

    /// The crossfeed as the official screen shows it (`w`, `3er7:14839–14841`): OFF in UAC 1.0.
    fn crossfeed(&self) -> Option<i32> {
        if self.uac1() {
            return Some(0);
        }
        Some(match *self.raw.get(&CMD_XFEED_TYPE)? {
            2 => 0,
            0 => 1 + i32::from(self.raw.get(&CMD_XFEED_CONV) == Some(&1)),
            1 => 3 + self.raw.get(&CMD_XFEED_SIMPLE).copied().unwrap_or(0).min(3) as i32,
            _ => return None,
        })
    }

    /// A setting's value from what the device sent.
    fn computed(&self, id: SettingId) -> Option<i32> {
        match id {
            SettingId::Power => self.powered.map(i32::from),
            // The official screen shows 0.0 dB while the line output is fixed.
            SettingId::Volume => self.volume.map(|v| if self.dac_locked() { 0 } else { v }),
            SettingId::SampleRate => self.shown_sample_rate(),
            SettingId::Crossfeed => self.crossfeed(),
            SettingId::BluetoothConnected => self.raw.get(&CMD_BT_STATE).map(|&c| i32::from(c == 1)),
            SettingId::EqEnabled => self.eq_enabled.map(i32::from),
            SettingId::EqPreset => self.current.map(i32::from),
            _ => self.field_value(field_of(id)?),
        }
    }

    /// Reports the settings whose values changed.
    fn refresh(&mut self, updates: &mut Vec<Update>) {
        for spec in DX5_II_SETTINGS {
            if let Some(value) = self.computed(spec.id)
                && self.reported.insert(spec.id, value) != Some(value)
            {
                updates.push(Update::Setting { id: spec.id, value });
            }
        }
    }

    /// The new values dacctl wrote count as reported.
    fn mark_reported(&mut self) {
        for spec in DX5_II_SETTINGS {
            if let Some(value) = self.computed(spec.id) {
                self.reported.insert(spec.id, value);
            }
        }
    }

    /// Why a setting cannot change now: the official app's locks (`nD`, `3er7:4943–4949`; the screen's
    /// conditions, `06qg:2995–3030`, `2xrl:10220–10626`, `11150–11545`).
    fn lock_reason(&self, id: SettingId) -> Option<&'static str> {
        match self.supported {
            None => return Some("Checking the DX5 II firmware"),
            Some(false) => return Some("Update the firmware to use device controls"),
            Some(true) => {}
        }
        if !self.settings_read {
            return Some("Reading DX5 II device parameters...");
        }
        if id == SettingId::Power {
            return self.wake_pending.then_some("Waking device");
        }
        if self.powered == Some(false) {
            return Some("Wake the device before changing settings");
        }
        if let Some(field) = field_of(id)
            && !self.has(field.since)
        {
            return Some(match field.since {
                Since::V243 => "this setting needs DX5 II firmware V2.43 or later",
                _ => "this setting needs DX5 II firmware V2.40 or later",
            });
        }
        match id {
            SettingId::Volume => self.dac_locked().then_some("Line out volume is fixed in LO-D mode"),
            SettingId::Gain => self.line_output().then_some("High gain is unavailable for line out"),
            SettingId::Crossfeed => self.uac1().then_some("Crossfeed is unavailable in UAC1.0 mode"),
            SettingId::InputOptions => (self.raw.get(&CMD_INPUT_MODE) == Some(&0) && !self.v243)
                .then_some("the manual cycle range is used when the switching mode is Manual"),
            _ => None,
        }
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        if !self.ready() {
            return Err(Error::NotReady(id));
        }
        match self.lock_reason(id) {
            Some(reason) => Err(Error::NotAllowed { id, reason }),
            None => Ok(()),
        }
    }

    /// The official PEQ switch and config choice (`setPeqEnabled`, `setPeqEffectiveTarget`, `selectPeqConfig`,
    /// `3er7:10853–10888`, `12146–12190`): the config first (120 ms) when it changes, then the switch.
    fn eq_requests(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let count = self.config_count().unwrap_or(0);
        let mut out = Vec::new();
        let enable = |out: &mut Vec<Request>, d: &mut Dx5IiDriver, target: u8| {
            if d.current != Some(target) {
                out.push(write(cmd::SWITCH_MCU_CONFIG, u32::from(target), 120));
            }
            out.push(write(CMD_PEQ_STATE, 1, 0));
            d.current = Some(target);
            d.eq_enabled = Some(true);
            d.peq_guard = Some(true);
        };
        if id == SettingId::EqEnabled {
            if value == 0 {
                out.push(write(CMD_PEQ_STATE, 0, 0));
                self.eq_enabled = Some(false);
                self.peq_guard = Some(false);
            } else {
                let target = self.current.unwrap_or(0).min(count.saturating_sub(1) as u8);
                enable(&mut out, self, target);
            }
            return Ok(out);
        }
        let configs = self.config_count().ok_or(Error::NotReady(id))?;
        if value as usize >= configs {
            return Err(Error::NotAllowed { id, reason: "the DX5 II has no PEQ config in that slot" });
        }
        let target = value as u8;
        if self.eq_enabled == Some(false) || self.current.is_none() {
            enable(&mut out, self, target);
        } else if self.current != Some(target) {
            out.push(write(cmd::SWITCH_MCU_CONFIG, u32::from(target), 120));
            self.current = Some(target);
        }
        Ok(out)
    }

    /// The official crossfeed writes (`ej`, `06qg:3164–3191`; `eW`, `2xrl:10418–10429`): the kind, then the
    /// room or variant.
    fn crossfeed_requests(&mut self, value: i32) -> Vec<Request> {
        let (kind, option) = match value {
            0 => (2, None),
            1 | 2 => (0, Some((CMD_XFEED_CONV, value as u32 - 1))),
            _ => (1, Some((CMD_XFEED_SIMPLE, value as u32 - 3))),
        };
        let mut out = vec![write(CMD_XFEED_TYPE, kind, 0)];
        self.raw.insert(CMD_XFEED_TYPE, kind);
        if let Some((cmd, data)) = option {
            out.push(write(cmd, data, 0));
            self.raw.insert(cmd, data);
        }
        out
    }

    /// The official volume write (`setDx5iiVolumeDb`, `3er7:10032–10071`): the device's value for the volume step,
    /// at most every 120 ms; the device's reports of another value are dropped meanwhile.
    fn volume_request(&mut self, tenths: i32) -> Result<Vec<Request>, Error> {
        let step = self.raw.get(&CMD_VOLUME_STEP).copied().ok_or(Error::NotReady(SettingId::Volume))?;
        let data = volume_value(tenths, step);
        let shown = volume_tenths(data, step);
        self.volume = Some(shown);
        self.volume_guard = Some(shown);
        Ok(vec![write(CMD_VOLUME, data, VOLUME_MS)])
    }

    /// A mask with the bits the firmware keeps on its own put back, as the official app writes it (the official
    /// writers refuse a mask without them).
    fn mask_request(&mut self, field: &Field, value: i32) -> Result<Request, Error> {
        let Read::Mask { keep, fixed } = field.read else { unreachable!("a mask field") };
        let last = self.raw.get(&field.cmd).copied().ok_or(Error::NotReady(field.id))?;
        if last & fixed != fixed {
            return Err(Error::NotAllowed {
                id: field.id,
                reason: "the DX5 II reported this cycle range without OFF; set it on the device",
            });
        }
        let data = (value as u32 | fixed) & keep;
        self.raw.insert(field.cmd, data);
        Ok(write(field.cmd, data, 0))
    }

    fn setting_requests(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        Ok(match id {
            SettingId::Power => {
                let on = value == 1;
                if on {
                    self.wake_pending = true;
                } else {
                    // The official app shows standby before sending.
                    self.powered = Some(false);
                    self.wake_pending = false;
                    self.announced = false;
                    self.snapshot_requested = false;
                }
                vec![power_frame(on)]
            }
            SettingId::Volume => self.volume_request(value)?,
            SettingId::EqEnabled | SettingId::EqPreset => self.eq_requests(id, value)?,
            SettingId::Crossfeed => self.crossfeed_requests(value),
            SettingId::Input => {
                self.raw.insert(CMD_INPUT, value as u32);
                self.input_changed();
                vec![write(CMD_INPUT, value as u32, SAMPLING_AFTER_INPUT_MS)]
            }
            _ => {
                let field = field_of(id).ok_or(Error::Unsupported(id))?;
                if matches!(field.read, Read::Mask { .. }) {
                    return Ok(vec![self.mask_request(field, value)?]);
                }
                // Read-modify-write is not needed (one value per command), but the value must be known: a
                // setting the firmware's block does not have stays unwritten.
                if !self.raw.contains_key(&field.cmd) {
                    return Err(Error::NotReady(id));
                }
                // A new volume step changes how the device's volume value reads; the official app keeps the volume
                // it shows until the device reports one, and reads those reports with the step the device reported.
                let data = value as u32;
                self.raw.insert(field.cmd, data);
                vec![write(field.cmd, data, 0)]
            }
        })
    }

    /// The EQ updates after the configs or the selected config changed, with a warning when the selected config
    /// is one dacctl cannot show.
    fn eq_changed(&mut self, updates: &mut Vec<Update>) {
        updates.push(Update::Eq);
        let (Some(configs), Some(current)) = (&self.configs, self.current) else { return };
        let shown =
            configs.get(usize::from(current)).and_then(|c| c.as_ref()).and_then(|c| c.linked_eq(peq::BANDS, current));
        if shown.is_some() || usize::from(current) >= configs.len() {
            self.warned_config = None;
            return;
        }
        if self.warned_config != Some(current) {
            self.warned_config = Some(current);
            let n = current + 1;
            let text = match configs[usize::from(current)] {
                None => format!("The DX5 II's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                Some(_) => format!(
                    "The DX5 II's PEQ config EQ{n} has separate left and right channels or fewer than 11 bands, so dacctl only shows its name. Edit it in the official app."
                ),
            };
            updates.push(Update::Warning(text));
        }
    }

    fn uploaded(&mut self, upload: peq::Upload, updates: &mut Vec<Update>) {
        let count = upload.configs.len();
        self.configs = Some(upload.configs);
        if let Some(current) = upload.current.filter(|&c| (c as usize) < count) {
            self.current = Some(current as u8);
        } else if self.current.is_some_and(|c| usize::from(c) >= count) {
            self.current = None;
        }
        if std::mem::take(&mut self.create_pending) {
            self.queue_create();
        }
        self.eq_changed(updates);
    }

    fn reported_config(&mut self, data: u32, updates: &mut Vec<Update>) {
        let index = match self.config_count() {
            Some(n) if n > 0 => data.min(n as u32 - 1),
            _ => data,
        };
        let Ok(index) = u8::try_from(index) else { return };
        self.current = Some(index);
        self.eq_changed(updates);
    }

    /// The official create (`createPeqConfig`, `3er7:9424–9553`), once the fresh list has come: a copy of the
    /// selected config (or an empty one) named "devconfigN" made unique, its first 74 words (`0x110B`, 20 ms after
    /// every tenth, 120 ms at the end), then its name written as a rename. The DX5 II's path selects nothing on the
    /// device (no `0x110E`); the official screen shows the new config as the current one.
    fn queue_create(&mut self) {
        let Some(configs) = self.configs.as_mut() else { return };
        if configs.len() >= MAX_CONFIGS {
            return;
        }
        let slot = configs.len();
        let names: Vec<&str> = configs.iter().flatten().map(|c| c.name.as_str()).collect();
        let name = unique_name(&format!("devconfig{}", slot + 1), &names, None, "devconfig");
        let source = self.current.map(usize::from).unwrap_or(slot.saturating_sub(1));
        let config = match configs.get(source.min(slot.saturating_sub(1))).and_then(Option::as_ref) {
            Some(c) => PeqConfig { name: name.clone(), ..c.clone() },
            None => empty_config(&name),
        };
        let words = config.words();
        let words = &words[..CREATE_WORDS];
        for (i, &w) in words.iter().enumerate() {
            let settle = if i + 1 == words.len() {
                120
            } else if i % 10 == 9 {
                20
            } else {
                0
            };
            let frame = Frame::write(cmd::DOWNLOAD_SINGLE_CONFIG, w).at(words.len() as u8, i as u8);
            self.steps.push_back(Step::Send(send(frame, LAYOUT, settle), Why::Other));
        }
        let slot = slot as u8;
        for request in rename_requests(slot, &name) {
            self.steps.push_back(Step::Send(request, Why::Other));
        }
        configs.push(Some(config));
        self.current = Some(slot);
    }
}

/// A config of the official seed's: 11 empty bands, 0 dB, both channels on.
fn empty_config(name: &str) -> PeqConfig {
    PeqConfig {
        name: name.to_owned(),
        filter_num: peq::BANDS as u8,
        enabled_l: true,
        enabled_r: true,
        preamp_l: peq::PREAMP_UNITY,
        preamp_r: peq::PREAMP_UNITY,
        bands_l: [peq::RawBand::OFF; peq::BANDS],
        bands_r: [peq::RawBand::OFF; peq::BANDS],
    }
}

/// `Math.round` as the official app rounds: halves up (toward +∞).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The device's volume for −99–0 dB (official `iz`, `ij`, `3er7:5621–5636`): with 0.5 dB steps (`step` 0) twice
/// the attenuation in dB (0–198), with 1 dB steps the attenuation (0–99), rounded as the official app rounds.
fn volume_value(tenths: i32, step: u32) -> u32 {
    let db = js_round(2.0 * (f64::from(tenths) / 10.0).clamp(-99.0, 0.0)) / 2.0;
    let (per_db, max) = if step == 1 { (1.0, 99.0) } else { (2.0, 198.0) };
    js_round(-db * per_db).clamp(0.0, max) as u32
}

/// The volume in tenths of a dB for the device's value (official `iQ`).
fn volume_tenths(data: u32, step: u32) -> i32 {
    let (per_db, max) = if step == 1 { (1.0, 99) } else { (2.0, 198) };
    let db = -f64::from(data.min(max)) / per_db;
    (js_round(2.0 * db) / 2.0 * 10.0).round() as i32
}

/// A sample rate in Hz (`tP`): codes 1–16 by the official table, values from 8000 as they are, else none (0).
fn sample_rate_hz(data: u32) -> u32 {
    const CODES: [u32; 16] = [
        44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000, 2_822_400, 5_644_800,
        11_289_600, 22_579_200, 45_158_400, 49_152_000,
    ];
    match data {
        1..=16 => CODES[data as usize - 1],
        8000.. => data,
        _ => 0,
    }
}

/// A config name as the official app cleans one up (41719 `nt`, `3er7:3904–3921`): trimmed, without control
/// characters and anything outside printable ASCII, cut to `max` bytes.
fn clean_name(name: &str, max: usize) -> String {
    name.trim().chars().filter(|c| (' '..='~').contains(c)).take(max).collect()
}

/// A name no other config has (official `eE`, `3er7:4674–4689`): the cleaned name, or `fallback`; on a clash
/// (letter case and spaces around aside, and leaving out `exclude`) the name without a trailing "(n)", cut to fit
/// "(1)", "(2)" …
fn unique_name(name: &str, names: &[&str], exclude: Option<&str>, fallback: &str) -> String {
    let key = |n: &str| n.trim().to_lowercase();
    let excluded = exclude.map(key);
    let taken = |n: &str| names.iter().any(|o| !key(o).is_empty() && Some(key(o)) != excluded && key(o) == key(n));
    let fallback = Some(clean_name(fallback, NAME_MAX)).filter(|f| !f.is_empty()).unwrap_or_else(|| "Config".into());
    let name = Some(clean_name(name, NAME_MAX)).filter(|n| !n.is_empty()).unwrap_or_else(|| fallback.clone());
    if !taken(&name) {
        return name;
    }
    let stripped = match name.rfind('(') {
        Some(at) if name.ends_with(')') && name[at + 1..name.len() - 1].chars().all(|c| c.is_ascii_digit()) => {
            name[..at].trim().to_owned()
        }
        _ => name.clone(),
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

/// A name in the 4 words of `0x110D` (41719 `nn`): bytes least significant first in each word, zeros after.
fn name_words(name: &str) -> [u32; 4] {
    let mut bytes = [0u8; 16];
    for (slot, b) in bytes.iter_mut().zip(name.bytes().take(NAME_MAX)) {
        *slot = b;
    }
    std::array::from_fn(|i| u32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]))
}

/// The official rename (27215 `w`, `1h15:531–547`): the slot (`0x110C`), 50 ms, the name in 4 frames (`0x110D`,
/// `total 4`, `cur` 0–3), 80 ms. Nothing waits for an answer and nothing is read back.
fn rename_requests(slot: u8, name: &str) -> Vec<Request> {
    let mut out = vec![write(cmd::RENAME_CONFIG_INDEX, u32::from(slot), 50)];
    let words = name_words(name);
    out.extend(words.iter().enumerate().map(|(i, &w)| {
        let settle = if i + 1 == words.len() { 80 } else { 0 };
        send(Frame::write(cmd::RENAME_CONFIG_NAME, w).at(4, i as u8), LAYOUT, settle)
    }));
    out
}

impl Driver for Dx5IiDriver {
    fn model(&self) -> &'static DeviceModel {
        &DX5_II
    }

    /// The official session's first frame: the PC session (`0x1101` = 2), then 700 ms before the first version
    /// read. The rest follows one request at a time from [`Driver::take_requests`], none waiting for an answer.
    fn init_requests(&self) -> Vec<Request> {
        self.init_pending.set(true);
        vec![write(cmd::CONNECT_STATE, 2, CONNECT_SETTLE_MS)]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        self.begin_round_if_pending();
        let Some(frame) = hid::parse(report) else { return Vec::new() };
        let mut updates = Vec::new();
        if frame.cmd == cmd::SOFTWARE_VERSION {
            self.version(frame.data, &mut updates);
            self.refresh(&mut updates);
            return updates;
        }
        // As in the official app, nothing else counts until the firmware is known to be supported.
        if self.supported != Some(true) {
            return updates;
        }
        match frame.cmd {
            CMD_GET_SETTINGS => {
                if let Some(words) = self.settings.push(&frame) {
                    self.apply_settings(&words);
                }
            }
            CMD_POWER => self.power_report(frame.data == 1),
            CMD_VOLUME => self.volume_report(frame.data),
            CMD_GET_SAMPLING => self.sampling_report(frame.data),
            // A recall: the official app guards the volume and reads the settings again (`3er7:7077–7079`).
            CMD_CALL_C1 | CMD_CALL_C2 => {
                self.scene_guard = true;
                self.steps.extend(settings_reads(false, 0, Why::Other));
            }
            CMD_XFEED_TYPE if frame.data <= 2 => _ = self.raw.insert(CMD_XFEED_TYPE, frame.data),
            CMD_XFEED_CONV if frame.data <= 1 => _ = self.raw.insert(CMD_XFEED_CONV, frame.data),
            CMD_XFEED_SIMPLE if frame.data <= 3 => _ = self.raw.insert(CMD_XFEED_SIMPLE, frame.data),
            CMD_BT_STATE => {
                self.v240 = true;
                self.raw.insert(CMD_BT_STATE, frame.data);
            }
            CMD_BT_CLEAR => self.v240 = true,
            CMD_PEQ_STATE => {
                let on = frame.data == 1;
                match self.peq_guard {
                    Some(target) if target != on => {}
                    _ => {
                        self.peq_guard = None;
                        self.eq_enabled = Some(on);
                    }
                }
            }
            cmd::MCU_EQ_CURRENT_CONFIG => self.reported_config(frame.data, &mut updates),
            cmd::UPLOAD => {
                self.round.upload_seen = true;
                if let Some(upload) = self.upload.push(&frame) {
                    self.uploaded(upload, &mut updates);
                }
            }
            other => {
                if let Some(field) = FIELDS.iter().find(|f| f.cmd == other) {
                    let input_was = self.raw.get(&CMD_INPUT).copied();
                    self.store(field, frame.data);
                    match other {
                        CMD_XFEED_OPTIONS => self.v243 = true,
                        CMD_VOLUME_STEP => self.device_step = self.raw.get(&CMD_VOLUME_STEP).copied(),
                        // The official app reads the block again when the volume memory changes (`3er7:7192–7200`).
                        CMD_VOLUME_MEMORY => {
                            self.steps.push_back(Step::Send(read(CMD_GET_SETTINGS, 0), Why::Other));
                        }
                        CMD_INPUT if self.raw.get(&CMD_INPUT).copied() != input_was => self.input_changed(),
                        _ => {}
                    }
                }
            }
        }
        self.refresh(&mut updates);
        updates
    }

    /// The connect, one request at a time, and what frames and changes queued. A call that follows a heartbeat
    /// ends the official app's timed guards.
    fn take_requests(&mut self) -> Vec<Request> {
        self.begin_round_if_pending();
        let tick = self.sequence.note_call();
        if self.own_pending > 0 {
            self.own_pending -= 1;
        } else if tick {
            self.tick();
            if let Some(request) = self.configs_request(0) {
                self.sequence.extend([request]);
            }
        }
        while self.sequence.is_empty() {
            let Some(step) = self.steps.pop_front() else { break };
            if let Some(request) = self.step_request(step) {
                self.sequence.extend([request]);
            }
        }
        self.sequence.hand_out()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = DX5_II.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        if self.choice_unavailable(id, value) {
            return Err(Error::NotAllowed { id, reason: "that choice is not available now" });
        }
        let requests = self.setting_requests(id, value)?;
        self.own_pending += requests.len();
        self.mark_reported();
        Ok(requests)
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.computed(id)
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        let current = self.current?;
        self.configs.as_ref()?.get(usize::from(current))?.as_ref()?.linked_eq(peq::BANDS, current)
    }

    /// Writes the selected config the way the official app saves one (`savePeqConfigToDevice`,
    /// `3er7:12257–12383`): select it, then every value with its own frame, both channels alike; with the PEQ off,
    /// turn it off again afterwards. Nothing is acknowledged or read back. The official `0x1112` (left/right
    /// mask) write after it is left out.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        DX5_II_EQ.validate(eq).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        let current = self.current.ok_or(Error::EqNotReady)?;
        let off = self.eq_enabled == Some(false);
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let slot = configs.get_mut(usize::from(current)).ok_or(Error::EqNotReady)?;
        let old = slot.as_ref().ok_or(Error::EqNotReady)?;
        if old.linked_eq(peq::BANDS, current).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels or fewer bands; edit it in the official app"
                    .into(),
            ));
        }
        let config = old.with_eq_filters(&DX5_II_EQ.quantize(eq), true).map_err(Error::InvalidEq)?;
        let mut requests = peq::runtime_writes(LAYOUT, Some(current), &config);
        if off {
            requests.push(write(CMD_PEQ_STATE, 0, AFTER_SAVE_MS));
            self.peq_guard = Some(false);
        } else if let Some(last) = requests.last_mut() {
            last.settle_ms += AFTER_SAVE_MS;
        }
        *slot = Some(config);
        self.own_pending += requests.len();
        Ok(requests)
    }

    fn eq_preset_name(&self, preset: u8) -> Option<String> {
        Some(self.configs.as_ref()?.get(usize::from(preset))?.as_ref()?.name.clone())
    }

    fn eq_preset_name_max(&self) -> Option<usize> {
        Some(NAME_MAX)
    }

    /// The official rename (`renamePeqConfig`, `3er7:9657–9700`): the name cleaned up and made unique among the
    /// configs (an empty one becomes "devconfigN"), then `0x110C` and `0x110D`.
    fn rename_eq_preset(&mut self, preset: u8, name: &str) -> Result<Vec<Request>, Error> {
        self.check_writable(SettingId::EqPreset)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let names: Vec<String> = configs.iter().flatten().map(|c| c.name.clone()).collect();
        let config = configs.get_mut(usize::from(preset)).and_then(Option::as_mut).ok_or(Error::EqNotReady)?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let name = unique_name(name, &names, Some(&config.name), &format!("devconfig{}", preset + 1));
        config.name = name.clone();
        let requests = rename_requests(preset, &name);
        self.own_pending += requests.len();
        Ok(requests)
    }

    fn creates_eq_presets(&self) -> bool {
        true
    }

    fn create_eq_preset_unavailable(&self) -> Option<&'static str> {
        if let Some(reason) = self.lock_reason(SettingId::EqPreset) {
            return Some(reason);
        }
        match &self.configs {
            None => Some("the DX5 II's PEQ configs have not arrived yet"),
            Some(c) if c.len() >= MAX_CONFIGS => Some("the DX5 II keeps up to 10 PEQ configs"),
            Some(_) if self.create_pending => Some("a new PEQ config is on its way"),
            Some(_) => None,
        }
    }

    /// The official create starts by reading the list again (`0x1120` = 1, `refreshPeqConfigsAndWait`); the new
    /// config's frames follow once the device has sent it ([`Dx5IiDriver::queue_create`]).
    fn create_eq_preset(&mut self) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.create_eq_preset_unavailable() {
            return Err(Error::NotAllowed { id: SettingId::EqPreset, reason });
        }
        self.create_pending = true;
        self.upload = ConfigUpload::default();
        self.own_pending += 1;
        Ok(vec![write(cmd::AGREEMENT_CONFIG, 1, 0)])
    }

    /// The heartbeat once the session has started; before, the official bootstrap's version read every 5 s.
    fn keepalive(&self) -> Option<Keepalive> {
        if !self.connected && !self.init_pending.get() {
            return None;
        }
        let request = match self.supported {
            Some(true) if self.round.started => write(CMD_HEARTBEAT, 1, 0),
            Some(_) => return None,
            None => read(cmd::SOFTWARE_VERSION, VERSION_ANSWER_MS),
        };
        Some(Keepalive { interval_ms: HEARTBEAT_MS, requests: vec![request] })
    }

    /// The official profile's disconnect command (`99532` `disconnectCommand`, `1h15:659–666`).
    fn close_requests(&self) -> Vec<Request> {
        if !self.connected {
            return Vec::new();
        }
        vec![write(cmd::SHUTDOWN_STATE, 1, 0)]
    }

    fn actions(&self) -> &'static [ActionSpec] {
        DX5_II_ACTIONS
    }

    /// Scenes C1–C2 (`callDx5iiScene`, `saveDx5iiScene`, `3er7:10741–10768`) and clearing the Bluetooth pairing
    /// records (value 0, `clearDx5iiBluetoothPairing`, `3er7:10330–10336`).
    fn act(&mut self, id: ActionId, value: i32) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.action_unavailable(id) {
            return Err(Error::ActionNotAllowed { id, reason });
        }
        let requests = match id {
            ActionId::SceneRecall | ActionId::SceneSave => {
                if !(0..2).contains(&value) {
                    return Err(Error::ActionNotAllowed { id, reason: "the DX5 II has scenes C1 and C2 only" });
                }
                if id == ActionId::SceneRecall {
                    self.scene_guard = true;
                    vec![write(if value == 0 { CMD_CALL_C1 } else { CMD_CALL_C2 }, 1, SCENE_RECALL_MS)]
                } else {
                    vec![write(if value == 0 { CMD_SAVE_C1 } else { CMD_SAVE_C2 }, 1, 0)]
                }
            }
            ActionId::BtPairingClear => {
                self.bt_clear_guard = true;
                vec![write(CMD_BT_CLEAR, 0, 0)]
            }
            // Actions other models add.
            #[allow(unreachable_patterns)]
            _ => return Err(Error::UnsupportedAction(id)),
        };
        self.own_pending += requests.len();
        Ok(requests)
    }

    fn sections(&self) -> &'static [Section] {
        DX5_II_SECTIONS
    }

    /// A UAC switch may make the device enumerate again (assumed: the official app expects nothing).
    fn reconnect_after(&self, id: SettingId, value: i32) -> Option<Reconnect> {
        let current = self.raw.get(&CMD_UAC).map(|&v| v as i32);
        (id == SettingId::UacMode && current != Some(value)).then_some(UAC_RECONNECT)
    }

    fn confirmation(&self, id: SettingId, value: i32) -> Option<&'static Confirm> {
        match id {
            SettingId::UacMode => Some(&UAC_CONFIRM),
            SettingId::LineOutMode if value == 1 => Some(&LINE_DAC_CONFIRM),
            SettingId::Output if self.raw.get(&CMD_LINE_MODE) == Some(&1) && OUTPUT_LINE.contains(&(value as u32)) => {
                Some(&LINE_OUTPUT_CONFIRM)
            }
            SettingId::PowerTrigger => Some(&POWER_TRIGGER_CONFIRM),
            SettingId::TriggerOutput => Some(&TRIGGER_OUTPUT_CONFIRM),
            SettingId::DcDetectSensitivity => Some(&DC_DETECT_CONFIRM),
            _ => None,
        }
    }

    fn unavailable(&self, id: SettingId) -> Option<&'static str> {
        self.lock_reason(id)
    }

    /// The official selectors' choices: Bluetooth only for its input from V2.40, the key functions of the
    /// firmware's list, the configs the device has.
    fn choice_unavailable(&self, id: SettingId, value: i32) -> bool {
        match id {
            SettingId::BluetoothMode => value == 2 && !self.v240,
            SettingId::KnobFunction
            | SettingId::KnobDoubleFunction
            | SettingId::RemoteButtonA
            | SettingId::RemoteButtonB => {
                if self.v243 {
                    KEYS_GONE_IN_V243.contains(&value)
                } else {
                    KEYS_BEFORE_V243.contains(&value)
                }
            }
            SettingId::EqPreset => self.config_count().is_some_and(|n| value as usize >= n),
            _ => false,
        }
    }

    fn action_unavailable(&self, id: ActionId) -> Option<&'static str> {
        if let Some(reason) = self.lock_reason(SettingId::Mute) {
            return Some(reason);
        }
        if id == ActionId::BtPairingClear {
            if !self.v240 {
                return Some("this setting needs DX5 II firmware V2.40 or later");
            }
            if self.bt_clear_guard {
                return Some("Clear command sent. Please wait.");
            }
        }
        None
    }

    /// The official −/+ (`stepDx5iiVolume`, `3er7:10072–10078`): one volume step; with 1 dB steps from the whole dB
    /// below.
    fn step(&self, id: SettingId, value: i32, up: bool) -> Option<i32> {
        if id != SettingId::Volume {
            return None;
        }
        let step = self.raw.get(&CMD_VOLUME_STEP).copied().unwrap_or(0);
        let db = f64::from(value) / 10.0;
        let next = if step == 1 { db.floor() + if up { 1.0 } else { -1.0 } } else { db + if up { 0.5 } else { -0.5 } };
        Some(volume_tenths(volume_value((next * 10.0).round() as i32, step), step))
    }

    fn device_name(&self) -> Option<String> {
        self.device_name.clone()
    }
}

#[cfg(test)]
mod tests;
