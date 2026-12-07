//! TOPPING E50 II.
//!
//! Spec: `docs/protocols/topping/e50-ii.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! dacctl does what the official TOPPING Home WEB app does for this model (build `azkria2TtBhpB5E-6bgIZ`): its
//! `e50ii` profile, the E50 II controller (module 57915) and home screen (`o9`, module 33235), and the store's PEQ
//! actions (module 79381).
//!
//! Connecting follows the profile: announce the PC session (`0x1101` = 1, 100 ms), the agreement (`0x1120` = 1,
//! 100 ms), read the PEQ switch (`0x1204`, 250 ms); then the controller's sync: read the 49-word settings block
//! (`0x710C`) and wait for the device's own system status (`0x7134`) and screen state (`0x7135`) frames. Like the
//! official app, dacctl sends every one of these without waiting for an answer and takes each value from whatever
//! frame brings it ([`hid::Sequence`]): a device that first sends its whole state, as a DX1 II does after `0x1101`,
//! is read the same way. Nothing is written until the official app would control the device: a settings block its
//! parser accepts, MCU firmware V1.52 or later, and both status frames since the block was asked for. The official
//! deadlines (10 s for the block, 15 s for the status frames, one more try) run on the heartbeat, which goes out
//! every second ([`Driver::keepalive`]). Once synced, dacctl reads the PEQ preview state (`0x7133`) on the
//! official schedule and the PEQ configs (`0x1106`).
//!
//! Every setting of the official home screen is here, in its order and groups ([`Driver::sections`]): power,
//! volume (the official −/+ steps), mute, sample rate, input, UAC mode (with a confirmation; the device drops off
//! USB and dacctl reconnects), Bluetooth mode, aptX Adaptive, Bluetooth status, pairing clear (confirmed), ADAT
//! rate and channel, output port, decode mode (preamp / DAC fixed 0 dB), output level, balance, polarity, PCM and
//! DSD filters, the PEQ switch and config, screen, auto standby, remote and SEL key functions, the cycle ranges,
//! scenes and the SEL key itself. Each write is the official frame, and waits as the official controller does for
//! the device's echo (5 s), except the UAC mode and the PEQ selector, which the official app sends without waiting.
//! PEQ configs can be renamed and created (the E50 II cannot delete one). Left out: factory reset, firmware update
//! and the cloud PEQ preview.

use std::cell::Cell;
use std::collections::BTreeMap;

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{
    ActionId, ActionSpec, AfterAction, Choice, Confirm, DeviceModel, Reconnect, Section, SectionItem, SettingId,
    SettingKind, SettingSpec, Status, Unit,
};
use crate::transport::{ReplyMatch, Request};

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Sequence, cmd, confirmed, send};
use super::peq::{self, ConfigUpload, PeqConfig};

const LAYOUT: Layout = Layout::Shifted;

// E50 II commands (official constant table, module 41306). The 0x71xx numbers are this model's own.
const CMD_POWER: u16 = 0x7101;
const CMD_VOLUME: u16 = 0x7102;
const CMD_MUTE: u16 = 0x7103;
const CMD_INPUT: u16 = 0x7104;
const CMD_OUTPUT: u16 = 0x7105;
const CMD_APTX: u16 = 0x7107;
const CMD_REMOTE: u16 = 0x7108;
/// 0 UAC 2.0, 1 UAC 1.0. The device re-enumerates.
const CMD_UAC_MODE: u16 = 0x7109;
const CMD_SCREEN_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as 49 frames.
const CMD_GET_SETTINGS: u16 = 0x710C;
const CMD_PCM_FILTER: u16 = 0x710D;
/// Decode mode (official `e50iiLineMode`): 0 preamp, 1 DAC (fixed 0 dB).
const CMD_LINE_MODE: u16 = 0x710E;
/// The sample rate code, reported by the device.
const CMD_GET_SAMPLING: u16 = 0x710F;
const CMD_CALL_C1: u16 = 0x7111;
const CMD_CALL_C2: u16 = 0x7112;
const CMD_BLUETOOTH_MODE: u16 = 0x7113;
const CMD_CLEAR_BT_PAIRING: u16 = 0x7114;
const CMD_ADAT_SAMPLING: u16 = 0x7115;
const CMD_ADAT_CHANNEL: u16 = 0x7116;
/// Output level (official name `e50iiDacVoltage`).
const CMD_OUTPUT_LEVEL: u16 = 0x7117;
const CMD_BALANCE: u16 = 0x7118;
const CMD_POLARITY: u16 = 0x7119;
const CMD_DSD_FILTER: u16 = 0x711A;
const CMD_DIM_SCREEN_TIMEOUT: u16 = 0x711B;
const CMD_RESIDENT_DISPLAY: u16 = 0x711C;
const CMD_AUTO_POWER_TIMEOUT: u16 = 0x711D;
const CMD_REMOTE_LR: u16 = 0x711E;
const CMD_REMOTE_MUTE: u16 = 0x711F;
const CMD_REMOTE_C1_ACTION: u16 = 0x7120;
const CMD_REMOTE_C2_ACTION: u16 = 0x7121;
const CMD_KEY_ACTION: u16 = 0x7124;
const CMD_KEY_DOUBLE_ACTION: u16 = 0x7125;
/// Presses SEL once (official `e50iiExecuteKeyAction`).
const CMD_EXECUTE_KEY: u16 = 0x7126;
/// Presses SEL twice (official `e50iiExecuteKeyDoubleAction`).
const CMD_EXECUTE_KEY_DOUBLE: u16 = 0x7127;
const CMD_INPUT_OPTIONS: u16 = 0x7128;
const CMD_BRIGHTNESS_OPTIONS: u16 = 0x7129;
const CMD_PCM_FILTER_OPTIONS: u16 = 0x712A;
const CMD_DSD_FILTER_OPTIONS: u16 = 0x712B;
const CMD_PEQ_OPTIONS: u16 = 0x712C;
const CMD_OUTPUT_OPTIONS: u16 = 0x712D;
const CMD_SAVE_C1: u16 = 0x712E;
const CMD_SAVE_C2: u16 = 0x712F;
/// Reported by the device: a Bluetooth source is connected.
const CMD_BLUETOOTH_STATE: u16 = 0x7131;
/// The official app's PEQ preview state, 3 frames. dacctl only reads it.
const CMD_PEQ_PREVIEW_STATE: u16 = 0x7133;
/// Reported by the device: 1 while its own settings menu is open, when the official app writes nothing.
const CMD_SYSTEM_STATUS: u16 = 0x7134;
/// Reported by the device: 0 screen on, 1 off.
const CMD_SCREEN_STATE: u16 = 0x7135;
const CMD_HEARTBEAT: u16 = 0x7136;

/// Frames of the settings block.
const SETTINGS_WORDS: usize = 49;
/// The official app controls nothing below this MCU firmware (V1.52; its download page asks for V1.56).
const MIN_MCU_VERSION: u32 = 0x0152;
/// Settings block words (official parser `w`, module 72775).
const W_POWERED: usize = 0;
const W_VOLUME: usize = 9;
const W_EQ_ENABLED: usize = 13;
const W_EQ_CONFIG: usize = 14;
const W_MCU_VERSION: usize = 31;
/// The official heartbeat period.
const HEARTBEAT_MS: u32 = 1000;
/// How long the official controller waits for the echo of a write (`eF`, 5 s).
const ECHO_MS: u32 = 5000;
/// The official volume writer's gap after a volume write (`eO`, 100 ms).
const VOLUME_GAP_MS: u32 = 100;
/// Heartbeats the official sync waits for the settings block (`readTimeoutMs` 10 s): the first heartbeat after a
/// request may come at once, so 11 make at least 10 s.
const SETTINGS_TICKS: u32 = 11;
/// Heartbeats it waits for the status frames (`ew`, 15 s from the request), at least 15 s.
const STATUS_TICKS: u32 = 16;
/// Sync attempts (official `T` = [0, 400 ms]).
const ATTEMPTS: u8 = 2;
/// The official PEQ upload read goes out 350 ms after the controller is ready (`onInitialReady`).
const UPLOAD_AFTER_READY_MS: u32 = 350;
/// The official preview state reads go out 0, 500, 1500, 3500 and 7000 ms after ready (`L`), until one is
/// answered; dacctl sends the first at once and the others at these heartbeats after ready, no earlier than the
/// official times.
const PREVIEW_TICKS: [u32; 4] = [2, 3, 5, 8];
/// Heartbeats a written volume stays guarded against other reported volumes (the official app: 1.3 s).
const VOLUME_GUARD_TICKS: u32 = 2;
/// After a scene recall, the official app reads the settings again 250 ms later (`ex`, `B`).
const RECALL_REREAD_MS: u32 = 250;
/// How long the official controller waits for a settings block it reads (`readTimeoutMs`, 10 s).
const REREAD_MS: u32 = 10_000;
/// A scene recall may make the device drop off USB: the official app watches 5 s and waits up to 45 s for it.
/// The UAC switch and SEL presses use the same watch.
const RECONNECT: Reconnect = Reconnect { watch_ms: 5_000, timeout_ms: 45_000 };
/// Bands the official app shows for the E50 II. Configs keep 11; the 11th is written back as read.
const BANDS: usize = 10;
/// PEQ config slots (EQ1–EQ3); the official app creates up to 3 (`eD`) and cannot delete one.
const SLOTS: u8 = 3;
/// The longest config name the official app writes (`nt`): 14 bytes of printable ASCII.
const NAME_MAX: usize = 14;
/// Words of a config the official app writes to this PID (the 78-word codec cut to 74).
const STORED_CONFIG_WORDS: usize = 74;
/// SEL key action number that turns the display off: the official app reads nothing after it.
const ACTION_DISPLAY_OFF: u32 = 11;

/// A value check of the official settings parser, also applied to the device's reports.
#[derive(Debug, Clone, Copy)]
enum Check {
    /// Anything (name and version words).
    Any,
    Range(i32, i32),
    OneOf(&'static [i32]),
    /// −95 to 95 in steps of 5 (balance, tenths of a dB).
    Balance,
    /// Only these bits may be set.
    Bits(u32),
    /// A non-empty subset of these bits.
    Mask(u32),
}

impl Check {
    fn accepts(self, data: u32) -> bool {
        let v = data as i32;
        match self {
            Check::Any => true,
            Check::Range(min, max) => (min..=max).contains(&v),
            Check::OneOf(values) => values.contains(&v),
            Check::Balance => (-95..=95).contains(&v) && v % 5 == 0,
            Check::Bits(bits) => data & !bits == 0,
            Check::Mask(bits) => data != 0 && data & !bits == 0,
        }
    }
}

const BOOL: Check = Check::Range(0, 1);
const KEY_ACTION: Check = Check::Range(0, 16);
const SCREEN_OFF_SECONDS: &[i32] = &[0, 5, 10, 30, 60];
const STANDBY_MINUTES: &[i32] = &[0, 1, 5, 10];

/// The official parser's check of each of the 49 words; it drops the whole block when one fails.
const BLOCK: [Check; SETTINGS_WORDS] = [
    BOOL, // 0 powered
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,                       // 1–8 device name
    Check::Range(0, 149),             // 9 volume
    BOOL,                             // 10 muted
    Check::Range(0, 3),               // 11 input
    Check::Range(0, 2),               // 12 output
    Check::Bits(0xC1),                // 13 PEQ switch (bit 0)
    Check::Range(0, 2),               // 14 PEQ config
    Check::Range(0, 2),               // 15 Bluetooth mode
    BOOL,                             // 16 aptX Adaptive
    BOOL,                             // 17 Bluetooth connected
    BOOL,                             // 18 remote
    BOOL,                             // 19 UAC mode
    Check::Range(0, 2),               // 20 screen brightness
    Check::Range(0, 2),               // 21 ADAT rate
    Check::Range(0, 3),               // 22 ADAT channel
    Check::Range(0, 5),               // 23 PCM filter
    BOOL,                             // 24 DSD filter
    BOOL,                             // 25 decode mode
    Check::OneOf(STANDBY_MINUTES),    // 26 auto standby
    Check::Range(0, 16),              // 27 sample rate code
    Check::Range(0, 3),               // 28 PEQ: 0 off, n config n − 1
    BOOL,                             // 29 output level
    Check::Any,                       // 30 XMOS version
    Check::Any,                       // 31 MCU version
    Check::Any,                       // 32 Bluetooth version
    Check::Balance,                   // 33 balance
    BOOL,                             // 34 polarity
    Check::OneOf(SCREEN_OFF_SECONDS), // 35 auto screen-off
    BOOL,                             // 36 resident display
    BOOL,                             // 37 remote left/right
    BOOL,                             // 38 remote mute
    KEY_ACTION,                       // 39 SEL single
    KEY_ACTION,                       // 40 SEL double
    KEY_ACTION,                       // 41 remote C1
    KEY_ACTION,                       // 42 remote C2
    Check::Mask(15),                  // 43 input cycle
    Check::Mask(7),                   // 44 brightness cycle
    Check::Mask(63),                  // 45 PCM filter cycle
    Check::Mask(3),                   // 46 DSD filter cycle
    Check::Mask(15),                  // 47 PEQ cycle
    Check::Mask(7),                   // 48 output cycle
];

/// A value with its own command, read from one word of the settings block (official parser `w` and writers `eL`).
struct Field {
    id: SettingId,
    cmd: u16,
    word: usize,
}

const FIELDS: &[Field] = &[
    Field { id: SettingId::Power, cmd: CMD_POWER, word: W_POWERED },
    Field { id: SettingId::Volume, cmd: CMD_VOLUME, word: W_VOLUME },
    Field { id: SettingId::Mute, cmd: CMD_MUTE, word: 10 },
    Field { id: SettingId::Input, cmd: CMD_INPUT, word: 11 },
    Field { id: SettingId::Output, cmd: CMD_OUTPUT, word: 12 },
    Field { id: SettingId::BluetoothMode, cmd: CMD_BLUETOOTH_MODE, word: 15 },
    Field { id: SettingId::BluetoothAptx, cmd: CMD_APTX, word: 16 },
    Field { id: SettingId::BluetoothConnected, cmd: CMD_BLUETOOTH_STATE, word: 17 },
    Field { id: SettingId::RemoteControl, cmd: CMD_REMOTE, word: 18 },
    Field { id: SettingId::UacMode, cmd: CMD_UAC_MODE, word: 19 },
    Field { id: SettingId::ScreenBrightness, cmd: CMD_SCREEN_BRIGHTNESS, word: 20 },
    Field { id: SettingId::AdatRate, cmd: CMD_ADAT_SAMPLING, word: 21 },
    Field { id: SettingId::AdatChannel, cmd: CMD_ADAT_CHANNEL, word: 22 },
    Field { id: SettingId::DigitalFilter, cmd: CMD_PCM_FILTER, word: 23 },
    Field { id: SettingId::DsdFilter, cmd: CMD_DSD_FILTER, word: 24 },
    Field { id: SettingId::LineOutMode, cmd: CMD_LINE_MODE, word: 25 },
    Field { id: SettingId::AutoStandby, cmd: CMD_AUTO_POWER_TIMEOUT, word: 26 },
    Field { id: SettingId::SampleRate, cmd: CMD_GET_SAMPLING, word: 27 },
    Field { id: SettingId::Gain, cmd: CMD_OUTPUT_LEVEL, word: 29 },
    Field { id: SettingId::Balance, cmd: CMD_BALANCE, word: 33 },
    Field { id: SettingId::Polarity, cmd: CMD_POLARITY, word: 34 },
    Field { id: SettingId::ScreenTimeout, cmd: CMD_DIM_SCREEN_TIMEOUT, word: 35 },
    Field { id: SettingId::ResidentDisplay, cmd: CMD_RESIDENT_DISPLAY, word: 36 },
    Field { id: SettingId::RemoteLrMode, cmd: CMD_REMOTE_LR, word: 37 },
    Field { id: SettingId::RemoteMuteMode, cmd: CMD_REMOTE_MUTE, word: 38 },
    Field { id: SettingId::KeyAction, cmd: CMD_KEY_ACTION, word: 39 },
    Field { id: SettingId::KeyDoubleAction, cmd: CMD_KEY_DOUBLE_ACTION, word: 40 },
    Field { id: SettingId::RemoteC1Action, cmd: CMD_REMOTE_C1_ACTION, word: 41 },
    Field { id: SettingId::RemoteC2Action, cmd: CMD_REMOTE_C2_ACTION, word: 42 },
    Field { id: SettingId::InputOptions, cmd: CMD_INPUT_OPTIONS, word: 43 },
    Field { id: SettingId::BrightnessOptions, cmd: CMD_BRIGHTNESS_OPTIONS, word: 44 },
    Field { id: SettingId::PcmFilterOptions, cmd: CMD_PCM_FILTER_OPTIONS, word: 45 },
    Field { id: SettingId::DsdFilterOptions, cmd: CMD_DSD_FILTER_OPTIONS, word: 46 },
    Field { id: SettingId::PeqOptions, cmd: CMD_PEQ_OPTIONS, word: 47 },
    Field { id: SettingId::OutputOptions, cmd: CMD_OUTPUT_OPTIONS, word: 48 },
];

fn field(id: SettingId) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.id == id)
}

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// In the official buttons' order (USB, BT, OPT, COAX, `oG`); the values are the device's.
const INPUTS: &[Choice] = &[
    choice(0, "usb", "USB"),
    choice(3, "bluetooth", "Bluetooth"),
    choice(1, "optical", "Optical"),
    choice(2, "coaxial", "Coaxial"),
];

