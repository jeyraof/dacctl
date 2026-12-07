//! TOPPING D900.
//!
//! Spec: `docs/protocols/topping/d900.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app's D900 controller (module 28793): read the serial number (1.2 s at
//! most), read the capability block (the official app controls nothing unless it matches), announce the PC
//! session until the device answers that it is ready (200 ms after each "not yet"), send `agreementConfig`,
//! read the 51-word settings block; then, with the device on, read the PEQ configs and, where the device
//! reports its screen, the screen state. Like the official app, each step goes out when the device has
//! answered the one before, and the step is sent again after 10 s without an answer (its phase watch). No
//! request waits for less: a device that first sends its state for seconds, as a real DX1 II does, is
//! answered in time. The controller's frames go out as frame 0 of 1 (`01 00`); the PEQ paths the official app
//! shares with other models keep their own `01 01`. A heartbeat goes out every 5 s; after more than 10 s
//! without a frame from the device, the session starts again from the capability block, as the official
//! controller does ([`Driver::keepalive`]). Closing sends the official "end session" command
//! ([`Driver::close_requests`]).
//!
//! Every official home screen control is here, in the official order and groups: power (standby), mute,
//! volume (−99 to +8 dB) and its step, the sample rate, the screen state, crossfeed, input, output, scenes, the
//! input settings (switching mode, options, USB port, UAC mode, Bluetooth, aptX, I²S phase and DSD channel, DSD
//! mute), the output settings (options, level, polarity, balance), the display settings (theme, home screen,
//! language, brightness, VU reference, level meter) and the advanced settings (power trigger, DSD bypass, the
//! three memories, remote, knob and remote button functions); the PEQ switch, choosing a config, writing its
//! 10 bands with every filter type and a preamp of ±12 dB, renaming and creating configs. Each setting write
//! waits for the device's result frame (`0x7145`), applies its value as the official controller does
//! (revision counters) and locks the controls while power, scenes, the USB port or the UAC mode change
//! (`controlsLocked`). Changes that may drop the device off USB say so ([`Driver::reconnect_after`]).
//! Left out: factory reset, firmware update, the cloud PEQ preview, the live VU and spectrum streams, and
//! the PEQ editor's per-value writes, L/R editing and deleting configs (docs/protocols/topping/d900.md).

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{
    ActionId, ActionSpec, AfterAction, Choice, Confirm, DeviceModel, Reconnect, Section, SectionItem, SettingId,
    SettingKind, SettingSpec, Status, Unit,
};
use crate::transport::{ReplyMatch, Request};

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Start, Words, cmd, confirmed, echo_of, send};
use super::peq::{self, ConfigUpload, PeqConfig, RawBand};

const LAYOUT: Layout = Layout::Shifted;

// D900 commands (official constant table, module 18773). The 0x71xx numbers are this model's own.
const CMD_POWER: u16 = 0x7101;
const CMD_VOLUME: u16 = 0x7102;
const CMD_MUTE: u16 = 0x7103;
const CMD_INPUT: u16 = 0x7104;
const CMD_OUTPUT: u16 = 0x7105;
const CMD_BLUETOOTH: u16 = 0x7106;
const CMD_APTX: u16 = 0x7107;
const CMD_REMOTE: u16 = 0x7108;
const CMD_UAC: u16 = 0x7109;
const CMD_SCREEN_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as 51 frames numbered from 0.
const CMD_GET_SETTINGS: u16 = 0x710C;
/// The sample rate, as the device reports it.
const CMD_SAMPLING: u16 = 0x710F;
const CMD_CALL_C1: u16 = 0x7111;
const CMD_CALL_C2: u16 = 0x7112;
const CMD_HOME_PAGE: u16 = 0x7113;
const CMD_THEME: u16 = 0x7114;
const CMD_POWER_TRIGGER: u16 = 0x7115;
const CMD_BALANCE: u16 = 0x7116;
/// Output level, 4 V or 5 V (the DX5 II's headphone gain has the same number).
const CMD_OUTPUT_LEVEL: u16 = 0x7117;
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
const CMD_USB_SELECT: u16 = 0x7127;
const CMD_IIS_PHASE: u16 = 0x7128;
const CMD_CROSSFEED_MEMORY: u16 = 0x7129;
const CMD_IIS_CHANNEL: u16 = 0x712A;
const CMD_CROSSFEED_TYPE: u16 = 0x712B;
const CMD_CROSSFEED_CONVOLUTION: u16 = 0x712C;
const CMD_CROSSFEED_SIMPLE: u16 = 0x712D;
const CMD_PEQ_STATE: u16 = 0x7132;
/// The serial number, 12 frames: read first on connect.
const CMD_SERIAL: u16 = 0x7133;
/// The display serial, 8 frames. dacctl does not ask for it; another app may ([`Driver::log_redact`]).
const CMD_DISPLAY_SERIAL: u16 = 0x7148;
const CMD_HEARTBEAT: u16 = 0x7134;
const CMD_SAVE_C1: u16 = 0x7135;
const CMD_SAVE_C2: u16 = 0x7136;
/// VU style: in the settings block, with no control on the D900's screen.
const CMD_VU_STYLE: u16 = 0x713A;
const CMD_DSD_MUTE: u16 = 0x713B;
const CMD_DSD_BYPASS: u16 = 0x713C;
/// Asks the device whether its screen is on; it answers with [`CMD_SCREEN_STATE`].
const CMD_GET_SCREEN_STATE: u16 = 0x7140;
const CMD_SCREEN_STATE: u16 = 0x7141;
/// The capability block, 12 frames numbered from 0.
const CMD_CAPABILITIES: u16 = 0x7144;
/// The result of a write: three frames, the command, a status (0 for success) and the value.
const CMD_RESULT: u16 = 0x7145;
/// The selected PEQ config, as the device reports it.
const CMD_PEQ_INDEX: u16 = 0x7149;

const CAPABILITY_WORDS: u8 = 12;
const SETTINGS_WORDS: u8 = 51;
const RESULT_WORDS: u8 = 3;

/// Settings block words (official parser, module 89988 `X`).
const W_POWERED: usize = 0;
const W_VOLUME: usize = 9;
const W_INPUT: usize = 11;
const W_OUTPUT: usize = 12;
const W_BALANCE: usize = 17;
const W_USB_SELECT: usize = 18;
const W_UAC: usize = 19;
const W_SAMPLING: usize = 26;
/// `0` auto (the device picks the input), `1` manual.
const W_INPUT_MODE: usize = 27;
/// Bit `n` set: input `n` can be chosen.
const W_INPUT_OPTIONS: usize = 28;
const W_OUTPUT_OPTIONS: usize = 29;
const W_VOLUME_STEP: usize = 30;
const W_CROSSFEED_TYPE: usize = 43;
const W_CONVOLUTION: usize = 44;
const W_SIMPLE: usize = 45;
const W_PEQ_INDEX: usize = 48;
const W_MCU_VERSION: usize = 49;

/// The settings block word each command's value goes to (official table, module 16004 `C`): the device reports
/// changes made on it with these commands, and a confirmed write lands there too.
const WORD_OF: &[(u16, usize)] = &[
    (CMD_POWER, W_POWERED),
    (CMD_VOLUME, W_VOLUME),
    (CMD_MUTE, 10),
    (CMD_INPUT, W_INPUT),
    (CMD_OUTPUT, W_OUTPUT),
    (CMD_OUTPUT_LEVEL, 13),
    (CMD_HOME_PAGE, 14),
    (CMD_THEME, 15),
    (CMD_POWER_TRIGGER, 16),
    (CMD_BALANCE, W_BALANCE),
    (CMD_USB_SELECT, W_USB_SELECT),
    (CMD_UAC, W_UAC),
    (CMD_BLUETOOTH, 20),
    (CMD_APTX, 21),
    (CMD_REMOTE, 22),
    (CMD_KNOB, 23),
    (CMD_SCREEN_BRIGHTNESS, 24),
    (CMD_LANGUAGE, 25),
    (CMD_SAMPLING, W_SAMPLING),
    (CMD_INPUT_MODE, W_INPUT_MODE),
    (CMD_INPUT_OPTIONS, W_INPUT_OPTIONS),
    (CMD_OUTPUT_OPTIONS, W_OUTPUT_OPTIONS),
    (CMD_VOLUME_STEP, W_VOLUME_STEP),
    (CMD_POLARITY, 31),
    (CMD_VOLUME_MEMORY, 32),
    (CMD_PEQ_MEMORY, 33),
    (CMD_CROSSFEED_MEMORY, 34),
    (CMD_IIS_PHASE, 35),
    (CMD_IIS_CHANNEL, 36),
    (CMD_DSD_MUTE, 37),
    (CMD_VU_LEVEL, 38),
    (CMD_VU_MODE, 39),
    (CMD_VU_STYLE, 40),
    (CMD_REMOTE_A, 41),
    (CMD_REMOTE_B, 42),
    (CMD_CROSSFEED_TYPE, W_CROSSFEED_TYPE),
    (CMD_CROSSFEED_CONVOLUTION, W_CONVOLUTION),
    (CMD_CROSSFEED_SIMPLE, W_SIMPLE),
    (CMD_DSD_BYPASS, 46),
    (CMD_PEQ_STATE, 47),
    (CMD_PEQ_INDEX, W_PEQ_INDEX),
];

fn word_of(command: u16) -> Option<usize> {
    WORD_OF.iter().find(|&&(c, _)| c == command).map(|&(_, i)| i)
}

/// The largest value of each settings block word the official parser accepts: a block with a larger one
/// is not a D900 settings block. Word 17 (balance) and words 28–29 have rules of their own.
const MAXIMA: &[(usize, u32)] = &[
    (0, 1),
    (9, 214),
    (10, 1),
    (11, 7),
    (12, 3),
    (13, 1),
    (14, 2),
    (15, 8),
    (16, 2),
    (18, 2),
    (19, 1),
    (20, 1),
    (21, 1),
    (22, 1),
    (23, 10),
    (24, 3),
    (25, 1),
    (26, 16),
    (27, 1),
    (28, 255),
    (29, 7),
    (30, 1),
    (31, 1),
    (32, 2),
    (33, 2),
    (34, 2),
    (35, 1),
    (36, 1),
    (37, 2),
    (38, 1),
    (39, 3),
    (40, 1),
    (41, 10),
    (42, 10),
    (43, 2),
    (44, 1),
    (45, 3),
    (46, 1),
    (47, 1),
    (48, 9),
];

/// Sample rates by the code in settings block word 26 (official table, module 16004 `J`); `0` no signal.
const SAMPLE_RATES: [i32; 17] = [
    0, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000, 2_822_400, 5_644_800,
    11_289_600, 22_579_200, 45_158_400, 49_152_000,
];

/// The official heartbeat period.
const HEARTBEAT_MS: u32 = 5000;
/// How long the official controller waits for the serial number before it goes on.
const SERIAL_MS: u32 = 1200;
/// The official controller's phase watch: a connect step goes out again after 10 s without an answer.
const PHASE_WATCH_MS: u32 = 10_000;
/// Times a connect step is sent again before dacctl gives up (the official app keeps trying).
const PHASE_RESENDS: u8 = 2;
/// The official app announces the session again 200 ms after the device answers "not yet".
const CONNECT_RETRY_MS: u32 = 200;
/// "Not yet" answers before giving up: 10 s of them, the official phase watch.
const MAX_NOT_YET: u8 = 50;
/// Reads of a block that arrived incomplete or that the official parser rejects, after the first.
const MAX_REREADS: u8 = 2;
/// How long the official app waits for a write's result frame.
const RESULT_TIMEOUT_MS: u32 = 5000;
/// How long the official app waits for the settings block outside the connect (`ek`).
const SYNC_READ_MS: u32 = 5000;
/// How long the official app checks for the device's report of a selected config (25 checks, 100 ms apart).
const SELECT_WAIT_MS: u32 = 2400;
/// The official app sends a volume at most every 120 ms.
const VOLUME_GAP_MS: u32 = 120;
/// After a write while the device's screen is off, the official app asks for its state 800 ms later.
const SCREEN_CHECK_MS: u32 = 800;
/// Keepalive ticks without a frame before the session starts again (more than 10 s, as the official app).
const SILENT_TICKS: u8 = 4;
/// Keepalive ticks without an upload frame before the PEQ read is sent again (the official app: 8 s).
const UPLOAD_TICKS: u8 = 2;
/// What the official app expects after a change that may drop the device off USB: the drop within 10 s, the
/// device back within 60 s (its reconnect watch for the USB port, the UAC mode and scenes; the 10 s
/// expected-disconnect window of standby).
const RECONNECT: Reconnect = Reconnect { watch_ms: 10_000, timeout_ms: 60_000 };

/// Highest band frequency and Q of the official D900 editor (other models: 20 kHz, Q 20).
const MAX_FREQ_HZ: u32 = 22_000;
const MAX_Q: f64 = 15.0;
/// Bands the official app shows and edits. A config keeps an 11th per channel, written back as read.
const BANDS: usize = 10;
/// Most configs a D900 keeps.
const MAX_CONFIGS: usize = 10;
/// The longest config name the official app writes (module 41719 `l`), in bytes of printable ASCII.
const NAME_MAX: usize = 14;
/// Words of a config the official app writes on create (`0x110B`).
const STORED_CONFIG_WORDS: usize = 74;

/// A setting written with its own command and read from one word of the settings block.
struct Field {
    id: SettingId,
    cmd: u16,
    word: usize,
}

/// The settings that are one command and one settings block word, as the official app writes and reads them.
const FIELDS: &[Field] = &[
    Field { id: SettingId::Power, cmd: CMD_POWER, word: W_POWERED },
    Field { id: SettingId::Mute, cmd: CMD_MUTE, word: 10 },
    Field { id: SettingId::EqEnabled, cmd: CMD_PEQ_STATE, word: 47 },
    Field { id: SettingId::Input, cmd: CMD_INPUT, word: W_INPUT },
    Field { id: SettingId::Output, cmd: CMD_OUTPUT, word: W_OUTPUT },
    Field { id: SettingId::InputSwitchMode, cmd: CMD_INPUT_MODE, word: W_INPUT_MODE },
    Field { id: SettingId::InputOptions, cmd: CMD_INPUT_OPTIONS, word: W_INPUT_OPTIONS },
    Field { id: SettingId::UsbSelect, cmd: CMD_USB_SELECT, word: W_USB_SELECT },
    Field { id: SettingId::UacMode, cmd: CMD_UAC, word: W_UAC },
    Field { id: SettingId::BluetoothMode, cmd: CMD_BLUETOOTH, word: 20 },
    Field { id: SettingId::BluetoothAptx, cmd: CMD_APTX, word: 21 },
    Field { id: SettingId::I2sPhase, cmd: CMD_IIS_PHASE, word: 35 },
    Field { id: SettingId::I2sDsdChannel, cmd: CMD_IIS_CHANNEL, word: 36 },
    Field { id: SettingId::I2sDsdMute, cmd: CMD_DSD_MUTE, word: 37 },
    Field { id: SettingId::OutputOptions, cmd: CMD_OUTPUT_OPTIONS, word: W_OUTPUT_OPTIONS },
    Field { id: SettingId::Gain, cmd: CMD_OUTPUT_LEVEL, word: 13 },
    Field { id: SettingId::Polarity, cmd: CMD_POLARITY, word: 31 },
    Field { id: SettingId::Balance, cmd: CMD_BALANCE, word: W_BALANCE },
    Field { id: SettingId::VolumeStep, cmd: CMD_VOLUME_STEP, word: W_VOLUME_STEP },
    Field { id: SettingId::ThemeColor, cmd: CMD_THEME, word: 15 },
    Field { id: SettingId::HomeScreen, cmd: CMD_HOME_PAGE, word: 14 },
    Field { id: SettingId::DeviceLanguage, cmd: CMD_LANGUAGE, word: 25 },
    Field { id: SettingId::ScreenBrightness, cmd: CMD_SCREEN_BRIGHTNESS, word: 24 },
    Field { id: SettingId::VuMeterReference, cmd: CMD_VU_LEVEL, word: 38 },
    Field { id: SettingId::LevelMeter, cmd: CMD_VU_MODE, word: 39 },
    Field { id: SettingId::PowerTrigger, cmd: CMD_POWER_TRIGGER, word: 16 },
    Field { id: SettingId::DsdBypass, cmd: CMD_DSD_BYPASS, word: 46 },
    Field { id: SettingId::VolumeMemory, cmd: CMD_VOLUME_MEMORY, word: 32 },
    Field { id: SettingId::EqMemory, cmd: CMD_PEQ_MEMORY, word: 33 },
    Field { id: SettingId::CrossfeedMemory, cmd: CMD_CROSSFEED_MEMORY, word: 34 },
    Field { id: SettingId::RemoteControl, cmd: CMD_REMOTE, word: 22 },
    Field { id: SettingId::KnobFunction, cmd: CMD_KNOB, word: 23 },
    Field { id: SettingId::RemoteButtonA, cmd: CMD_REMOTE_A, word: 41 },
    Field { id: SettingId::RemoteButtonB, cmd: CMD_REMOTE_B, word: 42 },
];

fn field(id: SettingId) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.id == id)
}

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's names (English, as its overview panel shows them; module 30161 `C`).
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

/// The input options: bit `n` offers input `n`.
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

/// Line Out is the DAC mode (fixed 0 dB), Preamp the variable output (official `dac`, `pre`, `all`).
const OUTPUTS: &[Choice] =
    &[choice(0, "line_out", "Line Out"), choice(1, "preamp", "Preamp"), choice(2, "all_outputs", "All")];

/// The output options: bit `n` offers output `n`.
const OUTPUT_BITS: &[Choice] =
    &[choice(1, "line_out", "Line Out"), choice(1 << 1, "preamp", "Preamp"), choice(1 << 2, "all_outputs", "All")];

/// The official crossfeed selector: off, the two convolution rooms, the four simple variants (module 64501).
const CROSSFEEDS: &[Choice] = &[
    choice(0, "off", "Off"),
    choice(1, "c1", "C1: Small Room"),
    choice(2, "c2", "C2: Studio Room"),
    choice(3, "s1", "S1: Improved"),
    choice(4, "s2", "S2: Default"),
    choice(5, "s3", "S3: ChuMoy"),
    choice(6, "s4", "S4: JanMeier"),
];

/// In the official order: manual first (value 1), then auto (0).
const INPUT_MODES: &[Choice] = &[choice(1, "manual", "Manual"), choice(0, "auto", "Auto")];
const USB_PORTS: &[Choice] = &[choice(0, "usb_b", "USB-B"), choice(1, "usb_c", "USB-C"), choice(2, "auto", "Auto")];
const UAC_MODES: &[Choice] = &[choice(0, "uac1", "UAC 1.0"), choice(1, "uac2", "UAC 2.0")];
const IIS_PHASES: &[Choice] = &[choice(0, "standard", "Standard"), choice(1, "inverted", "Inverted")];
const IIS_CHANNELS: &[Choice] = &[choice(0, "standard", "Standard"), choice(1, "swapped", "Swapped")];
const DSD_MUTES: &[Choice] = &[
    choice(0, "high_level", "High Level Active"),
    choice(1, "low_level", "Low Level Active"),
    choice(2, "off", "Off"),
];
const OUTPUT_LEVELS: &[Choice] = &[choice(0, "4v", "4 V"), choice(1, "5v", "5 V")];
const POLARITIES: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "inverted", "Reverse")];
const VOLUME_STEPS: &[Choice] = &[choice(0, "half_db", "0.5 dB"), choice(1, "one_db", "1 dB")];
const THEMES: &[Choice] = &[
    choice(0, "aurora", "Aurora"),
    choice(1, "orange", "Orange"),
    choice(2, "peru", "Peru"),
    choice(3, "pea_green", "Pea Green"),
    choice(4, "dark_khaki", "Dark Khaki"),
    choice(5, "rose_brown", "Rose Brown"),
    choice(6, "blue", "Blue"),
    choice(7, "purple_magic", "Purple Magic"),
    choice(8, "white", "White"),
];
const HOME_SCREENS: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "vu", "VU"), choice(2, "fft", "FFT")];
const LANGUAGES: &[Choice] = &[choice(0, "english", "English"), choice(1, "chinese", "Chinese")];
const BRIGHTNESS: &[Choice] =
    &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High"), choice(3, "auto", "Auto")];