/// The official "Output port" names.
const OUTPUTS: &[Choice] =
    &[choice(0, "rca_se", "RCA (SE)"), choice(1, "trs_bal", "TRS (BAL)"), choice(2, "rca_trs", "RCA + TRS (SE + BAL)")];

/// The official "Decode Mode" names.
const LINE_MODES: &[Choice] = &[
    choice(0, "preamp_adjustable", "Preamp Mode (Adjustable Volume)"),
    choice(1, "dac_fixed_0db", "DAC Mode (Fixed 0 dB)"),
];

/// In the official order: UAC 2.0 first.
const UAC_MODES: &[Choice] = &[choice(0, "uac2", "UAC 2.0"), choice(1, "uac1", "UAC 1.0")];

const BLUETOOTH_MODES: &[Choice] =
    &[choice(0, "on", "On"), choice(1, "input_only", "On for Bluetooth Input Only"), choice(2, "off", "Bluetooth Off")];

/// The official status line: connected or not, and "Off" while Bluetooth is off (computed, not a device code).
const BLUETOOTH_STATES: &[Choice] =
    &[choice(0, "disconnected", "Disconnected"), choice(1, "connected", "Connected"), choice(2, "off", "Off")];
const BLUETOOTH_STATE_OFF: i32 = 2;

const ADAT_RATES: &[Choice] = &[
    choice(0, "ada1", "44.1 / 48 kHz (AdA1)"),
    choice(1, "ada2", "88.2 / 96 kHz (AdA2)"),
    choice(2, "ada4", "176.4 / 192 kHz (AdA4)"),
];

const ADAT_CHANNELS: &[Choice] = &[
    choice(0, "ch_1_2", "1 + 2"),
    choice(1, "ch_3_4", "3 + 4"),
    choice(2, "ch_5_6", "5 + 6"),
    choice(3, "ch_7_8", "7 + 8"),
];

/// The official names (English).
const PCM_FILTERS: &[Choice] = &[
    choice(0, "f1", "F-1 · Sharp Roll-Off"),
    choice(1, "f2", "F-2 · Slow Roll-Off"),
    choice(2, "f3", "F-3 · SD Sharp Roll-Off"),
    choice(3, "f4", "F-4 · SD Slow Roll-Off"),
    choice(4, "f5", "F-5 · Super Slow Roll-Off"),
    choice(5, "f6", "F-6 · LD Short Delay"),
];

const DSD_FILTERS: &[Choice] = &[choice(0, "f1", "F-1 · 37 kHz"), choice(1, "f2", "F-2 · 65 kHz")];

/// Low 2.6 / 5.3 Vrms, high 5.6 / 11.3 Vrms (single-ended / balanced, product page).
const OUTPUT_LEVELS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

const POLARITIES: &[Choice] = &[choice(0, "normal", "Standard"), choice(1, "inverted", "Inverted")];

/// L-1 to L-3.
const BRIGHTNESS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];

/// Seconds, as the device stores them; in the official app's order.
const SCREEN_TIMEOUTS: &[Choice] = &[
    choice(5, "5s", "5 s"),
    choice(10, "10s", "10 s"),
    choice(30, "30s", "30 s"),
    choice(60, "60s", "60 s"),
    choice(0, "never", "Never"),
];

const RESIDENT_DISPLAYS: &[Choice] = &[choice(0, "volume", "Volume"), choice(1, "sample_rate", "Sample Rate")];

/// Minutes, as the device stores them; in the official app's order.
const STANDBY_TIMES: &[Choice] = &[
    choice(1, "1min", "1 min"),
    choice(5, "5min", "5 min"),
    choice(10, "10min", "10 min"),
    choice(0, "never", "Never"),
];

const REMOTE_ARROWS: &[Choice] =
    &[choice(0, "input_output", "Switch Input / Output"), choice(1, "prev_next_track", "Previous / Next Track")];

/// The official selector offers these two on a real device (its simulator adds play / pause, which the
/// controller refuses).
const REMOTE_MUTES: &[Choice] = &[choice(0, "mute", "Mute"), choice(1, "adaptive", "Adaptive Media / Mute")];

/// What the SEL key and the remote's C1 and C2 do, numbered as the device stores them (official list `V`).
const KEY_ACTIONS: &[Choice] = &[
    choice(0, "input", "Switch Input"),
    choice(1, "brightness", "Switch Brightness"),
    choice(2, "switch_filter", "Switch Filter"),
    choice(3, "switch_output_port", "Switch Output Port"),
    choice(4, "switch_peq_config", "Switch PEQ Configuration"),
    choice(5, "scene_c1", "Scene C1"),
    choice(6, "scene_c2", "Scene C2"),
    choice(7, "switch_scene", "Switch Scene"),
    choice(8, "display_mode", "Switch Resident Display"),
    choice(9, "switch_polarity", "Switch Polarity"),
    choice(10, "switch_adat_channel", "Switch ADAT Receive Channel"),
    choice(11, "display_off", "Turn Display Off"),
    choice(12, "mute", "Mute"),
    choice(13, "play_pause", "Play / Pause"),
    choice(14, "previous_track", "Previous Track"),
    choice(15, "next_track", "Next Track"),
    choice(16, "none", "No Function"),
];

/// The cycle range bits, in the official dialog's order (`o6`).
const INPUT_BITS: &[Choice] = &[
    choice(1, "usb", "USB"),
    choice(8, "bluetooth", "Bluetooth"),
    choice(4, "optical", "Optical"),
    choice(2, "coaxial", "Coaxial"),
];
const BRIGHTNESS_BITS: &[Choice] = &[choice(1, "l1", "L-1"), choice(1 << 1, "l2", "L-2"), choice(1 << 2, "l3", "L-3")];
const PCM_FILTER_BITS: &[Choice] = &[
    choice(1, "f1", "F-1 · Sharp Roll-Off"),
    choice(1 << 1, "f2", "F-2 · Slow Roll-Off"),
    choice(1 << 2, "f3", "F-3 · SD Sharp Roll-Off"),
    choice(1 << 3, "f4", "F-4 · SD Slow Roll-Off"),
    choice(1 << 4, "f5", "F-5 · Super Slow Roll-Off"),
    choice(1 << 5, "f6", "F-6 · LD Short Delay"),
];
const DSD_FILTER_BITS: &[Choice] = &[choice(1, "f1", "F-1 · 37 kHz"), choice(1 << 1, "f2", "F-2 · 65 kHz")];
const OUTPUT_BITS: &[Choice] =
    &[choice(1, "se", "SE"), choice(1 << 1, "bal", "BAL"), choice(1 << 2, "se_bal", "SE + BAL")];
const PEQ_BITS: &[Choice] = &[
    choice(1, "off", "OFF"),
    choice(1 << 1, "eq1", "EQ1"),
    choice(1 << 2, "eq2", "EQ2"),
    choice(1 << 3, "eq3", "EQ3"),
];

/// The three PEQ configs, as the official app's selector names them.
const CONFIGS: &[Choice] = &[choice(0, "eq1", "EQ1"), choice(1, "eq2", "EQ2"), choice(2, "eq3", "EQ3")];

const SCENES: &[Choice] = &[choice(0, "c1", "C1"), choice(1, "c2", "C2")];
const SEL_PRESSES: &[Choice] = &[choice(0, "single_click", "Single-click"), choice(1, "double_click", "Double-click")];
const CLEAR_ALL: &[Choice] = &[choice(0, "clear_all", "Clear All")];

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const fn mask(id: SettingId, label: &'static str, bits: &'static [Choice]) -> SettingSpec {
    spec(id, label, SettingKind::Mask { bits, min_set: 1 })
}

/// The official labels (English), in the order of the official home screen.
const E50_II_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Power, "Power", SettingKind::Toggle),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    // Tenths of a dB: 0.5 dB steps down to −50 dB, 1 dB below (the device has no −50.5 dB).
    SettingSpec {
        id: SettingId::Volume,
        label: "Volume",
        kind: SettingKind::Range { min: -990, max: 0, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::SampleRate, "Sample Rate", SettingKind::Status(Status::SampleRate)),
    spec(SettingId::Input, "Input", SettingKind::Choice(INPUTS)),
    spec(SettingId::UacMode, "USB Audio Mode", SettingKind::Choice(UAC_MODES)),
    spec(SettingId::BluetoothMode, "Bluetooth Switch", SettingKind::Choice(BLUETOOTH_MODES)),
    spec(SettingId::BluetoothAptx, "aptX Adaptive", SettingKind::Toggle),
    spec(SettingId::BluetoothConnected, "Bluetooth Status", SettingKind::Status(Status::Choices(BLUETOOTH_STATES))),
    spec(SettingId::AdatRate, "ADAT Sample-rate Mode", SettingKind::Choice(ADAT_RATES)),
    spec(SettingId::AdatChannel, "ADAT Receive Channel", SettingKind::Choice(ADAT_CHANNELS)),
    spec(SettingId::Output, "Output Port", SettingKind::Choice(OUTPUTS)),
    spec(SettingId::LineOutMode, "Decode Mode", SettingKind::Choice(LINE_MODES)),
    spec(SettingId::Gain, "Output Level", SettingKind::Choice(OUTPUT_LEVELS)),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5 dB" … "R 9.5 dB").
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::Polarity, "Polarity", SettingKind::Choice(POLARITIES)),
    spec(SettingId::DigitalFilter, "PCM Filter", SettingKind::Choice(PCM_FILTERS)),
    spec(SettingId::DsdFilter, "DSD Filter", SettingKind::Choice(DSD_FILTERS)),
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Choice(BRIGHTNESS)),
    spec(SettingId::ScreenTimeout, "Auto Screen-off Time", SettingKind::Choice(SCREEN_TIMEOUTS)),
    spec(SettingId::ResidentDisplay, "Resident Display", SettingKind::Choice(RESIDENT_DISPLAYS)),
    spec(SettingId::AutoStandby, "Auto Standby", SettingKind::Choice(STANDBY_TIMES)),
    spec(SettingId::RemoteControl, "Remote Control", SettingKind::Toggle),
    spec(SettingId::RemoteLrMode, "Remote Left/Right Buttons", SettingKind::Choice(REMOTE_ARROWS)),
    spec(SettingId::RemoteMuteMode, "Remote Mute Button", SettingKind::Choice(REMOTE_MUTES)),
    spec(SettingId::RemoteC1Action, "Remote C1", SettingKind::Choice(KEY_ACTIONS)),
    spec(SettingId::RemoteC2Action, "Remote C2", SettingKind::Choice(KEY_ACTIONS)),
    spec(SettingId::KeyAction, "SEL Single-click", SettingKind::Choice(KEY_ACTIONS)),
    spec(SettingId::KeyDoubleAction, "SEL Double-click", SettingKind::Choice(KEY_ACTIONS)),
    mask(SettingId::InputOptions, "Input Cycle Range", INPUT_BITS),
    mask(SettingId::BrightnessOptions, "Brightness Cycle Range", BRIGHTNESS_BITS),
    mask(SettingId::PcmFilterOptions, "PCM Filter Range", PCM_FILTER_BITS),
    mask(SettingId::DsdFilterOptions, "DSD Filter Range", DSD_FILTER_BITS),
    mask(SettingId::OutputOptions, "Output-port Range", OUTPUT_BITS),
    mask(SettingId::PeqOptions, "PEQ Configuration Range", PEQ_BITS),
];

/// The official Bluetooth pairing confirmation (`homeDx5iiBluetoothClearConfirmTitle`,
/// `homeE50iiBluetoothClearConfirmBody`, `homeE50iiClearAll`).
const BT_CLEAR: Confirm = Confirm {
    title: "Clear Bluetooth pairing records?",
    body: "This removes all pairing records and disconnects Bluetooth. Connection mode and codec settings remain unchanged.",
    button: "Clear All",
};
/// The official scene save confirmation (`homeDx1NextSceneSaveConfirmTitle`, `homeE50iiSceneSaveDescription`,
/// `homeDx1NextConfirmSave`); `{choice}` is the scene.
const SCENE_SAVE: Confirm = Confirm {
    title: "Save to {choice}",
    body: "The current main device settings will be saved. Mute, Bluetooth pairing records, and remote control and SEL button functions will not be saved. PEQ saves only the local OFF/EQ1/EQ2/EQ3 selection.",
    button: "Save",
};
/// dacctl's: the official app switches without asking.
const UAC_SWITCH: Confirm = Confirm {
    title: "Switch the USB audio mode?",
    body: "The E50 II restarts its USB connection in the new mode, so playback stops. dacctl waits up to 45 s for it to come back and reads it again.",
    button: "Switch",
};
/// dacctl's: the official app switches without asking.
const DAC_MODE: Confirm = Confirm {
    title: "Switch to DAC mode (fixed 0 dB)?",
    body: "The outputs play at a fixed 0 dB, full level, and the volume is locked. Lower the volume on the connected amplifier or speakers first.",
    button: "Switch",
};
/// dacctl's, in DAC mode only: the official app switches without asking.
const OUTPUT_AT_FULL_LEVEL: Confirm = Confirm {
    title: "Turn on an output at 0 dB?",
    body: "DAC mode fixes the outputs at 0 dB, full level: the output you turn on plays at full level at once. Lower the volume on the equipment connected to it first.",
    button: "Turn On",
};

const E50_II_ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::SelPress,
        label: "Press SEL",
        choices: SEL_PRESSES,
        confirm: None,
        after: AfterAction::Reconnect(RECONNECT),
    },
    ActionSpec {
        id: ActionId::BtPairingClear,
        label: "Bluetooth Pairing Records",
        choices: CLEAR_ALL,
        confirm: Some(BT_CLEAR),
        after: AfterAction::Nothing,
    },
    ActionSpec {
        id: ActionId::SceneRecall,
        label: "Recall Scene",
        choices: SCENES,
        confirm: None,
        after: AfterAction::Reconnect(RECONNECT),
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

/// The official home screen (`o9`): the product panel with the SEL key, the volume panel, the input and output
/// tabs, the display and advanced tabs, the cycle range dialog and the scenes card. The PEQ switch and config
/// are in the EQ panel.
const E50_II_SECTIONS: &[Section] = &[
    Section {
        key: "sel_control",
        label: "SEL Touch Control",
        note: "Single-click or double-click SEL to run the action assigned to it",
        items: &[SectionItem::Action(ActionId::SelPress)],
    },
    Section {
        key: "volume",
        label: "Volume",
        note: "",
        items: &[
            s(SettingId::Power),
            s(SettingId::Mute),
            s(SettingId::Volume),
            s(SettingId::SampleRate),
            s(SettingId::Input),
        ],
    },
    Section { key: "input_settings", label: "Input Settings", note: "", items: &[s(SettingId::UacMode)] },
    Section {
        key: "bluetooth",
        label: "Bluetooth",
        note: "Configure Bluetooth availability, codec, and pairing records.",
        items: &[
            s(SettingId::BluetoothMode),
            s(SettingId::BluetoothAptx),
            s(SettingId::BluetoothConnected),
            SectionItem::Action(ActionId::BtPairingClear),
        ],
    },
    Section {
        key: "optical_input",
        label: "Optical Input",
        note: "The device detects S/PDIF or ADAT automatically. The channel settings apply to ADAT only.",
        items: &[s(SettingId::AdatRate), s(SettingId::AdatChannel)],
    },
    Section {
        key: "output_settings",
        label: "Output Settings",
        note: "",
        items: &[
            s(SettingId::Output),
            s(SettingId::LineOutMode),
            s(SettingId::Gain),
            s(SettingId::Balance),
            s(SettingId::Polarity),
            s(SettingId::DigitalFilter),
            s(SettingId::DsdFilter),
        ],
    },
    Section {
        key: "display_settings",
        label: "Display Settings",
        note: "",
        items: &[s(SettingId::ScreenBrightness), s(SettingId::ScreenTimeout), s(SettingId::ResidentDisplay)],
    },
    Section {
        key: "advanced_settings",
        label: "Advanced Settings",
        note: "",
        items: &[
            s(SettingId::AutoStandby),
            s(SettingId::RemoteControl),
            s(SettingId::RemoteLrMode),
            s(SettingId::RemoteMuteMode),
            s(SettingId::RemoteC1Action),
            s(SettingId::RemoteC2Action),
            s(SettingId::KeyAction),
            s(SettingId::KeyDoubleAction),
        ],
    },
    Section {
        key: "cycle_range",
        label: "Cycle Range",
        note: "Keep at least one item in each cycle range",
        items: &[
            s(SettingId::InputOptions),
            s(SettingId::BrightnessOptions),
            s(SettingId::PcmFilterOptions),
            s(SettingId::DsdFilterOptions),
            s(SettingId::OutputOptions),
            s(SettingId::PeqOptions),
        ],
    },
    Section {
        key: "scenes",
        label: "Scenes",
        note: "",
        items: &[SectionItem::Action(ActionId::SceneRecall), SectionItem::Action(ActionId::SceneSave)],
    },
];

// Why something cannot change now, the official app's words where it has them.
/// The official sync screen (`syncingDeviceState`).
const SYNCING: &str = "Syncing device state...";
/// The official sync failure (`runtimeDeviceConfigReadFailed`).
const SYNC_FAILED: &str = "Failed to read device config. Click refresh and try again.";
/// The official low firmware screen (`firmwareCompatibilityE50iiLowVersionMessage`).
const LOW_FIRMWARE: &str =
    "This firmware version does not support device controls. Update to V1.52 or later, then reconnect the device.";
/// The official lock while the device's menu is open (`runtimeE50iiSettingsLocked`).
const MENU_OPEN: &str = "Exit the device system settings before making changes";
/// The official standby lock (`runtimeDx5iiStandbyLocked`).
const STANDBY: &str = "Wake the device before changing settings";
/// The official DAC mode notice (`homeE50iiDacFixedNotice`).
const DAC_FIXED: &str = "DAC mode is fixed at 0 dB. Volume is locked, but mute remains available.";
/// The official DSD filter tooltip (`homeE50iiDsdFilterHighOutputLocked`).
const DSD_HIGH: &str = "High output level is fixed to DSD F-1; switch to Low to choose a filter";
/// dacctl's (the official switch is greyed out without a word).
const APTX_BT_OFF: &str = "Bluetooth is off; turn it on to change aptX Adaptive";
/// The official limit (`devicePeqLocal_7c3fdc5f`, max 3).
const CONFIGS_FULL: &str = "Local configs have reached the device limit (max 3). Overwrite an existing config instead.";
const CONFIGS_UNKNOWN: &str = "the E50 II's PEQ configs have not arrived yet";

/// The official app's empty band.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official app clamps them, for its 10 E50 II bands. As on the DX5 II, dacctl writes no
/// positive preamp and lets users choose peaking bands only (filter types 2–5 are kept as read, see
/// [`peq::FILTER_CODES`]). The device computes its own coefficients; the sample rate is for drawing only.
static E50_II_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 20.0, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; BANDS],
    presets: &[],
    filter_types: &peq::EDITABLE_FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2] }),
};

fn open_e50_ii() -> Box<dyn Driver> {
    Box::new(E50IiDriver::new())
}

/// TOPPING E50 II (`docs/protocols/topping/e50-ii.md`).
pub static E50_II: DeviceModel = DeviceModel {
    id: "topping.e50-ii",
    vendor: "TOPPING",
    name: "E50 II",
    verified: false,
    hid_ids: &[],
    product_names: &["E50II$"],
    name_filters: &[APP_FILTER],
    settings: E50_II_SETTINGS,
    eq: Some(&E50_II_EQ),
    open: open_e50_ii,
};

/// A frame sent without waiting for anything, as the official app sends every frame of its connect.
fn write(cmd: u16, data: u32, settle_ms: u32) -> Request {
    send(Frame::write(cmd, data), LAYOUT, settle_ms)
}

fn read(cmd: u16, settle_ms: u32) -> Request {
    send(Frame::read(cmd), LAYOUT, settle_ms)
}

/// The device's echo of a single-value write as the official controller waits for it (`eP`): the same command and
/// value in a single frame of any protocol type, numbered 0 or 1 (the frame number is not compared). The official
/// controller does not fail when it does not come, so neither does the runner ([`ReplyMatch::Optional`]).
fn echo(cmd: u16, data: u32) -> ReplyMatch {
    let [hi, lo] = cmd.to_be_bytes();
    let mut bytes = vec![(0, 0x22), (1, 0x33), (3, 1), (5, hi), (6, lo)];
    bytes.extend(data.to_be_bytes().into_iter().enumerate().map(|(i, b)| (7 + i, b)));
    ReplyMatch::Optional(Box::new(ReplyMatch::Bytes { report_id: 0, bytes }))
}

/// A write as the official controller sends it (`eP`, `eI`): one frame, then up to 5 s for the device's echo, not
/// sent again.
fn echoed(cmd: u16, data: u32, settle_ms: u32) -> Request {
    confirmed(Frame::write(cmd, data).packet(LAYOUT), echo(cmd, data), ECHO_MS, settle_ms)
}

/// The settings read the official controller makes when a write's echo does not come (`ex`, `2zmg:842–850`): it
/// waits up to 10 s for the block and tries again on failure (700 ms, then 1500 ms later), three times in all. Here
/// the first frame of a block answers it, and a read that goes unanswered three times is reported.
fn reread() -> Request {
    let [hi, lo] = CMD_GET_SETTINGS.to_be_bytes();
    let block = ReplyMatch::Bytes {
        report_id: 0,
        bytes: vec![(0, 0x22), (1, 0x33), (3, SETTINGS_WORDS as u8), (5, hi), (6, lo)],
    };
    Request { retries: 2, ..confirmed(Frame::read(CMD_GET_SETTINGS).packet(LAYOUT), block, REREAD_MS, 0) }
}

/// The volume in tenths of a dB for a device value (official `m`): 0 is 0 dB, 1–100 are −0.5 to −50 dB, 101–149
/// are −51 to −99 dB.
fn volume_tenths(raw: u32) -> i32 {
    match raw {
        0 => 0,
        1..=100 => -5 * raw as i32,
        _ => -10 * (raw.min(149) as i32 - 50),
    }
}

/// The device value for a volume in tenths of a dB (official `p`, after clamping to −99–0 dB as `f` does): 0.5 dB
/// steps down to −50 dB, rounded to 1 dB below.
fn volume_value(tenths: i32) -> u32 {
    let db = f64::from(tenths.clamp(-990, 0)) / 10.0;
    let value = if db >= -50.0 { (-2.0 * db).round() } else { (-db + 50.0).round() };
    value.clamp(0.0, 149.0) as u32
}

/// Sample rate codes in Hz (official table `o`, module 72775): 0 none, PCM to 768 kHz, then DSD.
const SAMPLE_RATES: [i32; 17] = [
    0, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000, 2_822_400, 5_644_800,
    11_289_600, 22_579_200, 45_158_400, 49_152_000,
];

/// The highest ADAT channel pair the official app offers for a rate (`A`): AdA4 one, AdA2 two, AdA1 four.
fn adat_max_channel(rate: u32) -> u32 {
    match rate {
        2 => 0,
        1 => 1,
        _ => 3,
    }
}

/// A config's first [`BANDS`] bands as one EQ, when both channels are on and alike. The band count
/// stored in the config is not checked: the official app shows 10 bands on the E50 II whatever it says.
fn shown_eq(config: &PeqConfig, slot: u8) -> Option<Eq> {
    PeqConfig { filter_num: BANDS as u8, ..config.clone() }.linked_eq(BANDS, slot)
}

/// The official E50 II save timing on the frames of [`peq::runtime_writes`] (same frames, DX5 II waits):
/// 60 ms after selecting the config, the preamps back to back, 10 ms after every second band and 20 ms
/// after the last.
fn retime(mut requests: Vec<Request>) -> Vec<Request> {
    const HEAD: usize = 5;
    for (i, request) in requests.iter_mut().enumerate() {
        request.settle_ms = match i {
            0 => 60,
            1..HEAD => 0,
            _ => {
                let (band, param) = ((i - HEAD) / 10, (i - HEAD) % 10);
                match (param, band) {
                    (9, b) if b == peq::BANDS - 1 => 20,
                    (9, b) if b % 2 == 1 => 10,
                    _ => 0,
                }
            }
        };
    }
    requests
}

/// A config name as the official app cleans one up (`nt`): trimmed, without control characters and anything
/// outside printable ASCII, cut to `max` bytes.
fn clean_name(name: &str, max: usize) -> String {
    name.trim().chars().filter(|c| (' '..='~').contains(c)).take(max).collect()
}

/// A config name no other config has, as the official app makes one (`eE`): the cleaned name, or the cleaned
/// `fallback`; on a clash (letter case and spaces around aside) the name without a trailing "(n)", cut to fit
/// "(1)", "(2)" … `others` are the names to avoid.
fn unique_name(name: &str, others: &[String], fallback: &str) -> String {
    let key = |n: &str| n.trim().to_lowercase();
    let taken = |n: &str| others.iter().any(|o| !key(o).is_empty() && key(o) == key(n));
    let fallback = Some(clean_name(fallback, NAME_MAX)).filter(|f| !f.is_empty()).unwrap_or_else(|| "Config".into());
    let name = Some(clean_name(name, NAME_MAX)).filter(|n| !n.is_empty()).unwrap_or_else(|| fallback.clone());
    if !taken(&name) {
        return name;
    }
    // The official `eM`: the name before a trailing "(digits)".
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
        let head = Some(clean_name(&base, room))
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| fallback[..room.min(fallback.len())].to_owned());
        let candidate = format!("{head}{suffix}");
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

/// The official rename (`tz`): the config number the device gets (`iR`, `0x110C`), 50 ms, the name in 4 frames
/// (`0x110D`, `total 4`, `cur` 0–3), 80 ms. Nothing waits for an answer.
fn rename_requests(device_slot: u32, name: &str) -> Vec<Request> {
    let mut out = vec![write(cmd::RENAME_CONFIG_INDEX, device_slot, 50)];
    let words = name_words(name);
    out.extend(words.iter().enumerate().map(|(i, &w)| {
        let settle = if i + 1 == words.len() { 80 } else { 0 };
        send(Frame::write(cmd::RENAME_CONFIG_NAME, w).at(4, i as u8), LAYOUT, settle)
    }));
    out
}

/// Collects the 49 settings frames as the official collector does (module 4039): a frame numbered 0 starts a
/// 0-based block, one numbered 1 a 1-based block (or starts it again), and frames fill their place in any order.
#[derive(Debug, Default)]
struct BlockCollector {
    base: Option<u8>,
    words: Vec<Option<u32>>,
}

impl BlockCollector {
    fn push(&mut self, frame: &Frame) -> Option<Vec<u32>> {
        if usize::from(frame.total) != SETTINGS_WORDS {
            return None;
        }
        match (frame.cur, self.base) {
            (0, _) => self.start(0),
            (1, None | Some(1)) => self.start(1),
            _ => {}
        }
        let base = self.base?;
        let at = usize::from(frame.cur.checked_sub(base)?);
        *self.words.get_mut(at)? = Some(frame.data);
        let words: Option<Vec<u32>> = self.words.iter().copied().collect();
        if words.is_some() {
            self.reset();
        }
        words
    }

    fn start(&mut self, base: u8) {
        self.base = Some(base);
        self.words = vec![None; SETTINGS_WORDS];
    }

    fn reset(&mut self) {
        self.base = None;
        self.words.clear();
    }
}

/// Collects the 3 frames of the PEQ preview state as the official handler does: numbered 0–2 in order, a repeat
/// of an earlier frame tolerated, anything else starting over.
#[derive(Debug, Default)]
struct PreviewCollector {
    words: [u32; 3],
    next: u8,
}

impl PreviewCollector {
    fn push(&mut self, frame: &Frame) -> Option<[u32; 3]> {
        if frame.total != 3 || frame.cur > 2 {
            self.next = 0;
            return None;
        }
        if frame.cur == 0 {
            self.words[0] = frame.data;
            self.next = 1;
            return None;
        }
        if frame.cur < self.next && self.words[usize::from(frame.cur)] == frame.data {
            return None;
        }
        if frame.cur != self.next {
            self.next = 0;
            return None;
        }
        self.words[usize::from(frame.cur)] = frame.data;
        self.next = frame.cur + 1;
        if self.next < 3 {
            return None;
        }
        self.next = 0;
        Some(self.words)
    }
}

/// What one connect has seen and done so far: the official controller's sync (`eC`, `ew`).
#[derive(Debug, Default)]
struct Round {
    /// Settings reads sent (official attempts at 0 and 400 ms).
    attempt: u8,
    /// The clock when the last one went out.
    attempt_tick: u32,
    /// A settings block the official parser accepts arrived since then.
    block: bool,
    /// `0x7134` and `0x7135` arrived since then.
    status_seen: bool,
    screen_seen: bool,
    /// The official controller would be ready: writes may go out.
    ready: bool,
    ready_tick: u32,
    /// Both attempts failed (the official "incomplete" state).
    failed: bool,
    /// An upload frame came in this connect.
    upload_seen: bool,
    /// Preview state reads sent since ready.
    preview_reads: usize,
}

/// Driver for the E50 II.
#[derive(Debug, Default)]
pub struct E50IiDriver {
    firmware: Option<String>,
    /// Whether the MCU firmware is one the official app controls (V1.52 or later).
    supported: Option<bool>,
    /// Last values of the single-value commands, from the settings block, the device's reports and writes.
    raw: BTreeMap<u16, u32>,
    /// `0x7134` = 1: the device's own settings menu is open.
    menu_open: bool,
    eq_enabled: Option<bool>,
    /// The PEQ config in use as the official store numbers it (from 0, in the order of the upload), kept by the
    /// device while the PEQ is off too.
    slot: Option<u8>,
    /// The number the device last reported for it (settings block, `0x1206`, `0x110E`), as it came.
    device_slot: Option<u32>,
    /// Whether the device counts its PEQ configs from 1, as the official store guesses from the upload header
    /// (`"one"`, `3er7:6875–6882`): then its writes add 1 (`iR`) and its reads take 1 away (`ik`). From 0 until the
    /// header says otherwise.
    config_base_one: bool,
    /// The echo the first request of the last write or action waits for, until it comes.
    echo_wait: Option<(u16, u32)>,
    /// Whether the next call after that write's first request should look for its echo.
    echo_check: bool,
    configs: Option<Vec<Option<PeqConfig>>>,
    upload: ConfigUpload,
    block: BlockCollector,
    preview: PreviewCollector,
    /// Whether the official app's PEQ preview is active on the device, once read.
    preview_active: Option<bool>,
    warned_block: bool,
    warned_preview: bool,
    warned_config: Option<u8>,
    /// A volume dacctl wrote and the clock then: other volumes the device reports are dropped for a while (the
    /// official app: 1.3 s after each write).
    volume_guard: Option<(u32, u32)>,
    /// Set by [`Driver::init_requests`], which sends `0x1101`: a new connect starts with whatever comes next.
    init_pending: Cell<bool>,
    /// The rest of the connect, handed out one request at a time.
    sequence: Sequence,
    round: Round,
    /// Heartbeats since the driver was opened: `take_requests` calls that follow neither a request handed out by
    /// the sequence nor one of dacctl's own writes.
    ticks: u32,
    /// Requests of writes and actions that the runner has not sent yet, so that their calls are not ticks.
    own: u32,
    /// Values last reported to the platform, to report only changes.
    reported: BTreeMap<SettingId, i32>,
    /// Updates learned outside `handle_input` (on a heartbeat), reported with the next input.
    pending: Vec<Update>,
}

impl E50IiDriver {
    pub fn new() -> E50IiDriver {
        E50IiDriver::default()
    }

    /// Starts a new connect once [`Driver::init_requests`] has handed out `0x1101`: the rest of the official connect
    /// sequence, then the settings read.
    fn begin_round_if_pending(&mut self) {
        if self.init_pending.replace(false) {
            self.round = Round::default();
            self.own = 0;
            self.block.reset();
            self.preview = PreviewCollector::default();
            self.preview_active = None;
            self.warned_preview = false;
            self.sequence.restart([
                write(cmd::AGREEMENT_CONFIG, 1, 100),
                read(cmd::MCU_EQ_ENABLE_STATE, 250),
                read(CMD_GET_SETTINGS, 0),
            ]);
        }
    }

    /// A settings read went out: an official sync attempt starts, counting only the status frames from now on.
    fn start_attempt(&mut self) {
        let round = &mut self.round;
        round.attempt += 1;
        round.attempt_tick = self.ticks;
        round.block = false;
        round.status_seen = false;
        round.screen_seen = false;
    }

    /// The current sync attempt failed: the official app tries once more, then gives up ("incomplete").
    fn fail_attempt(&mut self, updates: &mut Vec<Update>) {
        if self.round.ready || self.round.failed {
            return;
        }
        if self.round.attempt < ATTEMPTS {
            // The official retry 400 ms later; this one goes out with the next request or heartbeat.
            self.sequence.extend([read(CMD_GET_SETTINGS, 0)]);
            // Until it goes out, no deadline runs.
            self.round.attempt_tick = u32::MAX;
            return;
        }
        self.round.failed = true;
        if !self.warned_block {
            updates.push(Update::Warning(
                "The E50 II did not send its settings and status as its official app expects, so dacctl changes nothing. Re-read to try again."
                    .into(),
            ));
        }
    }