const VU_LEVELS: &[Choice] = &[choice(0, "plus_4_dbu", "+4 dBu"), choice(1, "plus_10_dbu", "+10 dBu")];
const LEVEL_METERS: &[Choice] = &[
    choice(0, "all_off", "All Off"),
    choice(1, "all_on", "All On"),
    choice(2, "normal_page", "Normal Page"),
    choice(3, "fft_page", "FFT Page"),
];
const TRIGGERS: &[Choice] = &[choice(0, "signal", "Signal"), choice(1, "12v", "12V"), choice(2, "off", "Off")];
const MEMORIES: &[Choice] = &[
    choice(0, "follow_input", "Follow Input"),
    choice(1, "follow_output", "Follow Output"),
    choice(2, "no_memory", "None"),
];
/// What the knob press and the remote's buttons A and B can do (official module 16004 `c`, labels from the
/// home screen's `sr`). Value 7 is "Power Trigger" on screen and `auto` inside the official app.
const BUTTON_FUNCTIONS: &[Choice] = &[
    choice(0, "mute", "Mute"),
    choice(1, "input", "Input Select"),
    choice(2, "output", "Output Select"),
    choice(3, "home", "Home Select"),
    choice(4, "brightness", "Brightness Select"),
    choice(5, "dim_screen", "Dim Screen"),
    choice(6, "peq_select", "PEQ Select"),
    choice(7, "trigger", "Power Trigger"),
    choice(8, "peq_on_off", "PEQ On/Off"),
    choice(9, "crossfeed_type", "Crossfeed Type"),
    choice(10, "crossfeed_config", "Crossfeed Configuration"),
];
const SCREEN_STATES: &[Choice] = &[choice(0, "off", "Off"), choice(1, "on", "On")];
const SCENES: &[Choice] = &[choice(0, "c1", "C1"), choice(1, "c2", "C2")];

/// PEQ config slots, as the official app's quick selector names them (EQ1…). A D900 has up to 10.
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

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const fn choices(id: SettingId, label: &'static str, choices: &'static [Choice]) -> SettingSpec {
    spec(id, label, SettingKind::Choice(choices))
}

const fn mask(id: SettingId, label: &'static str, bits: &'static [Choice]) -> SettingSpec {
    spec(id, label, SettingKind::Mask { bits, min_set: 1 })
}

/// The official app's labels (English), in the order of its D900 home screen (module 33235 `sd`): the volume
/// panel, the input and output panels, the scenes, then the settings tabs.
const D900_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Power, "Power", SettingKind::Toggle),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    // Tenths of a dB in 0.5 dB steps, −99 to +8 dB (official `Y("volume")`: round(2 · dB + 198)).
    SettingSpec {
        id: SettingId::Volume,
        label: "Volume",
        kind: SettingKind::Range { min: -990, max: 80, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::SampleRate, "Sample Rate", SettingKind::Status(Status::SampleRate)),
    spec(SettingId::ScreenAwake, "Device Display", SettingKind::Status(Status::Choices(SCREEN_STATES))),
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    choices(SettingId::EqPreset, "PEQ Config", CONFIGS),
    choices(SettingId::Crossfeed, "Crossfeed", CROSSFEEDS),
    choices(SettingId::Input, "Input", INPUTS),
    choices(SettingId::Output, "Output", OUTPUTS),
    choices(SettingId::InputSwitchMode, "Input Switching Mode", INPUT_MODES),
    mask(SettingId::InputOptions, "Input Options", INPUT_BITS),
    choices(SettingId::UsbSelect, "USB Selection", USB_PORTS),
    choices(SettingId::UacMode, "UAC", UAC_MODES),
    spec(SettingId::BluetoothMode, "Bluetooth", SettingKind::Toggle),
    spec(SettingId::BluetoothAptx, "Bluetooth aptX", SettingKind::Toggle),
    choices(SettingId::I2sPhase, "IIS Phase", IIS_PHASES),
    choices(SettingId::I2sDsdChannel, "IIS DSD Channel", IIS_CHANNELS),
    choices(SettingId::I2sDsdMute, "DSD MUTE", DSD_MUTES),
    mask(SettingId::OutputOptions, "Output Options", OUTPUT_BITS),
    // The D900 is a DAC: its one output level is its gain.
    choices(SettingId::Gain, "Output Level", OUTPUT_LEVELS),
    choices(SettingId::Polarity, "Polarity", POLARITIES),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5dB" … "R 9.5dB").
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    choices(SettingId::VolumeStep, "Volume Step", VOLUME_STEPS),
    choices(SettingId::ThemeColor, "Theme", THEMES),
    choices(SettingId::HomeScreen, "Home Screen", HOME_SCREENS),
    choices(SettingId::DeviceLanguage, "Language", LANGUAGES),
    choices(SettingId::ScreenBrightness, "Screen Brightness", BRIGHTNESS),
    choices(SettingId::VuMeterReference, "Classic VU 0dB Level", VU_LEVELS),
    choices(SettingId::LevelMeter, "Level Meter", LEVEL_METERS),
    choices(SettingId::PowerTrigger, "Power Trigger", TRIGGERS),
    spec(SettingId::DsdBypass, "DSD Bypass", SettingKind::Toggle),
    choices(SettingId::VolumeMemory, "Volume Memory", MEMORIES),
    choices(SettingId::EqMemory, "PEQ Memory", MEMORIES),
    choices(SettingId::CrossfeedMemory, "Xfeed Memory", MEMORIES),
    spec(SettingId::RemoteControl, "Remote", SettingKind::Toggle),
    choices(SettingId::KnobFunction, "Knob Press", BUTTON_FUNCTIONS),
    choices(SettingId::RemoteButtonA, "Button A", BUTTON_FUNCTIONS),
    choices(SettingId::RemoteButtonB, "Button B", BUTTON_FUNCTIONS),
];

/// Why the controls are locked while power, scenes, the USB port or the UAC mode change (official
/// `controlsLocked`). The DX1 II's words, which the web app translates.
const BUSY: &str = "Device is busy, controls are temporarily locked";
const STANDBY: &str = "the D900 is in standby; power it on first";
const NOT_READY: &str = "the D900 is not ready yet";
const FIRMWARE: &str = "the D900's firmware does not support web control; update it to V1.52 or later first";
/// The official reasons (`homeE50iiDacFixedNotice`, `autoDetectModeCannotSelectInput`,
/// `homeDx5iiCrossfeedUnavailableUac1`).
const DAC_FIXED: &str = "DAC mode is fixed at 0 dB. Volume is locked, but mute remains available.";
const AUTO_INPUT: &str =
    "Cannot manually select input source in auto-detect mode, please switch to manual selection mode first";
const UAC1_CROSSFEED: &str = "Crossfeed is unavailable in UAC1.0 mode";

// dacctl's safety additions: the official app asks nothing before these (docs/protocols/topping/d900.md).

/// Asked before Line Out (dacctl's: the official app has no question, only this notice on the volume dial).
const LINE_OUT_CONFIRM: Confirm = Confirm {
    title: "Switch to Line Out?",
    body: "DAC mode is fixed at 0 dB. Volume is locked, but mute remains available. Lower the volume on downstream equipment first.",
    button: "Switch",
};
/// Asked before a UAC mode change (dacctl's: the official app goes ahead and waits for the device to come back).
const UAC_CONFIRM: Confirm = Confirm {
    title: "Switch to {choice}?",
    body: "The D900 restarts its USB connection to change the USB audio mode: playback stops for a moment, and dacctl waits up to 60 s for it to come back. Crossfeed is unavailable in UAC1.0 mode.",
    button: "Switch",
};
/// Asked before USB selection goes to Auto (dacctl's).
const USB_AUTO_CONFIRM: Confirm = Confirm {
    title: "Switch USB selection to {choice}?",
    body: "The D900 may restart its USB connection: playback stops for a moment, and dacctl waits up to 60 s for it to come back.",
    button: "Switch",
};
/// Asked before USB selection goes from Auto to one port (dacctl's). Nothing the D900 reports says which port
/// the PC uses (docs/protocols/topping/d900.md).
const USB_PORT_CONFIRM: Confirm = Confirm {
    title: "Use only {choice}?",
    body: "The D900 then turns its other USB port off. dacctl cannot tell which port this PC is connected to: if it is the other one, the D900 drops off and dacctl loses it until you set USB selection back on the D900 itself.",
    button: "Switch",
};
/// Asked before a power trigger change (dacctl's: the official app has no warning for it).
const TRIGGER_CONFIRM: Confirm = Confirm {
    title: "Change the power trigger?",
    body: "The power trigger switches equipment connected to the D900's 12V trigger output on and off. Changing it may turn that equipment on or off now.",
    button: "Change",
};
/// The official scene save confirmation (`homeDx1NextSceneSaveConfirmTitle`, `homeD900SceneSaveDescription`).
const SAVE_CONFIRM: Confirm = Confirm {
    title: "Save to {choice}",
    body: "Current D900 settings will be saved to the selected scene. Power and mute states are not saved.",
    button: "Save",
};

const D900_ACTIONS: &[ActionSpec] = &[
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
        confirm: Some(SAVE_CONFIRM),
        after: AfterAction::Nothing,
    },
];

const fn s(id: SettingId) -> SectionItem {
    SectionItem::Setting(id)
}

/// The official D900 home screen's panels and tabs, in its order. The PEQ switch and config are in the EQ panel.
const D900_SECTIONS: &[Section] = &[
    Section {
        key: "volume",
        label: "Volume",
        note: "",
        items: &[
            s(SettingId::Power),
            s(SettingId::Mute),
            s(SettingId::Volume),
            s(SettingId::SampleRate),
            s(SettingId::ScreenAwake),
            s(SettingId::EqEnabled),
            s(SettingId::EqPreset),
            s(SettingId::Crossfeed),
        ],
    },
    Section { key: "input", label: "Input", note: "", items: &[s(SettingId::Input)] },
    Section { key: "output", label: "Output", note: "", items: &[s(SettingId::Output)] },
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
            s(SettingId::InputSwitchMode),
            s(SettingId::InputOptions),
            s(SettingId::UsbSelect),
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
            s(SettingId::OutputOptions),
            s(SettingId::Gain),
            s(SettingId::Polarity),
            s(SettingId::Balance),
            s(SettingId::VolumeStep),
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
            s(SettingId::DsdBypass),
            s(SettingId::VolumeMemory),
            s(SettingId::EqMemory),
            s(SettingId::CrossfeedMemory),
            s(SettingId::RemoteControl),
            s(SettingId::KnobFunction),
            s(SettingId::RemoteButtonA),
            s(SettingId::RemoteButtonB),
        ],
    },
];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official D900 editor clamps them, preamp included (±12 dB, which the D900's formula
/// encodes exactly). Every filter type of [`peq::FILTER_CODES`], as the official PEQ editor numbers them. The
/// device computes its own coefficients; the sample rate is for drawing only.
static D900_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 22_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: MAX_Q, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; BANDS],
    presets: &[],
    filter_types: &peq::FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] }),
};

fn open_d900() -> Box<dyn Driver> {
    Box::new(D900Driver::new())
}

/// TOPPING D900 (`docs/protocols/topping/d900.md`).
pub static D900: DeviceModel = DeviceModel {
    id: "topping.d900",
    vendor: "TOPPING",
    name: "D900",
    verified: false,
    hid_ids: &[],
    product_names: &["D900$"],
    name_filters: &[APP_FILTER],
    settings: D900_SETTINGS,
    eq: Some(&D900_EQ),
    open: open_d900,
};

/// The D900's preamp value: `round(2^25 · 10^(dB/20))` (its own formula, not the other models' table).
/// `None` outside ±12 dB.
pub fn preamp_value(db: f64) -> Option<u32> {
    if !db.is_finite() || !(-12.0..=12.0).contains(&db) {
        return None;
    }
    Some((10f64.powf(db / 20.0) * f64::from(peq::PREAMP_UNITY)).round() as u32)
}

/// A D900 preamp value in dB, to 0.1 dB and within ±12 dB, as the official app reads it (`0` reads as 0 dB).
pub fn preamp_db(value: u32) -> f64 {
    if value == 0 {
        return 0.0;
    }
    ((200.0 * (f64::from(value) / f64::from(peq::PREAMP_UNITY)).log10()).round() / 10.0).clamp(-12.0, 12.0)
}

/// A frame as the official D900 controller sends it: a write, frame 0 of 1.
fn d900_frame(cmd: u16, data: u32) -> Frame {
    Frame::write(cmd, data).at(1, 0)
}

/// The last frame of a `total`-frame value of `cmd`, so that the whole value has arrived when the runner
/// goes on.
fn last_frame(cmd: u16, total: u8) -> ReplyMatch {
    let [hi, lo] = cmd.to_be_bytes();
    ReplyMatch::Bytes { report_id: 0, bytes: vec![(0, 0x22), (1, 0x33), (3, total), (4, total - 1), (5, hi), (6, lo)] }
}

/// A connect step: the controller's frame, done when the device's answer (`reply`) has come, sent again after
/// the official 10 s phase watch.
fn connect_step(cmd: u16, data: u32, reply: ReplyMatch, settle_ms: u32) -> Request {
    Request {
        packet: d900_frame(cmd, data).packet(LAYOUT),
        reply: Some(reply),
        timeout_ms: PHASE_WATCH_MS,
        retries: PHASE_RESENDS,
        settle_ms,
    }
}

/// The serial number read the official controller starts with: it goes on once the 12 frames or a failure
/// result have come, or after 1.2 s. dacctl keeps the 1.2 s and does not use the serial number.
fn serial_read() -> Request {
    send(d900_frame(CMD_SERIAL, 0), LAYOUT, SERIAL_MS)
}

fn capabilities_read() -> Request {
    connect_step(CMD_CAPABILITIES, 0, last_frame(CMD_CAPABILITIES, CAPABILITY_WORDS), 0)
}

/// The PC session announcement. The wait after it is the official app's before announcing again.
fn connect_announcement() -> Request {
    connect_step(cmd::CONNECT_STATE, 2, hid::frame_of(cmd::CONNECT_STATE, 1, 0), CONNECT_RETRY_MS)
}

fn settings_read() -> Request {
    connect_step(CMD_GET_SETTINGS, 0, last_frame(CMD_GET_SETTINGS, SETTINGS_WORDS), 0)
}

/// The settings read of the official resync and wake (`ek`): 5 s for the block, not sent again.
fn settings_sync() -> Request {
    confirmed(
        d900_frame(CMD_GET_SETTINGS, 0).packet(LAYOUT),
        last_frame(CMD_GET_SETTINGS, SETTINGS_WORDS),
        SYNC_READ_MS,
        0,
    )
}

/// A controller frame sent without waiting (the capability read of the official resync, the screen state read,
/// `agreementConfig`, the heartbeat).
fn controller_send(cmd: u16, data: u32) -> Request {
    send(d900_frame(cmd, data), LAYOUT, 0)
}

/// The official app's PEQ read for the D900 (its shared path, so `01 01`): data 0, or 1 when it asks again. The
/// device answers with the L/R mask (`EQ_UI`), the config in use (`MCU_EQ_CURRENT_CONFIG`), then the upload,
/// which the official app collects as it comes.
fn upload_request(data: u32) -> Request {
    send(Frame::write(cmd::UPLOAD, data), LAYOUT, 0)
}

/// Whether a capability block is one the official app controls (its "D900 V2 control protocol").
fn capabilities_supported(words: &[u32]) -> bool {
    // Word 6 holds feature bits, of which 4–8 must be set; word 7 is not looked at.
    const EXPECTED: [(usize, u32); 10] =
        [(0, 2), (1, 255), (2, 7), (3, 10), (4, 10), (5, 30), (8, 74), (9, 78), (10, 74), (11, 10)];
    words.len() == usize::from(CAPABILITY_WORDS)
        && EXPECTED.iter().all(|&(i, v)| words[i] == v)
        && words[6] & 0x1F0 == 0x1F0
}

/// Capability word 6 bit 18: the device reports whether its screen is on (official module 16004 `m`).
const SCREEN_STATE_BIT: u32 = 1 << 18;

/// Whether a settings block is one the official parser accepts.
fn settings_valid(words: &[u32]) -> bool {
    let balance = words.get(W_BALANCE).map_or(i32::MAX, |&w| w as i32);
    words.len() == usize::from(SETTINGS_WORDS)
        && MAXIMA.iter().all(|&(i, max)| words[i] <= max)
        && balance.abs() <= 95
        && balance % 5 == 0
        && words[W_INPUT_OPTIONS] != 0
        && words[W_OUTPUT_OPTIONS] != 0
}

/// A firmware version as the official app shows it: the hexadecimal digits read as a decimal number of
/// hundredths (`0x152` is V1.52). `None` for 0 or a value with digits a–f.
fn version_text(word: u32) -> Option<String> {
    let digits = format!("{word:x}");
    if word == 0 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u32 = digits.parse().ok()?;
    Some(format!("{}.{:02}", n / 100, n % 100))
}

/// The config as one EQ of 10 bands, when dacctl can show and edit it: both channels on and identical in
/// the bands the official app shows (the hidden 11th band may differ), with known filter types.
fn shown_eq(config: &PeqConfig, preset: u8) -> Option<Eq> {
    let linked = config.enabled_l
        && config.enabled_r
        && config.preamp_l == config.preamp_r
        && config.bands_l[..BANDS] == config.bands_r[..BANDS];
    if !linked {
        return None;
    }
    let bands =
        config.bands_l[..BANDS].iter().map(|b| b.eq_band_within(MAX_FREQ_HZ, MAX_Q)).collect::<Option<Vec<_>>>()?;
    Some(Eq { preamp_db: preamp_db(config.preamp_l), bands, preset: Some(preset) })
}

/// `config` holding `eq` (10 bands, ranges checked) on both channels: every filter type, as the official editor
/// sets them. An off band of the user's that matches an off band read from the device keeps that band exactly.
/// The name, band count, channel flags and the hidden 11th band of each channel stay as read.
fn with_eq(config: &PeqConfig, eq: &Eq) -> Result<PeqConfig, String> {
    let preamp = preamp_value(eq.preamp_db).ok_or("the preamp must be −12 to +12 dB")?;
    let mut out = config.clone();
    out.preamp_l = preamp;
    out.preamp_r = preamp;
    for (i, band) in eq.bands.iter().enumerate().take(BANDS) {
        let new =
            RawBand::from_eq_band_within(band, MAX_FREQ_HZ, MAX_Q).ok_or("the D900 cannot store this filter type")?;
        let old = config.bands_l[i];
        let kept = if !new.enabled && !old.enabled && (old.freq_hz, old.q) == (new.freq_hz, new.q) { old } else { new };
        out.bands_l[i] = kept;
        out.bands_r[i] = kept;
    }
    Ok(out)
}

/// A band as the official D900 normalisation keeps it (module 89988 `B`): type 1–5 (0 reads as 1), gain ±12 dB,
/// frequency 20–22000 Hz, Q 0.1–15.
fn normalized(b: &RawBand) -> RawBand {
    RawBand {
        enabled: b.enabled,
        filter: b.filter.clamp(1, 5),
        gain: b.gain.clamp(-120, 120),
        freq_hz: b.freq_hz.clamp(20, MAX_FREQ_HZ),
        q: b.q.clamp(1000, (MAX_Q * 10_000.0) as u32),
    }
}