    /// A heartbeat went by (about a second): the official deadlines and the preview reads.
    fn tick(&mut self, updates: &mut Vec<Update>) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.volume_guard.is_some_and(|(_, at)| self.ticks.wrapping_sub(at) >= VOLUME_GUARD_TICKS) {
            self.volume_guard = None;
        }
        let round = &self.round;
        if round.attempt > 0 && round.attempt_tick != u32::MAX && !round.ready && !round.failed {
            let age = self.ticks.wrapping_sub(round.attempt_tick);
            let blocked = self.supported == Some(false);
            if !blocked && ((!round.block && age >= SETTINGS_TICKS) || age >= STATUS_TICKS) {
                self.fail_attempt(updates);
            }
        }
        if self.round.ready && self.preview_active.is_none() {
            let since = self.ticks.wrapping_sub(self.round.ready_tick);
            if let Some(&at) = PREVIEW_TICKS.get(self.round.preview_reads - 1)
                && since >= at
            {
                self.round.preview_reads += 1;
                self.sequence.extend([read(CMD_PEQ_PREVIEW_STATE, 0)]);
            }
        }
    }

    /// The official controller is ready once the block is read, the firmware is supported and both status frames
    /// came: then the preview state read, and 350 ms later the PEQ configs.
    fn check_ready(&mut self) {
        let round = &self.round;
        if round.ready
            || round.failed
            || !round.block
            || !round.status_seen
            || !round.screen_seen
            || self.supported != Some(true)
        {
            return;
        }
        self.round.ready = true;
        self.round.ready_tick = self.ticks;
        self.round.preview_reads = 1;
        let mut requests = vec![read(CMD_PEQ_PREVIEW_STATE, UPLOAD_AFTER_READY_MS)];
        if !self.round.upload_seen && !self.upload.in_progress() {
            requests.push(read(cmd::UPLOAD, 0));
        }
        self.sequence.extend(requests);
    }

    fn raw(&self, cmd: u16) -> Option<u32> {
        self.raw.get(&cmd).copied()
    }

    fn dac_mode(&self) -> bool {
        self.raw(CMD_LINE_MODE) == Some(1)
    }

    fn standby(&self) -> bool {
        self.raw(CMD_POWER) == Some(0)
    }

    /// A value as the official home screen shows it, once the firmware is known to be supported.
    fn computed(&self, id: SettingId) -> Option<i32> {
        if self.supported != Some(true) {
            return None;
        }
        match id {
            SettingId::EqEnabled => self.eq_enabled.map(i32::from),
            SettingId::EqPreset => self.slot.map(i32::from),
            // The official screen shows 0.0 dB in DAC mode (the device keeps the preamp volume).
            SettingId::Volume if self.dac_mode() => Some(0),
            SettingId::Volume => self.raw(CMD_VOLUME).map(volume_tenths),
            SettingId::SampleRate => self.raw(CMD_GET_SAMPLING).and_then(|c| SAMPLE_RATES.get(c as usize)).copied(),
            SettingId::BluetoothConnected if self.raw(CMD_BLUETOOTH_MODE) == Some(2) => Some(BLUETOOTH_STATE_OFF),
            // The official app shows F-1 at the high output level, whatever the device reports.
            SettingId::DsdFilter if self.raw(CMD_OUTPUT_LEVEL) == Some(1) => Some(0),
            _ => self.raw(field(id)?.cmd).map(|v| v as i32),
        }
    }

    /// Reports every value that changed (or became known) since the last report.
    fn refresh(&mut self, updates: &mut Vec<Update>) {
        for spec in E50_II_SETTINGS {
            if let Some(value) = self.computed(spec.id)
                && self.reported.insert(spec.id, value) != Some(value)
            {
                updates.push(Update::Setting { id: spec.id, value });
            }
        }
    }

    /// A settings block: values, firmware, and the sync.
    fn apply_block(&mut self, words: &[u32], updates: &mut Vec<Update>) {
        if !words.iter().zip(BLOCK).all(|(&w, check)| check.accepts(w)) {
            if !self.warned_block {
                self.warned_block = true;
                updates.push(Update::Warning(
                    "The E50 II's settings did not read as its official app expects, so dacctl leaves it alone. Please report this."
                        .into(),
                ));
            }
            // The official read fails at once, and the sync tries again.
            if self.round.attempt > 0 {
                self.fail_attempt(updates);
            }
            return;
        }
        let mcu = words[W_MCU_VERSION];
        let text = format!("{}.{:02X}", (mcu >> 8) & 0xFF, mcu & 0xFF);
        if self.firmware.as_deref() != Some(&text) {
            updates.push(Update::Firmware(text.clone()));
            self.firmware = Some(text.clone());
        }
        let supported = mcu >= MIN_MCU_VERSION;
        if !supported && self.supported != Some(false) {
            updates.push(Update::Warning(format!(
                "This E50 II runs firmware V{text}; its official app controls it from V1.52 on, so dacctl leaves it alone. Update the firmware first."
            )));
        }
        self.supported = Some(supported);
        for f in FIELDS {
            let value = words[f.word];
            // A volume just written stays until the device reports it (the official app drops others for 1.3 s).
            if f.cmd == CMD_VOLUME && self.volume_guard.is_some_and(|(v, _)| v != value) {
                continue;
            }
            self.raw.insert(f.cmd, value);
        }
        self.eq_enabled = Some(words[W_EQ_ENABLED] & 1 != 0);
        self.select_reported(words[W_EQ_CONFIG], updates);
        if self.round.attempt > 0 {
            self.round.block = true;
            self.check_ready();
        }
    }

    fn config_count(&self) -> usize {
        self.configs.as_ref().map_or(usize::from(SLOTS), Vec::len)
    }

    /// The number the official store sends for a config (`iR`, `3er7:5416–5419`): one more while the device counts
    /// from 1.
    fn to_device(&self, slot: u8) -> u32 {
        u32::from(slot) + u32::from(self.config_base_one)
    }

    /// A config number the device reported, as the official store reads it (`ik`, `3er7:5408–5415`): one less while
    /// the device counts from 1, within the configs known. `None` outside what the official controller takes
    /// (0–2, or 1–3 while counting from 1).
    fn slot_from_device(&self, data: u32) -> Option<u8> {
        let first = u32::from(self.config_base_one);
        if !(first..first + u32::from(SLOTS)).contains(&data) {
            return None;
        }
        let slot = data - first;
        let known = self.configs.as_ref().map_or(0, Vec::len) as u32;
        Some(if known > 0 { slot.min(known - 1) } else { slot } as u8)
    }

    /// The device reported the config in use.
    fn select_reported(&mut self, data: u32, updates: &mut Vec<Update>) -> bool {
        let Some(slot) = self.slot_from_device(data) else { return false };
        self.device_slot = Some(data);
        self.select(slot, updates);
        true
    }

    /// The config in use changed (or became known).
    fn select(&mut self, slot: u8, updates: &mut Vec<Update>) {
        if self.slot == Some(slot) {
            return;
        }
        self.slot = Some(slot);
        self.eq_changed(updates);
    }

    /// The EQ update after the configs or the config in use changed, with a warning when that config is one dacctl
    /// cannot show.
    fn eq_changed(&mut self, updates: &mut Vec<Update>) {
        updates.push(Update::Eq);
        let (Some(configs), Some(slot)) = (&self.configs, self.slot) else { return };
        let Some(config) = configs.get(usize::from(slot)) else { return };
        if config.as_ref().and_then(|c| shown_eq(c, slot)).is_some() {
            self.warned_config = None;
            return;
        }
        if self.warned_config != Some(slot) {
            self.warned_config = Some(slot);
            let n = slot + 1;
            let text = match config {
                None => format!("The E50 II's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                Some(_) => format!(
                    "The E50 II's PEQ config EQ{n} has separate left and right channels, so dacctl only shows its name. Edit it in the official app."
                ),
            };
            updates.push(Update::Warning(text));
        }
    }

    /// The PEQ configs arrived. The official app drops an upload whose first three names are the same (a mixed-up
    /// answer, `upload_finalize_discarded_reentrant`).
    fn uploaded(&mut self, upload: peq::Upload, updates: &mut Vec<Update>) {
        let names: Vec<String> =
            upload.configs.iter().flatten().map(|c| c.name.trim().to_lowercase()).filter(|n| !n.is_empty()).collect();
        if let Some(first) = names.first()
            && names.len() >= 3
            && names.iter().filter(|n| *n == first).count() >= 3
        {
            return;
        }
        let count = upload.configs.len() as u32;
        self.configs = Some(upload.configs);
        // The official store's guess (`3er7:6875–6882`): a header index of 0 means the device counts from 0, one equal
        // to the config count that it counts from 1; anything else leaves the guess as it was.
        if let Some(index) = upload.current
            && count > 0
        {
            let index = if index == u32::MAX { 0 } else { index };
            let one = (1..=count).contains(&index);
            if one != (index < count) {
                self.config_base_one = one;
            }
        }
        // The config the device reported last, read again with the guess; else the header's.
        let reported = self.device_slot.or(upload.current);
        self.slot = reported.and_then(|d| self.slot_from_device(d)).or(self.slot.filter(|&s| u32::from(s) < count));
        self.eq_changed(updates);
    }

    /// The preview state arrived: warn once when the official app left a preview playing.
    fn previewed(&mut self, words: [u32; 3], updates: &mut Vec<Update>) {
        let active = (words[0] >> 24) & 0xFF != 0;
        self.preview_active = Some(active);
        if active && !self.warned_preview {
            self.warned_preview = true;
            updates.push(Update::Warning(
                "The E50 II is playing a PEQ preview from its official app, so what you hear may differ from the PEQ config dacctl shows. End the preview in the official app."
                    .into(),
            ));
        }
    }

    /// Why a setting (or an action) cannot change now: the official locks (the home screen's `fieldset`, the
    /// controller's `eE` and the store's `nD`), or `None`.
    fn lock_reason(&self, id: Option<SettingId>) -> Option<&'static str> {
        if self.supported == Some(false) {
            return Some(LOW_FIRMWARE);
        }
        if self.round.failed {
            return Some(SYNC_FAILED);
        }
        if !self.round.ready {
            return Some(SYNCING);
        }
        if self.menu_open {
            return Some(MENU_OPEN);
        }
        // In standby the official screen takes only its power button.
        if self.standby() && id != Some(SettingId::Power) {
            return Some(STANDBY);
        }
        match id? {
            SettingId::Volume if self.dac_mode() => Some(DAC_FIXED),
            SettingId::DsdFilter if self.raw(CMD_OUTPUT_LEVEL) == Some(1) => Some(DSD_HIGH),
            SettingId::BluetoothAptx if self.raw(CMD_BLUETOOTH_MODE) == Some(2) => Some(APTX_BT_OFF),
            _ => None,
        }
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        if self.supported.is_none() {
            return Err(Error::NotReady(id));
        }
        match self.lock_reason(Some(id)) {
            Some(reason) => Err(Error::NotAllowed { id, reason }),
            None => Ok(()),
        }
    }

    /// The PEQ switch and config, as the official selector and the store change them (`19s2` `X`, `setPeqEnabled`):
    /// off, and another config while on, go to the controller, which sends `0x110E` alone; a config while off turns
    /// the PEQ on the store's way, `0x110E` then the `0x1204` read.
    fn eq_requests(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let on = self.eq_enabled.ok_or(Error::NotReady(id))?;
        // The store's way (`setPeqEnabled`): the config's number for the device (`iR`), 170 ms, the switch read.
        let turn_on =
            |device: u32| vec![write(cmd::SWITCH_MCU_CONFIG, device, 170), read(cmd::MCU_EQ_ENABLE_STATE, 90)];
        let requests = match (id, value) {
            (SettingId::EqEnabled, 0) if !on => Vec::new(),
            (SettingId::EqEnabled, 0) => vec![write(cmd::SWITCH_MCU_CONFIG, u32::MAX, 0)],
            (SettingId::EqEnabled, _) if on => Vec::new(),
            (SettingId::EqEnabled, _) => turn_on(self.to_device(self.slot.ok_or(Error::NotReady(id))?)),
            _ => {
                let slot = value as u8;
                if usize::from(slot) >= self.config_count() {
                    return Err(Error::NotAllowed { id, reason: "the E50 II has no PEQ config in that slot" });
                }
                // While on, the home selector's way (the controller): the number as it is, even while the device
                // counts from 1 (official `2zmg:951–964`).
                let requests = match (on, self.slot == Some(slot)) {
                    (true, true) => Vec::new(),
                    (true, false) => vec![write(cmd::SWITCH_MCU_CONFIG, u32::from(slot), 0)],
                    (false, _) => turn_on(self.to_device(slot)),
                };
                let mut updates = Vec::new();
                self.select(slot, &mut updates);
                self.pending.extend(updates);
                self.eq_enabled = Some(true);
                return Ok(requests);
            }
        };
        self.eq_enabled = Some(value == 1);
        Ok(requests)
    }

    /// Notes requests about to go out from a write or an action, so that the calls after them are not ticks, and the
    /// echo their first request waits for. When it does not come, the settings are read again, unless the
    /// requests read them anyway (SEL, scenes), as the official controller merges the two reads.
    fn mark_own(&mut self, requests: Vec<Request>) -> Vec<Request> {
        self.own = self.own.saturating_add(requests.len() as u32);
        self.echo_wait = requests
            .first()
            .filter(|r| r.reply_optional())
            .and_then(|r| hid::parse(r.packet.data()))
            .map(|f| (f.cmd, f.data));
        let reads_anyway =
            requests.iter().skip(1).filter_map(|r| hid::parse(r.packet.data())).any(|f| f.cmd == CMD_GET_SETTINGS);
        self.echo_check = self.echo_wait.is_some() && !reads_anyway;
        requests
    }
}