/// The five values the official D900 writer sends for one band, clamped as it clamps them.
fn band_values(b: &RawBand) -> [u32; 5] {
    let b = normalized(b);
    [u32::from(b.filter), b.freq_hz, i32::from(b.gain) as u32, b.q, u32::from(b.enabled)]
}

/// How the official app saves a config on the D900 (module 79381 `savePeqConfigToDevice`, `iH`): 114 frames of
/// `01 00` — the preamps and channel flags, every left band (type, frequency, gain, Q, on), every right band —
/// with 10 ms after each tenth frame and 20 + 30 ms after the last; then, when the config's bit of the L/R
/// mask changes (`eqUi`), the new mask (`01 01`); then 35 ms. No frame is acknowledged.
fn save_writes(config: &PeqConfig, eq_ui: Option<u32>) -> Vec<Request> {
    let mut frames = vec![
        (peq::CMD_PREAMP_L, config.preamp_l),
        (peq::CMD_ENABLE_L, u32::from(config.enabled_l)),
        (peq::CMD_PREAMP_R, config.preamp_r),
        (peq::CMD_ENABLE_R, u32::from(config.enabled_r)),
    ];
    for (bands, first_param) in [(&config.bands_l, 1u8), (&config.bands_r, 6u8)] {
        for (i, band) in bands.iter().enumerate() {
            for (k, value) in band_values(band).into_iter().enumerate() {
                frames.push((peq::band_cmd(i as u8 + 1, first_param + k as u8), value));
            }
        }
    }
    let last = frames.len() - 1;
    let mut out: Vec<Request> = frames
        .into_iter()
        .enumerate()
        .map(|(i, (command, value))| {
            let settle = if i == last {
                20 + 30 + if eq_ui.is_some() { 0 } else { 35 }
            } else if i % 10 == 9 {
                10
            } else {
                0
            };
            send(d900_frame(command, value), LAYOUT, settle)
        })
        .collect();
    if let Some(mask) = eq_ui {
        out.push(send(Frame::write(cmd::EQ_UI, mask), LAYOUT, 35));
    }
    out
}

/// A config name as the official app cleans one up (module 41719 `o`): trimmed, without control characters and
/// anything outside printable ASCII, cut to `max` bytes.
fn clean_name(name: &str, max: usize) -> String {
    name.trim().chars().filter(|c| (' '..='~').contains(c)).take(max).collect()
}

/// A name that no other config has (official `eE`, module 18873): the cleaned name, or `fallback`; on a clash
/// (letter case and spaces around aside, configs named `exclude` aside) the name without a trailing "(n)", cut
/// to fit "(1)", "(2)" …
fn unique_name(name: &str, names: &[&str], exclude: Option<&str>, fallback: &str) -> String {
    let key = |n: &str| n.trim().to_lowercase();
    let exclude = exclude.map(key);
    let taken: Vec<String> =
        names.iter().map(|n| key(n)).filter(|k| !k.is_empty() && Some(k) != exclude.as_ref()).collect();
    let taken = |n: &str| taken.contains(&key(n));
    let fallback = Some(clean_name(fallback, NAME_MAX)).filter(|f| !f.is_empty()).unwrap_or_else(|| "Config".into());
    let name = Some(clean_name(name, NAME_MAX)).filter(|n| !n.is_empty()).unwrap_or_else(|| fallback.clone());
    if !taken(&name) {
        return name;
    }
    // `^(.*?)(?:\((\d+)\))?$`, its first group trimmed, or the name.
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

/// A copy of `config` as the official D900 create writes it (module 89988 `l`): named `name`, 10 bands, the
/// preamps written again by the D900's formula from their value read to 0.1 dB, every band normalised.
fn created(config: &PeqConfig, name: &str) -> PeqConfig {
    let preamp = |v: u32| preamp_value(preamp_db(v)).unwrap_or(peq::PREAMP_UNITY);
    PeqConfig {
        name: name.to_owned(),
        filter_num: BANDS as u8,
        enabled_l: config.enabled_l,
        enabled_r: config.enabled_r,
        preamp_l: preamp(config.preamp_l),
        preamp_r: preamp(config.preamp_r),
        bands_l: config.bands_l.map(|b| normalized(&b)),
        bands_r: config.bands_r.map(|b| normalized(&b)),
    }
}

/// Where the connection stands (the official controller's phases).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Not connected yet.
    #[default]
    Idle,
    /// Reading the serial number.
    Serial,
    /// Reading the capability block.
    Capabilities,
    /// Announcing the PC session until the device answers that it is ready.
    Connect,
    /// Reading the settings block.
    Settings,
    /// Connected: the settings are known.
    Ready,
    /// The capability block is not one the official app controls. Nothing is written.
    Locked,
    /// The device never answered as expected. Nothing is written.
    Stopped,
}

/// How a connect (or a Re-read) begins, decided by [`Driver::init_requests`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Begin {
    /// A new connect: the serial number first.
    Fresh,
    /// The official "Check again": from the capability block.
    Recheck,
    /// The official "Refresh" of a connected device: the capability block and the settings again.
    Resync,
}

/// What the connect step that went out last waits for: whether its answer has come is decided in
/// [`Driver::take_requests`], which the runner calls once the step is done (answered, or sent again until it gave
/// up).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Await {
    #[default]
    Nothing,
    Serial,
    /// `seen`: a frame of the command has come since.
    Capabilities {
        seen: bool,
    },
    Connect {
        seen: bool,
    },
    Settings {
        seen: bool,
    },
}

/// What a write is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Setting,
    Power,
    Scene,
}

/// A write as the official controller sends it (`eE`): one frame, then the device's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Write {
    cmd: u16,
    data: u32,
    kind: Kind,
    /// Whether the controls lock until its result (`controlsLocked`).
    locks: bool,
}

/// A write that went out and waits for its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pending {
    write: Write,
    /// The revision of its command when it went out (official `$`).
    revision: u32,
    /// The device's screen was off: its state is read again after the result (official 800 ms check).
    screen_check: bool,
}

/// A request the driver hands out from [`Driver::take_requests`].
#[derive(Debug, Clone)]
enum Step {
    Send(Request, Await),
    /// The PEQ read (with its data): sent without waiting, its configs collected as they come.
    Upload(u32),
    /// A write built when it goes out, so that it takes the revision of its command then.
    Write(Write),
}

/// What a PEQ read checks once the configs are in: a config just created or renamed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Check {
    Created { index: u8, name: String },
    Renamed { index: u8, name: String },
}

/// A PEQ read in progress (the official refresh session `t0`).
#[derive(Debug, Default, Clone)]
struct UploadState {
    /// A read went out and its configs have not all come.
    awaiting: bool,
    /// The read went out again (data 1), as the official app does once.
    retried: bool,
    check: Option<Check>,
}

/// The frames that come before a PEQ upload on the D900 (official app): the L/R mask, then the config in
/// use. Upload frames count only after both.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Prefix {
    #[default]
    None,
    EqUi(u32),
    Current(u32, u32),
}

/// Driver for the D900.
#[derive(Debug)]
pub struct D900Driver {
    phase: Phase,
    awaiting: Await,
    /// Reads of the current phase's block after the first.
    rereads: u8,
    not_yet: u8,
    capability_words: Words,
    settings_words: Words,
    result_words: Words,
    screen_supported: bool,
    /// The settings block as the device last reported it, with the changes it reported since.
    block: Option<Vec<u32>>,
    /// Values as last reported to the platform.
    reported: BTreeMap<SettingId, i32>,
    firmware: Option<String>,
    screen_awake: Option<bool>,
    /// The official first-ready reads have gone out (`A`): they wait for the device to be on.
    first_ready: bool,
    /// The device is waking from standby: the settings read after it is due (`powerTransition` "waking").
    waking: bool,
    /// The settings read of a Re-read: the PEQ configs are read again with the block.
    rereading: bool,
    /// The official `controlsLocked`.
    locked: bool,
    pending: Option<Pending>,
    /// Revision of each command, counted up whenever a value of it is applied (official `$`, `X`).
    revisions: BTreeMap<u16, u32>,
    revision: u32,
    steps: VecDeque<Step>,
    upload: UploadState,
    prefix: Prefix,
    collector: ConfigUpload,
    configs: Option<Vec<Option<PeqConfig>>>,
    /// The L/R mask (`eqUi`) of the last upload: bit `n` set, config `n` is edited with separate channels.
    eq_ui: Option<u32>,
    /// The config the device uses.
    current: Option<u8>,
    /// The config last reported as one dacctl cannot show, so that the warning comes once.
    warned_config: Option<u8>,
    warned_settings: bool,
    /// Updates learned in [`Driver::take_requests`], reported with the next input.
    queued: Vec<Update>,
    // What [`Driver::init_requests`] and [`Driver::keepalive`] decide, applied by the next call that can.
    begin: Cell<Option<Begin>>,
    /// Keepalive ticks since the last frame that shows the device alive (official `L`).
    silent: Cell<u8>,
    /// A keepalive tick found a write without its result: the official resync is due.
    expired: Cell<bool>,
    /// Keepalive ticks since the last upload frame while a PEQ read is in progress.
    upload_ticks: Cell<u8>,
    /// A keepalive tick restarted the session (official `ep`).
    restart: Cell<bool>,
    /// The first step went out as the keepalive.
    lead_out: Cell<bool>,
}

impl Default for D900Driver {
    fn default() -> D900Driver {
        D900Driver::new()
    }
}

impl D900Driver {
    pub fn new() -> D900Driver {
        D900Driver {
            phase: Phase::Idle,
            awaiting: Await::Nothing,
            rereads: 0,
            not_yet: 0,
            capability_words: Words::new(Start::Zero, Some(CAPABILITY_WORDS)),
            settings_words: Words::new(Start::Zero, Some(SETTINGS_WORDS)),
            result_words: Words::new(Start::Zero, Some(RESULT_WORDS)),
            screen_supported: false,
            block: None,
            reported: BTreeMap::new(),
            firmware: None,
            screen_awake: None,
            first_ready: false,
            waking: false,
            rereading: false,
            locked: false,
            pending: None,
            revisions: BTreeMap::new(),
            revision: 0,
            steps: VecDeque::new(),
            upload: UploadState::default(),
            prefix: Prefix::None,
            collector: ConfigUpload::default(),
            configs: None,
            eq_ui: None,
            current: None,
            warned_config: None,
            warned_settings: false,
            queued: Vec::new(),
            begin: Cell::new(None),
            silent: Cell::new(0),
            expired: Cell::new(false),
            upload_ticks: Cell::new(0),
            restart: Cell::new(false),
            lead_out: Cell::new(false),
        }
    }

    fn word(&self, index: usize) -> Option<u32> {
        self.block.as_ref().and_then(|b| b.get(index).copied())
    }

    fn powered(&self) -> Option<bool> {
        self.word(W_POWERED).map(|w| w == 1)
    }

    /// A frame that shows the device alive (official `L`).
    fn alive(&self) {
        self.silent.set(0);
    }

    /// Starts what [`Driver::init_requests`] or [`Driver::keepalive`] began: a connect, a Re-read or a restart.
    fn begin_if_pending(&mut self) {
        let restart = self.restart.take();
        let Some(begin) = self.begin.take().or(restart.then_some(Begin::Recheck)) else { return };
        self.steps.clear();
        self.pending = None;
        self.locked = false;
        self.waking = false;
        self.rereading = false;
        self.expired.set(false);
        self.lead_out.set(false);
        self.silent.set(0);
        self.capability_words.reset();
        self.settings_words.reset();
        self.result_words.reset();
        self.rereads = 0;
        self.not_yet = 0;
        match begin {
            Begin::Fresh => {
                self.phase = Phase::Serial;
                self.awaiting = Await::Serial;
            }
            Begin::Recheck => {
                self.phase = Phase::Capabilities;
                self.awaiting = Await::Capabilities { seen: false };
                if restart {
                    // The official restart (`ep`) reads the PEQ configs again once ready.
                    self.first_ready = false;
                }
            }
            Begin::Resync => {
                self.awaiting = Await::Nothing;
                self.rereading = true;
            }
        }
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.rereads = 0;
    }

    /// Gives up the connect: the device did not answer as the official app expects.
    fn stop(&mut self, warn: bool) {
        self.enter(Phase::Stopped);
        self.steps.clear();
        if warn {
            self.queued.push(Update::Warning(
                "The D900 did not answer as its official app expects, so dacctl changes nothing. Re-read to try again."
                    .into(),
            ));
        }
    }

    /// What follows a connect step, now that it is done: the next one, or the same block again when it came
    /// incomplete, or giving up when nothing came.
    fn after(&mut self, done: Await) {
        match done {
            Await::Serial if self.phase == Phase::Serial => {
                self.enter(Phase::Capabilities);
                self.steps.push_front(Step::Send(capabilities_read(), Await::Capabilities { seen: false }));
            }
            Await::Capabilities { seen } if self.phase == Phase::Capabilities => {
                self.read_again(seen, capabilities_read, Await::Capabilities { seen: false })
            }
            Await::Connect { seen } if self.phase == Phase::Connect && self.steps.is_empty() => {
                // An answer other than 0 or 1, or none at all.
                self.stop(seen);
            }
            Await::Settings { seen } if self.phase == Phase::Settings => {
                self.read_again(seen, settings_read, Await::Settings { seen: false })
            }
            _ => {}
        }
    }

    /// A block read that brought frames but no block the official parser accepts is read again, at most twice;
    /// one that brought nothing even after the official phase watch's resends ends the connect.
    fn read_again(&mut self, seen: bool, read: fn() -> Request, awaiting: Await) {
        if seen && self.rereads < MAX_REREADS {
            self.rereads += 1;
            self.steps.push_front(Step::Send(read(), awaiting));
        } else {
            // A settings block the parser rejected was warned about already.
            self.stop(seen && !self.warned_settings);
        }
    }

    fn capabilities(&mut self, words: &[u32], updates: &mut Vec<Update>) {
        let supported = capabilities_supported(words);
        if !supported {
            self.enter(Phase::Locked);
            self.steps.clear();
            updates.push(Update::Warning(
                "This D900's firmware does not support the control protocol its official app needs (V1.52 or later), so dacctl leaves it alone. Update the firmware first."
                    .into(),
            ));
            return;
        }
        self.alive();
        self.screen_supported = words[6] & SCREEN_STATE_BIT != 0;
        if !self.screen_supported {
            self.screen_awake = None;
        }
        if matches!(self.phase, Phase::Capabilities | Phase::Locked) {
            self.enter(Phase::Connect);
            self.not_yet = 0;
            self.steps.push_back(Step::Send(connect_announcement(), Await::Connect { seen: false }));
        }
    }

    fn connect_state(&mut self, frame: &Frame) {
        if self.phase != Phase::Connect || (frame.total, frame.cur) != (1, 0) {
            return;
        }
        match frame.data {
            0 => {
                self.alive();
                let queued = self.steps.iter().any(|s| matches!(s, Step::Send(_, Await::Connect { .. })));
                if queued {
                    return;
                }
                self.not_yet += 1;
                if self.not_yet > MAX_NOT_YET {
                    self.stop(true);
                } else {
                    // The official app announces again 200 ms later: the wait after this announcement.
                    self.steps.push_back(Step::Send(connect_announcement(), Await::Connect { seen: false }));
                }
            }
            1 => {
                self.alive();
                self.enter(Phase::Settings);
                self.steps.clear();
                self.steps.push_back(Step::Send(controller_send(cmd::AGREEMENT_CONFIG, 1), Await::Nothing));
                self.steps.push_back(Step::Send(settings_read(), Await::Settings { seen: false }));
            }
            _ => {}
        }
    }