impl Driver for E50IiDriver {
    fn model(&self) -> &'static DeviceModel {
        &E50_II
    }

    /// `0x1101` = 1, the first frame of the official connect sequence (`e50ii`). The rest follows one request at a
    /// time from [`Driver::take_requests`], each sent without waiting for an answer.
    fn init_requests(&self) -> Vec<Request> {
        self.init_pending.set(true);
        vec![write(cmd::CONNECT_STATE, 1, 100)]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        self.begin_round_if_pending();
        let mut updates = std::mem::take(&mut self.pending);
        let Some(frame) = hid::parse(report) else { return updates };
        // A single-frame report, as the official parser (`M`) takes them.
        let single = frame.total == 1 && frame.cur <= 1;
        if single && self.echo_wait == Some((frame.cmd, frame.data)) {
            self.echo_wait = None;
        }
        match frame.cmd {
            CMD_GET_SETTINGS => {
                if let Some(words) = self.block.push(&frame) {
                    self.apply_block(&words, &mut updates);
                }
            }
            CMD_SYSTEM_STATUS if single && frame.data <= 1 => {
                self.menu_open = frame.data == 1;
                self.round.status_seen = self.round.attempt > 0;
                self.check_ready();
            }
            CMD_SCREEN_STATE if single && frame.data <= 1 => {
                self.round.screen_seen = self.round.attempt > 0;
                self.check_ready();
            }
            CMD_PEQ_PREVIEW_STATE => {
                if let Some(words) = self.preview.push(&frame) {
                    self.previewed(words, &mut updates);
                }
            }
            cmd::UPLOAD => {
                self.round.upload_seen = true;
                if let Some(upload) = self.upload.push(&frame) {
                    self.uploaded(upload, &mut updates);
                }
            }
            cmd::MCU_EQ_ENABLE_STATE if single => self.eq_enabled = Some(frame.data & 1 != 0),
            cmd::MCU_EQ_CURRENT_CONFIG if single => {
                self.select_reported(frame.data, &mut updates);
            }
            cmd::SWITCH_MCU_CONFIG if single => {
                if frame.data == u32::MAX {
                    self.eq_enabled = Some(false);
                } else if self.select_reported(frame.data, &mut updates) {
                    self.eq_enabled = Some(true);
                }
            }
            CMD_VOLUME if single && self.volume_guard.is_some_and(|(v, _)| v != frame.data) => {}
            other if single => {
                if let Some(f) = FIELDS.iter().find(|f| f.cmd == other)
                    && BLOCK[f.word].accepts(frame.data)
                {
                    self.raw.insert(other, frame.data);
                }
            }
            _ => {}
        }
        self.refresh(&mut updates);
        updates
    }

    /// The connect, one request at a time. Calls that follow a heartbeat drive the official deadlines; what they
    /// learn is reported with the next input.
    fn take_requests(&mut self) -> Vec<Request> {
        self.begin_round_if_pending();
        let own = self.own > 0;
        self.own = self.own.saturating_sub(1);
        // The first request of a write went out and its echo did not come within 5 s: the official controller reads
        // the settings again (`ex`), without an error.
        if own && std::mem::take(&mut self.echo_check) && self.echo_wait.take().is_some() {
            self.sequence.extend([reread()]);
        }
        if self.sequence.note_call() && !own {
            let mut updates = Vec::new();
            self.tick(&mut updates);
            self.pending.extend(updates);
        }
        let out = self.sequence.hand_out();
        if out
            .first()
            .and_then(|r| hid::parse(r.packet.data()))
            .is_some_and(|f| f.cmd == CMD_GET_SETTINGS && f.protocol_type == hid::READ_NACK)
        {
            self.start_attempt();
        }
        out
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = E50_II.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        if self.choice_unavailable(id, value) {
            return Err(Error::NotAllowed { id, reason: "that choice is not available now" });
        }
        let requests = match id {
            SettingId::EqEnabled | SettingId::EqPreset => self.eq_requests(id, value)?,
            SettingId::Volume => {
                let raw = volume_value(value);
                self.volume_guard = Some((raw, self.ticks));
                self.raw.insert(CMD_VOLUME, raw);
                vec![echoed(CMD_VOLUME, raw, VOLUME_GAP_MS)]
            }
            // Sent without waiting (official `ep`): the device re-enumerates.
            SettingId::UacMode => {
                if self.raw(CMD_UAC_MODE) == Some(value as u32) {
                    return Ok(Vec::new());
                }
                self.raw.insert(CMD_UAC_MODE, value as u32);
                vec![write(CMD_UAC_MODE, value as u32, 0)]
            }
            _ => {
                let f = field(id).ok_or(Error::Unsupported(id))?;
                self.raw.insert(f.cmd, value as u32);
                vec![echoed(f.cmd, value as u32, 0)]
            }
        };
        let requests = self.mark_own(requests);
        // The new value is assumed to apply; report it as known so that it is not reported again.
        for spec in E50_II_SETTINGS {
            if let Some(v) = self.computed(spec.id) {
                self.reported.insert(spec.id, v);
            }
        }
        Ok(requests)
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.computed(id)
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        let slot = self.slot?;
        shown_eq(self.configs.as_ref()?.get(usize::from(slot))?.as_ref()?, slot)
    }

    /// Writes the config in use the way the official app saves one: select it, then every value with its
    /// own frame, both channels alike, the 11th band as read. No frame is acknowledged.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        E50_II_EQ.validate(&peq::as_peaking(eq)).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        if self.eq_enabled != Some(true) {
            return Err(Error::NotAllowed { id: SettingId::EqEnabled, reason: "turn the PEQ on first" });
        }
        let slot = self.slot.ok_or(Error::EqNotReady)?;
        // The store's save selects the config by its number for the device (`iR`, `3er7:12305`).
        let device = u8::try_from(self.to_device(slot)).map_err(|_| Error::EqNotReady)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let stored = configs.get_mut(usize::from(slot)).ok_or(Error::EqNotReady)?;
        let old = stored.as_ref().ok_or(Error::EqNotReady)?;
        if shown_eq(old, slot).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels; edit it in the official app".into(),
            ));
        }
        let mut config = old.with_eq(&E50_II_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        config.filter_num = old.filter_num;
        config.bands_l[BANDS..].copy_from_slice(&old.bands_l[BANDS..]);
        config.bands_r[BANDS..].copy_from_slice(&old.bands_r[BANDS..]);
        let requests = retime(peq::runtime_writes(LAYOUT, Some(device), &config));
        *stored = Some(config);
        Ok(self.mark_own(requests))
    }

    /// The heartbeat of the official profile (`0x7136` = 1 every second), from the connect on whatever the
    /// firmware.
    fn keepalive(&self) -> Option<Keepalive> {
        Some(Keepalive { interval_ms: HEARTBEAT_MS, requests: vec![write(CMD_HEARTBEAT, 1, 0)] })
    }

    /// The official profile's disconnect command (`0x1111` = 1), which the official app sends when the user
    /// disconnects.
    fn close_requests(&self) -> Vec<Request> {
        vec![write(cmd::SHUTDOWN_STATE, 1, 0)]
    }

    fn eq_preset_name(&self, preset: u8) -> Option<String> {
        Some(self.configs.as_ref()?.get(usize::from(preset))?.as_ref()?.name.clone())
    }

    fn eq_preset_name_max(&self) -> Option<usize> {
        Some(NAME_MAX)
    }

    /// The official rename (`renamePeqConfig`, `tz`): the name cleaned up and made unique among the configs (an
    /// empty one becomes "devconfigN"), then `0x110C` and `0x110D`.
    fn rename_eq_preset(&mut self, preset: u8, name: &str) -> Result<Vec<Request>, Error> {
        self.check_writable(SettingId::EqPreset)?;
        let device = self.to_device(preset);
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let current = configs.get(usize::from(preset)).and_then(Option::as_ref).ok_or(Error::EqNotReady)?;
        // The official `excludeName`: every config with the renamed one's name is left out of the clash check.
        let own = current.name.trim().to_lowercase();
        let others: Vec<String> =
            configs.iter().flatten().map(|c| c.name.clone()).filter(|n| n.trim().to_lowercase() != own).collect();
        let name = unique_name(name, &others, &format!("devconfig{}", preset + 1));
        if let Some(Some(config)) = configs.get_mut(usize::from(preset)) {
            config.name = name.clone();
        }
        Ok(self.mark_own(rename_requests(device, &name)))
    }

    fn creates_eq_presets(&self) -> bool {
        true
    }

    fn create_eq_preset_unavailable(&self) -> Option<&'static str> {
        if let Some(reason) = self.lock_reason(Some(SettingId::EqPreset)) {
            return Some(reason);
        }
        match &self.configs {
            None => Some(CONFIGS_UNKNOWN),
            _ if self.upload.in_progress() => Some(CONFIGS_UNKNOWN),
            Some(c) if c.len() >= usize::from(SLOTS) => Some(CONFIGS_FULL),
            Some(c) if c.iter().any(Option::is_none) => Some(CONFIGS_UNKNOWN),
            Some(_) => None,
        }
    }

    /// The official create (`createPeqConfig`): a copy of the config in use named "devconfigN" (made unique), its
    /// 74 words (`0x110B`, `total 74`, 20 ms after every tenth, 120 ms at the end), the new config selected
    /// (`0x110E`, 120 ms, which turns the PEQ on), then its name written as a rename.
    fn create_eq_preset(&mut self) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.create_eq_preset_unavailable() {
            return Err(Error::NotAllowed { id: SettingId::EqPreset, reason });
        }
        let count = self.configs.as_ref().map_or(0, Vec::len);
        // The store's numbers for the device (`iR`, `3er7:9485`).
        let device = self.to_device(count as u8);
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let source = usize::from(self.slot.unwrap_or(count.saturating_sub(1) as u8)).min(count.saturating_sub(1));
        let source = configs.get(source).and_then(Option::as_ref).ok_or(Error::EqNotReady)?;
        let names: Vec<String> = configs.iter().flatten().map(|c| c.name.clone()).collect();
        let name = unique_name(&format!("devconfig{}", count + 1), &names, "devconfig");
        let config = PeqConfig { name: name.clone(), ..source.clone() };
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
        let slot = count as u8;
        out.push(write(cmd::SWITCH_MCU_CONFIG, device, 120));
        out.extend(rename_requests(device, &name));
        configs.push(Some(config));
        self.eq_enabled = Some(true);
        let mut updates = Vec::new();
        self.select(slot, &mut updates);
        self.pending.extend(updates);
        Ok(self.mark_own(out))
    }

    fn actions(&self) -> &'static [ActionSpec] {
        E50_II_ACTIONS
    }

    /// The official controller's commands (`eN`): each waits for the device's echo of 1 (5 s). A SEL press reads
    /// the settings again unless its action turns the display off; a scene recall reads them 250 ms after the echo
    /// (official `ex`); a scene save reads them again; a pairing clear marks Bluetooth disconnected.
    fn act(&mut self, id: ActionId, value: i32) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.action_unavailable(id) {
            return Err(Error::ActionNotAllowed { id, reason });
        }
        let pick = |a: u16, b: u16| match value {
            0 => Ok(a),
            1 => Ok(b),
            _ => Err(Error::ActionNotAllowed { id, reason: "the E50 II has no such choice" }),
        };
        let requests = match id {
            ActionId::SelPress => {
                let cmd = pick(CMD_EXECUTE_KEY, CMD_EXECUTE_KEY_DOUBLE)?;
                let assigned = self.raw(if value == 0 { CMD_KEY_ACTION } else { CMD_KEY_DOUBLE_ACTION });
                let mut out = vec![echoed(cmd, 1, 0)];
                if assigned != Some(ACTION_DISPLAY_OFF) {
                    out.push(read(CMD_GET_SETTINGS, 0));
                }
                out
            }
            ActionId::BtPairingClear => {
                if value != 0 {
                    return Err(Error::ActionNotAllowed { id, reason: "the E50 II has no such choice" });
                }
                self.raw.insert(CMD_BLUETOOTH_STATE, 0);
                vec![echoed(CMD_CLEAR_BT_PAIRING, 1, 0)]
            }
            ActionId::SceneRecall => {
                let cmd = pick(CMD_CALL_C1, CMD_CALL_C2)?;
                vec![echoed(cmd, 1, RECALL_REREAD_MS), read(CMD_GET_SETTINGS, 0)]
            }
            ActionId::SceneSave => {
                let cmd = pick(CMD_SAVE_C1, CMD_SAVE_C2)?;
                vec![echoed(cmd, 1, 0), read(CMD_GET_SETTINGS, 0)]
            }
            // Actions other models add.
            #[allow(unreachable_patterns)]
            _ => return Err(Error::UnsupportedAction(id)),
        };
        Ok(self.mark_own(requests))
    }

    fn sections(&self) -> &'static [Section] {
        E50_II_SECTIONS
    }

    /// A UAC mode switch makes the device re-enumerate: the official app drops the connection itself and reconnects
    /// for up to 45 s.
    fn reconnect_after(&self, id: SettingId, value: i32) -> Option<Reconnect> {
        (id == SettingId::UacMode && self.raw(CMD_UAC_MODE) != Some(value as u32)).then_some(RECONNECT)
    }

    /// dacctl's questions before the changes that cannot be heard back at once or that play at full level: the UAC
    /// switch, DAC mode, and turning on an output while in DAC mode.
    fn confirmation(&self, id: SettingId, value: i32) -> Option<&'static Confirm> {
        match id {
            SettingId::UacMode if self.raw(CMD_UAC_MODE) != Some(value as u32) => Some(&UAC_SWITCH),
            SettingId::LineOutMode if value == 1 => Some(&DAC_MODE),
            SettingId::Output if self.dac_mode() => {
                // RCA is bit 0 of the ports (0 RCA, 1 TRS, 2 both); a port that was off goes on.
                let ports = |v: u32| match v {
                    0 => 1,
                    1 => 2,
                    _ => 3,
                };
                let now = self.raw(CMD_OUTPUT).map_or(3, ports);
                (ports(value as u32) & !now != 0).then_some(&OUTPUT_AT_FULL_LEVEL)
            }
            _ => None,
        }
    }

    fn unavailable(&self, id: SettingId) -> Option<&'static str> {
        self.lock_reason(Some(id))
    }

    /// The ADAT channels the official selector offers for the ADAT rate.
    fn choice_unavailable(&self, id: SettingId, value: i32) -> bool {
        match id {
            SettingId::AdatChannel => {
                self.raw(CMD_ADAT_SAMPLING).is_some_and(|rate| value as u32 > adat_max_channel(rate))
            }
            _ => false,
        }
    }

    fn action_unavailable(&self, _id: ActionId) -> Option<&'static str> {
        self.lock_reason(None)
    }

    /// The official −/+ steps of the volume (`r`, module 72775): 0.5 dB above −50 dB, 1 dB below it (and down from
    /// −50 dB).
    fn step(&self, id: SettingId, value: i32, up: bool) -> Option<i32> {
        if id != SettingId::Volume {
            return None;
        }
        let db = f64::from(volume_tenths(volume_value(value))) / 10.0;
        let step = if db < -50.0 || (db == -50.0 && !up) { 1.0 } else { 0.5 };
        let next = if up { db + step } else { db - step };
        Some(volume_tenths(volume_value((next.clamp(-99.0, 0.0) * 10.0).round() as i32)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::topping::testing::{
        Device, Exchange, Wire, device_frame, device_words, hex, run, run_init, sent,
    };
    use crate::eq::FilterType;

    /// A simulated E50 II. Its state is invented and its replies follow the official parsers' layouts. What it
    /// does beyond that is assumed (no real E50 II has been seen): it echoes a setting write once, with the same
    /// command and value, numbered 0; it answers the settings read with the 49 frames and then its system status
    /// and screen state (the official app waits for both after that read); it answers a preview state read with
    /// its 3 frames and a `0x110E` write with its value; heartbeats and the UAC switch get no answer. With `dumps`
    /// it answers `0x1101` the way a real DX1 II does: its whole state first, the reads only after that.
    struct Sim {
        words: Vec<u32>,
        configs: Vec<PeqConfig>,
        /// Words per config in the upload (74 or 78; which one a real E50 II sends is unconfirmed).
        config_words: usize,
        /// Numbering of the settings block frames (0 or 1).
        base: u8,
        writes: Vec<(u16, u32)>,
        /// Whether it sends `0x7134` and `0x7135` after the settings block.
        status: bool,
        /// Whether it answers the settings read.
        answers_settings: bool,
        dumps: bool,
        preview: [u32; 3],
        /// Whether it answers the preview state read.
        answers_preview: bool,
        /// A rename or a new config on its way: its slot and words.
        incoming: Option<(usize, Vec<u32>)>,
        /// Whether it echoes setting writes.
        echoes: bool,
        /// The index the upload header reports, when not the settings block's config.
        header_current: Option<u32>,
    }

    fn config(name: &str, gain: i8) -> PeqConfig {
        let mut bands = [peq::RawBand::OFF; peq::BANDS];
        bands[0] = peq::RawBand { enabled: gain != 0, filter: 1, gain, freq_hz: 1000, q: 14100 };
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

    impl Sim {
        fn new() -> Sim {
            let mut words = vec![0u32; 49];
            words[0] = 1; // on
            words[1] = 0x3035_3445; // "E50 II" (invented name)
            words[2] = 0x0000_4949;
            words[9] = 100; // −50 dB
            words[11] = 2; // coaxial
            words[12] = 2; // RCA + TRS
            words[13] = 1; // PEQ on
            words[14] = 1; // config 2
            words[15] = 0; // Bluetooth on
            words[16] = 1; // aptX Adaptive allowed
            words[18] = 1; // remote on
            words[20] = 1; // medium brightness
            words[21] = 1; // AdA2
            words[22] = 1; // channels 3 + 4
            words[23] = 2; // F-3
            words[24] = 1; // DSD F-2
            words[26] = 5; // standby after 5 min
            words[27] = 6; // 192 kHz
            words[28] = 2; // PEQ: config 2
            words[29] = 0; // low output level
            words[31] = 0x0156; // MCU V1.56
            words[33] = (-15i32) as u32; // balance L 1.5 dB
            words[34] = 1; // inverted
            words[35] = 30; // screen off after 30 s
            words[36] = 1; // sample rate shown
            words[37] = 1; // remote arrows: tracks
            words[38] = 1; // remote mute: adaptive
            words[39] = 0; // SEL: input
            words[40] = 16; // SEL twice: nothing
            words[41] = 5; // C1: scene C1
            words[42] = 6; // C2: scene C2
            words[43..49].copy_from_slice(&[15, 7, 63, 3, 15, 7]);
            Sim {
                words,
                configs: vec![config("devconfig1", 30), config("Bass", -20), config("devconfig3", 0)],
                config_words: peq::CONFIG_WORDS,
                base: 0,
                writes: Vec::new(),
                status: true,
                answers_settings: true,
                dumps: false,
                preview: [0x0000_FF00, 0, 0],
                answers_preview: true,
                incoming: None,
                echoes: true,
                header_current: None,
            }
        }

        fn upload(&self) -> Vec<Vec<u8>> {
            let current = self.header_current.unwrap_or(self.words[W_EQ_CONFIG]);
            let mut out = vec![
                device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32),
                device_frame(cmd::UPLOAD, 2, 1, current),
            ];
            for c in &self.configs {
                out.extend(device_words(cmd::UPLOAD, &c.words()[..self.config_words], 0));
            }
            out
        }

        fn status(&self) -> Vec<Vec<u8>> {
            vec![device_frame(CMD_SYSTEM_STATUS, 1, 0, 0), device_frame(CMD_SCREEN_STATE, 1, 0, 0)]
        }

        /// Assumed, after a real DX1 II: the echo of `0x1101`, every single value, the status, the PEQ switch and
        /// config, then the PEQ configs (276 frames, 4.4 s at 16 ms).
        fn dump(&self) -> Vec<Vec<u8>> {
            let mut out = vec![device_frame(cmd::CONNECT_STATE, 1, 0, 1)];
            out.extend(FIELDS.iter().map(|f| device_frame(f.cmd, 1, 0, self.words[f.word])));
            out.extend(self.status());
            out.push(device_frame(cmd::MCU_EQ_ENABLE_STATE, 1, 0, self.words[13] & 1));
            out.push(device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, self.words[14]));
            out.extend(self.upload());
            out
        }

        fn current(&mut self) -> &mut PeqConfig {
            let slot = self.words[W_EQ_CONFIG] as usize;
            &mut self.configs[slot]
        }

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            if f.protocol_type == hid::WRITE_NACK {
                self.writes.push((f.cmd, f.data));
            }
            let echoes = self.echoes;
            let echo = || if echoes { vec![device_frame(f.cmd, 1, 0, f.data)] } else { Vec::new() };
            match (f.cmd, f.protocol_type) {
                (cmd::CONNECT_STATE, hid::WRITE_NACK) if self.dumps => self.dump(),
                (cmd::MCU_EQ_ENABLE_STATE, hid::READ_NACK) => {
                    vec![device_frame(cmd::MCU_EQ_ENABLE_STATE, 1, 0, self.words[13] & 1)]
                }
                (CMD_GET_SETTINGS, hid::READ_NACK) if self.answers_settings => {
                    let mut out = device_words(CMD_GET_SETTINGS, &self.words, self.base);
                    if self.status {
                        out.extend(self.status());
                    }
                    out
                }
                (cmd::UPLOAD, hid::READ_NACK) => self.upload(),
                (CMD_PEQ_PREVIEW_STATE, hid::READ_NACK) if self.answers_preview => {
                    device_words(CMD_PEQ_PREVIEW_STATE, &self.preview, 0)
                }
                (cmd::SWITCH_MCU_CONFIG, hid::WRITE_NACK) => {
                    if f.data == u32::MAX {
                        self.words[28] = 0;
                        self.words[13] = 0;
                    } else {
                        self.words[W_EQ_CONFIG] = f.data;
                        self.words[28] = f.data + 1;
                        self.words[13] = 1;
                    }
                    echo()
                }
                (c, hid::WRITE_NACK) if (0x9101..=0x9B0A).contains(&c) => {
                    let (band, param) = (usize::from((c >> 8) as u8 & 0x0F) - 1, (c & 0xFF) as u8);
                    let config = self.current();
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
                (peq::CMD_PREAMP_L, _) => {
                    self.current().preamp_l = f.data;
                    Vec::new()
                }
                (peq::CMD_PREAMP_R, _) => {
                    self.current().preamp_r = f.data;
                    Vec::new()
                }
                (cmd::RENAME_CONFIG_INDEX, _) => {
                    self.incoming = Some((f.data as usize, Vec::new()));
                    Vec::new()
                }
                (cmd::RENAME_CONFIG_NAME, _) => {
                    if let Some((slot, words)) = &mut self.incoming {
                        words.push(f.data);
                        if words.len() == 4 {
                            let slot = *slot;
                            let name = hid::text_from_words(words);
                            self.configs[slot].name = name;
                            self.incoming = None;
                        }
                    }
                    Vec::new()
                }
                (cmd::DOWNLOAD_SINGLE_CONFIG, _) => {
                    if f.cur == 0 {
                        self.incoming = Some((self.configs.len(), Vec::new()));
                    }
                    if let Some((_, words)) = &mut self.incoming {
                        words.push(f.data);
                        if words.len() == usize::from(f.total) {
                            let mut words = words.clone();
                            words.resize(peq::CONFIG_WORDS, 0);
                            self.configs.push(PeqConfig::parse(&words).unwrap());
                            self.incoming = None;
                        }
                    }
                    Vec::new()
                }
                (CMD_UAC_MODE, hid::WRITE_NACK) => {
                    self.words[19] = f.data;
                    Vec::new()
                }
                (
                    CMD_EXECUTE_KEY
                    | CMD_EXECUTE_KEY_DOUBLE
                    | CMD_CALL_C1
                    | CMD_CALL_C2
                    | CMD_SAVE_C1
                    | CMD_SAVE_C2
                    | CMD_CLEAR_BT_PAIRING,
                    hid::WRITE_NACK,
                ) => echo(),
                (c, hid::WRITE_NACK) => match FIELDS.iter().find(|x| x.cmd == c) {
                    Some(field) => {
                        self.words[field.word] = f.data;
                        echo()
                    }
                    None => Vec::new(),
                },
                _ => Vec::new(),
            }
        }
    }

    impl Device for Sim {
        fn receive(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            self.answer(report)
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = E50_II.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    fn warnings(updates: &[Update]) -> Vec<&str> {
        updates.iter().filter_map(|u| if let Update::Warning(w) = u { Some(w.as_str()) } else { None }).collect()
    }

    /// The only request of a write.
    fn only(d: &mut Box<dyn Driver>, id: SettingId, value: i32) -> Request {
        let mut requests = d.set(id, value).unwrap();
        assert_eq!(requests.len(), 1, "{id:?} = {value}");
        requests.remove(0)
    }

    /// A write that waits 5 s for the device's echo, numbered 0 or 1, as the official controller does, and goes on
    /// when it does not come.
    fn assert_echoed(request: &Request, bytes: &str) {
        assert_eq!(request.packet.data(), hex(bytes));
        assert_eq!((request.timeout_ms, request.retries, request.reply_optional()), (5000, 0, true));
        let frame = sent(request);
        for cur in [0, 1] {
            let echo = Frame { protocol_type: hid::WRITE_NACK, cur, ..frame }.report(LAYOUT, true);
            assert!(request.is_reply(0, &echo), "{bytes}: echo numbered {cur}");
        }
        let other = Frame { data: frame.data ^ 1, ..frame }.report(LAYOUT, false);
        assert!(!request.is_reply(0, &other), "{bytes}: another value");
    }

    #[test]
    fn connects_send_only_in_the_official_order() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), [(0x1101, 1), (0x1120, 1), (0x1204, 0), (0x710C, 0), (0x7133, 0), (0x1106, 0)]);
        // Frames as the official app sends them, shifted, none waiting for an answer.
        assert_eq!(ex.sent[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[2].packet.data(), hex("22 33 10 01 01 12 04 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[3].packet.data(), hex("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[4].packet.data(), hex("22 33 10 01 01 71 33 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[5].packet.data(), hex("22 33 10 01 01 11 06 00 00 00 00 00 00 66 77 00"));
        assert!(ex.sent.iter().all(|r| r.reply.is_none()));
        assert_eq!(ex.sent.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [100, 100, 250, 0, 350, 0]);
        assert!(ex.updates.contains(&Update::Firmware("1.56".into())));
        assert_eq!(d.firmware(), Some("1.56"));
        let values: Vec<_> = E50_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::Power, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::Volume, Some(-500)),
                (SettingId::SampleRate, Some(192_000)),
                (SettingId::Input, Some(2)),
                (SettingId::UacMode, Some(0)),
                (SettingId::BluetoothMode, Some(0)),
                (SettingId::BluetoothAptx, Some(1)),
                (SettingId::BluetoothConnected, Some(0)),
                (SettingId::AdatRate, Some(1)),
                (SettingId::AdatChannel, Some(1)),
                (SettingId::Output, Some(2)),
                (SettingId::LineOutMode, Some(0)),
                (SettingId::Gain, Some(0)),
                (SettingId::Balance, Some(-15)),
                (SettingId::Polarity, Some(1)),
                (SettingId::DigitalFilter, Some(2)),
                (SettingId::DsdFilter, Some(1)),
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::ScreenBrightness, Some(1)),
                (SettingId::ScreenTimeout, Some(30)),
                (SettingId::ResidentDisplay, Some(1)),
                (SettingId::AutoStandby, Some(5)),
                (SettingId::RemoteControl, Some(1)),
                (SettingId::RemoteLrMode, Some(1)),
                (SettingId::RemoteMuteMode, Some(1)),
                (SettingId::RemoteC1Action, Some(5)),
                (SettingId::RemoteC2Action, Some(6)),
                (SettingId::KeyAction, Some(0)),
                (SettingId::KeyDoubleAction, Some(16)),
                (SettingId::InputOptions, Some(15)),
                (SettingId::BrightnessOptions, Some(7)),
                (SettingId::PcmFilterOptions, Some(63)),
                (SettingId::DsdFilterOptions, Some(3)),
                (SettingId::OutputOptions, Some(7)),
                (SettingId::PeqOptions, Some(15)),
            ]
        );
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db, eq.bands.len()), (Some(1), 0.0, 10));
        assert_eq!(eq.bands[0], EqBand::peaking(1000.0, 1.41, -2.0));
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("Bass"));
        assert_eq!(warnings(&ex.updates), Vec::<&str>::new());
        assert_eq!(d.unavailable(SettingId::Mute), None);
    }

    /// Assumed scenario (no real E50 II has been seen): the device answers `0x1101` as a real DX1 II does, with its
    /// whole state for 4.4 s, and answers the reads only after that. Nothing waits for an answer, so nothing goes
    /// unanswered; the values come from the dump and the settings block once it arrives, and writes wait until the
    /// official sync is done.
    #[test]
    fn reads_a_device_that_sends_its_state_first_with_nothing_unanswered() {
        let mut wire = Wire::new(E50_II.open(), Sim { dumps: true, ..Sim::new() });
        assert_eq!(wire.init(), 0);
        let read_at = |wire: &Wire<Sim>, cmd: u16| {
            wire.sent.iter().filter(|(_, r)| sent(r).cmd == cmd).map(|&(t, _)| t).collect::<Vec<_>>()
        };
        // The connect is sent in 0.6 s while the dump goes on.
        assert!(read_at(&wire, CMD_GET_SETTINGS)[0] < 700);
        assert!(!wire.quiet());
        assert_eq!(wire.driver.unavailable(SettingId::Mute), Some(SYNCING));
        assert!(matches!(wire.driver.set(SettingId::Mute, 1), Err(Error::NotReady(_) | Error::NotAllowed { .. })));
        wire.heartbeats(6);
        wire.wait(500);
        assert!(wire.quiet());
        assert_eq!(wire.unanswered, 0);
        // One settings read: the block came within the official 10 s. The configs came in the dump, so they
        // are not asked for again; the preview state is read once and answered.
        let frames: Vec<u16> = wire.frames().iter().map(|f| f.cmd).filter(|&c| c != CMD_HEARTBEAT).collect();
        assert_eq!(frames, [0x1101, 0x1120, 0x1204, 0x710C, 0x7133]);
        assert!(wire.sent.iter().all(|(_, r)| r.reply.is_none()));
        let d = &wire.driver;
        assert_eq!(d.value(SettingId::Input), Some(2));
        assert_eq!(d.value(SettingId::Balance), Some(-15));
        assert_eq!(d.eq().unwrap().preset, Some(1));
        assert_eq!(d.unavailable(SettingId::Mute), None);
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
        assert!(wire.driver.set(SettingId::Mute, 1).is_ok());
    }

    /// The official sync needs the system status and screen state after the settings read (15 s), tries once
    /// more, and then gives up until the user retries.
    #[test]
    fn waits_for_the_status_frames_and_tries_once_more() {
        let mut wire = Wire::new(E50_II.open(), Sim { status: false, ..Sim::new() });
        assert_eq!(wire.init(), 0);
        wire.heartbeats(2);
        // The values are shown, but nothing is written.
        assert_eq!(wire.driver.value(SettingId::Input), Some(2));
        assert_eq!(wire.driver.unavailable(SettingId::Input), Some(SYNCING));
        assert!(wire.driver.actions().iter().all(|a| wire.driver.action_unavailable(a.id) == Some(SYNCING)));
        let reads = |wire: &Wire<Sim>| wire.frames().iter().filter(|f| f.cmd == CMD_GET_SETTINGS).count();
        wire.heartbeats(13);
        assert_eq!(reads(&wire), 1);
        wire.heartbeats(1);
        assert_eq!(reads(&wire), 2);
        wire.heartbeats(16);
        assert_eq!(reads(&wire), 2);
        assert_eq!(wire.driver.unavailable(SettingId::Input), Some(SYNC_FAILED));
        // The warning goes out with the next report.
        wire.updates.extend(wire.driver.handle_input(0, &device_frame(CMD_SCREEN_STATE, 1, 0, 0)));
        assert_eq!(warnings(&wire.updates).len(), 1);
        assert!(warnings(&wire.updates)[0].contains("did not send its settings and status"));
        assert_eq!(wire.driver.unavailable(SettingId::Input), Some(SYNC_FAILED));
        // No PEQ configs or preview state are read.
        assert!(!wire.frames().iter().any(|f| [cmd::UPLOAD, CMD_PEQ_PREVIEW_STATE].contains(&f.cmd)));
        // Reading again starts over; with the status frames it is ready.
        wire.device.status = true;
        assert_eq!(wire.init(), 0);
        wire.wait(1500);
        assert_eq!(wire.driver.unavailable(SettingId::Input), None);
        wire.heartbeats(1);
        assert!(wire.frames().iter().any(|f| f.cmd == cmd::UPLOAD));
    }

    /// No settings block within 10 s: the official sync reads it once more.
    #[test]
    fn reads_the_settings_again_when_none_came_in_ten_seconds() {
        let mut wire = Wire::new(E50_II.open(), Sim { answers_settings: false, ..Sim::new() });
        assert_eq!(wire.init(), 0);
        wire.heartbeats(10);
        assert_eq!(wire.frames().iter().filter(|f| f.cmd == CMD_GET_SETTINGS).count(), 1);
        wire.device.answers_settings = true;
        wire.heartbeats(1);
        wire.wait(1500);
        assert_eq!(wire.frames().iter().filter(|f| f.cmd == CMD_GET_SETTINGS).count(), 2);
        assert_eq!(wire.driver.unavailable(SettingId::Mute), None);
        assert_eq!(wire.unanswered, 0);
    }

    #[test]
    fn takes_settings_numbered_from_one_in_any_order_and_74_word_configs() {
        let mut sim = Sim { base: 1, config_words: 74, ..Sim::new() };
        let (d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::DigitalFilter), Some(2));
        assert_eq!(d.eq().unwrap().bands[0].gain_db, -2.0);
        // The official collector places each frame by its number.
        let mut d = E50_II.open();
        d.init_requests();
        let mut frames = device_words(CMD_GET_SETTINGS, &Sim::new().words, 0);
        frames.swap(5, 30);
        for f in frames {
            d.handle_input(0, &f);
        }
        assert_eq!(d.firmware(), Some("1.56"));
    }

    #[test]
    fn leaves_old_firmware_alone() {
        let mut sim = Sim::new();
        sim.words[W_MCU_VERSION] = 0x0151;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x1101, 0x1120, 0x1204, 0x710C]);
        assert!(warnings(&ex.updates).iter().any(|w| w.contains("V1.51")));
        // The official heartbeat goes on (it belongs to the profile, not to the controller).
        assert!(d.keepalive().is_some());
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotAllowed { id: SettingId::Mute, reason: LOW_FIRMWARE }));
        assert_eq!(d.unavailable(SettingId::Mute), Some(LOW_FIRMWARE));
        assert_eq!(d.value(SettingId::Mute), None);
        assert_eq!(d.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 0, 2)), vec![]);
    }

    /// A block the official parser would drop (here a PEQ config index of 3) is not used, and is read again.
    #[test]
    fn drops_a_settings_block_the_official_parser_rejects() {
        let mut sim = Sim::new();
        sim.words[W_EQ_CONFIG] = 3;
        let (mut d, ex) = connect(&mut sim);
        assert!(warnings(&ex.updates).iter().any(|w| w.contains("did not read")));
        assert_eq!(d.firmware(), None);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        // Read again at once (the official retry), then given up.
        assert_eq!(ex.commands(), [0x1101, 0x1120, 0x1204, 0x710C, 0x710C]);
        assert_eq!(warnings(&ex.updates).len(), 1);
    }

    #[test]
    fn keeps_a_heartbeat_every_second_and_ends_the_session_as_the_official_app() {
        let d = E50_II.open();
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 1000);
        assert_eq!(keepalive.requests.len(), 1);
        assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 01 71 36 00 00 00 01 00 00 66 77 00"));
        assert!(keepalive.requests[0].reply.is_none());
        let close = d.close_requests();
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].packet.data(), hex("22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00"));
        assert!(close[0].reply.is_none());
    }

    /// Writes as the official controller sends them (one frame each, write without acknowledgement), each waiting
    /// 5 s for the device's echo.
    #[test]
    fn writes_settings_with_their_own_commands_and_waits_for_the_echo() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        for (id, value, bytes) in [
            (SettingId::Power, 0, "22 33 20 01 01 71 01 00 00 00 00 00 00 66 77 00"),
            (SettingId::Power, 1, "22 33 20 01 01 71 01 00 00 00 01 00 00 66 77 00"),
            (SettingId::Mute, 1, "22 33 20 01 01 71 03 00 00 00 01 00 00 66 77 00"),
            (SettingId::Input, 3, "22 33 20 01 01 71 04 00 00 00 03 00 00 66 77 00"),
            (SettingId::Output, 1, "22 33 20 01 01 71 05 00 00 00 01 00 00 66 77 00"),
            (SettingId::BluetoothAptx, 0, "22 33 20 01 01 71 07 00 00 00 00 00 00 66 77 00"),
            (SettingId::RemoteControl, 0, "22 33 20 01 01 71 08 00 00 00 00 00 00 66 77 00"),
            (SettingId::ScreenBrightness, 2, "22 33 20 01 01 71 0A 00 00 00 02 00 00 66 77 00"),
            (SettingId::DigitalFilter, 5, "22 33 20 01 01 71 0D 00 00 00 05 00 00 66 77 00"),
            (SettingId::LineOutMode, 1, "22 33 20 01 01 71 0E 00 00 00 01 00 00 66 77 00"),
            (SettingId::LineOutMode, 0, "22 33 20 01 01 71 0E 00 00 00 00 00 00 66 77 00"),
            (SettingId::BluetoothMode, 1, "22 33 20 01 01 71 13 00 00 00 01 00 00 66 77 00"),
            (SettingId::AdatRate, 0, "22 33 20 01 01 71 15 00 00 00 00 00 00 66 77 00"),
            (SettingId::AdatChannel, 3, "22 33 20 01 01 71 16 00 00 00 03 00 00 66 77 00"),
            (SettingId::DsdFilter, 0, "22 33 20 01 01 71 1A 00 00 00 00 00 00 66 77 00"),
            (SettingId::Gain, 1, "22 33 20 01 01 71 17 00 00 00 01 00 00 66 77 00"),
            (SettingId::Gain, 0, "22 33 20 01 01 71 17 00 00 00 00 00 00 66 77 00"),
            (SettingId::Balance, -15, "22 33 20 01 01 71 18 FF FF FF F1 00 00 66 77 00"),
            (SettingId::Balance, 95, "22 33 20 01 01 71 18 00 00 00 5F 00 00 66 77 00"),
            (SettingId::Polarity, 0, "22 33 20 01 01 71 19 00 00 00 00 00 00 66 77 00"),
            (SettingId::ScreenTimeout, 0, "22 33 20 01 01 71 1B 00 00 00 00 00 00 66 77 00"),
            (SettingId::ScreenTimeout, 60, "22 33 20 01 01 71 1B 00 00 00 3C 00 00 66 77 00"),
            (SettingId::ResidentDisplay, 0, "22 33 20 01 01 71 1C 00 00 00 00 00 00 66 77 00"),
            (SettingId::AutoStandby, 10, "22 33 20 01 01 71 1D 00 00 00 0A 00 00 66 77 00"),
            (SettingId::RemoteLrMode, 0, "22 33 20 01 01 71 1E 00 00 00 00 00 00 66 77 00"),
            (SettingId::RemoteMuteMode, 0, "22 33 20 01 01 71 1F 00 00 00 00 00 00 66 77 00"),
            (SettingId::RemoteC1Action, 12, "22 33 20 01 01 71 20 00 00 00 0C 00 00 66 77 00"),
            (SettingId::RemoteC2Action, 16, "22 33 20 01 01 71 21 00 00 00 10 00 00 66 77 00"),
            (SettingId::KeyAction, 11, "22 33 20 01 01 71 24 00 00 00 0B 00 00 66 77 00"),
            (SettingId::KeyDoubleAction, 7, "22 33 20 01 01 71 25 00 00 00 07 00 00 66 77 00"),
            (SettingId::InputOptions, 9, "22 33 20 01 01 71 28 00 00 00 09 00 00 66 77 00"),
            (SettingId::BrightnessOptions, 5, "22 33 20 01 01 71 29 00 00 00 05 00 00 66 77 00"),
            (SettingId::PcmFilterOptions, 33, "22 33 20 01 01 71 2A 00 00 00 21 00 00 66 77 00"),
            (SettingId::DsdFilterOptions, 2, "22 33 20 01 01 71 2B 00 00 00 02 00 00 66 77 00"),
            (SettingId::PeqOptions, 14, "22 33 20 01 01 71 2C 00 00 00 0E 00 00 66 77 00"),
            (SettingId::OutputOptions, 4, "22 33 20 01 01 71 2D 00 00 00 04 00 00 66 77 00"),
        ] {
            let request = only(&mut d, id, value);
            assert_echoed(&request, bytes);
            run(d.as_mut(), vec![request], |data| sim.answer(data));
            assert_eq!(d.value(id), Some(value), "{id:?}");
        }
        assert_eq!(sim.words[33] as i32, 95);
        for (id, value) in [
            (SettingId::Balance, 7),
            (SettingId::ScreenTimeout, 20),
            (SettingId::RemoteMuteMode, 2),
            (SettingId::KeyAction, 17),
            (SettingId::InputOptions, 0),
            (SettingId::InputOptions, 16),
            (SettingId::SampleRate, 44_100),
            (SettingId::BluetoothConnected, 1),
        ] {
            assert_eq!(d.set(id, value), Err(Error::OutOfRange { id, value }), "{id:?}");
        }
        for held in [SettingId::DacMode, SettingId::Crossfeed] {
            assert_eq!(d.set(held, 0), Err(Error::Unsupported(held)));
        }
    }

    #[test]
    fn sets_the_volume_in_the_official_steps() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        for (tenths, bytes, shown) in [
            (-300, "22 33 20 01 01 71 02 00 00 00 3C 00 00 66 77 00", -300),
            (0, "22 33 20 01 01 71 02 00 00 00 00 00 00 66 77 00", 0),
            (-5, "22 33 20 01 01 71 02 00 00 00 01 00 00 66 77 00", -5),
            (-500, "22 33 20 01 01 71 02 00 00 00 64 00 00 66 77 00", -500),
            // No −50.5 dB: rounded to −51 dB, as the official app does.
            (-505, "22 33 20 01 01 71 02 00 00 00 65 00 00 66 77 00", -510),
            (-990, "22 33 20 01 01 71 02 00 00 00 95 00 00 66 77 00", -990),
        ] {
            let request = only(&mut d, SettingId::Volume, tenths);
            assert_echoed(&request, bytes);
            // The official gap between volume writes.
            assert_eq!(request.settle_ms, 100);
            run(d.as_mut(), vec![request], |data| sim.answer(data));
            assert_eq!(d.value(SettingId::Volume), Some(shown), "{tenths}");
        }
        // The official −/+ steps: 0.5 dB above −50 dB, 1 dB below and down from −50 dB.
        assert_eq!(d.step(SettingId::Volume, -300, true), Some(-295));
        assert_eq!(d.step(SettingId::Volume, -500, true), Some(-495));
        assert_eq!(d.step(SettingId::Volume, -500, false), Some(-510));
        assert_eq!(d.step(SettingId::Volume, -510, true), Some(-500));
        assert_eq!(d.step(SettingId::Volume, 0, true), Some(0));
        assert_eq!(d.step(SettingId::Volume, -990, false), Some(-990));
        assert_eq!(d.step(SettingId::Mute, 0, true), None);
    }

    #[test]
    fn keeps_a_written_volume_against_stale_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        d.set(SettingId::Volume, -300).unwrap();
        // The knob's earlier value, reported while the write is on its way: dropped.
        d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 100));
        assert_eq!(d.value(SettingId::Volume), Some(-300));
        d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 60));
        // The write's own call, then two heartbeats: the device's reports count again.
        for _ in 0..3 {
            d.take_requests();
        }
        d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 80));
        assert_eq!(d.value(SettingId::Volume), Some(-400));
    }

    #[test]
    fn locks_the_volume_in_dac_mode_and_asks_before_full_level() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.confirmation(SettingId::LineOutMode, 1), Some(&DAC_MODE));
        assert_eq!(d.confirmation(SettingId::LineOutMode, 0), None);
        assert_eq!(d.confirmation(SettingId::Output, 0), None);
        let dac = d.set(SettingId::LineOutMode, 1).unwrap();
        run(d.as_mut(), dac, |data| sim.answer(data));
        // The official screen: 0.0 dB, locked, mute still free.
        assert_eq!(d.value(SettingId::Volume), Some(0));
        assert_eq!(d.unavailable(SettingId::Volume), Some(DAC_FIXED));
        assert!(matches!(d.set(SettingId::Volume, -300), Err(Error::NotAllowed { reason: DAC_FIXED, .. })));
        assert!(d.set(SettingId::Mute, 1).is_ok());
        // RCA + TRS now: dropping one needs no question; RCA alone, then TRS or both turns a port on at 0 dB.
        assert_eq!(d.confirmation(SettingId::Output, 0), None);
        let rca = d.set(SettingId::Output, 0).unwrap();
        run(d.as_mut(), rca, |data| sim.answer(data));
        assert_eq!(d.confirmation(SettingId::Output, 1), Some(&OUTPUT_AT_FULL_LEVEL));
        assert_eq!(d.confirmation(SettingId::Output, 2), Some(&OUTPUT_AT_FULL_LEVEL));
        let pre = d.set(SettingId::LineOutMode, 0).unwrap();
        run(d.as_mut(), pre, |data| sim.answer(data));
        assert_eq!(d.value(SettingId::Volume), Some(-500));
        assert_eq!(d.confirmation(SettingId::Output, 1), None);
    }

    /// The UAC switch: asked first, sent without waiting (official `ep`), and the device is expected to drop off
    /// USB and come back (official 45 s).
    #[test]
    fn switches_the_uac_mode_with_a_confirmation_and_a_reconnect() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.confirmation(SettingId::UacMode, 1), Some(&UAC_SWITCH));
        assert_eq!(d.reconnect_after(SettingId::UacMode, 1), Some(Reconnect { watch_ms: 5000, timeout_ms: 45_000 }));
        assert_eq!((d.confirmation(SettingId::UacMode, 0), d.reconnect_after(SettingId::UacMode, 0)), (None, None));
        assert_eq!(d.set(SettingId::UacMode, 0).unwrap(), vec![]);
        let request = only(&mut d, SettingId::UacMode, 1);
        assert_eq!(request.packet.data(), hex("22 33 20 01 01 71 09 00 00 00 01 00 00 66 77 00"));
        assert!(request.reply.is_none());
        assert_eq!(d.value(SettingId::UacMode), Some(1));
        assert_eq!(d.reconnect_after(SettingId::Mute, 1), None);
    }

    #[test]
    fn locks_what_the_official_screen_locks() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        // The device's own menu.
        d.handle_input(0, &device_frame(CMD_SYSTEM_STATUS, 1, 0, 1));
        assert_eq!(d.unavailable(SettingId::Mute), Some(MENU_OPEN));
        assert!(matches!(d.set(SettingId::Mute, 1), Err(Error::NotAllowed { reason: MENU_OPEN, .. })));
        let eq = d.eq().unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::NotAllowed { .. })));
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), Some(MENU_OPEN));
        d.handle_input(0, &device_frame(CMD_SYSTEM_STATUS, 1, 0, 0));
        assert!(d.set(SettingId::Mute, 1).is_ok());
        // Standby: only the power button.
        d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 0));
        assert_eq!(d.value(SettingId::Power), Some(0));
        assert_eq!(d.unavailable(SettingId::Mute), Some(STANDBY));
        assert_eq!(d.unavailable(SettingId::Power), None);
        assert_eq!(d.action_unavailable(ActionId::SelPress), Some(STANDBY));
        assert!(matches!(d.create_eq_preset(), Err(Error::NotAllowed { .. })));
        assert_echoed(&only(&mut d, SettingId::Power, 1), "22 33 20 01 01 71 01 00 00 00 01 00 00 66 77 00");
        assert_eq!(d.unavailable(SettingId::Mute), None);
        // The DSD filter at the high output level, shown as F-1.
        d.handle_input(0, &device_frame(CMD_OUTPUT_LEVEL, 1, 0, 1));
        assert_eq!(d.value(SettingId::DsdFilter), Some(0));
        assert_eq!(d.unavailable(SettingId::DsdFilter), Some(DSD_HIGH));
        assert!(matches!(d.set(SettingId::DsdFilter, 1), Err(Error::NotAllowed { reason: DSD_HIGH, .. })));
        d.set(SettingId::Gain, 0).unwrap();
        assert_eq!(d.value(SettingId::DsdFilter), Some(1));
        assert!(d.set(SettingId::DsdFilter, 1).is_ok());
        // aptX Adaptive with Bluetooth off; the status then reads "Off".
        d.set(SettingId::BluetoothMode, 2).unwrap();
        assert_eq!(d.unavailable(SettingId::BluetoothAptx), Some(APTX_BT_OFF));
        assert_eq!(d.value(SettingId::BluetoothConnected), Some(BLUETOOTH_STATE_OFF));
        // The ADAT channels the official selector offers for the rate.
        let offered = |d: &dyn Driver| (0..4).filter(|&c| !d.choice_unavailable(SettingId::AdatChannel, c)).count();
        assert_eq!(offered(d.as_ref()), 2);
        d.set(SettingId::AdatRate, 2).unwrap();
        assert_eq!(offered(d.as_ref()), 1);
        assert!(matches!(d.set(SettingId::AdatChannel, 1), Err(Error::NotAllowed { .. })));
        d.set(SettingId::AdatRate, 0).unwrap();
        assert_eq!(offered(d.as_ref()), 4);
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let updates = d.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 0, 4));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::DigitalFilter, value: 4 }]);
        let updates = d.handle_input(0, &device_frame(CMD_BALANCE, 1, 1, (-40i32) as u32));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Balance, value: -40 }]);
        let updates = d.handle_input(0, &device_frame(CMD_GET_SAMPLING, 1, 0, 11));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::SampleRate, value: 2_822_400 }]);
        let updates = d.handle_input(0, &device_frame(CMD_BLUETOOTH_STATE, 1, 0, 1));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::BluetoothConnected, value: 1 }]);
        let updates = d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 120));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Volume, value: -700 }]);
        // Values the official parser drops: out of range, not in steps of 5, a zero mask, or a multi-frame report.
        for (c, data) in [
            (CMD_PCM_FILTER, 6),
            (CMD_BALANCE, 7),
            (CMD_DIM_SCREEN_TIMEOUT, 20),
            (CMD_INPUT, 4),
            (CMD_INPUT_OPTIONS, 0),
            (CMD_KEY_ACTION, 17),
            (CMD_GET_SAMPLING, 17),
            (CMD_VOLUME, 150),
        ] {
            assert_eq!(d.handle_input(0, &device_frame(c, 1, 0, data)), vec![], "{c:04X}");
        }
        assert_eq!(d.handle_input(0, &device_frame(CMD_PCM_FILTER, 2, 0, 1)), vec![]);
        // The PEQ switch and config: −1 is off; a config turns it on.
        let updates = d.handle_input(0, &device_frame(cmd::SWITCH_MCU_CONFIG, 1, 0, u32::MAX));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        let updates = d.handle_input(0, &device_frame(cmd::SWITCH_MCU_CONFIG, 1, 0, 0));
        assert_eq!(
            updates,
            [
                Update::Eq,
                Update::Setting { id: SettingId::EqEnabled, value: 1 },
                Update::Setting { id: SettingId::EqPreset, value: 0 },
            ]
        );
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 3.0);
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_ENABLE_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 2));
        assert_eq!(updates, [Update::Eq, Update::Setting { id: SettingId::EqPreset, value: 2 }]);
        assert_eq!(d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 3)), vec![]);
        // Another report id, or not a frame.
        assert_eq!(d.handle_input(1, &device_frame(CMD_PCM_FILTER, 1, 0, 1)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
    }

    /// The official selector: off and another config while on go out alone (controller); on, and a config while
    /// off, the store's way, with the `0x1204` read after it.
    #[test]
    fn switches_the_peq_as_the_official_selector_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let frames = |requests: &[Request]| -> Vec<(u16, u32, u32)> {
            requests.iter().map(|r| (sent(r).cmd, sent(r).data, r.settle_ms)).collect()
        };
        let off = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].packet.data(), hex("22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00"));
        assert_eq!((off[0].settle_ms, off[0].reply.is_none()), (0, true));
        run(d.as_mut(), off, |data| sim.answer(data));
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(0), Some(1)));
        assert_eq!(d.set(SettingId::EqEnabled, 0).unwrap(), vec![]);
        let on = d.set(SettingId::EqEnabled, 1).unwrap();
        assert_eq!(frames(&on), [(0x110E, 1, 170), (0x1204, 0, 90)]);
        assert_eq!(on[1].packet.data(), hex("22 33 10 01 01 12 04 00 00 00 00 00 00 66 77 00"));
        run(d.as_mut(), on, |data| sim.answer(data));
        let choose = d.set(SettingId::EqPreset, 2).unwrap();
        assert_eq!(choose.len(), 1);
        assert_eq!(choose[0].packet.data(), hex("22 33 20 01 01 11 0E 00 00 00 02 00 00 66 77 00"));
        run(d.as_mut(), choose, |data| sim.answer(data));
        assert_eq!(sim.words[28], 3);
        assert_eq!(d.eq().unwrap().preset, Some(2));
        assert_eq!(d.set(SettingId::EqPreset, 2).unwrap(), vec![]);
        // A config while off turns the PEQ on.
        let off = d.set(SettingId::EqEnabled, 0).unwrap();
        run(d.as_mut(), off, |data| sim.answer(data));
        let choose = d.set(SettingId::EqPreset, 0).unwrap();
        assert_eq!(frames(&choose), [(0x110E, 0, 170), (0x1204, 0, 90)]);
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(1), Some(0)));
    }

    #[test]
    fn applies_an_eq_to_the_config_in_use_as_the_official_app_saves_it() {
        let mut sim = Sim::new();
        sim.configs[1].bands_l[0] = peq::RawBand { enabled: true, filter: 4, gain: -10, freq_hz: 105, q: 7070 };
        // The 11th band, which the official app does not show on the E50 II.
        sim.configs[1].bands_l[10] = peq::RawBand { enabled: true, filter: 1, gain: 5, freq_hz: 9000, q: 20000 };
        sim.configs[1].bands_r = sim.configs[1].bands_l;
        let (mut d, _) = connect(&mut sim);
        let mut eq = d.eq().unwrap();
        assert_eq!(eq.bands.len(), 10);
        assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
        eq.preamp_db = -3.5;
        eq.bands[0].gain_db = -2.5;
        eq.bands[1] = EqBand::peaking(1000.0, 1.41, 3.0);
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(sent(&requests[0]), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        assert_eq!(requests.len(), 1 + 4 + 10 * peq::BANDS);
        // The official E50 II timing: 60 ms after the switch, 10 ms after every second band, 20 ms at the end.
        let settles: Vec<(usize, u32)> =
            requests.iter().enumerate().filter(|(_, r)| r.settle_ms > 0).map(|(i, r)| (i, r.settle_ms)).collect();
        assert_eq!(settles, [(0, 60), (24, 10), (44, 10), (64, 10), (84, 10), (104, 10), (114, 20)]);
        run(d.as_mut(), requests, |data| sim.answer(data));
        let stored = &sim.configs[1];
        assert_eq!(stored.preamp_l, 0x0156310D);
        assert_eq!(stored.bands_l[0], peq::RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
        assert_eq!(stored.bands_r[1], peq::RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 });
        assert_eq!(stored.bands_r[2], peq::RawBand::OFF);
        assert_eq!(stored.bands_r[10], peq::RawBand { enabled: true, filter: 1, gain: 5, freq_hz: 9000, q: 20000 });
        assert_eq!(stored.name, "Bass");
        let shown = d.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db), (Some(1), -3.5));
        assert_eq!(shown.bands[1], EqBand::peaking(1000.0, 1.41, 3.0));
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let eq = d.eq().unwrap();
        let mut loud = eq.clone();
        loud.preamp_db = 1.0;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        let mut wide = eq.clone();
        wide.bands[3].q = 25.0;
        assert!(matches!(d.set_eq(&wide), Err(Error::InvalidEq(_))));
        let mut eleven = eq.clone();
        eleven.bands.push(EMPTY);
        assert!(matches!(d.set_eq(&eleven), Err(Error::InvalidEq(_))));
        let mut shelf = eq.clone();
        shelf.bands[3].filter = FilterType::LowShelf;
        assert!(matches!(d.set_eq(&shelf), Err(Error::InvalidEq(m)) if m.contains("peaking")));
        d.set(SettingId::EqEnabled, 0).unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::NotAllowed { id: SettingId::EqEnabled, .. })));
    }

    #[test]
    fn shows_a_config_with_separate_channels_read_only() {
        let mut sim = Sim::new();
        sim.configs[1].bands_r[0].gain = 10;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert!(warnings(&ex.updates).iter().any(|w| w.contains("EQ2")));
        assert!(matches!(d.set_eq(&E50_II_EQ.default_eq()), Err(Error::InvalidEq(_))));
        d.set(SettingId::EqPreset, 0).unwrap();
        assert!(d.eq().is_some());
    }

    /// The official rename (`tz`) and create (`createPeqConfig`): the E50 II keeps up to 3 configs and cannot delete
    /// one.
    #[test]
    fn renames_and_creates_configs_as_the_official_app_does() {
        let mut sim = Sim::new();
        sim.configs.pop();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.eq_preset_name_max(), Some(14));
        assert!(d.creates_eq_presets());
        let rename = d.rename_eq_preset(1, "  Warm\u{7}é Bass for the desk  ").unwrap();
        let frames: Vec<(u16, u8, u8, u32, u32)> =
            rename.iter().map(|r| (sent(r).cmd, sent(r).total, sent(r).cur, sent(r).data, r.settle_ms)).collect();
        assert_eq!(
            frames,
            [
                (0x110C, 1, 1, 1, 50),
                (0x110D, 4, 0, u32::from_le_bytes(*b"Warm"), 0),
                (0x110D, 4, 1, u32::from_le_bytes(*b" Bas"), 0),
                (0x110D, 4, 2, u32::from_le_bytes(*b"s fo"), 0),
                (0x110D, 4, 3, u32::from_le_bytes([b'r', b' ', 0, 0]), 80),
            ]
        );
        assert!(rename.iter().all(|r| r.reply.is_none()));
        assert_eq!(rename[1].packet.data(), hex("22 33 20 04 00 11 0D 6D 72 61 57 00 00 66 77 00"));
        run(d.as_mut(), rename, |data| sim.answer(data));
        // Cut to 14 bytes after the clean-up, as the official app does: the space before "the" stays.
        assert_eq!(sim.configs[1].name, "Warm Bass for ");
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("Warm Bass for "));
        // A clash gets "(1)"; an empty name becomes "devconfigN".
        let clash = d.rename_eq_preset(1, "DEVCONFIG1").unwrap();
        run(d.as_mut(), clash, |data| sim.answer(data));
        assert_eq!(sim.configs[1].name, "DEVCONFIG1(1)");
        let empty = d.rename_eq_preset(1, "  ").unwrap();
        run(d.as_mut(), empty, |data| sim.answer(data));
        assert_eq!(sim.configs[1].name, "devconfig2");
        // Create: a copy of the config in use (EQ2), its 74 words, the new config selected, then its name.
        assert_eq!(d.create_eq_preset_unavailable(), None);
        let create = d.create_eq_preset().unwrap();
        assert_eq!(create.len(), 74 + 1 + 5);
        let first = sent(&create[0]);
        assert_eq!((first.cmd, first.total, first.cur), (0x110B, 74, 0));
        assert_eq!(create[0].packet.data()[..5], hex("22 33 20 4A 00")[..]);
        let settles: Vec<(usize, u32)> =
            create.iter().enumerate().filter(|(_, r)| r.settle_ms > 0).map(|(i, r)| (i, r.settle_ms)).collect();
        assert_eq!(
            settles,
            [
                (9, 20),
                (19, 20),
                (29, 20),
                (39, 20),
                (49, 20),
                (59, 20),
                (69, 20),
                (73, 120),
                (74, 120),
                (75, 50),
                (79, 80)
            ]
        );
        assert_eq!(sent(&create[74]), Frame::write(cmd::SWITCH_MCU_CONFIG, 2));
        assert_eq!(sent(&create[75]), Frame::write(cmd::RENAME_CONFIG_INDEX, 2));
        run(d.as_mut(), create, |data| sim.answer(data));
        assert_eq!(sim.configs.len(), 3);
        assert_eq!(sim.configs[2].name, "devconfig3");
        assert_eq!(sim.configs[2].bands_l, sim.configs[1].bands_l);
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(1), Some(2)));
        assert_eq!(d.eq_preset_name(2).as_deref(), Some("devconfig3"));
        // Three configs: no more.
        assert_eq!(d.create_eq_preset_unavailable(), Some(CONFIGS_FULL));
        assert!(matches!(d.create_eq_preset(), Err(Error::NotAllowed { reason: CONFIGS_FULL, .. })));
    }

    /// The official controller's commands (`eN`): the SEL key, the pairing clear and the scenes, each waiting for
    /// the echo of 1.
    #[test]
    fn runs_the_official_actions() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let actions: Vec<(ActionId, AfterAction, bool)> =
            d.actions().iter().map(|a| (a.id, a.after, a.confirm.is_some())).collect();
        let reconnect = AfterAction::Reconnect(Reconnect { watch_ms: 5000, timeout_ms: 45_000 });
        assert_eq!(
            actions,
            [
                (ActionId::SelPress, reconnect, false),
                (ActionId::BtPairingClear, AfterAction::Nothing, true),
                (ActionId::SceneRecall, reconnect, false),
                (ActionId::SceneSave, AfterAction::Nothing, true),
            ]
        );
        // SEL once (assigned: switch input): the press, then the settings read again.
        let press = d.act(ActionId::SelPress, 0).unwrap();
        assert_eq!(press.len(), 2);
        assert_echoed(&press[0], "22 33 20 01 01 71 26 00 00 00 01 00 00 66 77 00");
        assert_eq!(press[1].packet.data(), hex("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00"));
        assert!(press[1].reply.is_none());
        run(d.as_mut(), press, |data| sim.answer(data));
        // SEL twice with "turn display off" assigned: nothing read after it.
        d.set(SettingId::KeyDoubleAction, 11).unwrap();
        let press = d.act(ActionId::SelPress, 1).unwrap();
        assert_eq!(press.len(), 1);
        assert_echoed(&press[0], "22 33 20 01 01 71 27 00 00 00 01 00 00 66 77 00");
        // The pairing clear, asked first: Bluetooth shows disconnected.
        d.handle_input(0, &device_frame(CMD_BLUETOOTH_STATE, 1, 0, 1));
        assert_eq!(d.action_confirmation(ActionId::BtPairingClear, 0), Some(&BT_CLEAR));
        let clear = d.act(ActionId::BtPairingClear, 0).unwrap();
        assert_eq!(clear.len(), 1);
        assert_echoed(&clear[0], "22 33 20 01 01 71 14 00 00 00 01 00 00 66 77 00");
        assert_eq!(d.value(SettingId::BluetoothConnected), Some(0));
        // Scenes: recall (the settings read 250 ms after the echo) and save (asked first, then read again).
        assert_eq!(d.action_confirmation(ActionId::SceneRecall, 1), None);
        let recall = d.act(ActionId::SceneRecall, 1).unwrap();
        assert_echoed(&recall[0], "22 33 20 01 01 71 12 00 00 00 01 00 00 66 77 00");
        assert_eq!((recall[0].settle_ms, sent(&recall[1]).cmd, recall[1].reply.is_none()), (250, 0x710C, true));
        assert_eq!(d.action_confirmation(ActionId::SceneSave, 0), Some(&SCENE_SAVE));
        let save = d.act(ActionId::SceneSave, 0).unwrap();
        assert_echoed(&save[0], "22 33 20 01 01 71 2E 00 00 00 01 00 00 66 77 00");
        assert_eq!((save[0].settle_ms, sent(&save[1]).cmd), (0, 0x710C));
        assert_echoed(&d.act(ActionId::SceneSave, 1).unwrap()[0], "22 33 20 01 01 71 2F 00 00 00 01 00 00 66 77 00");
        assert_echoed(&d.act(ActionId::SceneRecall, 0).unwrap()[0], "22 33 20 01 01 71 11 00 00 00 01 00 00 66 77 00");
        assert!(matches!(d.act(ActionId::SceneRecall, 2), Err(Error::ActionNotAllowed { .. })));
        assert!(matches!(d.act(ActionId::BtPairingClear, 1), Err(Error::ActionNotAllowed { .. })));
    }

    /// The official app reads the preview state after the sync (0, 0.5, 1.5, 3.5 and 7 s, until answered).
    #[test]
    fn reads_the_preview_state_and_warns_when_a_preview_plays() {
        let reads = |wire: &Wire<Sim>| wire.frames().iter().filter(|f| f.cmd == CMD_PEQ_PREVIEW_STATE).count();
        let mut wire = Wire::new(E50_II.open(), Sim { answers_preview: false, ..Sim::new() });
        assert_eq!(wire.init(), 0);
        wire.heartbeats(9);
        assert_eq!(reads(&wire), 5);
        // Answered: no more reads. A preview the official app left playing: warned once.
        let mut wire = Wire::new(E50_II.open(), Sim { preview: [0x0101_0100, 7, 9], ..Sim::new() });
        assert_eq!(wire.init(), 0);
        wire.heartbeats(9);
        assert_eq!(reads(&wire), 1);
        assert_eq!(warnings(&wire.updates).len(), 1);
        assert!(warnings(&wire.updates)[0].contains("PEQ preview"));
    }

    /// No echo within 5 s: the official controller reads the settings again (`ex`) and shows no error. The read
    /// waits for the block (10 s, three times) and fails only when that does not come either.
    #[test]
    fn reads_the_settings_again_when_a_write_is_not_echoed() {
        let mut sim = Sim { echoes: false, ..Sim::new() };
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::DigitalFilter, 4).unwrap();
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(ex.frames(), [(0x710D, 4), (0x710C, 0)]);
        let reread = &ex.sent[1];
        assert_eq!(reread.packet.data(), hex("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00"));
        assert_eq!((reread.timeout_ms, reread.retries, reread.reply_optional()), (10_000, 2, false));
        assert!(reread.is_reply(0, &device_frame(CMD_GET_SETTINGS, 49, 0, 1)));
        assert!(!reread.is_reply(0, &device_frame(CMD_GET_SETTINGS, 1, 0, 1)));
        assert_eq!(d.value(SettingId::DigitalFilter), Some(4));
        // An echo that comes: nothing more.
        sim.echoes = true;
        let requests = d.set(SettingId::DigitalFilter, 2).unwrap();
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(ex.frames(), [(0x710D, 2)]);
        // Actions that read the settings anyway read them once.
        sim.echoes = false;
        let requests = d.act(ActionId::SceneSave, 0).unwrap();
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(ex.commands(), [0x712E, 0x710C]);
        // The UAC switch and the PEQ selector wait for nothing.
        let requests = d.set(SettingId::EqPreset, 2).unwrap();
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(ex.commands(), [0x110E]);
    }

    /// The official store guesses from the upload header whether the device counts its PEQ configs from 1 and then
    /// adds 1 to the numbers it sends (`iR`) and takes 1 from those it gets (`ik`). The home selector, while the
    /// PEQ is on, sends the number as it is.
    #[test]
    fn numbers_peq_configs_from_one_when_the_upload_header_says_so() {
        // From 0: the header's index is below the count.
        let mut sim = Sim::new();
        sim.configs.pop();
        let (mut d, _) = connect(&mut sim);
        let first = |requests: &[Request]| sent(&requests[0]);
        assert_eq!(first(&d.set_eq(&d.eq().unwrap()).unwrap()), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        // From 1: the header's index equals the count (2 of 2).
        let mut sim = Sim { header_current: Some(2), ..Sim::new() };
        sim.configs.pop();
        let (mut d, _) = connect(&mut sim);
        // The block's config 1 is the store's config 0 now.
        assert_eq!((d.value(SettingId::EqPreset), d.eq().unwrap().preset), (Some(0), Some(0)));
        let save = d.set_eq(&d.eq().unwrap()).unwrap();
        assert_eq!(first(&save), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        assert_eq!(first(&d.rename_eq_preset(0, "Room").unwrap()), Frame::write(cmd::RENAME_CONFIG_INDEX, 1));
        // The home selector while on: as it is.
        assert_eq!(first(&d.set(SettingId::EqPreset, 1).unwrap()), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        // The store's switch: one more.
        d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(first(&d.set(SettingId::EqPreset, 0).unwrap()), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(first(&d.set(SettingId::EqEnabled, 1).unwrap()), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        let create = d.create_eq_preset().unwrap();
        assert_eq!(sent(&create[74]), Frame::write(cmd::SWITCH_MCU_CONFIG, 3));
        assert_eq!(sent(&create[75]), Frame::write(cmd::RENAME_CONFIG_INDEX, 3));
        // Reports: 1–3, one less.
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 2));
        assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 1 }));
        assert_eq!(d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 0)), vec![]);
        // A header index of 0 means from 0 again.
        let mut d = E50_II.open();
        let mut sim = Sim { header_current: Some(2), ..Sim::new() };
        sim.configs.pop();
        run_init(d.as_mut(), |data| sim.answer(data));
        sim.header_current = Some(0);
        assert_eq!(d.value(SettingId::EqPreset), Some(0));
        run(d.as_mut(), vec![read(cmd::UPLOAD, 0)], |data| sim.answer(data));
        // The block's config 1 is the store's config 1 again, and goes out as 1.
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert_eq!(first(&d.set_eq(&d.eq().unwrap()).unwrap()), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
    }

    #[test]
    fn groups_the_settings_as_the_official_home_screen_does() {
        let d = E50_II.open();
        let in_sections: Vec<SettingId> = d
            .sections()
            .iter()
            .flat_map(|s| s.items)
            .filter_map(|i| if let SectionItem::Setting(id) = i { Some(*id) } else { None })
            .collect();
        let mut expected: Vec<SettingId> = E50_II
            .settings
            .iter()
            .map(|s| s.id)
            .filter(|id| ![SettingId::EqEnabled, SettingId::EqPreset].contains(id))
            .collect();
        assert_eq!(in_sections, expected);
        expected.sort();
        expected.dedup();
        assert_eq!(expected.len(), in_sections.len());
        let actions: Vec<ActionId> = d
            .sections()
            .iter()
            .flat_map(|s| s.items)
            .filter_map(|i| if let SectionItem::Action(id) = i { Some(*id) } else { None })
            .collect();
        assert_eq!(actions, [ActionId::SelPress, ActionId::BtPairingClear, ActionId::SceneRecall, ActionId::SceneSave]);
        let keys: Vec<&str> = d.sections().iter().map(|s| s.key).collect();
        assert_eq!(
            keys,
            [
                "sel_control",
                "volume",
                "input_settings",
                "bluetooth",
                "optical_input",
                "output_settings",
                "display_settings",
                "advanced_settings",
                "cycle_range",
                "scenes"
            ]
        );
    }

    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let mut d = E50_II.open();
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert_eq!(d.set_eq(&E50_II_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.eq(), None);
        assert_eq!(d.unavailable(SettingId::Mute), Some(SYNCING));
        assert!(matches!(d.act(ActionId::SceneRecall, 0), Err(Error::ActionNotAllowed { reason: SYNCING, .. })));
        assert!(d.take_requests().is_empty());
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut sim = Sim::new();
        sim.configs.pop();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in E50_II.settings {
            let values: Vec<i32> = match spec.kind {
                SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
                SettingKind::Mask { bits, .. } => bits.iter().map(|c| c.value).collect(),
                SettingKind::Status(_) | SettingKind::Toggle => vec![0, 1],
                SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).collect(),
            };
            for v in values {
                if let Ok(r) = d.set(spec.id, v) {
                    ex.sent.extend(r);
                }
            }
        }
        d.set(SettingId::Power, 1).unwrap();
        d.set(SettingId::EqEnabled, 1).unwrap();
        d.set(SettingId::EqPreset, 0).unwrap();
        ex.sent.extend(d.set_eq(&E50_II_EQ.default_eq()).unwrap());
        ex.sent.extend(d.rename_eq_preset(0, "x").unwrap());
        ex.sent.extend(d.create_eq_preset().unwrap());
        for action in d.actions() {
            for c in action.choices {
                ex.sent.extend(d.act(action.id, c.value).unwrap());
            }
        }
        ex.sent.extend(d.keepalive().unwrap().requests);
        ex.sent.extend(d.close_requests());
        // Factory reset, unused numbers, the remote buttons' own commands, the system save, the USB serial, PEQ
        // config delete and L/R modes, other models' save, preview and heartbeat commands.
        let forbidden = [
            0x710B, 0x7106, 0x7110, 0x7122, 0x7123, 0x7130, 0x7132, 0x110A, 0x1112, 0x110F, 0x1110, 0x9E01, 0x111A,
            0x111B, 0x1109, 0x1207,
        ];
        for f in ex.sent.iter().map(sent) {
            assert!(!forbidden.contains(&f.cmd), "sent {:04X}", f.cmd);
            // The preview state is only read.
            assert!(!(f.cmd == CMD_PEQ_PREVIEW_STATE && f.protocol_type != hid::READ_NACK), "wrote the preview state");
        }
    }
}