    fn settings_block(&mut self, words: Vec<u32>, updates: &mut Vec<Update>) {
        if !settings_valid(&words) {
            if !self.warned_settings {
                self.warned_settings = true;
                updates.push(Update::Warning(
                    "The D900 sent a settings block dacctl does not understand, so it changes nothing. Re-read to try again."
                        .into(),
                ));
            }
            return;
        }
        self.warned_settings = false;
        self.alive();
        let was_standby = self.powered() == Some(false);
        if let Some(text) = version_text(words[W_MCU_VERSION])
            && self.firmware.as_deref() != Some(&text)
        {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text));
        }
        self.block = Some(words);
        self.enter(Phase::Ready);
        self.peq_index_changed(updates);
        let screen = self.screen_supported.then(|| controller_send(CMD_GET_SCREEN_STATE, 0));
        let mut after: Vec<Step> = Vec::new();
        if self.powered() == Some(true) {
            if self.waking || self.rereading || (was_standby && self.first_ready) {
                // Woken, or a Re-read: the screen state, then the PEQ configs.
                after.extend(screen.map(|r| Step::Send(r, Await::Nothing)));
                after.push(Step::Upload(0));
            } else if !self.first_ready {
                // The official first-ready reads: the PEQ configs, then the screen state.
                after.push(Step::Upload(0));
                after.extend(screen.map(|r| Step::Send(r, Await::Nothing)));
            } else {
                after.extend(screen.map(|r| Step::Send(r, Await::Nothing)));
            }
            self.first_ready = true;
            self.waking = false;
            self.locked = false;
        } else {
            self.standby();
            after.extend(screen.map(|r| Step::Send(r, Await::Nothing)));
        }
        self.rereading = false;
        self.steps.extend(after);
    }

    /// The device went to standby (official `onStandby`): a PEQ read in progress ends.
    fn standby(&mut self) {
        self.upload = UploadState::default();
        self.prefix = Prefix::None;
        self.screen_awake = None;
    }

    /// A value the device reported for one settings block word, or a write's confirmed value (official `eb`):
    /// kept when the block stays one the official parser accepts. Returns whether it was kept.
    fn report(&mut self, command: u16, index: usize, data: u32, updates: &mut Vec<Update>) -> bool {
        if command == CMD_POWER && data == 0 && self.waking {
            return true;
        }
        let Some(block) = &self.block else { return false };
        let mut changed = block.clone();
        changed[index] = data;
        if !settings_valid(&changed) {
            return false;
        }
        let woke = block[W_POWERED] == 0 && changed[W_POWERED] == 1;
        self.alive();
        self.block = Some(changed);
        self.revision += 1;
        self.revisions.insert(command, self.revision);
        if index == W_PEQ_INDEX {
            self.peq_index_changed(updates);
        }
        if self.powered() == Some(false) {
            self.standby();
        }
        let powering = self.pending.is_some_and(|p| p.write.kind == Kind::Power);
        if woke && !powering && !self.waking {
            // Turned on at the device: the official resync (`eU`), then the PEQ configs.
            self.waking = true;
            self.steps.push_back(Step::Send(controller_send(CMD_CAPABILITIES, 0), Await::Nothing));
            self.steps.push_back(Step::Send(settings_sync(), Await::Nothing));
        }
        true
    }

    /// The device's result frame for a write (official `eF`, `eV`).
    fn result(&mut self, words: &[u32], updates: &mut Vec<Update>) {
        let [command, status, value] = [words[0], words[1], words[2]];
        let known = command == u32::from(cmd::UPLOAD) || (0x7101..=0x7149).contains(&command);
        if !known || status > 4 {
            return;
        }
        self.alive();
        let command = command as u16;
        if command == cmd::UPLOAD && status != 0 {
            self.upload = UploadState::default();
            self.prefix = Prefix::None;
            updates.push(Update::Warning(format!(
                "The D900 could not send its PEQ configs (status {status}). Re-read to try again."
            )));
            return;
        }
        let Some(pending) = self.pending.filter(|p| p.write.cmd == command) else { return };
        self.pending = None;
        let write = pending.write;
        if write.locks {
            self.locked = false;
        }
        if status != 0 {
            if write.kind == Kind::Power {
                self.waking = false;
            }
            // The rest of a write that took more than one frame is not sent (the official loop stops).
            self.steps.retain(|s| !matches!(s, Step::Write(_)));
            updates.push(Update::Warning(format!(
                "The D900 refused a change (command 0x{command:04X}, status {status}) and keeps its current value."
            )));
            return;
        }
        match write.kind {
            Kind::Power => {
                if value != write.data {
                    self.waking = false;
                    updates.push(not_applied(command));
                } else if write.data == 0 {
                    self.report(command, W_POWERED, 0, updates);
                } else {
                    // The official app reads the settings again; the controls stay locked until they come.
                    self.waking = true;
                    self.locked = true;
                    self.steps.push_front(Step::Send(settings_sync(), Await::Nothing));
                }
            }
            Kind::Scene => {}
            Kind::Setting => {
                // A value the device reported meanwhile wins over the result's (official revision check); the
                // volume's result always counts.
                let unchanged =
                    command == CMD_VOLUME || self.revisions.get(&command).copied().unwrap_or(0) == pending.revision;
                if unchanged && let Some(index) = word_of(command) {
                    self.report(command, index, value, updates);
                }
                // The official check of input, output, input switching mode and volume (`em`).
                if [CMD_INPUT, CMD_OUTPUT, CMD_INPUT_MODE, CMD_VOLUME].contains(&command) {
                    let held = word_of(command)
                        .and_then(|i| self.word(i))
                        .map(|w| if command == CMD_OUTPUT { w.min(2) } else { w });
                    if value != write.data || held != Some(write.data) {
                        updates.push(not_applied(command));
                    }
                }
                if pending.screen_check && self.screen_awake == Some(false) {
                    self.steps.push_front(Step::Send(controller_send(CMD_GET_SCREEN_STATE, 0), Await::Nothing));
                }
            }
        }
    }

    /// The write request of `write`, which now goes out and waits for its result.
    fn write_request(&mut self, write: Write) -> Request {
        let revision = self.revisions.get(&write.cmd).copied().unwrap_or(0);
        // The official 800 ms screen check follows every write but power while the screen is reported off.
        let screen_check = self.screen_supported && self.screen_awake == Some(false) && write.kind != Kind::Power;
        let settle = if screen_check {
            SCREEN_CHECK_MS
        } else if write.cmd == CMD_VOLUME {
            VOLUME_GAP_MS
        } else {
            0
        };
        self.pending = Some(Pending { write, revision, screen_check });
        if write.locks {
            self.locked = true;
        }
        confirmed(
            d900_frame(write.cmd, write.data).packet(LAYOUT),
            last_frame(CMD_RESULT, RESULT_WORDS),
            RESULT_TIMEOUT_MS,
            settle,
        )
    }

    /// Hands out the next step.
    fn next_step(&mut self) -> Vec<Request> {
        let Some(step) = self.steps.pop_front() else { return Vec::new() };
        match step {
            Step::Send(request, awaiting) => {
                self.awaiting = awaiting;
                vec![request]
            }
            Step::Upload(data) => {
                self.start_upload(data == 1);
                vec![upload_request(data)]
            }
            Step::Write(write) => vec![self.write_request(write)],
        }
    }

    /// A PEQ read goes out: its frames count from now (the official refresh session).
    fn start_upload(&mut self, retry: bool) {
        self.upload.awaiting = true;
        self.upload.retried = retry;
        self.upload_ticks.set(0);
        self.prefix = Prefix::None;
        self.collector = ConfigUpload::default();
    }

    /// What keepalive ticks decided: the resync after a write that got no result, or the PEQ read again.
    fn tick_checks(&mut self) {
        if self.expired.take() && self.phase == Phase::Ready {
            // Official: an error toast (the runner's), then the resync 500 ms later.
            self.pending = None;
            self.locked = false;
            self.waking = false;
            self.steps.retain(|s| !matches!(s, Step::Write(_)));
            self.steps.push_back(Step::Send(controller_send(CMD_CAPABILITIES, 0), Await::Nothing));
            self.steps.push_back(Step::Send(settings_sync(), Await::Nothing));
        }
        if self.upload.awaiting && self.upload_ticks.get() >= UPLOAD_TICKS {
            self.upload_ticks.set(0);
            if !self.upload.retried && self.powered() == Some(true) {
                self.steps.push_back(Step::Upload(1));
            } else {
                self.upload = UploadState::default();
                self.prefix = Prefix::None;
                self.queued
                    .push(Update::Warning("The D900 did not send its PEQ configs. Re-read to try again.".into()));
            }
        }
    }

    fn upload_frame(&mut self, frame: &Frame, updates: &mut Vec<Update>) {
        if !self.upload.awaiting {
            return;
        }
        self.upload_ticks.set(0);
        match frame.cmd {
            cmd::EQ_UI if (frame.total, frame.cur) == (1, 1) => {
                self.prefix = if frame.data <= 1023 { Prefix::EqUi(frame.data) } else { Prefix::None };
                self.collector = ConfigUpload::default();
            }
            cmd::MCU_EQ_CURRENT_CONFIG if (frame.total, frame.cur) == (1, 1) => {
                if let Prefix::EqUi(mask) = self.prefix
                    && frame.data < 10
                {
                    self.prefix = Prefix::Current(mask, frame.data);
                }
            }
            cmd::UPLOAD => {
                if let Prefix::Current(mask, current) = self.prefix
                    && let Some(upload) = self.collector.push(frame)
                {
                    self.prefix = Prefix::None;
                    self.uploaded(upload.configs, mask, current, updates);
                }
            }
            _ => {}
        }
    }

    fn uploaded(&mut self, configs: Vec<Option<PeqConfig>>, mask: u32, current: u32, updates: &mut Vec<Update>) {
        let count = configs.len();
        let check = std::mem::take(&mut self.upload).check;
        if count > MAX_CONFIGS || (count > 0 && current as usize >= count) {
            updates.push(Update::Warning(
                "The D900's PEQ configs did not arrive consistently. Re-read to try again.".into(),
            ));
            return;
        }
        self.eq_ui = Some(mask);
        self.configs = Some(configs);
        self.current = (count > 0).then_some(current as u8);
        self.eq_changed(updates);
        match check {
            Some(Check::Created { index, name }) => {
                if self.config_name(index).as_deref() == Some(name.as_str())
                    && self.config_count() == Some(usize::from(index) + 1)
                {
                    // The official app selects the new config (shared path, `01 01`) and waits 120 ms.
                    self.steps.push_back(Step::Send(
                        send(Frame::write(cmd::SWITCH_MCU_CONFIG, u32::from(index)), LAYOUT, 120),
                        Await::Nothing,
                    ));
                    self.current = Some(index);
                    self.eq_changed(updates);
                } else {
                    updates.push(Update::Warning(
                        "The D900 did not keep the new PEQ config. Re-read to try again.".into(),
                    ));
                }
            }
            Some(Check::Renamed { index, name }) if self.config_name(index).as_deref() != Some(name.as_str()) => {
                updates.push(Update::Warning(format!(
                    "The D900 did not keep the new name of EQ{}. Re-read to try again.",
                    index + 1
                )));
            }
            _ => {}
        }
    }

    fn config_count(&self) -> Option<usize> {
        self.configs.as_ref().map(Vec::len)
    }

    fn config_name(&self, index: u8) -> Option<String> {
        Some(self.configs.as_ref()?.get(usize::from(index))?.as_ref()?.name.clone())
    }

    /// The config in use follows settings block word 48 (official `onSnapshot`), unless the device has none.
    fn peq_index_changed(&mut self, updates: &mut Vec<Update>) {
        let Some(index) = self.word(W_PEQ_INDEX) else { return };
        let index = (self.config_count() != Some(0)).then_some(index as u8);
        if self.current != index {
            self.current = index;
            self.eq_changed(updates);
        }
    }

    /// The EQ updates after the configs or the selected config changed, with a warning when the selected
    /// config is one dacctl cannot show.
    fn eq_changed(&mut self, updates: &mut Vec<Update>) {
        updates.push(Update::Eq);
        let (Some(configs), Some(current)) = (&self.configs, self.current) else { return };
        let Some(config) = configs.get(usize::from(current)) else {
            self.warned_config = None;
            return;
        };
        if config.as_ref().and_then(|c| shown_eq(c, current)).is_some() {
            self.warned_config = None;
            return;
        }
        if self.warned_config != Some(current) {
            self.warned_config = Some(current);
            let n = current + 1;
            let text = match config {
                None => format!("The D900's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                Some(_) => format!(
                    "The D900's PEQ config EQ{n} has separate left and right channels, so dacctl only shows its name. Edit it in the official app."
                ),
            };
            updates.push(Update::Warning(text));
        }
    }

    /// A setting's value from the settings block, as the official screen shows it.
    fn computed(&self, id: SettingId) -> Option<i32> {
        let block = self.block.as_ref()?;
        let w = |i: usize| block[i];
        Some(match id {
            // Line Out is the DAC mode: the official dial shows 0.0 dB.
            SettingId::Volume if w(W_OUTPUT) == 0 => 0,
            SettingId::Volume => (w(W_VOLUME) as i32 - 198) * 5,
            SettingId::SampleRate => SAMPLE_RATES.get(w(W_SAMPLING) as usize).copied().unwrap_or(0),
            // The official selector shows Off in UAC 1.0.
            SettingId::Crossfeed => match w(W_CROSSFEED_TYPE) {
                _ if w(W_UAC) == 0 => 0,
                0 => 1 + w(W_CONVOLUTION) as i32,
                1 => 3 + w(W_SIMPLE) as i32,
                _ => 0,
            },
            // Value 3 shows as All.
            SettingId::Output => w(W_OUTPUT).min(2) as i32,
            SettingId::EqPreset => i32::from(self.current?),
            SettingId::ScreenAwake => i32::from(self.screen_awake?),
            _ => w(field(id)?.word) as i32,
        })
    }

    /// Reports the values that changed.
    fn refresh(&mut self, updates: &mut Vec<Update>) {
        for spec in D900_SETTINGS {
            if let Some(value) = self.computed(spec.id)
                && self.reported.insert(spec.id, value) != Some(value)
            {
                updates.push(Update::Setting { id: spec.id, value });
            }
        }
    }

    /// Why nothing can be changed now, or `None`.
    fn general_lock(&self) -> Option<&'static str> {
        match self.phase {
            Phase::Locked => return Some(FIRMWARE),
            Phase::Ready => {}
            _ if self.block.is_some() => return Some(NOT_READY),
            _ => return None,
        }
        if self.locked || self.waking {
            return Some(BUSY);
        }
        None
    }

    /// Why a setting cannot be changed now (the official screen's locks), or `None`.
    fn lock_reason(&self, id: SettingId) -> Option<&'static str> {
        if let Some(reason) = self.general_lock() {
            return Some(reason);
        }
        if self.powered() == Some(false) && id != SettingId::Power {
            return Some(STANDBY);
        }
        match id {
            SettingId::Volume if self.word(W_OUTPUT) == Some(0) => Some(DAC_FIXED),
            SettingId::Input if self.word(W_INPUT_MODE) != Some(1) => Some(AUTO_INPUT),
            SettingId::Crossfeed if self.word(W_UAC) == Some(0) => Some(UAC1_CROSSFEED),
            _ => None,
        }
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        match self.phase {
            Phase::Locked => return Err(Error::NotAllowed { id, reason: FIRMWARE }),
            Phase::Ready => {}
            _ => return Err(Error::NotReady(id)),
        }
        match self.lock_reason(id) {
            Some(reason) => Err(Error::NotAllowed { id, reason }),
            None => Ok(()),
        }
    }

    /// The official crossfeed writes (module 64501): the room or variant first, then the kind; off is the kind
    /// alone.
    fn crossfeed_writes(value: i32) -> Vec<(u16, u32)> {
        match value {
            0 => vec![(CMD_CROSSFEED_TYPE, 2)],
            1 | 2 => vec![(CMD_CROSSFEED_CONVOLUTION, value as u32 - 1), (CMD_CROSSFEED_TYPE, 0)],
            _ => vec![(CMD_CROSSFEED_SIMPLE, value as u32 - 3), (CMD_CROSSFEED_TYPE, 1)],
        }
    }

    fn create_unavailable(&self) -> Option<&'static str> {
        if let Some(reason) = self.lock_reason(SettingId::EqPreset) {
            return Some(reason);
        }
        if self.phase != Phase::Ready {
            return Some(NOT_READY);
        }
        match &self.configs {
            _ if self.upload.awaiting => Some("the D900 is still sending its PEQ configs"),
            None => Some("the D900's PEQ configs have not arrived yet"),
            Some(c) if c.len() >= MAX_CONFIGS => Some("the D900 keeps up to 10 PEQ configs"),
            Some(_) => None,
        }
    }

    /// The PEQ read that confirms a create or a rename (official: `refreshPeqConfigs`, then the check). Sent
    /// along with the change, without waiting.
    fn checking_upload(&mut self, check: Check) -> Request {
        self.start_upload(false);
        self.upload.check = Some(check);
        upload_request(0)
    }
}

/// The official app's failure for a write whose result does not hold the value sent (`runtimeDx1NextCommandFailed`).
fn not_applied(command: u16) -> Update {
    Update::Warning(format!("The D900 did not apply a change (command 0x{command:04X}) and keeps its current value."))
}

impl Driver for D900Driver {
    fn model(&self) -> &'static DeviceModel {
        &D900
    }

    /// A new connect starts with the official controller's serial number read; a Re-read of a connected device
    /// is the official "Refresh" (the capability block, then the settings, which dacctl follows with the PEQ
    /// configs); one that did not connect is its "Check again" (from the capability block).
    fn init_requests(&self) -> Vec<Request> {
        let begin = match self.phase {
            Phase::Idle => Begin::Fresh,
            Phase::Ready => Begin::Resync,
            _ => Begin::Recheck,
        };
        self.begin.set(Some(begin));
        match begin {
            Begin::Fresh => vec![serial_read()],
            Begin::Recheck => vec![capabilities_read()],
            Begin::Resync => vec![controller_send(CMD_CAPABILITIES, 0), settings_sync()],
        }
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        self.begin_if_pending();
        let mut updates = std::mem::take(&mut self.queued);
        let Some(frame) = hid::parse(report) else { return updates };
        match (&mut self.awaiting, frame.cmd) {
            (Await::Capabilities { seen }, CMD_CAPABILITIES)
            | (Await::Connect { seen }, cmd::CONNECT_STATE)
            | (Await::Settings { seen }, CMD_GET_SETTINGS) => *seen = true,
            _ => {}
        }
        let single = (frame.total, frame.cur) == (1, 0);
        match frame.cmd {
            CMD_CAPABILITIES if matches!(self.phase, Phase::Capabilities | Phase::Locked | Phase::Ready) => {
                if let Some(words) = self.capability_words.push(&frame) {
                    self.capabilities(&words, &mut updates);
                }
            }
            cmd::CONNECT_STATE => self.connect_state(&frame),
            CMD_GET_SETTINGS if matches!(self.phase, Phase::Settings | Phase::Ready) => {
                if let Some(words) = self.settings_words.push(&frame) {
                    self.settings_block(words, &mut updates);
                }
            }
            // As in the official app, nothing else counts before the settings are known.
            _ if self.phase != Phase::Ready => {}
            CMD_RESULT => {
                if let Some(words) = self.result_words.push(&frame) {
                    self.result(&words, &mut updates);
                }
            }
            CMD_SCREEN_STATE if single && frame.data <= 1 => {
                if self.screen_supported {
                    self.alive();
                    self.screen_awake = Some(frame.data == 1);
                }
            }
            CMD_HEARTBEAT if single && frame.data == 1 => self.alive(),
            cmd::EQ_UI | cmd::MCU_EQ_CURRENT_CONFIG | cmd::UPLOAD => self.upload_frame(&frame, &mut updates),
            other if single => {
                if let Some(index) = word_of(other) {
                    self.report(other, index, frame.data, &mut updates);
                }
            }
            _ => {}
        }
        self.refresh(&mut updates);
        updates
    }

    fn take_requests(&mut self) -> Vec<Request> {
        self.begin_if_pending();
        if self.lead_out.take()
            && let Some(Step::Send(_, awaiting)) = self.steps.pop_front()
        {
            // It went out as the keepalive.
            self.awaiting = awaiting;
        }
        self.tick_checks();
        let done = std::mem::take(&mut self.awaiting);
        self.after(done);
        self.next_step()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = D900.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        if self.choice_unavailable(id, value) {
            let reason = match id {
                SettingId::Input => "this input is turned off in the D900's input options",
                SettingId::UsbSelect => "the D900 would turn off the USB port this PC uses; choose Auto first",
                _ => "the D900 has no PEQ config in that slot",
            };
            return Err(Error::NotAllowed { id, reason });
        }
        let setting = |cmd: u16, data: u32| Write { cmd, data, kind: Kind::Setting, locks: false };
        let writes: Vec<Write> = match id {
            SettingId::EqPreset => {
                let count = self.config_count().ok_or(Error::NotReady(id))?;
                if value as usize >= count {
                    return Err(Error::NotAllowed { id, reason: "the D900 has no PEQ config in that slot" });
                }
                let frame = d900_frame(cmd::SWITCH_MCU_CONFIG, value as u32);
                // Official `eN`: no result; the device's report of the config in use (word 48) is checked for
                // 2.4 s, at once when it already is the one.
                if self.current == Some(value as u8) {
                    return Ok(vec![send(frame, LAYOUT, 0)]);
                }
                let report = Frame::write(CMD_PEQ_INDEX, value as u32).at(1, 0);
                return Ok(vec![confirmed(frame.packet(LAYOUT), echo_of(report), SELECT_WAIT_MS, 0)]);
            }
            SettingId::Power => {
                if self.powered() == Some(value == 1) {
                    return Ok(Vec::new());
                }
                vec![Write { cmd: CMD_POWER, data: value as u32, kind: Kind::Power, locks: true }]
            }
            SettingId::Volume => vec![setting(CMD_VOLUME, (value / 5 + 198) as u32)],
            SettingId::Crossfeed => Self::crossfeed_writes(value).into_iter().map(|(c, d)| setting(c, d)).collect(),
            SettingId::UsbSelect | SettingId::UacMode => {
                let field = field(id).ok_or(Error::Unsupported(id))?;
                vec![Write { cmd: field.cmd, data: value as u32, kind: Kind::Setting, locks: true }]
            }
            _ => {
                let field = field(id).ok_or(Error::Unsupported(id))?;
                vec![setting(field.cmd, value as u32)]
            }
        };
        let mut writes = writes.into_iter();
        let Some(first) = writes.next() else { return Ok(Vec::new()) };
        for (i, write) in writes.enumerate() {
            self.steps.insert(i, Step::Write(write));
        }
        Ok(vec![self.write_request(first)])
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.computed(id)
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        let current = self.current?;
        shown_eq(self.configs.as_ref()?.get(usize::from(current))?.as_ref()?, current)
    }

    /// Writes the selected config the way the official app saves one on the D900: every value with its own
    /// frame, both channels alike, the hidden 11th bands as read; then the L/R mask without the config's bit,
    /// as the official save clears it for a config whose channels are alike. No frame is acknowledged.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        D900_EQ.validate(eq).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        let current = self.current.ok_or(Error::EqNotReady)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let slot = configs.get_mut(usize::from(current)).ok_or(Error::EqNotReady)?;
        let old = slot.as_ref().ok_or(Error::EqNotReady)?;
        if shown_eq(old, current).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels; edit it in the official app".into(),
            ));
        }
        let config = with_eq(old, &D900_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        let bit = 1u32 << current;
        let eq_ui = self.eq_ui.filter(|mask| mask & bit != 0).map(|mask| mask & !bit);
        let requests = save_writes(&config, eq_ui);
        *slot = Some(config);
        if let Some(mask) = eq_ui {
            self.eq_ui = Some(mask);
        }
        Ok(requests)
    }

    fn eq_preset_name(&self, preset: u8) -> Option<String> {
        self.config_name(preset)
    }

    fn eq_preset_name_max(&self) -> Option<usize> {
        Some(NAME_MAX)
    }

    /// The official rename (module 79381 `renamePeqConfig`, `tz`): the name cleaned up and made unique (an empty
    /// one becomes "devconfigN"), the index (`0x110C`, 50 ms), the name in 4 frames (`0x110D`, 80 ms), then the
    /// PEQ configs read again to check it.
    fn rename_eq_preset(&mut self, preset: u8, name: &str) -> Result<Vec<Request>, Error> {
        self.check_writable(SettingId::EqPreset)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let names: Vec<String> = configs.iter().flatten().map(|c| c.name.clone()).collect();
        let config = configs.get_mut(usize::from(preset)).and_then(Option::as_mut).ok_or(Error::EqNotReady)?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let name = unique_name(name, &names, Some(&config.name), &format!("devconfig{}", preset + 1));
        config.name = name.clone();
        let mut out = vec![send(Frame::write(cmd::RENAME_CONFIG_INDEX, u32::from(preset)), LAYOUT, 50)];
        let words = name_words(&name);
        out.extend(words.iter().enumerate().map(|(i, &w)| {
            let settle = if i + 1 == words.len() { 80 } else { 0 };
            send(Frame::write(cmd::RENAME_CONFIG_NAME, w).at(4, i as u8), LAYOUT, settle)
        }));
        out.push(self.checking_upload(Check::Renamed { index: preset, name }));
        Ok(out)
    }

    fn creates_eq_presets(&self) -> bool {
        true
    }

    fn create_eq_preset_unavailable(&self) -> Option<&'static str> {
        self.create_unavailable()
    }

    /// The official create (module 79381 `createPeqConfig`): a copy of the config in use named "devconfigN"
    /// (made unique), its 74 words (`0x110B`, 20 ms after every tenth, 120 ms at the end), then the PEQ configs
    /// read again; once they show the new one, it is selected (`0x110E`, 120 ms).
    fn create_eq_preset(&mut self) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.create_unavailable() {
            return Err(Error::NotAllowed { id: SettingId::EqPreset, reason });
        }
        let configs = self.configs.as_ref().ok_or(Error::EqNotReady)?;
        let count = configs.len();
        let names: Vec<&str> = configs.iter().flatten().map(|c| c.name.as_str()).collect();
        let name = unique_name(&format!("devconfig{}", count + 1), &names, None, "devconfig");
        let source = self.current.map_or(count.checked_sub(1), |c| Some(usize::from(c)));
        let config = match source.and_then(|i| configs.get(i)).and_then(Option::as_ref) {
            Some(config) => created(config, &name),
            None => PeqConfig {
                name: name.clone(),
                filter_num: BANDS as u8,
                enabled_l: true,
                enabled_r: true,
                preamp_l: peq::PREAMP_UNITY,
                preamp_r: peq::PREAMP_UNITY,
                bands_l: [RawBand::OFF; peq::BANDS],
                bands_r: [RawBand::OFF; peq::BANDS],
            },
        };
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
        out.push(self.checking_upload(Check::Created { index: count as u8, name }));
        Ok(out)
    }

    /// The heartbeat every 5 s while the session is ready (official `C` interval), and the clock for what the
    /// official app decides on timers: after more than 10 s without a frame from the device the session starts
    /// again from the capability block; a write without its result, or a PEQ read that stopped, is dealt with
    /// at the next request.
    fn keepalive(&self) -> Option<Keepalive> {
        if matches!(self.phase, Phase::Idle | Phase::Locked | Phase::Stopped) {
            return None;
        }
        let silent = self.silent.get().saturating_add(1);
        self.silent.set(silent);
        if self.upload.awaiting {
            self.upload_ticks.set(self.upload_ticks.get().saturating_add(1));
        }
        let quiet = |requests: Vec<Request>| Some(Keepalive { interval_ms: HEARTBEAT_MS, requests });
        if self.phase != Phase::Ready {
            // Connecting again: nothing to send on the beat.
            return quiet(Vec::new());
        }
        if (self.pending.is_some() || self.waking) && self.steps.is_empty() {
            self.expired.set(true);
            return quiet(vec![controller_send(CMD_HEARTBEAT, 1)]);
        }
        if self.waking {
            // No heartbeat while waking (official `_`). The resync of a device turned on at the device goes out on
            // the beat instead, the official app sending it at once.
            return match self.steps.front() {
                Some(Step::Send(request, _)) => {
                    self.lead_out.set(true);
                    quiet(vec![request.clone()])
                }
                _ => quiet(Vec::new()),
            };
        }
        if silent >= SILENT_TICKS {
            self.restart.set(true);
            return quiet(vec![capabilities_read()]);
        }
        quiet(vec![controller_send(CMD_HEARTBEAT, 1)])
    }

    /// The serial numbers, with their values and checksums zeroed: the answer to dacctl's `0x7133` read, and the
    /// display serial (`0x7148`) another app may ask for. Users paste the Protocol log into public reports; the
    /// driver uses neither.
    fn log_redact(&self, report_id: u8, report: &[u8]) -> Option<Vec<u8>> {
        let frame = hid::parse(report).filter(|_| report_id == 0)?;
        if ![CMD_SERIAL, CMD_DISPLAY_SERIAL].contains(&frame.cmd) {
            return None;
        }
        // The value and the CRC after it: bytes 7–12 in the shifted layout, 8–13 after a leading byte.
        let at = if report[..2] == [0x22, 0x33] { 7 } else { 8 };
        let mut out = report.to_vec();
        out[at..at + 6].fill(0);
        Some(out)
    }

    /// The official profile's disconnect command (`d900ShutdownState` = 1, `01 00`), which it sends when the user
    /// disconnects or picks another device.
    fn close_requests(&self) -> Vec<Request> {
        vec![controller_send(cmd::SHUTDOWN_STATE, 1)]
    }

    fn actions(&self) -> &'static [ActionSpec] {
        D900_ACTIONS
    }

    /// Scenes (official `recallScene`, `saveScene`): `0x7111`/`0x7112` or `0x7135`/`0x7136` = 0, each waiting for
    /// its result with the controls locked. A recall may drop the device off USB (its spec's
    /// [`AfterAction::Reconnect`]); nothing is read again after it, as in the official app.
    fn act(&mut self, id: ActionId, value: i32) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.action_unavailable(id) {
            return Err(Error::ActionNotAllowed { id, reason });
        }
        let command = match (id, value) {
            (ActionId::SceneRecall, 0) => CMD_CALL_C1,
            (ActionId::SceneRecall, 1) => CMD_CALL_C2,
            (ActionId::SceneSave, 0) => CMD_SAVE_C1,
            (ActionId::SceneSave, 1) => CMD_SAVE_C2,
            _ => return Err(Error::ActionNotAllowed { id, reason: "the D900 has scenes C1 and C2 only" }),
        };
        Ok(vec![self.write_request(Write { cmd: command, data: 0, kind: Kind::Scene, locks: true })])
    }

    fn sections(&self) -> &'static [Section] {
        D900_SECTIONS
    }

    /// Standby, the UAC mode and the USB port: the official app expects the device to drop off USB within 10 s
    /// and come back within 60 s.
    fn reconnect_after(&self, id: SettingId, value: i32) -> Option<Reconnect> {
        match id {
            SettingId::Power => (value == 0 && self.powered() != Some(false)).then_some(RECONNECT),
            SettingId::UacMode | SettingId::UsbSelect => Some(RECONNECT),
            _ => None,
        }
    }

    fn confirmation(&self, id: SettingId, value: i32) -> Option<&'static Confirm> {
        match (id, value) {
            (SettingId::Output, 0) => Some(&LINE_OUT_CONFIRM),
            (SettingId::UacMode, _) => Some(&UAC_CONFIRM),
            (SettingId::UsbSelect, 2) => Some(&USB_AUTO_CONFIRM),
            (SettingId::UsbSelect, _) => Some(&USB_PORT_CONFIRM),
            (SettingId::PowerTrigger, _) => Some(&TRIGGER_CONFIRM),
            _ => None,
        }
    }

    fn unavailable(&self, id: SettingId) -> Option<&'static str> {
        self.lock_reason(id)
    }

    /// The official screen's disabled choices: inputs turned off in the input options, configs the device does not
    /// have; and dacctl's inference: the USB port the PC is not on while the other is selected (the PC must be on
    /// the selected one). Outputs are all offered, as in the official settings tab (its overview panel greys out
    /// those turned off in the output options).
    fn choice_unavailable(&self, id: SettingId, value: i32) -> bool {
        let off = |word: usize| self.word(word).is_some_and(|mask| mask & (1 << value) == 0);
        match id {
            SettingId::Input => off(W_INPUT_OPTIONS),
            SettingId::UsbSelect => matches!((self.word(W_USB_SELECT), value), (Some(0), 1) | (Some(1), 0)),
            SettingId::EqPreset => self.config_count().is_some_and(|n| value as usize >= n),
            _ => false,
        }
    }

    fn action_unavailable(&self, _id: ActionId) -> Option<&'static str> {
        if let Some(reason) = self.general_lock() {
            return Some(reason);
        }
        match self.phase {
            Phase::Ready if self.powered() == Some(false) => Some(STANDBY),
            Phase::Ready => None,
            _ => Some(NOT_READY),
        }
    }

    /// The official −/+ step of the volume (module 16711 `X`): 0.5 dB, or 1 dB with the volume step set so,
    /// from the volume as it is, within −99 to +8 dB.
    fn step(&self, id: SettingId, value: i32, up: bool) -> Option<i32> {
        if id != SettingId::Volume {
            return None;
        }
        let step = if self.word(W_VOLUME_STEP) == Some(1) { 10 } else { 5 };
        Some(if up { value + step } else { value - step }.clamp(-990, 80))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::topping::testing::{
        self, Device, Exchange, Wire, device_frame, device_words, hex, hex_string, run, run_init, sent,
    };
    use crate::eq::FilterType;

    /// A simulated D900 for flow tests. Its state is invented; it answers as the official app expects
    /// (docs/protocols/topping/d900.md): every write with a result frame (`0x7145`: command, status, value), a
    /// selected config with `0x7149`, the PEQ read with the L/R mask and the config in use first, the screen state
    /// read with `0x7141`. That it answers in these ways is what the official code waits for, not seen on a real
    /// D900 (assumed).
    struct Sim {
        capabilities: Vec<u32>,
        words: Vec<u32>,
        configs: Vec<PeqConfig>,
        eq_ui: u32,
        /// The serial number's 12 words; `None` answers the read with a failure result.
        serial: Option<Vec<u32>>,
        /// "Not yet" answers to the session announcement before "ready".
        busy: u8,
        /// Status of the result frames for writes (0: accepted).
        status: u32,
        /// Leaves out frame 5 of the next capability block.
        drop_capability_frame: bool,
        screen_on: bool,
        /// Frames sent before the answer to the next session announcement (a simulated connect dump).
        dump: Vec<Vec<u8>>,
        /// Answers PEQ reads.
        uploads: bool,
        /// Scenes saved: the settings block words then.
        scenes: [Option<Vec<u32>>; 2],
        incoming: Vec<u32>,
        rename: Option<u32>,
        rename_words: Vec<u32>,
        heartbeats: u32,
    }

    fn band(enabled: bool, filter: u8, gain: i8, freq_hz: u32, q: u32) -> RawBand {
        RawBand { enabled, filter, gain, freq_hz, q }
    }

    fn config(name: &str, preamp_db: f64, first: RawBand) -> PeqConfig {
        let mut bands = [RawBand::OFF; peq::BANDS];
        bands[0] = first;
        let mut config = PeqConfig {
            name: name.into(),
            filter_num: 10,
            enabled_l: true,
            enabled_r: true,
            preamp_l: preamp_value(preamp_db).unwrap(),
            preamp_r: preamp_value(preamp_db).unwrap(),
            bands_l: bands,
            bands_r: bands,
        };
        // The hidden 11th bands, different on each side.
        config.bands_l[10] = band(true, 1, -20, 16_000, 7070);
        config.bands_r[10] = band(true, 5, 15, 21_000, 5000);
        config
    }

    /// The serial number's format (official module 16004 `t`), invented digits.
    const SERIAL: &str = "A-0554-AB12-C3D4E-F5G6H-J7K8L-M9N0P-Q1R2S-T3U4V";

    fn text_words(text: &str, count: usize) -> Vec<u32> {
        let mut bytes = text.as_bytes().to_vec();
        bytes.resize(4 * count, 0);
        bytes.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    impl Sim {
        fn new() -> Sim {
            let mut words = vec![0u32; 51];
            words[0] = 1; // on
            words[9] = 138; // volume −30 dB
            words[11] = 0; // USB
            words[12] = 2; // output: all
            words[13] = 1; // 5 V
            words[14] = 2; // home screen: FFT
            words[15] = 2; // theme: Peru
            words[16] = 2; // power trigger off
            words[17] = (-15i32) as u32; // balance L 1.5 dB
            words[18] = 2; // USB select: auto
            words[19] = 1; // UAC 2.0
            words[20] = 1; // Bluetooth on
            words[22] = 1; // remote on
            words[23] = 2; // knob: output select
            words[24] = 1; // medium brightness
            words[26] = 2; // 48 kHz
            words[27] = 1; // input switching: manual
            words[28] = 0b0111_1111; // every input but Bluetooth
            words[29] = 7;
            words[31] = 1; // inverted
            words[32] = 1; // volume memory: follow output
            words[37] = 2; // DSD mute off
            words[39] = 1; // level meter: all on
            words[41] = 6; // button A: PEQ select
            words[42] = 7; // button B: power trigger
            words[43] = 1; // crossfeed: simple
            words[45] = 2; // S3 ChuMoy
            words[47] = 1; // PEQ on
            words[48] = 1; // EQ2
            words[49] = 0x152; // MCU V1.52
            words[50] = 0x130;
            Sim {
                capabilities: vec![2, 255, 7, 10, 10, 30, 0x0004_03F0, 0, 74, 78, 74, 10],
                words,
                configs: vec![
                    config("devconfig1", 0.0, band(true, 1, 30, 1000, 14100)),
                    config("Bass", -4.0, band(true, 4, 40, 105, 7070)),
                ],
                eq_ui: 0,
                serial: Some(text_words(SERIAL, 12)),
                busy: 0,
                status: 0,
                drop_capability_frame: false,
                screen_on: true,
                dump: Vec::new(),
                uploads: true,
                scenes: [None, None],
                incoming: Vec::new(),
                rename: None,
                rename_words: Vec::new(),
                heartbeats: 0,
            }
        }

        fn current(&self) -> usize {
            self.words[W_PEQ_INDEX] as usize
        }

        fn upload(&self) -> Vec<Vec<u8>> {
            let mut out = vec![
                device_frame(cmd::EQ_UI, 1, 1, self.eq_ui),
                device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 1, self.words[W_PEQ_INDEX]),
                device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32),
                device_frame(cmd::UPLOAD, 2, 1, 0),
            ];
            for c in &self.configs {
                out.extend(device_words(cmd::UPLOAD, &c.words(), 0));
            }
            out
        }

        fn result(&self, command: u16, value: u32) -> Vec<Vec<u8>> {
            device_words(CMD_RESULT, &[u32::from(command), self.status, value], 0)
        }

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            match f.cmd {
                CMD_SERIAL => match &self.serial {
                    Some(words) => device_words(CMD_SERIAL, words, 0),
                    None => device_words(CMD_RESULT, &[u32::from(CMD_SERIAL), 1, 0], 0),
                },
                CMD_CAPABILITIES => {
                    let mut out = device_words(CMD_CAPABILITIES, &self.capabilities, 0);
                    if std::mem::take(&mut self.drop_capability_frame) {
                        out.remove(5);
                    }
                    out
                }
                cmd::CONNECT_STATE if f.data == 2 => {
                    let ready = if self.busy > 0 {
                        self.busy -= 1;
                        0
                    } else {
                        1
                    };
                    let mut out = std::mem::take(&mut self.dump);
                    out.push(device_frame(cmd::CONNECT_STATE, 1, 0, ready));
                    out
                }
                CMD_GET_SETTINGS => device_words(CMD_GET_SETTINGS, &self.words, 0),
                cmd::UPLOAD if self.uploads => self.upload(),
                cmd::SWITCH_MCU_CONFIG => {
                    self.words[W_PEQ_INDEX] = f.data;
                    vec![device_frame(CMD_PEQ_INDEX, 1, 0, f.data)]
                }
                CMD_HEARTBEAT => {
                    self.heartbeats += 1;
                    vec![device_frame(CMD_HEARTBEAT, 1, 0, 1)]
                }
                CMD_GET_SCREEN_STATE => vec![device_frame(CMD_SCREEN_STATE, 1, 0, u32::from(self.screen_on))],
                cmd::EQ_UI => {
                    self.eq_ui = f.data;
                    Vec::new()
                }
                cmd::DOWNLOAD_SINGLE_CONFIG => {
                    self.incoming.push(f.data);
                    if self.incoming.len() == usize::from(f.total) {
                        let mut words = std::mem::take(&mut self.incoming);
                        words.extend([0; 4]);
                        self.configs.push(PeqConfig::parse(&words).unwrap());
                    }
                    Vec::new()
                }
                cmd::RENAME_CONFIG_INDEX => {
                    self.rename = Some(f.data);
                    self.rename_words.clear();
                    Vec::new()
                }
                cmd::RENAME_CONFIG_NAME => {
                    self.rename_words.push(f.data);
                    if let (4, Some(index)) = (self.rename_words.len(), self.rename) {
                        self.configs[index as usize].name = hid::text_from_words(&self.rename_words);
                    }
                    Vec::new()
                }
                c @ 0x9101..=0x9B0A => {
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
                c @ 0x9C01..=0x9C04 => {
                    let current = self.current();
                    let config = &mut self.configs[current];
                    match c {
                        0x9C01 => config.preamp_l = f.data,
                        0x9C02 => config.enabled_l = f.data == 1,
                        0x9C03 => config.preamp_r = f.data,
                        _ => config.enabled_r = f.data == 1,
                    }
                    Vec::new()
                }
                CMD_SAVE_C1 | CMD_SAVE_C2 => {
                    self.scenes[usize::from(f.cmd == CMD_SAVE_C2)] = Some(self.words.clone());
                    self.result(f.cmd, 0)
                }
                // A recall sets what the scene holds (power, mute and the sample rate aside) and reports each changed
                // value, then its result (assumed).
                CMD_CALL_C1 | CMD_CALL_C2 => {
                    let mut out = Vec::new();
                    if let Some(scene) = self.scenes[usize::from(f.cmd == CMD_CALL_C2)].clone() {
                        for &(command, index) in WORD_OF {
                            if ![W_POWERED, 10, W_SAMPLING].contains(&index) && self.words[index] != scene[index] {
                                self.words[index] = scene[index];
                                out.push(device_frame(command, 1, 0, scene[index]));
                            }
                        }
                    }
                    out.extend(self.result(f.cmd, 0));
                    out
                }
                c => {
                    let Some(index) = word_of(c) else { return Vec::new() };
                    if self.status == 0 {
                        self.words[index] = f.data;
                    }
                    self.result(c, self.words[index])
                }
            }
        }
    }

    impl Device for Sim {
        fn receive(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            self.answer(report)
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = D900.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    fn warned(updates: &[Update], text: &str) -> bool {
        updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains(text)))
    }

    fn warnings(updates: &[Update]) -> Vec<&str> {
        updates.iter().filter_map(|u| if let Update::Warning(w) = u { Some(w.as_str()) } else { None }).collect()
    }

    /// The official connect: serial number, capabilities, session, agreement, settings; then, with the device
    /// on, the PEQ configs and the screen state.
    const CONNECT: [(u16, u32); 7] =
        [(0x7133, 0), (0x7144, 0), (0x1101, 2), (0x1120, 1), (0x710C, 0), (0x1106, 0), (0x7140, 0)];

    /// The same, as the bytes the official app builds them (module 28793 `eg`; the PEQ read's shared `01 01`).
    const CONNECT_TX: [&str; 7] = [
        "22 33 20 01 00 71 33 00 00 00 00 00 00 66 77 00",
        "22 33 20 01 00 71 44 00 00 00 00 00 00 66 77 00",
        "22 33 20 01 00 11 01 00 00 00 02 00 00 66 77 00",
        "22 33 20 01 00 11 20 00 00 00 01 00 00 66 77 00",
        "22 33 20 01 00 71 0C 00 00 00 00 00 00 66 77 00",
        "22 33 20 01 01 11 06 00 00 00 00 00 00 66 77 00",
        "22 33 20 01 00 71 40 00 00 00 00 00 00 66 77 00",
    ];

    #[test]
    fn connects_in_the_official_order() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), CONNECT);
        let tx: Vec<Vec<u8>> = ex.sent.iter().map(|r| r.packet.data().to_vec()).collect();
        assert_eq!(tx, CONNECT_TX.map(hex));
        // The serial number goes on after 1.2 s; each step waits for its answer, sent again after the official
        // 10 s phase watch; the PEQ read and the screen state read do not wait.
        let waits: Vec<(Option<u32>, u8, u32)> =
            ex.sent.iter().map(|r| (r.reply.as_ref().map(|_| r.timeout_ms), r.retries, r.settle_ms)).collect();
        assert_eq!(
            waits,
            [
                (None, 0, 1200),
                (Some(10_000), 2, 0),
                (Some(10_000), 2, 200),
                (None, 0, 0),
                (Some(10_000), 2, 0),
                (None, 0, 0),
                (None, 0, 0),
            ]
        );
        assert!(ex.sent[1].is_reply(0, &device_frame(CMD_CAPABILITIES, 12, 11, 10)));
        assert!(!ex.sent[1].is_reply(0, &device_frame(CMD_CAPABILITIES, 12, 0, 2)));
        assert!(ex.sent[2].is_reply(0, &device_frame(cmd::CONNECT_STATE, 1, 0, 0)));
        assert!(!ex.sent[2].is_reply(0, &device_frame(cmd::CONNECT_STATE, 1, 1, 1)));
        assert!(ex.sent[4].is_reply(0, &device_frame(CMD_GET_SETTINGS, 51, 50, 0)));
        assert!(ex.updates.contains(&Update::Firmware("1.52".into())));
        assert_eq!(d.firmware(), Some("1.52"));
        let values: Vec<_> = D900.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::Power, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::Volume, Some(-300)),
                (SettingId::SampleRate, Some(48_000)),
                (SettingId::ScreenAwake, Some(1)),
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::Crossfeed, Some(5)),
                (SettingId::Input, Some(0)),
                (SettingId::Output, Some(2)),
                (SettingId::InputSwitchMode, Some(1)),
                (SettingId::InputOptions, Some(0x7F)),
                (SettingId::UsbSelect, Some(2)),
                (SettingId::UacMode, Some(1)),
                (SettingId::BluetoothMode, Some(1)),
                (SettingId::BluetoothAptx, Some(0)),
                (SettingId::I2sPhase, Some(0)),
                (SettingId::I2sDsdChannel, Some(0)),
                (SettingId::I2sDsdMute, Some(2)),
                (SettingId::OutputOptions, Some(7)),
                (SettingId::Gain, Some(1)),
                (SettingId::Polarity, Some(1)),
                (SettingId::Balance, Some(-15)),
                (SettingId::VolumeStep, Some(0)),
                (SettingId::ThemeColor, Some(2)),
                (SettingId::HomeScreen, Some(2)),
                (SettingId::DeviceLanguage, Some(0)),
                (SettingId::ScreenBrightness, Some(1)),
                (SettingId::VuMeterReference, Some(0)),
                (SettingId::LevelMeter, Some(1)),
                (SettingId::PowerTrigger, Some(2)),
                (SettingId::DsdBypass, Some(0)),
                (SettingId::VolumeMemory, Some(1)),
                (SettingId::EqMemory, Some(0)),
                (SettingId::CrossfeedMemory, Some(0)),
                (SettingId::RemoteControl, Some(1)),
                (SettingId::KnobFunction, Some(2)),
                (SettingId::RemoteButtonA, Some(6)),
                (SettingId::RemoteButtonB, Some(7)),
            ]
        );
        let eq = d.eq().unwrap();
        assert_eq!(eq.bands.len(), 10);
        assert_eq!((eq.preset, eq.preamp_db), (Some(1), -4.0));
        assert_eq!(eq.bands[0], EqBand { freq_hz: 105.0, q: 0.707, gain_db: 4.0, filter: FilterType::LowShelf });
        assert_eq!([d.eq_preset_name(0), d.eq_preset_name(1)], [Some("devconfig1".into()), Some("Bass".into())]);
        assert!(ex.updates.contains(&Update::Eq));
        assert_eq!(warnings(&ex.updates), Vec::<&str>::new());
    }

    /// A simulated connect dump: the device sends its settings as single frames for about 4.6 s after the
    /// session announcement, then answers it (assumed: a real DX1 II does so, docs/protocols/topping/hid.md; not
    /// seen on a D900).
    fn dump(sim: &Sim) -> Vec<Vec<u8>> {
        let frames: Vec<Vec<u8>> = WORD_OF.iter().map(|&(c, i)| device_frame(c, 1, 0, sim.words[i])).collect();
        frames.iter().cycle().take(286).cloned().collect()
    }

    /// Every connect step waits for its answer as long as the official phase watch: a device that sends its
    /// state first is answered in time, nothing goes unanswered, and nothing it sent before is taken as an answer.
    #[test]
    fn waits_through_a_connect_dump() {
        let mut sim = Sim::new();
        sim.dump = dump(&sim);
        let mut wire = Wire::new(D900.open(), sim);
        assert_eq!(wire.init(), 0);
        let frames: Vec<(u16, u32)> = wire.frames().iter().map(|f| (f.cmd, f.data)).collect();
        assert_eq!(frames, CONNECT);
        let at = |cmd: u16| wire.sent.iter().find(|(_, r)| sent(r).cmd == cmd).map(|&(t, _)| t).unwrap();
        // 1.2 s after the serial number read; the session answer comes after the 4.6 s dump.
        assert_eq!(at(CMD_CAPABILITIES), 1216);
        assert!(at(cmd::AGREEMENT_CONFIG) - at(cmd::CONNECT_STATE) > 4500);
        wire.wait(4000);
        let d = &wire.driver;
        assert_eq!(d.value(SettingId::Volume), Some(-300));
        assert!(d.eq().is_some());
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
        // A device still sending a dump when dacctl opens it: the answers come after it, in time.
        let sim = Sim::new();
        let early = dump(&sim);
        let mut wire = Wire::new(D900.open(), sim);
        wire.preload(early);
        assert_eq!(wire.init(), 0);
        assert_eq!(wire.frames().iter().map(|f| (f.cmd, f.data)).collect::<Vec<_>>(), CONNECT);
    }

    /// Replays a session log as the runner goes through it: a request that waits for an answer is followed by the
    /// next only once the answer is in the log. Panics at a sent line that is not what the driver sends there.
    fn replay(d: &mut dyn Driver, log: &str) -> (Vec<Update>, Vec<Request>) {
        let mut queue: VecDeque<Request> = d.init_requests().into();
        let mut waiting: Option<Request> = None;
        let mut updates = Vec::new();
        for (kind, bytes) in log.lines().filter_map(testing::log_line) {
            if kind == "RX" {
                updates.extend(d.handle_input(0, &bytes));
                if waiting.as_ref().is_some_and(|r| r.is_reply(0, &bytes)) {
                    waiting = None;
                    for next in d.take_requests().into_iter().rev() {
                        queue.push_front(next);
                    }
                }
                continue;
            }
            assert!(waiting.is_none(), "sent {bytes:02X?} before the answer");
            let request = queue.pop_front().expect("a request to send");
            assert_eq!(hex_string(request.packet.data()), hex_string(&bytes));
            if request.reply.is_some() {
                waiting = Some(request);
            } else {
                for next in d.take_requests().into_iter().rev() {
                    queue.push_front(next);
                }
            }
        }
        (updates, queue.into())
    }

    /// A connect with the simulated dump, as a Protocol log (assumed device behaviour, see [`dump`]): the driver
    /// sends exactly the official frames, each after the answer to the one before, and the device's "not yet"
    /// after its dump makes it announce once more.
    #[test]
    fn replays_a_connect_with_a_dump() {
        let mut sim = Sim { busy: 1, ..Sim::new() };
        sim.dump = dump(&sim);
        let mut log = String::new();
        let tx = [&CONNECT_TX[..3], &CONNECT_TX[2..]].concat();
        for frame in tx {
            let bytes = hex(frame);
            log.push_str(&format!("00:00:00.000  TX  {}\n", hex_string(&bytes)));
            for reply in sim.answer(&bytes) {
                log.push_str(&format!("00:00:00.000  RX  {}\n", hex_string(&reply)));
            }
        }
        let mut d = D900.open();
        let (updates, pending) = replay(d.as_mut(), &log);
        assert!(pending.is_empty());
        assert_eq!(warnings(&updates), Vec::<&str>::new());
        assert_eq!(d.value(SettingId::Crossfeed), Some(5));
        assert_eq!(d.eq().map(|eq| eq.preset), Some(Some(1)));
    }

    #[test]
    fn goes_on_without_the_serial_number() {
        let mut sim = Sim { serial: None, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), CONNECT);
        assert!(d.eq().is_some());
    }

    #[test]
    fn announces_again_while_the_device_says_not_yet() {
        let mut sim = Sim { busy: 2, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7133, 0x7144, 0x1101, 0x1101, 0x1101, 0x1120, 0x710C, 0x1106, 0x7140]);
        assert!(d.keepalive().is_some());
    }

    #[test]
    fn gives_up_when_the_device_never_gets_ready() {
        let mut sim = Sim { busy: u8::MAX, ..Sim::new() };
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands().iter().filter(|&&c| c == 0x1101).count(), 1 + usize::from(MAX_NOT_YET));
        assert!(!ex.commands().contains(&0x710C));
        assert_eq!(d.keepalive(), None);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        // Re-read is the official "Check again": from the capability block.
        assert_eq!(sent(&d.init_requests()[0]).cmd, CMD_CAPABILITIES);
    }

    #[test]
    fn stops_when_a_step_gets_no_answer() {
        let mut d = D900.open();
        assert_eq!(sent(&d.init_requests()[0]).cmd, CMD_SERIAL);
        d.handle_input(0, &device_frame(CMD_SERIAL, 12, 0, 0));
        let next = d.take_requests();
        assert_eq!(sent(&next[0]).cmd, CMD_CAPABILITIES);
        // No answer even after the resends: the runner asks for what follows, and there is nothing.
        assert!(d.take_requests().is_empty());
        assert_eq!(d.keepalive(), None);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
    }

    #[test]
    fn reads_the_capabilities_again_when_a_frame_is_missing() {
        let mut sim = Sim { drop_capability_frame: true, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7133, 0x7144, 0x7144, 0x1101, 0x1120, 0x710C, 0x1106, 0x7140]);
        assert!(d.eq().is_some());
    }

    /// The official app locks control when the capability block is not the one it expects.
    #[test]
    fn locks_control_on_unknown_capabilities() {
        let mut sim = Sim::new();
        sim.capabilities[0] = 1;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7133, 0x7144]);
        assert!(warned(&ex.updates, "V1.52"));
        assert!(matches!(d.set(SettingId::Mute, 1), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.set_eq(&D900_EQ.default_eq()), Err(Error::NotAllowed { .. })));
        assert_eq!(d.unavailable(SettingId::Mute), Some(FIRMWARE));
        assert_eq!(d.keepalive(), None);
        // Nothing but the capability block counts.
        assert_eq!(d.handle_input(0, &device_frame(CMD_MUTE, 1, 0, 1)), vec![]);
        let mut sim = Sim::new();
        sim.capabilities[6] = 0x0F0;
        let (_, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7133, 0x7144]);
    }

    #[test]
    fn refuses_a_settings_block_the_official_parser_rejects() {
        let mut sim = Sim::new();
        sim.words[17] = 7; // balance not in 0.5 dB steps
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7133, 0x7144, 0x1101, 0x1120, 0x710C, 0x710C, 0x710C]);
        assert_eq!(warnings(&ex.updates).len(), 1);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert_eq!(d.value(SettingId::Mute), None);
    }

    #[test]
    fn keeps_a_heartbeat_once_connected() {
        assert_eq!(D900.open().keepalive(), None);
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 5000);
        assert_eq!(keepalive.requests.len(), 1);
        assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 00 71 34 00 00 00 01 00 00 66 77 00"));
        assert!(keepalive.requests[0].reply.is_none());
        // The device's answer keeps the session alive and changes nothing else.
        assert_eq!(d.handle_input(0, &device_frame(CMD_HEARTBEAT, 1, 0, 1)), vec![]);
    }

    /// After more than 10 s without a frame from the device, the official controller starts the session again
    /// from the capability block (`ep`), and reads the PEQ configs again once ready.
    #[test]
    fn starts_again_after_ten_seconds_of_silence() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        // The ask when the init requests are done, then beats with no frame from the device.
        let beats: Vec<Vec<u16>> =
            (0..4).map(|_| d.keepalive().unwrap().requests.iter().map(|r| sent(r).cmd).collect()).collect();
        assert_eq!(beats, [vec![0x7134], vec![0x7134], vec![0x7134], vec![0x7144]]);
        let ex = run(d.as_mut(), vec![capabilities_read()], |data| sim.answer(data));
        assert_eq!(ex.commands(), [0x7144, 0x1101, 0x1120, 0x710C, 0x1106, 0x7140]);
        let mute = d.set(SettingId::Mute, 1).unwrap();
        run(d.as_mut(), mute, |data| sim.answer(data));
        // A device that answers the heartbeat is not restarted.
        for _ in 0..6 {
            let beat = d.keepalive().unwrap().requests;
            assert_eq!(run(d.as_mut(), beat, |data| sim.answer(data)).commands(), [0x7134]);
        }
    }

    /// Writes as the official controller sends them (`eg`: frame 0 of 1), each done when its result has arrived.
    #[test]
    fn writes_every_setting_as_the_official_controller() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let cases: [(SettingId, i32, &str); 38] = [
            (SettingId::Mute, 1, "71 03 00 00 00 01"),
            (SettingId::Volume, -300, "71 02 00 00 00 8A"),
            (SettingId::Volume, 80, "71 02 00 00 00 D6"),
            (SettingId::Volume, -990, "71 02 00 00 00 00"),
            (SettingId::EqEnabled, 0, "71 32 00 00 00 00"),
            (SettingId::Input, 5, "71 04 00 00 00 05"),
            (SettingId::Output, 1, "71 05 00 00 00 01"),
            (SettingId::InputSwitchMode, 0, "71 1A 00 00 00 00"),
            (SettingId::InputSwitchMode, 1, "71 1A 00 00 00 01"),
            (SettingId::InputOptions, 0x0F, "71 1B 00 00 00 0F"),
            (SettingId::UsbSelect, 2, "71 27 00 00 00 02"),
            (SettingId::UacMode, 0, "71 09 00 00 00 00"),
            (SettingId::UacMode, 1, "71 09 00 00 00 01"),
            (SettingId::BluetoothMode, 0, "71 06 00 00 00 00"),
            (SettingId::BluetoothAptx, 1, "71 07 00 00 00 01"),
            (SettingId::I2sPhase, 1, "71 28 00 00 00 01"),
            (SettingId::I2sDsdChannel, 1, "71 2A 00 00 00 01"),
            (SettingId::I2sDsdMute, 0, "71 3B 00 00 00 00"),
            (SettingId::OutputOptions, 3, "71 1C 00 00 00 03"),
            (SettingId::Gain, 0, "71 17 00 00 00 00"),
            (SettingId::Polarity, 0, "71 1D 00 00 00 00"),
            (SettingId::Balance, -95, "71 16 FF FF FF A1"),
            (SettingId::VolumeStep, 1, "71 1E 00 00 00 01"),
            (SettingId::ThemeColor, 8, "71 14 00 00 00 08"),
            (SettingId::HomeScreen, 1, "71 13 00 00 00 01"),
            (SettingId::DeviceLanguage, 1, "71 19 00 00 00 01"),
            (SettingId::ScreenBrightness, 3, "71 0A 00 00 00 03"),
            (SettingId::VuMeterReference, 1, "71 1F 00 00 00 01"),
            (SettingId::LevelMeter, 3, "71 20 00 00 00 03"),
            (SettingId::PowerTrigger, 1, "71 15 00 00 00 01"),
            (SettingId::DsdBypass, 1, "71 3C 00 00 00 01"),
            (SettingId::VolumeMemory, 2, "71 21 00 00 00 02"),
            (SettingId::EqMemory, 1, "71 22 00 00 00 01"),
            (SettingId::CrossfeedMemory, 2, "71 29 00 00 00 02"),
            (SettingId::RemoteControl, 0, "71 08 00 00 00 00"),
            (SettingId::KnobFunction, 10, "71 18 00 00 00 0A"),
            (SettingId::RemoteButtonA, 0, "71 23 00 00 00 00"),
            (SettingId::RemoteButtonB, 9, "71 24 00 00 00 09"),
        ];
        for (id, value, bytes) in cases {
            let requests = d.set(id, value).unwrap_or_else(|e| panic!("{id:?} = {value}: {e}"));
            assert_eq!(requests.len(), 1, "{id:?}");
            assert_eq!(requests[0].packet.data(), hex(&format!("22 33 20 01 00 {bytes} 00 00 66 77 00")), "{id:?}");
            assert!(requests[0].is_reply(0, &device_frame(CMD_RESULT, 3, 2, 0)));
            assert!(!requests[0].is_reply(0, &device_frame(CMD_RESULT, 3, 0, 0)));
            assert_eq!(requests[0].timeout_ms, 5000);
            let ex = run(d.as_mut(), requests, |data| sim.answer(data));
            assert_eq!(warnings(&ex.updates), Vec::<&str>::new(), "{id:?}");
            assert_eq!(d.value(id), Some(value), "{id:?}");
        }
        assert_eq!(sim.words[17] as i32, -95);
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(d.set(SettingId::Volume, 85), Err(Error::OutOfRange { id: SettingId::Volume, value: 85 }));
        assert_eq!(d.set(SettingId::InputOptions, 0), Err(Error::OutOfRange { id: SettingId::InputOptions, value: 0 }));
        assert_eq!(
            d.set(SettingId::OutputOptions, 8),
            Err(Error::OutOfRange { id: SettingId::OutputOptions, value: 8 })
        );
        assert!(matches!(d.set(SettingId::SampleRate, 44_100), Err(Error::OutOfRange { .. })));
        assert_eq!(d.set(SettingId::MicMute, 0), Err(Error::Unsupported(SettingId::MicMute)));
    }

    /// The volume as the official app writes it: 0.5 dB units, 120 ms between volume frames, its −/+ step from the
    /// volume step setting; locked at Line Out, where the official dial shows 0.0 dB.
    #[test]
    fn writes_the_volume_as_the_official_app() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::Volume, -295).unwrap();
        assert_eq!(requests[0].settle_ms, 120);
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(sim.words[9], 139);
        assert_eq!(d.step(SettingId::Volume, -295, true), Some(-290));
        assert_eq!(d.step(SettingId::Volume, 80, true), Some(80));
        assert_eq!(d.step(SettingId::Volume, -990, false), Some(-990));
        assert_eq!(d.step(SettingId::Mute, 0, true), None);
        let step = d.set(SettingId::VolumeStep, 1).unwrap();
        run(d.as_mut(), step, |data| sim.answer(data));
        assert_eq!(d.step(SettingId::Volume, -295, true), Some(-285));
        assert_eq!(d.step(SettingId::Volume, 75, true), Some(80));
        // Line Out: 0 dB fixed, the volume locked, mute still available.
        assert_eq!(d.confirmation(SettingId::Output, 0), Some(&LINE_OUT_CONFIRM));
        let line_out = d.set(SettingId::Output, 0).unwrap();
        run(d.as_mut(), line_out, |data| sim.answer(data));
        assert_eq!(d.value(SettingId::Volume), Some(0));
        assert_eq!(d.unavailable(SettingId::Volume), Some(DAC_FIXED));
        assert_eq!(d.unavailable(SettingId::Mute), None);
        assert_eq!(d.set(SettingId::Volume, -100), Err(Error::NotAllowed { id: SettingId::Volume, reason: DAC_FIXED }));
        let all = d.set(SettingId::Output, 2).unwrap();
        let ex = run(d.as_mut(), all, |data| sim.answer(data));
        assert!(ex.updates.contains(&Update::Setting { id: SettingId::Volume, value: -295 }));
    }

    /// The official controller applies a result's value only when the device has not reported the command
    /// meanwhile (`$`, `X`): the report wins.
    #[test]
    fn a_value_the_device_reported_meanwhile_wins_over_the_result() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::ThemeColor, 5).unwrap();
        // Turned at the device while the write was on its way.
        d.handle_input(0, &device_frame(CMD_THEME, 1, 0, 7));
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(warnings(&ex.updates), Vec::<&str>::new());
        assert_eq!(d.value(SettingId::ThemeColor), Some(7));
        // Without a report, the result's value is taken, even one other than sent.
        let _write = d.set(SettingId::HomeScreen, 1).unwrap();
        for frame in device_words(CMD_RESULT, &[u32::from(CMD_HOME_PAGE), 0, 0], 0) {
            d.handle_input(0, &frame);
        }
        assert_eq!(d.value(SettingId::HomeScreen), Some(0));
    }

    #[test]
    fn a_refused_write_keeps_the_device_value() {
        let mut sim = Sim { status: 2, ..Sim::new() };
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::HomeScreen, 0).unwrap();
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert!(warned(&ex.updates, "0x7113") && warned(&ex.updates, "status 2"));
        assert_eq!(d.value(SettingId::HomeScreen), Some(2));
        // A crossfeed change stops after its first frame, as the official loop does.
        let requests = d.set(SettingId::Crossfeed, 1).unwrap();
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_CROSSFEED_CONVOLUTION]);
    }

    /// The official check of input, output, input switching mode and volume (`em`): the result must hold the
    /// value sent.
    #[test]
    fn warns_when_the_result_does_not_hold_the_value_sent() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let _write = d.set(SettingId::Input, 3).unwrap();
        let updates: Vec<Update> = device_words(CMD_RESULT, &[u32::from(CMD_INPUT), 0, 2], 0)
            .iter()
            .flat_map(|frame| d.handle_input(0, frame))
            .collect();
        assert!(warned(&updates, "did not apply a change (command 0x7104)"));
        assert_eq!(d.value(SettingId::Input), Some(2));
    }

    /// The official crossfeed selector: the room or variant, then the kind (module 64501); off alone. In UAC 1.0
    /// it shows off and takes nothing.
    #[test]
    fn crossfeed_writes_the_selection_then_the_kind() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        for (value, frames) in [
            (2, vec![(0x712C, 1), (0x712B, 0)]),
            (6, vec![(0x712D, 3), (0x712B, 1)]),
            (0, vec![(0x712B, 2)]),
            (1, vec![(0x712C, 0), (0x712B, 0)]),
        ] {
            let requests = d.set(SettingId::Crossfeed, value).unwrap();
            let ex = run(d.as_mut(), requests, |data| sim.answer(data));
            assert_eq!(ex.frames(), frames);
            assert!(ex.sent.iter().all(|r| r.reply.is_some()));
            assert_eq!(d.value(SettingId::Crossfeed), Some(value));
        }
        let uac1 = d.set(SettingId::UacMode, 0).unwrap();
        run(d.as_mut(), uac1, |data| sim.answer(data));
        assert_eq!(d.value(SettingId::Crossfeed), Some(0));
        assert_eq!(d.unavailable(SettingId::Crossfeed), Some(UAC1_CROSSFEED));
        assert_eq!(
            d.set(SettingId::Crossfeed, 3),
            Err(Error::NotAllowed { id: SettingId::Crossfeed, reason: UAC1_CROSSFEED })
        );
    }

    /// Power, scenes, the USB port and the UAC mode lock every control until their result (`controlsLocked`).
    #[test]
    fn locks_the_controls_while_power_scenes_usb_and_uac_change() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::UacMode, 0).unwrap();
        assert_eq!(d.unavailable(SettingId::Mute), Some(BUSY));
        assert_eq!(d.action_unavailable(ActionId::SceneSave), Some(BUSY));
        assert!(matches!(d.set(SettingId::Mute, 1), Err(Error::NotAllowed { reason: BUSY, .. })));
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(d.unavailable(SettingId::Mute), None);
        // A plain setting does not lock.
        let _write = d.set(SettingId::Mute, 1).unwrap();
        assert_eq!(d.unavailable(SettingId::Gain), None);
    }

    #[test]
    fn says_which_changes_may_drop_the_device_off_usb() {
        let mut sim = Sim::new();
        let (d, _) = connect(&mut sim);
        let expected = Some(Reconnect { watch_ms: 10_000, timeout_ms: 60_000 });
        assert_eq!(d.reconnect_after(SettingId::Power, 0), expected);
        assert_eq!(d.reconnect_after(SettingId::Power, 1), None);
        assert_eq!(d.reconnect_after(SettingId::UacMode, 0), expected);
        assert_eq!(d.reconnect_after(SettingId::UsbSelect, 2), expected);
        assert_eq!(d.reconnect_after(SettingId::Output, 0), None);
        let recall = d.actions().iter().find(|a| a.id == ActionId::SceneRecall).unwrap();
        assert_eq!(recall.after, AfterAction::Reconnect(RECONNECT));
        assert_eq!(d.confirmation(SettingId::UacMode, 0), Some(&UAC_CONFIRM));
        // As in the official app, no question before standby or a scene recall.
        assert_eq!(d.confirmation(SettingId::Power, 0), None);
        assert_eq!(d.confirmation(SettingId::Power, 1), None);
        assert_eq!(d.action_confirmation(ActionId::SceneRecall, 0), None);
        assert_eq!(d.confirmation(SettingId::PowerTrigger, 0), Some(&TRIGGER_CONFIRM));
        assert_eq!(d.confirmation(SettingId::Mute, 1), None);
    }

    /// No choice turns off the USB port the PC uses: with one port selected the PC is on it, so the other is not
    /// offered; from Auto either port takes a question first.
    #[test]
    fn never_turns_off_the_usb_port_in_use() {
        let mut sim = Sim::new();
        sim.words[18] = 0; // USB-B
        let (mut d, _) = connect(&mut sim);
        assert!(d.choice_unavailable(SettingId::UsbSelect, 1));
        assert!(!d.choice_unavailable(SettingId::UsbSelect, 2));
        assert!(matches!(d.set(SettingId::UsbSelect, 1), Err(Error::NotAllowed { .. })));
        assert_eq!(d.confirmation(SettingId::UsbSelect, 2), Some(&USB_AUTO_CONFIRM));
        let auto = d.set(SettingId::UsbSelect, 2).unwrap();
        run(d.as_mut(), auto, |data| sim.answer(data));
        assert!(!d.choice_unavailable(SettingId::UsbSelect, 0) && !d.choice_unavailable(SettingId::UsbSelect, 1));
        assert_eq!(d.confirmation(SettingId::UsbSelect, 1), Some(&USB_PORT_CONFIRM));
        let c = d.set(SettingId::UsbSelect, 1).unwrap();
        assert_eq!(c[0].packet.data(), hex("22 33 20 01 00 71 27 00 00 00 01 00 00 66 77 00"));
        run(d.as_mut(), c, |data| sim.answer(data));
        assert!(d.choice_unavailable(SettingId::UsbSelect, 0));
    }

    /// Standby and waking as the official controller does them: the result must hold the value; waking reads the
    /// settings again (5 s), then the screen state and the PEQ configs; standby locks everything but power.
    #[test]
    fn standby_and_wake_as_the_official_app() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let standby = d.set(SettingId::Power, 0).unwrap();
        assert_eq!(standby[0].packet.data(), hex("22 33 20 01 00 71 01 00 00 00 00 00 00 66 77 00"));
        let ex = run(d.as_mut(), standby, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_POWER]);
        assert_eq!(d.value(SettingId::Power), Some(0));
        assert_eq!(d.unavailable(SettingId::Mute), Some(STANDBY));
        assert_eq!(d.unavailable(SettingId::Power), None);
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), Some(STANDBY));
        assert!(matches!(d.set(SettingId::Gain, 0), Err(Error::NotAllowed { reason: STANDBY, .. })));
        assert_eq!(d.set(SettingId::Power, 0), Ok(Vec::new()));
        let wake = d.set(SettingId::Power, 1).unwrap();
        let ex = run(d.as_mut(), wake, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_POWER, CMD_GET_SETTINGS, CMD_GET_SCREEN_STATE, cmd::UPLOAD]);
        assert_eq!(ex.sent[1].timeout_ms, 5000);
        assert_eq!(d.value(SettingId::Power), Some(1));
        assert_eq!(d.unavailable(SettingId::Mute), None);
    }

    /// Turned on at the device: the official resync (`eU`: the capability block, the settings within 5 s), then the
    /// screen state and the PEQ configs. No heartbeat goes out meanwhile; the resync goes out on the beat.
    #[test]
    fn reads_again_a_device_turned_on_at_the_device() {
        let mut sim = Sim::new();
        sim.words[0] = 0;
        let (mut d, ex) = connect(&mut sim);
        // No PEQ configs are read in standby.
        assert!(!ex.commands().contains(&cmd::UPLOAD));
        assert_eq!(d.eq(), None);
        sim.words[0] = 1;
        d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 1));
        assert_eq!(d.unavailable(SettingId::Mute), Some(BUSY));
        let beat = d.keepalive().unwrap().requests;
        assert_eq!(beat.iter().map(|r| sent(r).cmd).collect::<Vec<_>>(), [CMD_CAPABILITIES]);
        let ex = run(d.as_mut(), beat, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_CAPABILITIES, CMD_GET_SETTINGS, CMD_GET_SCREEN_STATE, cmd::UPLOAD]);
        assert!(d.eq().is_some());
        assert_eq!(d.unavailable(SettingId::Mute), None);
    }

    /// Scenes as the official app sends them: `0x7111`/`0x7112` to recall, `0x7135`/`0x7136` to save, value 0, each
    /// waiting for its result with the controls locked; a recall reads nothing again.
    #[test]
    fn recalls_and_saves_scenes_as_the_official_app() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.action_confirmation(ActionId::SceneSave, 0), Some(&SAVE_CONFIRM));
        let save = d.act(ActionId::SceneSave, 1).unwrap();
        assert_eq!(save[0].packet.data(), hex("22 33 20 01 00 71 36 00 00 00 00 00 00 66 77 00"));
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), Some(BUSY));
        run(d.as_mut(), save, |data| sim.answer(data));
        assert_eq!(d.action_unavailable(ActionId::SceneRecall), None);
        let theme = d.set(SettingId::ThemeColor, 6).unwrap();
        run(d.as_mut(), theme, |data| sim.answer(data));
        let recall = d.act(ActionId::SceneRecall, 1).unwrap();
        assert_eq!(recall[0].packet.data(), hex("22 33 20 01 00 71 12 00 00 00 00 00 00 66 77 00"));
        let ex = run(d.as_mut(), recall, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_CALL_C2]);
        assert_eq!(d.value(SettingId::ThemeColor), Some(2));
        assert!(matches!(d.act(ActionId::SceneRecall, 2), Err(Error::ActionNotAllowed { .. })));
        let c1 = d.act(ActionId::SceneRecall, 0).unwrap();
        assert_eq!(c1[0].packet.data(), hex("22 33 20 01 00 71 11 00 00 00 00 00 00 66 77 00"));
    }

    /// The official settings tab: inputs turned off in the input options cannot be chosen; every output can,
    /// whatever the output options say.
    #[test]
    fn blocks_inputs_the_official_app_blocks() {
        let mut sim = Sim::new();
        sim.words[29] = 0b011; // Line Out and Preamp offered
        let (mut d, _) = connect(&mut sim);
        // Bluetooth is turned off in the input options.
        assert!(d.choice_unavailable(SettingId::Input, 7) && !d.choice_unavailable(SettingId::Input, 6));
        assert!(
            matches!(d.set(SettingId::Input, 7), Err(Error::NotAllowed { reason, .. }) if reason.contains("options"))
        );
        assert!((0..3).all(|v| !d.choice_unavailable(SettingId::Output, v)));
        let all = d.set(SettingId::Output, 1).unwrap();
        run(d.as_mut(), all, |data| sim.answer(data));
        let all = d.set(SettingId::Output, 2).unwrap();
        assert_eq!(all[0].packet.data(), hex("22 33 20 01 00 71 05 00 00 00 02 00 00 66 77 00"));
        // Input switching set to auto on the device.
        d.handle_input(0, &device_frame(CMD_INPUT_MODE, 1, 0, 0));
        assert_eq!(d.unavailable(SettingId::Input), Some(AUTO_INPUT));
        assert!(matches!(d.set(SettingId::Input, 1), Err(Error::NotAllowed { reason: AUTO_INPUT, .. })));
        assert!(d.choice_unavailable(SettingId::EqPreset, 2) && !d.choice_unavailable(SettingId::EqPreset, 1));
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let updates = d.handle_input(0, &device_frame(CMD_INPUT, 1, 0, 3));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Input, value: 3 }]);
        let updates = d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, 40));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Balance, value: 40 }]);
        // A value the official parser rejects (balance not in 0.5 dB steps, input 9) is dropped.
        assert_eq!(d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, 42)), vec![]);
        assert_eq!(d.handle_input(0, &device_frame(CMD_INPUT, 1, 0, 9)), vec![]);
        assert_eq!(d.value(SettingId::Balance), Some(40));
        let updates = d.handle_input(0, &device_frame(CMD_SAMPLING, 1, 0, 11));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::SampleRate, value: 2_822_400 }]);
        let updates = d.handle_input(0, &device_frame(CMD_VOLUME, 1, 0, 214));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Volume, value: 80 }]);
        let updates = d.handle_input(0, &device_frame(CMD_SCREEN_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::ScreenAwake, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(CMD_PEQ_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(CMD_PEQ_INDEX, 1, 0, 0));
        assert!(
            updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 0 }) && updates.contains(&Update::Eq)
        );
        assert_eq!(d.eq().unwrap().bands[0], EqBand::peaking(1000.0, 1.41, 3.0));
        // Not a single frame, another report id, or not a frame.
        assert_eq!(d.handle_input(0, &device_frame(CMD_INPUT, 1, 1, 2)), vec![]);
        assert_eq!(d.handle_input(1, &device_frame(CMD_INPUT, 1, 0, 2)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
    }

    /// With the screen reported off, a write is followed 800 ms after its result by the screen state read.
    #[test]
    fn reads_the_screen_state_after_a_write_while_it_is_off() {
        let mut sim = Sim { screen_on: false, ..Sim::new() };
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::ScreenAwake), Some(0));
        let requests = d.set(SettingId::Mute, 1).unwrap();
        assert_eq!(requests[0].settle_ms, 800);
        sim.screen_on = true;
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_MUTE, CMD_GET_SCREEN_STATE]);
        assert_eq!(d.value(SettingId::ScreenAwake), Some(1));
        // Without the capability bit, nothing is asked.
        let mut sim = Sim::new();
        sim.capabilities[6] = 0x3F0;
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), CONNECT[..6].iter().map(|&(c, _)| c).collect::<Vec<_>>());
        assert_eq!(d.value(SettingId::ScreenAwake), None);
    }

    /// Choosing a config: `0x110E` as frame 0 of 1, then (official `eN`) the device's report of it within 2.4 s.
    #[test]
    fn selects_a_config_and_waits_for_the_device_report() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::EqPreset, 0).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 00 11 0E 00 00 00 00 00 00 66 77 00"));
        assert_eq!(requests[0].timeout_ms, 2400);
        assert!(requests[0].is_reply(0, &device_frame(CMD_PEQ_INDEX, 1, 0, 0)));
        assert!(!requests[0].is_reply(0, &device_frame(CMD_PEQ_INDEX, 1, 0, 1)));
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!((d.value(SettingId::EqPreset), d.eq().unwrap().preset), (Some(0), Some(0)));
        // The config in use already: sent, nothing waited for.
        let again = d.set(SettingId::EqPreset, 0).unwrap();
        assert!(again[0].reply.is_none());
        assert!(matches!(d.set(SettingId::EqPreset, 2), Err(Error::NotAllowed { .. })));
    }

    /// Values from the official formula (module 89988, `U`), as in docs/protocols/topping/d900.md.
    #[test]
    fn preamps_follow_the_d900_formula() {
        assert_eq!(preamp_value(12.0), Some(0x07F6_4F08));
        assert_eq!(preamp_value(6.0), Some(0x03FD_9306));
        assert_eq!(preamp_value(0.0), Some(0x0200_0000));
        assert_eq!(preamp_value(-0.1), Some(0x01FA_23A2));
        assert_eq!(preamp_value(-6.0), Some(0x0100_9B9D));
        assert_eq!(preamp_value(-12.0), Some(0x0080_9BCC));
        assert_eq!(preamp_value(12.1), None);
        assert_eq!(preamp_value(f64::NAN), None);
        for tenths in -120..=120 {
            let db = f64::from(tenths) / 10.0;
            assert_eq!(preamp_db(preamp_value(db).unwrap()), db, "{db}");
        }
        // The other models' table value for −6 dB reads as −6 dB too; 0 reads as 0 dB.
        assert_eq!(preamp_db(0x0100_9B95), -6.0);
        assert_eq!(preamp_db(0), 0.0);
        assert_eq!(preamp_db(u32::MAX), 12.0);
    }

    #[test]
    fn applies_an_eq_to_the_selected_config_as_the_official_app_saves_it() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.preamp_db = 6.5;
        eq.bands[0].gain_db = -2.5; // the low shelf read from the device
        eq.bands[1] = EqBand::peaking(21_500.0, 12.5, -3.5);
        eq.bands[2] = EqBand { freq_hz: 8000.0, q: 0.7, gain_db: 0.0, filter: FilterType::HighPass };
        eq.bands[3] = EqBand { freq_hz: 60.0, q: 0.71, gain_db: 4.0, filter: FilterType::LowShelf };
        let requests = d.set_eq(&eq).unwrap();
        // The selected config is the device's: no switch first; the L/R mask has no bit to clear.
        assert_eq!(requests.len(), 114);
        assert!(requests.iter().all(|r| r.reply.is_none()));
        let frames: Vec<Frame> = requests.iter().map(sent).collect();
        assert!(frames.iter().all(|f| (f.protocol_type, f.total, f.cur) == (hid::WRITE_NACK, 1, 0)));
        let values: Vec<(u16, u32)> = frames.iter().map(|f| (f.cmd, f.data)).collect();
        let preamp = preamp_value(6.5).unwrap();
        assert_eq!(values[..4], [(0x9C01, preamp), (0x9C02, 1), (0x9C03, preamp), (0x9C04, 1)]);
        assert_eq!(values[4..9], [(0x9101, 4), (0x9102, 105), (0x9103, (-25i32) as u32), (0x9104, 7070), (0x9105, 1)]);
        assert_eq!(
            values[9..14],
            [(0x9201, 1), (0x9202, 21_500), (0x9203, (-35i32) as u32), (0x9204, 125_000), (0x9205, 1)]
        );
        assert_eq!(values[14..19], [(0x9301, 3), (0x9302, 8000), (0x9303, 0), (0x9304, 7000), (0x9305, 1)]);
        assert_eq!(values[19..24], [(0x9401, 4), (0x9402, 60), (0x9403, 40), (0x9404, 7100), (0x9405, 1)]);
        // Every left band, then every right band; the hidden 11th band of each side as read.
        assert_eq!(
            values[54..59],
            [(0x9B01, 1), (0x9B02, 16_000), (0x9B03, (-20i32) as u32), (0x9B04, 7070), (0x9B05, 1)]
        );
        assert_eq!(values[59], (0x9106, 4));
        assert_eq!(values[109..114], [(0x9B06, 5), (0x9B07, 21_000), (0x9B08, 15), (0x9B09, 5000), (0x9B0A, 1)]);
        assert_eq!(requests[1].packet.data(), hex("22 33 20 01 00 9C 02 00 00 00 01 00 00 66 77 00"));
        assert_eq!(requests[6].packet.data(), hex("22 33 20 01 00 91 03 FF FF FF E7 00 00 66 77 00"));
        // 10 ms after each tenth frame; 20 + 30 ms after the last, and the 35 ms after the (unneeded) mask.
        let settles: Vec<(usize, u32)> =
            requests.iter().map(|r| r.settle_ms).enumerate().filter(|&(_, s)| s > 0).collect();
        let mut expected: Vec<(usize, u32)> = (0..11).map(|n| (n * 10 + 9, 10)).collect();
        expected.push((113, 85));
        assert_eq!(settles, expected);
        run(d.as_mut(), requests, |data| sim.answer(data));
        let stored = &sim.configs[1];
        let read = &Sim::new().configs[1];
        assert_eq!(stored.preamp_l, preamp);
        assert_eq!(stored.bands_l[0], band(true, 4, -25, 105, 7070));
        assert_eq!(stored.bands_r[1], band(true, 1, -35, 21_500, 125_000));
        assert_eq!(stored.bands_r[2], band(true, 3, 0, 8000, 7000));
        assert_eq!(stored.bands_r[4], RawBand::OFF);
        assert_eq!((stored.bands_l[10], stored.bands_r[10]), (read.bands_l[10], read.bands_r[10]));
        let shown = d.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db), (Some(1), 6.5));
        assert_eq!(shown.bands[1], EqBand::peaking(21_500.0, 12.5, -3.5));
        assert_eq!(shown.bands[2].filter, FilterType::HighPass);
    }

    /// The official save clears the config's bit of the L/R mask when its channels are alike, sending the mask
    /// (`01 01`) 30 ms after the bands, then 35 ms.
    #[test]
    fn clears_the_lr_mask_bit_of_a_config_it_saves() {
        let mut sim = Sim { eq_ui: 0b110, ..Sim::new() };
        let (mut d, _) = connect(&mut sim);
        let eq = d.eq().unwrap();
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests.len(), 115);
        assert_eq!(requests[113].settle_ms, 50);
        assert_eq!(requests[114].packet.data(), hex("22 33 20 01 01 11 12 00 00 00 04 00 00 66 77 00"));
        assert_eq!(requests[114].settle_ms, 35);
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(sim.eq_ui, 0b100);
        // Saved again: the bit is clear, nothing more is sent.
        assert_eq!(d.set_eq(&eq).unwrap().len(), 114);
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let eq = d.eq().unwrap();
        let mut loud = eq.clone();
        loud.preamp_db = 12.5;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        let mut wide = eq.clone();
        wide.bands[3].q = 16.0;
        assert!(matches!(d.set_eq(&wide), Err(Error::InvalidEq(_))));
        let mut high = eq.clone();
        high.bands[3].freq_hz = 22_001.0;
        assert!(matches!(d.set_eq(&high), Err(Error::InvalidEq(_))));
        let mut eleven = eq.clone();
        eleven.bands.push(EMPTY);
        assert!(matches!(d.set_eq(&eleven), Err(Error::InvalidEq(_))));
        let mut band_pass = eq;
        band_pass.bands[3].filter = FilterType::BandPass;
        assert!(matches!(d.set_eq(&band_pass), Err(Error::InvalidEq(_))));
    }

    #[test]
    fn shows_a_config_with_separate_channels_read_only() {
        let mut sim = Sim::new();
        sim.configs[1].bands_r[0].gain = 10;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert!(warned(&ex.updates, "EQ2"));
        assert!(matches!(d.set_eq(&D900_EQ.default_eq()), Err(Error::InvalidEq(_))));
        let select = d.set(SettingId::EqPreset, 0).unwrap();
        run(d.as_mut(), select, |data| sim.answer(data));
        assert!(d.eq().is_some());
    }

    /// Upload frames count only during a PEQ read of dacctl's (the official refresh session), after the L/R mask
    /// and the config in use.
    #[test]
    fn uploads_count_only_after_their_lead_frames() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        sim.configs[1].bands_l[0].gain = 50;
        sim.configs[1].bands_r[0].gain = 50;
        // Not asked for: ignored.
        for frame in sim.upload() {
            assert!(!d.handle_input(0, &frame).contains(&Update::Eq));
        }
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 4.0);
        // Re-read asks again; without the mask and the config in use first, the frames are ignored.
        let first = d.init_requests();
        let ex = run(d.as_mut(), first, |data| {
            let mut out = sim.answer(data);
            if hid::parse(data).unwrap().cmd == cmd::UPLOAD {
                out.drain(..2);
            }
            out
        });
        assert_eq!(ex.commands(), [CMD_CAPABILITIES, CMD_GET_SETTINGS, CMD_GET_SCREEN_STATE, cmd::UPLOAD]);
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 4.0);
        // A config in use beyond the configs sent: the upload is dropped.
        let first = d.init_requests();
        let ex = run(d.as_mut(), first, |data| {
            let mut out = sim.answer(data);
            if hid::parse(data).unwrap().cmd == cmd::UPLOAD {
                out[1] = device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 1, 5);
            }
            out
        });
        assert!(warned(&ex.updates, "consistently"));
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 4.0);
        // With them, the new values count.
        let first = d.init_requests();
        run(d.as_mut(), first, |data| sim.answer(data));
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 5.0);
    }

    /// A PEQ read that does not come is asked once more with data 1 (official, after 8 s), then given up.
    #[test]
    fn asks_once_more_for_peq_configs_that_do_not_come() {
        let mut sim = Sim { uploads: false, ..Sim::new() };
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        let mut beat = |d: &mut Box<dyn Driver>| {
            let requests = d.keepalive().unwrap().requests;
            run(d.as_mut(), requests, |data| sim.answer(data))
        };
        assert_eq!(beat(&mut d).commands(), [CMD_HEARTBEAT]);
        let ex = beat(&mut d);
        assert_eq!(ex.commands(), [CMD_HEARTBEAT, cmd::UPLOAD]);
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 20 01 01 11 06 00 00 00 01 00 00 66 77 00"));
        beat(&mut d);
        assert_eq!(beat(&mut d).commands(), [CMD_HEARTBEAT]);
        let updates = d.handle_input(0, &device_frame(CMD_HEARTBEAT, 1, 0, 1));
        assert!(warned(&updates, "did not send its PEQ configs"));
    }

    /// Re-read of a connected device is the official "Refresh" (`eU`: the capability block without waiting, the
    /// settings within 5 s), which dacctl follows with the screen state and the PEQ configs.
    #[test]
    fn rereads_as_the_official_refresh() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let first = d.init_requests();
        let kinds: Vec<(u16, bool)> = first.iter().map(|r| (sent(r).cmd, r.reply.is_some())).collect();
        assert_eq!(kinds, [(0x7144, false), (0x710C, true)]);
        assert_eq!(first[1].timeout_ms, 5000);
        sim.words[13] = 0;
        let ex = run(d.as_mut(), first, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_CAPABILITIES, CMD_GET_SETTINGS, CMD_GET_SCREEN_STATE, cmd::UPLOAD]);
        assert!(ex.updates.contains(&Update::Setting { id: SettingId::Gain, value: 0 }));
    }

    /// A write whose result never comes: at the next beat, the official resync (the capability block, the settings
    /// within 5 s) and the controls unlocked.
    #[test]
    fn reads_again_after_a_write_without_its_result() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let _lost = d.set(SettingId::UacMode, 0).unwrap();
        assert_eq!(d.unavailable(SettingId::Mute), Some(BUSY));
        let beat = d.keepalive().unwrap().requests;
        let ex = run(d.as_mut(), beat, |data| sim.answer(data));
        assert_eq!(ex.commands(), [CMD_HEARTBEAT, CMD_CAPABILITIES, CMD_GET_SETTINGS, CMD_GET_SCREEN_STATE]);
        assert_eq!(d.unavailable(SettingId::Mute), None);
    }

    /// The official rename (`tz`, then the read that checks it): the index (`01 01`, 50 ms), the name in 4 frames
    /// (`04 00` … `04 03`, 80 ms), then the PEQ read.
    #[test]
    fn renames_a_config_as_the_official_app() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.eq_preset_name_max(), Some(14));
        let requests = d.rename_eq_preset(1, "  Warm Bass Ü!  ").unwrap();
        let tx: Vec<String> = requests.iter().map(|r| hex_string(r.packet.data())).collect();
        assert_eq!(
            tx,
            [
                "22 33 20 01 01 11 0C 00 00 00 01 00 00 66 77 00",
                "22 33 20 04 00 11 0D 6D 72 61 57 00 00 66 77 00",
                "22 33 20 04 01 11 0D 73 61 42 20 00 00 66 77 00",
                "22 33 20 04 02 11 0D 00 21 20 73 00 00 66 77 00",
                "22 33 20 04 03 11 0D 00 00 00 00 00 00 66 77 00",
                "22 33 20 01 01 11 06 00 00 00 00 00 00 66 77 00",
            ]
        );
        assert_eq!(requests.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [50, 0, 0, 0, 80, 0]);
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(warnings(&ex.updates), Vec::<&str>::new());
        assert_eq!(sim.configs[1].name, "Warm Bass !");
        assert_eq!(d.eq_preset_name(1), Some("Warm Bass !".into()));
        // A name another config has gets "(1)"; an empty one the official fallback.
        let requests = d.rename_eq_preset(0, "warm bass !").unwrap();
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(d.eq_preset_name(0), Some("warm bass !(1)".into()));
        let requests = d.rename_eq_preset(0, "   ").unwrap();
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(d.eq_preset_name(0), Some("devconfig1".into()));
        // A device that does not keep the name is caught by the read.
        let requests = d.rename_eq_preset(0, "Kept?").unwrap();
        let ex = run(d.as_mut(), requests, |data| {
            if hid::parse(data).unwrap().cmd == cmd::RENAME_CONFIG_NAME { Vec::new() } else { sim.answer(data) }
        });
        assert!(warned(&ex.updates, "did not keep the new name of EQ1"));
    }

    #[test]
    fn makes_names_unique_as_the_official_app() {
        let names = ["devconfig1", "Bass", "Bass(1)"];
        assert_eq!(unique_name("Treble", &names, None, "devconfig"), "Treble");
        assert_eq!(unique_name("bass", &names, None, "devconfig"), "bass(2)");
        assert_eq!(unique_name("Bass(1)", &names, None, "devconfig"), "Bass(2)");
        assert_eq!(unique_name("Bass", &names, Some("bass"), "devconfig"), "Bass");
        assert_eq!(unique_name("", &names, None, "devconfig3"), "devconfig3");
        assert_eq!(unique_name("devconfig1", &names, None, "devconfig"), "devconfig1(1)");
        assert_eq!(unique_name("A very long config name", &[], None, "x"), "A very long co");
        assert_eq!(unique_name("Abcdefghijklmn", &["abcdefghijklmn"], None, "x"), "Abcdefghijk(1)");
    }

    /// The official create: a copy of the config in use named "devconfigN", its 74 words (`0x110B`, 20 ms after
    /// each tenth, 120 ms at the end), the PEQ read, and once it shows the new config, the selection (`0x110E`,
    /// `01 01`, 120 ms).
    #[test]
    fn creates_a_config_as_the_official_app() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        assert!(d.creates_eq_presets());
        assert_eq!(d.create_eq_preset_unavailable(), None);
        let requests = d.create_eq_preset().unwrap();
        assert_eq!(requests.len(), 75);
        let frames: Vec<Frame> = requests.iter().map(sent).collect();
        assert!(frames[..74].iter().enumerate().all(|(i, f)| (f.cmd, f.total, f.cur) == (0x110B, 74, i as u8)));
        assert_eq!(requests[0].packet.data(), hex("22 33 20 4A 00 11 0B 63 76 65 64 00 00 66 77 00"));
        let settles: Vec<(usize, u32)> =
            requests.iter().map(|r| r.settle_ms).enumerate().filter(|&(_, s)| s > 0).collect();
        let mut expected: Vec<(usize, u32)> = (0..7).map(|n| (n * 10 + 9, 20)).collect();
        expected.push((73, 120));
        assert_eq!(settles, expected);
        assert_eq!(frames[74].cmd, cmd::UPLOAD);
        // Here the device answers at once, so the selection follows the read; on a real line it goes out with
        // the next request after the configs have come.
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(warnings(&ex.updates), Vec::<&str>::new());
        assert_eq!(sim.configs.len(), 3);
        assert_eq!(sim.configs[2].name, "devconfig3");
        assert_eq!(sim.configs[2].bands_l[..10], sim.configs[1].bands_l[..10]);
        assert_eq!(sim.configs[2].filter_num, 10);
        assert_eq!(ex.commands()[74..], [cmd::UPLOAD, cmd::SWITCH_MCU_CONFIG]);
        assert_eq!(ex.sent[75].packet.data(), hex("22 33 20 01 01 11 0E 00 00 00 02 00 00 66 77 00"));
        assert_eq!(ex.sent[75].settle_ms, 120);
        assert_eq!(sim.words[48], 2);
        assert_eq!((d.value(SettingId::EqPreset), d.eq_preset_name(2)), (Some(2), Some("devconfig3".into())));
        // Up to 10.
        sim.configs.extend((3..10).map(|n| config(&format!("c{n}"), 0.0, RawBand::OFF)));
        let first = d.init_requests();
        run(d.as_mut(), first, |data| sim.answer(data));
        assert_eq!(d.create_eq_preset_unavailable(), Some("the D900 keeps up to 10 PEQ configs"));
    }

    /// The serial numbers never reach the log: their values and checksums are zeroed there, in either layout, and
    /// nothing else is touched. The driver still gets the frames as they came.
    #[test]
    fn hides_the_serial_number_from_the_log() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let serial = sim.answer(&hex(CONNECT_TX[0]));
        assert_eq!(serial.len(), 12);
        for frame in &serial {
            let shown = d.log_redact(0, frame).unwrap();
            assert_eq!(shown[..7], frame[..7]);
            assert_eq!(shown[7..13], [0; 6]);
            assert_eq!(shown[13..], frame[13..]);
            assert!(hid::parse(&shown).is_some_and(|f| (f.cmd, f.data) == (CMD_SERIAL, 0)));
        }
        let text: Vec<u8> = serial.iter().flat_map(|f| f[7..11].iter().rev().copied()).take(47).collect();
        assert_eq!(String::from_utf8(text).unwrap(), SERIAL);
        // As a real DX1 II sends frames, with a CRC; and with a leading report byte.
        let real = testing::real_frame(0x20, 12, 3, CMD_SERIAL, 0x4142_4344);
        assert_eq!(hex_string(&d.log_redact(0, &real).unwrap()), "22 33 20 0C 03 71 33 00 00 00 00 00 00 66 77 00");
        let mut full = vec![0x00];
        full.extend(&device_frame(0x7148, 8, 0, 0x4142_4344)[..15]);
        assert_eq!(hex_string(&d.log_redact(0, &full).unwrap()), "00 22 33 11 08 00 71 48 00 00 00 00 00 00 66 77");
        // Anything else is logged as it is.
        assert_eq!(d.log_redact(0, &device_frame(CMD_GET_SETTINGS, 51, 0, 1)), None);
        assert_eq!(d.log_redact(0, &device_frame(CMD_RESULT, 3, 0, u32::from(CMD_SERIAL))), None);
        assert_eq!(d.log_redact(1, &serial[0]), None);
        assert_eq!(d.log_redact(0, &[0; 16]), None);
        // The driver takes the serial frames as before.
        assert!(d.handle_input(0, &serial[0]).is_empty());
    }

    #[test]
    fn sends_the_end_session_command_on_close() {
        let d = D900.open();
        let close = d.close_requests();
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].packet.data(), hex("22 33 20 01 00 11 11 00 00 00 01 00 00 66 77 00"));
        assert!(close[0].reply.is_none());
    }

    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let mut d = D900.open();
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert_eq!(d.set_eq(&D900_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.eq(), None);
        assert_eq!(d.init_requests().len(), 1);
        assert_eq!(d.unavailable(SettingId::Mute), None);
    }

    #[test]
    fn groups_the_settings_as_the_official_home_screen() {
        let d = D900.open();
        let keys: Vec<&str> = d.sections().iter().map(|s| s.key).collect();
        assert_eq!(
            keys,
            [
                "volume",
                "input",
                "output",
                "scenes",
                "input_settings",
                "output_settings",
                "display_settings",
                "advanced_settings"
            ]
        );
        let named: Vec<SettingId> = d
            .sections()
            .iter()
            .flat_map(|s| s.items)
            .filter_map(|i| if let SectionItem::Setting(id) = i { Some(*id) } else { None })
            .collect();
        let all: Vec<SettingId> = D900.settings.iter().map(|s| s.id).collect();
        assert_eq!(named, all);
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut sim = Sim::new();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in D900.settings {
            let values: Vec<i32> = match spec.kind {
                SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
                SettingKind::Mask { bits, .. } => bits.iter().map(|b| b.value).collect(),
                SettingKind::Status(_) => Vec::new(),
                SettingKind::Toggle => vec![0, 1],
                SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).take(40).collect(),
            };
            for v in values {
                if let Ok(r) = d.set(spec.id, v) {
                    ex.sent.extend(run(d.as_mut(), r, |data| sim.answer(data)).sent);
                }
            }
        }
        for (id, value) in [(ActionId::SceneSave, 0), (ActionId::SceneRecall, 0), (ActionId::SceneRecall, 1)] {
            if let Ok(r) = d.act(id, value) {
                ex.sent.extend(run(d.as_mut(), r, |data| sim.answer(data)).sent);
            }
        }
        if let Ok(r) = d.create_eq_preset() {
            ex.sent.extend(r);
        }
        if let Ok(r) = d.rename_eq_preset(0, "x") {
            ex.sent.extend(r);
        }
        if let Some(eq) = d.eq() {
            ex.sent.extend(d.set_eq(&eq).unwrap());
        }
        ex.sent.extend(d.keepalive().unwrap().requests);
        ex.sent.extend(d.close_requests());
        // Firmware update, factory reset, key execution, the cloud preview, the live VU/FFT stream, the display
        // serial and binding, version reads, deleting a config, and the VU style the D900's screen has no control
        // for.
        let forbidden = [
            0x712E, 0x710B, 0x7125, 0x7126, 0x7142, 0x7137, 0x9E01, 0x7146, 0x7147, 0x7148, 0x1201, 0x1202, 0x1203,
            0x1204, 0x110A, 0x713A,
        ];
        for (cmd, _) in ex.frames() {
            assert!(!forbidden.contains(&cmd), "sent {cmd:04X}");
        }
    }
}
