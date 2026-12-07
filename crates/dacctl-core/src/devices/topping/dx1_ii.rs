//! TOPPING DX1 II.
//!
//! Spec: `docs/protocols/topping/dx1-ii.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app's `legacy-8750` profile: announce the PC session, the protocol
//! agreement, read the PEQ switch and ask for the PEQ configs, then the official basic reads (versions,
//! device state, firmware, the web feature flag `0x8107`, …). Like the official app, dacctl sends every one
//! of them without waiting for an answer and takes each value from whatever frame brings it: a real DX1 II
//! answers `0x1101` by sending all its state (286 frames over 4.6 s) and answers reads only after that,
//! in order (2026-12-07). The order of the requests is fixed when connecting ([`hid::Sequence`]); frames the
//! device sends never add to it, except that the first `0x8107` = `0xC0` of a connect queues the Next session
//! reads.
//!
//! The flag picks one of two command sets: `0xC0` is the "Next" set of current firmware, anything else the
//! older set. A real DX1 II sends `0xC0` in its connect dump. dacctl takes the older set without a flag only
//! once it is clear none is coming: the answer to the `0x8400` read, sent after the `0x8107` read and
//! answered after it, has arrived; or, for a device that answers neither, 15 heartbeats have gone by. A flag
//! that comes later still switches to Next. Some command numbers mean different things in the two sets, so
//! nothing is written before the set is known, and with the older set only the settings both sets share
//! (input, PCM filter, headphone gain) and the PEQ change. A heartbeat goes out every second
//! ([`Driver::keepalive`]); nothing is sent on disconnect.
//!
//! With the Next set dacctl does what the official Next home screen does (module 20351 of the official app):
//! power (standby), volume and mute, output selection, LO / OPT fixed 0 dB, volume link and control target,
//! PEQ output routing, input, headphone gain, PCM filter, both balances, OPT input mode, the display and
//! remote settings, the knob and remote button functions, the cycle ranges, scenes, the sample rate, the
//! microphone, the PEQ switch and slot, and writing a slot's bands. Its locks are the official ones: standby
//! takes only the power button, the device's menu, saving and resetting take nothing. Left out: factory reset
//! and firmware update (docs/protocols/topping/dx1-ii.md).
//!
//! Every write waits for what the official app waits for: the device's echo of a single value, the 12 output
//! frames after an output state write, the 7 cycle range frames, the microphone's 4 state frames. Volume and
//! mute frames go out without waiting, at most every 100 ms, as the official app sends them. A real DX1 II
//! answered each of these (2026-12-08): single values echoed twice, groups sent whole as type 0x21. Waking it
//! from standby is sent only: it answers nothing and drops off USB, and the platform reconnects
//! ([`Driver::reconnect_after`]). Next writes wait until the device has answered the last Next read, as it
//! is busy sending its state for about 9 s after a connect (`Round::settled`).

use std::cell::Cell;
use std::collections::BTreeMap;

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqEdit, EqEditing, EqSpec, FilterType, Limits, LiveEq, StereoEq};
use crate::model::{
    ActionId, ActionSpec, AfterAction, Choice, Confirm, DeviceModel, Reconnect, Section, SectionItem, SettingId,
    SettingKind, SettingSpec, Status, Unit,
};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Sequence, cmd, confirmed, echo_of, frame_of, send, send_crc};
use super::peq::{self, ConfigUpload, PeqConfig};

const LAYOUT: Layout = Layout::Shifted;

// DX1 II commands (official constant tables: module 2833, and the Next controller's in module 39406).
// The 0x71xx–0x84xx numbers are this model's own.
const CMD_SAMPLING: u16 = 0x1107;
const CMD_DEVICE_ID: u16 = 0x1203;
/// Device state (working, standby, menu …). Writing 1 or 2 is the power button (official `setStandby`).
const CMD_STATE: u16 = 0x7100;
const CMD_FILTER: u16 = 0x7300;
/// Older set: the output (0 headphone, 1 line out, 2 all). Read only, to know when high gain is off.
const CMD_OUTPUT_LEGACY: u16 = 0x7400;
const CMD_GAIN: u16 = 0x7500;
/// Scene save and recall, values 1–3 (official `sceneSave`, `sceneCall`).
const CMD_SCENE_SAVE: u16 = 0x7700;
const CMD_SCENE_RECALL: u16 = 0x7800;
/// Means different things in the two sets.
const CMD_AUTO_STANDBY: u16 = 0x7900;
/// Means different things in the two sets.
const CMD_BRIGHTNESS: u16 = 0x7A00;
const CMD_INPUT: u16 = 0x7B00;
const CMD_OPT_MODE: u16 = 0x7C00;
/// Next: auto screen-off. Older set: OPT output EQ follow.
const CMD_AUTO_SCREEN_OFF: u16 = 0x7D00;
/// 0 lets the remote control the device, 1 ignores it.
const CMD_REMOTE_DISABLE: u16 = 0x8102;
const CMD_OPT_LOCK: u16 = 0x8103;
const CMD_USB_LOCK: u16 = 0x8104;
/// The firmware versions of the UAC 2 and UAC 1 parts, in the upper and lower halves.
const CMD_UAC_VERSIONS: u16 = 0x8105;
/// Which command set the firmware speaks ([`NEXT_HOME`]).
const CMD_WEB_FEATURE_FLAG: u16 = 0x8107;
const CMD_DISPLAY_MODE: u16 = 0x8109;
/// Next: outputs, volumes and mutes, 12 frames numbered from 1.
const CMD_OUTPUT_STATE: u16 = 0x810A;
/// Next: LO / HP balance.
const CMD_ANALOG_BALANCE: u16 = 0x810B;
const CMD_OPT_BALANCE: u16 = 0x810C;
/// Next: what the knob and remote cycle through, 7 frames numbered from 1.
const CMD_CYCLE_RANGE: u16 = 0x810D;
const CMD_REMOTE_ARROW: u16 = 0x810E;
const CMD_REMOTE_MUTE: u16 = 0x810F;
/// Microphone volume (0–100), mute, and state (4 frames numbered from 1): CRC frames (official module 84917).
const CMD_MIC_VOLUME: u16 = 0x8110;
const CMD_MIC_MUTE: u16 = 0x8111;
const CMD_MIC_STATE: u16 = 0x8112;
const CMD_KNOB_SINGLE: u16 = 0x8200;
const CMD_KNOB_DOUBLE: u16 = 0x8300;
/// Read: which knob presses can be made from the app (bit 0 single, bit 1 double). A write presses the knob (1 single,
/// 2 double), as the official product picture's knob does ([`ActionId::KnobPress`]).
const CMD_KNOB_EVENT: u16 = 0x8400;
// TOPPING PEQ
/// The official editor's end of a flow of PEQ writes (`refreshRuntimePeqConfig`, official name `configSwitch`): 0, then
/// 20 ms.
const CMD_CONFIG_SWITCH: u16 = 0x9E01;

/// `0x8107` value of firmware that speaks the Next set (official "nextHome").
const NEXT_HOME: u32 = 0xC0;
/// `0x8107` values the official app reads as the older set ("legacyHome", "unsupported").
const LEGACY_FLAGS: [u32; 2] = [0x80, 0x40];
/// Protocol types the official app accepts for the `0x8107` answer.
const FLAG_TYPES: [u8; 4] = [hid::READ_NACK, hid::READ_ACK, hid::R_ACK, hid::WRITE_NACK];
/// Device states (`0x7100`, official module 39406 `s`): working, standby, display off. The others (menu,
/// saving, resets …) lock every control.
const STATE_WORKING: u32 = 1;
const STATE_STANDBY: u32 = 2;
const STATE_DISPLAY_OFF: u32 = 11;

/// The official heartbeat (`legacy-8750` profile): `0x111A` = 1 every second.
const HEARTBEAT_MS: u32 = 1000;
/// Heartbeats after the connect reads before asking for the PEQ configs again when no upload frame came: the
/// official app asks again after 1.2 s.
const CONFIGS_FALLBACK_TICKS: u32 = 1;
/// Heartbeats after the connect reads before a device that answered neither the `0x8107` nor the `0x8400`
/// read counts as one with the older set. A real DX1 II's dump and the answers after it take about 9 s
/// (2026-12-07); its dump carries the flag at about 4.3 s.
const FLAG_BACKSTOP_TICKS: u32 = 15;
/// How long the official Next controller waits for an echo or a frame group after a write (`readTimeoutMs`,
/// and its confirmation waits).
const ECHO_MS: u32 = 1800;
/// The official Next controller reads the output state again 180 ms after an output state write.
const OUTPUT_REREAD_MS: u32 = 180;
/// ... and 140 ms after a scene recall.
const SCENE_REREAD_MS: u32 = 140;
/// Volume and mute frames go out at most every 100 ms (official throttle).
const VOLUME_MS: u32 = 100;
/// The official microphone controller waits 1 s for the microphone state.
const MIC_MS: u32 = 1000;
/// Microphone state reads the official microphone controller makes before it gives up on a device that
/// sends no state.
const MIC_PROBES: u32 = 3;
/// Heartbeats without a microphone state after which its values count as stale (the official app: 2.5 s).
const MIC_STALE_BEATS: u32 = 3;
/// Why Next writes wait after a connect ([`Round::settled`]).
const SETTLING: &str = "the DX1 II is still sending its state after connecting; wait a few seconds";
/// Heartbeats after the Next reads went out before writes are taken even though their last answer has not come
/// ([`Round::settled`]). A real DX1 II answers them about 4–5 s after its flag (2026-12-07).
const SETTLE_BACKSTOP_TICKS: u32 = 12;
/// Waking a real DX1 II from standby makes it drop off USB about 40 ms later and come back a few seconds later
/// (2026-12-08). The platform waits this long for the drop, then this long for it to come back.
const WAKE_RECONNECT: Reconnect = Reconnect { watch_ms: 3_000, timeout_ms: 30_000 };

/// The official app's basic reads after the connect sequence (`requestBasicInfo` for a DX1-style device), in
/// order.
const BASIC_READS: [u16; 10] = [
    cmd::HARDWARE_VERSION,
    cmd::SOFTWARE_VERSION,
    CMD_STATE,
    CMD_UAC_VERSIONS,
    CMD_WEB_FEATURE_FLAG,
    CMD_OPT_LOCK,
    CMD_USB_LOCK,
    CMD_KNOB_EVENT,
    CMD_DEVICE_ID,
    cmd::MCU_EQ_ENABLE_STATE,
];
/// The official Next controller's reads when it starts (on `0x8107` = `0xC0`), in order.
const NEXT_READS: [u16; 9] = [
    CMD_OUTPUT_STATE,
    CMD_CYCLE_RANGE,
    CMD_STATE,
    CMD_REMOTE_ARROW,
    CMD_REMOTE_MUTE,
    CMD_KNOB_SINGLE,
    CMD_KNOB_DOUBLE,
    cmd::MCU_EQ_ENABLE_STATE,
    cmd::MCU_EQ_CURRENT_CONFIG,
];

/// Output state frames (Next, numbered from 1; official module 39406 `f`).
const OUTPUT_FRAMES: u8 = 12;
/// The state word's frame number.
const OUT_STATE_FRAME: u8 = 2;
/// The frame number of the HP volume; LO, LO + HP and OPT follow.
const OUT_VOLUME_FRAME: u8 = 3;
/// The frame number of the mute bits.
const OUT_MUTE_FRAME: u8 = 7;
/// Output mask bits of the state word (official `Q`).
const OUT_LO: u32 = 1;
const OUT_HP: u32 = 2;
const OUT_OPT: u32 = 4;
const OUT_ALL: u32 = 7;
const OUT_ANALOG: u32 = OUT_LO | OUT_HP;
/// Mute bits.
const MUTE_ANALOG: u32 = 1;
const MUTE_OPT: u32 = 2;
/// Volumes are 0–990, dB = value / 10 − 99.
const VOLUME_MAX: u32 = 990;
/// Volume indexes: the HP, LO, LO + HP and OPT volumes (frames 3–6).
const VOL_HP: usize = 0;
const VOL_LO: usize = 1;
const VOL_LO_HP: usize = 2;
const VOL_OPT: usize = 3;

/// Cycle range frames (Next, numbered from 1; official module 39406 `m`, `g`).
const CYCLE_FRAMES: u8 = 7;
/// The cycle range settings, their frame number, and the bits each may have.
const CYCLE_RANGES: [(SettingId, u8, u32); 6] = [
    (SettingId::OutputOptions, 2, 0x7F),
    (SettingId::FixedOutputOptions, 3, 0x07),
    (SettingId::PeqOutputRouteOptions, 4, 0x07),
    (SettingId::PcmFilterOptions, 5, 0xFF),
    (SettingId::PeqOptions, 6, 0x0F),
    (SettingId::SceneOptions, 7, 0x07),
];

/// Words of a config as the official app writes one to this model (`0x110B`): the 78-word layout cut to 74.
const STORED_CONFIG_WORDS: usize = 74;

/// PEQ slots (EQ1–EQ3) and the bands dacctl edits in each (the product's 10; configs keep 11 slots).
const SLOTS: usize = 3;
const BANDS: usize = 10;

// TOPPING PEQ: the official PEQ editor (`/device/peq`, chunk `1wiyw18q651v2.js`; `editor.js` lines of its prettier
// copy) and the store it calls (module 79381, `3er7i7q7qs1tw.js`). docs/protocols/topping/dx1-ii.md "PEQ 편집기".

/// The official editor's timing: while a value is dragged, one flow at a time, the next 30 ms after the last started
/// (`oG`, `oO`: `editor.js:5574–5626`); 80 ms after a change, the changes made, once no drag or flow is going (`oV`,
/// `o$`: `5673–5692`, `5534–5569`); 1.2 s after the last change, the whole config (`oX`: `5693–5734`); 150 ms after the
/// store's last value write, the PEQ state read (`scheduleEqEnableStateRefresh`, `3er7i7q7qs1tw.js:5346–5356`).
const EDITOR_LIVE: LiveEq = LiveEq { drag_ms: 30, settle_ms: 80, save_ms: 1200, refresh_ms: 150 };
/// After the official save writes a config: 30 ms, the L/R mask if it changes, 35 ms (`savePeqConfigToDevice`,
/// `3er7i7q7qs1tw.js:5571`).
const SAVE_MASK_MS: u32 = 30;
const SAVE_END_MS: u32 = 35;
/// The official end of a flow (`refreshRuntimePeqConfig`, `3er7i7q7qs1tw.js:5124–5131`): `0x9E01` = 0, then 20 ms.
const FLOW_END_MS: u32 = 20;
/// The official editor writes nothing while the device plays DSD or PCM above 192 kHz (`ok`, module 89198 `M`:
/// `0yv35rg7qlbt7.js:2362–2370` of the `topping-base/pretty` copy): these rates, and anything above 768 kHz.
const PEQ_UNSUPPORTED_RATES: [u32; 4] = [352_800, 384_000, 705_600, 768_000];
/// The official text for it (`devicePeqLocal_5257690a`).
const PEQ_RATE_UNAVAILABLE: &str = "Device PEQ is unavailable at this sample rate";
/// The official refusal of a config delete on this model (`peqLocalDeleteUnsupported`; `canDelete` is false for it).
const DELETE_UNAVAILABLE: &str = "Current device does not support deleting configs on Web";
/// After a knob press the official Next controller waits 140 ms and reads the output state (`3er7i7q7qs1tw.js:1758–1760`).
const KNOB_REREAD_MS: u32 = 140;

/// The command set the firmware speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommandSet {
    /// Current firmware (`0x8107` = `0xC0`).
    Next,
    /// Older firmware: `0x8107` = `0x80` or `0x40`, or no answer.
    Legacy,
}

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const INPUTS: &[Choice] = &[choice(0, "usb", "USB"), choice(1, "optical", "OPT")];

/// The official app's names (homeDevice_f_1 … f_8), F-1 to F-8.
const PCM_FILTERS: &[Choice] = &[
    choice(0, "f1", "F-1 Minimum Phase"),
    choice(1, "f2", "F-2 Linear Phase Fast Roll-Off (Apodizing)"),
    choice(2, "f3", "F-3 Linear Phase Fast Roll-Off"),
    choice(3, "f4", "F-4 Linear Phase Fast Roll-Off (Low Ripple)"),
    choice(4, "f5", "F-5 Linear Phase Slow Roll-Off"),
    choice(5, "f6", "F-6 Minimum Phase Fast Roll-Off"),
    choice(6, "f7", "F-7 Minimum Phase Slow Roll-Off"),
    choice(7, "f8", "F-8 Minimum Phase Slow Roll-Off (Low Dispersion)"),
];
/// The same filters as cycle range bits (bit n = F-n+1).
const PCM_FILTER_BITS: &[Choice] = &[
    choice(1, "f1", "F-1 Minimum Phase"),
    choice(1 << 1, "f2", "F-2 Linear Phase Fast Roll-Off (Apodizing)"),
    choice(1 << 2, "f3", "F-3 Linear Phase Fast Roll-Off"),
    choice(1 << 3, "f4", "F-4 Linear Phase Fast Roll-Off (Low Ripple)"),
    choice(1 << 4, "f5", "F-5 Linear Phase Slow Roll-Off"),
    choice(1 << 5, "f6", "F-6 Minimum Phase Fast Roll-Off"),
    choice(1 << 6, "f7", "F-7 Minimum Phase Slow Roll-Off"),
    choice(1 << 7, "f8", "F-8 Minimum Phase Slow Roll-Off (Low Dispersion)"),
];

const GAINS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// Next: the device menu's L-1 to L-3.
const BRIGHTNESS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];

/// Seconds (0 never), in the official app's order. The device stores the index ([`SCREEN_OFF_SECONDS`]).
const SCREEN_TIMEOUTS: &[Choice] = &[
    choice(5, "5s", "5 s"),
    choice(10, "10s", "10 s"),
    choice(30, "30s", "30 s"),
    choice(60, "60s", "60 s"),
    choice(0, "never", "Never"),
];
const SCREEN_OFF_SECONDS: [i32; 5] = [5, 10, 30, 60, 0];

const RESIDENT_DISPLAYS: &[Choice] = &[choice(0, "volume", "Volume"), choice(1, "sample_rate", "Sample Rate")];

/// Minutes (0 never), in the official app's order. The device stores other numbers ([`AUTO_STANDBY_CODES`]).
const AUTO_STANDBY: &[Choice] = &[
    choice(1, "1min", "1 min"),
    choice(5, "5min", "5 min"),
    choice(10, "10min", "10 min"),
    choice(0, "never", "Never"),
];
/// Next: minutes and the value the device stores for them (official app).
const AUTO_STANDBY_CODES: [(i32, u32); 4] = [(1, 5), (5, 0), (10, 1), (0, 4)];

/// Output masks in the official selector's order (official `tT`), named as the official app names them (`tV`).
const OUTPUTS: &[Choice] = &[
    choice(1, "lo_out", "LO"),
    choice(2, "hp_out", "HP"),
    choice(4, "opt_out", "OPT"),
    choice(3, "lo_hp", "LO + HP"),
    choice(5, "lo_opt", "LO + OPT"),
    choice(6, "hp_opt", "HP + OPT"),
    choice(7, "lo_hp_opt", "LO + HP + OPT"),
];
/// The output masks as cycle range bits: bit n is the n-th of [`OUTPUTS`] (official cycle range dialog).
const OUTPUT_BITS: &[Choice] = &[
    choice(1, "lo_out", "LO"),
    choice(1 << 1, "hp_out", "HP"),
    choice(1 << 2, "opt_out", "OPT"),
    choice(1 << 3, "lo_hp", "LO + HP"),
    choice(1 << 4, "lo_opt", "LO + OPT"),
    choice(1 << 5, "hp_opt", "HP + OPT"),
    choice(1 << 6, "lo_hp_opt", "LO + HP + OPT"),
];
/// The outputs at fixed 0 dB (official `tO`) as cycle range bits.
const FIXED_OUTPUT_BITS: &[Choice] =
    &[choice(1, "lo_out", "LO"), choice(1 << 1, "opt_out", "OPT"), choice(1 << 2, "lo_opt", "LO + OPT")];
/// Volume control target (state word bit 5).
const TARGETS: &[Choice] = &[choice(0, "analog", "Analog"), choice(1, "opt", "OPT")];

/// PEQ output routing (state word bits 6–7), the official app's names.
const PEQ_ROUTES: &[Choice] = &[
    choice(0, "analog_lo_hp", "Analog (LO / HP)"),
    choice(1, "digital_opt", "Digital (OPT)"),
    choice(2, "analog_digital", "Analog + digital"),
];
const PEQ_ROUTE_BITS: &[Choice] = &[
    choice(1, "analog_lo_hp", "Analog (LO / HP)"),
    choice(1 << 1, "digital_opt", "Digital (OPT)"),
    choice(1 << 2, "analog_digital", "Analog + digital"),
];

const PEQ_BITS: &[Choice] = &[
    choice(1, "off", "OFF"),
    choice(1 << 1, "eq1", "EQ1"),
    choice(1 << 2, "eq2", "EQ2"),
    choice(1 << 3, "eq3", "EQ3"),
];

const SCENES: &[Choice] = &[choice(0, "c1", "C1"), choice(1, "c2", "C2"), choice(2, "c3", "C3")];
const SCENE_BITS: &[Choice] = &[choice(1, "c1", "C1"), choice(1 << 1, "c2", "C2"), choice(1 << 2, "c3", "C3")];

const OPT_MODES: &[Choice] = &[choice(0, "mode_1", "Mode 1"), choice(1, "mode_2", "Mode 2")];

/// Remote left / right buttons (official module 39406 `d`).
const REMOTE_ARROWS: &[Choice] =
    &[choice(0, "input", "Switch Input"), choice(1, "prev_next_track", "Previous / Next Track")];
/// Remote mute button (official `p`). The official selector offers mute and adaptive only, and turns a reported
/// play / pause (1) into adaptive; dacctl shows 1 as unknown and never writes it.
const REMOTE_MUTES: &[Choice] = &[choice(0, "mute", "Mute"), choice(2, "adaptive", "Adaptive Media / Mute")];

/// Knob functions in the official selector's order, with the number the device stores in the upper 16 bits
/// (official module 39406 `a`; selector `eX2`).
const KNOB_FUNCTIONS: &[Choice] = &[
    choice(1, "input", "Switch Input"),
    choice(2, "brightness", "Switch Brightness"),
    choice(3, "filter", "Switch PCM Filter"),
    choice(4, "output", "Select Output"),
    choice(5, "eq", "Switch Local PEQ"),
    choice(6, "gain", "Switch Gain"),
    choice(7, "scene", "Recall Scene"),
    choice(14, "display_mode", "Switch Resident Display"),
    choice(15, "peq_route", "PEQ Output Routing"),
    choice(16, "volume_link", "Volume Link"),
    choice(17, "control_target", "Volume Control Target"),
    choice(8, "display_off", "Turn Display Off"),
    choice(9, "mute", "Mute"),
    choice(11, "play_pause", "Play / Pause"),
    choice(13, "previous_track", "Previous Track"),
    choice(12, "next_track", "Next Track"),
    choice(10, "none", "No Function"),
];

/// The PEQ slots, as the official app and the device's display name them.
const CONFIGS: &[Choice] = &[choice(0, "eq1", "EQ1"), choice(1, "eq2", "EQ2"), choice(2, "eq3", "EQ3")];

/// Volume in tenths of a dB, −99 to 0 dB. The device takes 1 dB steps up to −10 dB and 0.5 dB steps above
/// ([`volume_value`]).
const VOLUME_SPEC: SettingSpec = SettingSpec {
    id: SettingId::Volume,
    label: "Volume",
    kind: SettingKind::Range { min: -990, max: 0, step: 5 },
    unit: Unit::DB_TENTHS,
};

/// Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5dB" … "R 9.5dB").
const fn balance(id: SettingId, label: &'static str) -> SettingSpec {
    SettingSpec { id, label, kind: SettingKind::Range { min: -95, max: 95, step: 5 }, unit: Unit::DB_TENTHS }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const fn mask(id: SettingId, label: &'static str, bits: &'static [Choice]) -> SettingSpec {
    spec(id, label, SettingKind::Mask { bits, min_set: 1 })
}

/// The official app's labels (English), in the order of its Next home screen.
const DX1_II_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Power, "Power", SettingKind::Toggle),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    VOLUME_SPEC,
    spec(SettingId::SampleRate, "Sample Rate", SettingKind::Status(Status::SampleRate)),
    spec(SettingId::VolumeTarget, "Volume Control Target", SettingKind::Choice(TARGETS)),
    spec(SettingId::VolumeLink, "Volume Link", SettingKind::Toggle),
    spec(SettingId::Input, "Input", SettingKind::Choice(INPUTS)),
    spec(SettingId::Gain, "Headphone Gain", SettingKind::Choice(GAINS)),
    spec(SettingId::OptInputMode, "OPT Input Mode", SettingKind::Choice(OPT_MODES)),
    spec(SettingId::LineOutMode, "LO / OPT Fixed 0 dB", SettingKind::Toggle),
    spec(SettingId::Output, "Output Selection", SettingKind::Choice(OUTPUTS)),
    spec(SettingId::PeqOutputRoute, "PEQ Output Routing", SettingKind::Choice(PEQ_ROUTES)),
    spec(SettingId::DigitalFilter, "PCM Filter", SettingKind::Choice(PCM_FILTERS)),
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    balance(SettingId::Balance, "LO / HP Balance"),
    balance(SettingId::OptBalance, "OPT Balance"),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Choice(BRIGHTNESS)),
    spec(SettingId::ScreenTimeout, "Auto Screen-off Time", SettingKind::Choice(SCREEN_TIMEOUTS)),
    spec(SettingId::ResidentDisplay, "Resident Display", SettingKind::Choice(RESIDENT_DISPLAYS)),
    spec(SettingId::AutoStandby, "Auto Standby", SettingKind::Choice(AUTO_STANDBY)),
    spec(SettingId::RemoteControl, "Remote Control", SettingKind::Toggle),
    spec(SettingId::RemoteLrMode, "Remote Left/Right Buttons", SettingKind::Choice(REMOTE_ARROWS)),
    spec(SettingId::RemoteMuteMode, "Remote Mute Button", SettingKind::Choice(REMOTE_MUTES)),
    spec(SettingId::KnobFunction, "Knob Single-click", SettingKind::Choice(KNOB_FUNCTIONS)),
    spec(SettingId::KnobDoubleFunction, "Knob Double-click", SettingKind::Choice(KNOB_FUNCTIONS)),
    mask(SettingId::OutputOptions, "Output Selection (Normal)", OUTPUT_BITS),
    mask(SettingId::FixedOutputOptions, "Output Selection (Fixed 0 dB)", FIXED_OUTPUT_BITS),
    mask(SettingId::PeqOutputRouteOptions, "PEQ Output Routing", PEQ_ROUTE_BITS),
    mask(SettingId::PcmFilterOptions, "PCM Filter", PCM_FILTER_BITS),
    mask(SettingId::PeqOptions, "Local PEQ", PEQ_BITS),
    mask(SettingId::SceneOptions, "Recall Scene", SCENE_BITS),
    spec(SettingId::MicVolume, "Mic Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::MicMute, "Mic Mute", SettingKind::Toggle),
];

/// What dacctl changes on firmware with the older command set: what both sets write the same way.
const LEGACY_SETTINGS: [SettingId; 5] =
    [SettingId::Input, SettingId::DigitalFilter, SettingId::Gain, SettingId::EqEnabled, SettingId::EqPreset];

/// The official confirmations (`homeDx1NextFixedWarning*`, `homeDx1NextDisableFixedWarning*`).
const FIXED_ON: Confirm = Confirm {
    title: "Enable fixed 0 dB?",
    body: "Enabling this mode disables headphone output and fixes the line and OPT output volumes at 0 dB. Volume cannot be adjusted on this device. Lower the volume on downstream equipment before confirming.",
    button: "Enable",
};
const FIXED_OFF: Confirm = Confirm {
    title: "Disable fixed 0 dB?",
    body: "Disabling this mode restores the output combination, volume levels, and volume linking state from before it was enabled, which may re-enable headphone output. The current mute state remains unchanged.",
    button: "Disable",
};
/// The official scene save confirmation (`homeDx1NextSceneSaveConfirm*`); `{choice}` is the scene.
const SCENE_SAVE: Confirm = Confirm {
    title: "Save to {choice}",
    body: "The current device state will overwrite this scene. Mute state is not saved.",
    button: "Save",
};
/// ... and its body while fixed 0 dB is on (`homeDx1NextSceneFixedWarning`).
const SCENE_SAVE_FIXED: Confirm = Confirm {
    title: "Save to {choice}",
    body: "Fixed 0 dB is active. Recalling this scene will restore full-volume output immediately. Mute state is not saved.",
    button: "Save",
};

const DX1_II_ACTIONS: &[ActionSpec] = &[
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
        confirm: Some(SCENE_SAVE),
        after: AfterAction::Nothing,
    },
    // TOPPING PEQ
    ActionSpec {
        id: ActionId::KnobPress,
        label: "Press Knob",
        choices: KNOB_PRESSES,
        // Asked by `action_confirmation`, which names the function the knob is set to.
        confirm: None,
        after: AfterAction::Nothing,
    },
];

// TOPPING PEQ
/// The official product picture's knob: one click a single press, two within 400 ms a double press
/// (`2xrl8warxlfch.js:540–553`); the value is what `0x8400` takes (`3er7i7q7qs1tw.js:1759`).
const KNOB_PRESSES: &[Choice] = &[choice(1, "single", "Single press"), choice(2, "double", "Double press")];

/// The question before a knob press, by the function the knob is set to for that press (`0x8200` / `0x8300`, the
/// number of [`KNOB_FUNCTIONS`]); `{choice}` is the press. The official app asks nothing; dacctl does, as the press does
/// whatever the knob is set to.
macro_rules! knob_press {
    ($function:literal) => {
        Confirm {
            title: concat!("{choice}: ", $function),
            body: "The DX1 II will do what its knob is set to do, as if you pressed it.",
            button: "Press",
        }
    };
}
const KNOB_PRESS_CONFIRMS: [(i32, Confirm); 17] = [
    (1, knob_press!("Switch Input")),
    (2, knob_press!("Switch Brightness")),
    (3, knob_press!("Switch PCM Filter")),
    (4, knob_press!("Select Output")),
    (5, knob_press!("Switch Local PEQ")),
    (6, knob_press!("Switch Gain")),
    (7, knob_press!("Recall Scene")),
    (8, knob_press!("Turn Display Off")),
    (9, knob_press!("Mute")),
    (10, knob_press!("No Function")),
    (11, knob_press!("Play / Pause")),
    (12, knob_press!("Next Track")),
    (13, knob_press!("Previous Track")),
    (14, knob_press!("Switch Resident Display")),
    (15, knob_press!("PEQ Output Routing")),
    (16, knob_press!("Volume Link")),
    (17, knob_press!("Volume Control Target")),
];

const fn s(id: SettingId) -> SectionItem {
    SectionItem::Setting(id)
}

/// The official Next home screen's cards and tabs, in its order. The PEQ switch and slot are in the EQ panel.
const DX1_II_SECTIONS: &[Section] = &[
    Section {
        key: "volume",
        label: "Volume",
        note: "",
        items: &[
            s(SettingId::Power),
            s(SettingId::Mute),
            s(SettingId::Volume),
            s(SettingId::SampleRate),
            s(SettingId::VolumeTarget),
            s(SettingId::VolumeLink),
            s(SettingId::Input),
            s(SettingId::Gain),
            // TOPPING PEQ: the official volume card's product picture, whose knob can be pressed.
            SectionItem::Action(ActionId::KnobPress),
        ],
    },
    Section { key: "input_settings", label: "Input Settings", note: "", items: &[s(SettingId::OptInputMode)] },
    Section {
        key: "output_settings",
        label: "Output Settings",
        note: "",
        items: &[
            s(SettingId::LineOutMode),
            s(SettingId::Output),
            s(SettingId::PeqOutputRoute),
            s(SettingId::DigitalFilter),
            s(SettingId::Balance),
            s(SettingId::OptBalance),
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
            s(SettingId::KnobFunction),
            s(SettingId::KnobDoubleFunction),
        ],
    },
    Section {
        key: "cycle_range",
        label: "Cycle Range",
        note: "Keep at least one item in each cycle range. Output switching cycles only through the selections for the active mode.",
        items: &[
            s(SettingId::OutputOptions),
            s(SettingId::FixedOutputOptions),
            s(SettingId::PeqOutputRouteOptions),
            s(SettingId::PcmFilterOptions),
            s(SettingId::PeqOptions),
            s(SettingId::SceneOptions),
        ],
    },
    Section {
        key: "scenes",
        label: "Scenes",
        note: "Save up to three presets for quick switching between different listening scenarios. Each preset stores the input, output, volume, and local EQ selection. Note: Cloud EQ settings are not stored.",
        items: &[SectionItem::Action(ActionId::SceneRecall), SectionItem::Action(ActionId::SceneSave)],
    },
    Section {
        key: "microphone",
        label: "Microphone",
        note: "",
        items: &[s(SettingId::MicVolume), s(SettingId::MicMute)],
    },
];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official PEQ editor clamps them (`t1`, `t2`, `t3`, `t5`: `editor.js:3200–3246`): 20–20000 Hz,
/// ±12 dB, Q 0.1–15 (its store would write up to 20, but the editor never sends more than 15), and a preamp of
/// ±12 dB (its preamp control, `editor.js:3546–3566`), written by the official table (+12 dB is about +11.9 dB).
/// Every filter type of [`peq::FILTER_CODES`], as the official PEQ editor numbers them (`tH`: 1 peaking, 2 low pass,
/// 3 high pass, 4 low shelf, 5 high shelf), which the real one's stored configs match. The device computes its
/// own coefficients; the sample rate is for drawing only.
static DX1_II_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: peq::EDITOR_MAX_Q, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; BANDS],
    presets: &[],
    filter_types: &peq::FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2] }),
};

fn open_dx1_ii() -> Box<dyn Driver> {
    Box::new(Dx1IiDriver::new())
}

/// TOPPING DX1 II (`docs/protocols/topping/dx1-ii.md`).
pub static DX1_II: DeviceModel = DeviceModel {
    id: "topping.dx1-ii",
    vendor: "TOPPING",
    name: "DX1 II",
    verified: true,
    hid_ids: &[],
    // The official model code rule: the product string, letters and digits only, contains one of these.
    product_names: &["DX1II", "DX12"],
    name_filters: &[APP_FILTER],
    settings: DX1_II_SETTINGS,
    eq: Some(&DX1_II_EQ),
    open: open_dx1_ii,
};

/// A read as the official app sends every one to this model: without waiting for the answer.
fn read(cmd: u16) -> Request {
    send(Frame::read(cmd), LAYOUT, 0)
}

fn write(cmd: u16, data: u32, settle_ms: u32) -> Request {
    send(Frame::write(cmd, data), LAYOUT, settle_ms)
}

/// A single-value write of the Next set, as the official controller sends it (`th`): it waits up to 1.8 s for
/// the device to send the same command with the same value.
fn echoed(cmd: u16, data: u32) -> Request {
    let frame = Frame::write(cmd, data);
    confirmed(frame.packet(LAYOUT), echo_of(frame), ECHO_MS, 0)
}

/// A write whose answer is the next single frame of the same command, whatever its value (the official
/// controller's waits for the device state and the remote button functions).
fn answered(cmd: u16, data: u32) -> Request {
    confirmed(Frame::write(cmd, data).packet(LAYOUT), frame_of(cmd, 1, 1), ECHO_MS, 0)
}

/// A read whose answer the official controller waits for: a single frame of `cmd`.
fn read_answered(cmd: u16) -> Request {
    confirmed(Frame::read(cmd).packet(LAYOUT), frame_of(cmd, 1, 1), ECHO_MS, 0)
}

/// One frame of a multi-frame Next value, waiting (as the official controller does) for the device to send
/// the whole value again: its last frame.
fn group_write(cmd: u16, total: u8, cur: u8, data: u32, settle_ms: u32) -> Request {
    confirmed(Frame::write(cmd, data).at(total, cur).packet(LAYOUT), frame_of(cmd, total, total), ECHO_MS, settle_ms)
}

/// A microphone frame: the official app sends these with a CRC.
fn mic_read() -> Request {
    let request = send_crc(Frame::read(CMD_MIC_STATE), LAYOUT, 0);
    Request { reply: Some(frame_of(CMD_MIC_STATE, 4, 4)), timeout_ms: MIC_MS, ..request }
}

/// What goes out after `0x1101` (sent by [`Driver::init_requests`] with 100 ms after it): the rest of the
/// official connect sequence (`0x1120`, 100 ms, the `0x1204` read, 250 ms, the `0x1106` read), then the basic
/// reads.
fn connect_requests() -> Vec<Request> {
    let mut requests = vec![
        write(cmd::AGREEMENT_CONFIG, 1, 100),
        send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, 250),
        read(cmd::UPLOAD),
    ];
    requests.extend(BASIC_READS.map(read));
    requests
}

/// What one connect has seen and done so far.
#[derive(Debug, Default)]
struct Round {
    /// The device echoed this connect's `0x1101`. What it sends before that may still be what it queued for
    /// an earlier session (seen on a real DX1 II, 2026-12-07).
    echoed: bool,
    /// An upload frame came, so the PEQ configs are on their way.
    upload_seen: bool,
    /// The PEQ config fallback was decided.
    configs_checked: bool,
    /// The Next session reads were queued, and the tick count then.
    next_reads: bool,
    next_reads_tick: u32,
    /// The device has answered the last Next read (`0x1206`), so it is done sending what this connect asked for:
    /// its dump, the PEQ configs again, and the answers, about 9 s on a real DX1 II (2026-12-07). Until then a
    /// write's echo would come only after all that, later than the official 1.8 s, so Next writes wait for this.
    settled: bool,
}

/// The official save of a config into `slot` (`savePeqConfigToDevice`, `3er7i7q7qs1tw.js:5519–5575`): the store's
/// writer (`iH`, [`peq::config_writes`]: the slot selected first when `select`, 60 ms; the preamps; the 11 bands,
/// 10 ms after every second one and 20 ms at the end), 30 ms, the L/R mask (`0x1112`) when it changes, 35 ms.
/// Returns the requests and the new mask.
fn save_requests(slot: u8, config: &PeqConfig, mask: Option<u32>, select: bool) -> (Vec<Request>, Option<u32>) {
    let mut out = peq::config_writes(LAYOUT, select.then_some(slot), config, peq::MAX_Q);
    let next = config.mask_after_save(mask, slot);
    if let Some(last) = out.last_mut() {
        last.settle_ms += SAVE_MASK_MS;
    }
    match next {
        Some(next) => out.push(write(cmd::EQ_UI, next, SAVE_END_MS)),
        None => {
            if let Some(last) = out.last_mut() {
                last.settle_ms += SAVE_END_MS;
            }
        }
    }
    (out, next.or(mask))
}

/// A config as the 10-band two-channel EQ the official editor shows (it shows up to 10 bands, `tL`), when dacctl can
/// show it: a band count of 10 or 11, the 11th band off on both channels, filter types it knows. `mask` is the L/R
/// mask the device reported (`0x1112`). `None` otherwise.
fn shown_stereo(config: &PeqConfig, slot: u8, mask: Option<u32>) -> Option<StereoEq> {
    let tenth_free = !config.bands_l[BANDS].enabled && !config.bands_r[BANDS].enabled;
    if !matches!(config.filter_num, 10 | 11) || !tenth_free {
        return None;
    }
    config.stereo(BANDS, slot, mask.map(|m| m >> slot & 1 == 1), peq::EDITOR_MAX_Q)
}

/// The left channel of [`shown_stereo`]: the EQ [`Driver::eq`] reports (both channels when they are alike).
fn shown_eq(config: &PeqConfig, slot: u8) -> Option<Eq> {
    shown_stereo(config, slot, None).map(|s| s.left)
}

/// Whether `eq` is within the official editor's ranges (`DX1_II_EQ`) on both channels, with a switch for each band.
fn validate_stereo(eq: &StereoEq) -> Result<(), Error> {
    for (channel, on) in [(&eq.left, &eq.left_on), (&eq.right, &eq.right_on)] {
        DX1_II_EQ.validate(channel).map_err(Error::InvalidEq)?;
        if on.len() != channel.bands.len() {
            return Err(Error::InvalidEq("expected a switch for each band".into()));
        }
    }
    Ok(())
}

/// Whether one edit is within the official editor's ranges: a band of the 10, its values within `DX1_II_EQ`, a preamp
/// of ±12 dB. Errors are messages for the user.
fn validate_edit(edit: &EqEdit) -> Result<(), String> {
    let spec = &DX1_II_EQ;
    match *edit {
        EqEdit::Preamp { db, .. } => {
            if !spec.preamp_db.contains(db) {
                return Err(format!("preamp must be {} to {} dB", spec.preamp_db.min, spec.preamp_db.max));
            }
        }
        EqEdit::Band { band, change, .. } => {
            let n = band + 1;
            if band >= BANDS {
                return Err(format!("band {n}: this EQ has {BANDS} bands"));
            }
            if change.freq_hz.is_some_and(|f| !spec.freq_hz.contains(f)) {
                return Err(format!("band {n}: frequency must be {} to {} Hz", spec.freq_hz.min, spec.freq_hz.max));
            }
            if change.gain_db.is_some_and(|g| !spec.gain_db.contains(g)) {
                return Err(format!("band {n}: gain must be {} to {} dB", spec.gain_db.min, spec.gain_db.max));
            }
            if change.q.is_some_and(|q| !spec.q.contains(q)) {
                return Err(format!("band {n}: Q must be {} to {}", spec.q.min, spec.q.max));
            }
            if change.filter.is_some_and(|f: FilterType| !spec.filter_types.contains(&f)) {
                return Err(format!("band {n}: this device has no such filter"));
            }
        }
    }
    Ok(())
}

/// The longest config name the official app writes ([`peq::NAME_MAX`], 14 bytes).
const NAME_MAX: usize = peq::NAME_MAX;
/// The configs a DX1 II keeps (official limit 3; it cannot delete one).
const MAX_CONFIGS: usize = 3;

/// The official rename for this model ([`peq::rename_requests`]: `0x110C`, 50 ms, `0x110D` ×4, 80 ms). Nothing waits
/// for an answer and nothing is read back (the official store reads the configs again for the D900 only).
fn rename_requests(slot: u8, name: &str) -> Vec<Request> {
    peq::rename_requests(LAYOUT, slot, name)
}

/// Balance as the device stores it: 0 centre, 1–19 left, 20–38 right, in 0.5 dB steps (official `G`).
fn balance_code(tenths: i32) -> u32 {
    let steps = tenths / 5;
    match steps {
        0 => 0,
        s if s < 0 => s.unsigned_abs(),
        s => 19 + s as u32,
    }
}

/// The official `O`.
fn balance_tenths(code: u32) -> Option<i32> {
    match code {
        0 => Some(0),
        1..=19 => Some(-(code as i32) * 5),
        20..=38 => Some((code as i32 - 19) * 5),
        _ => None,
    }
}

/// A version as the official app reads `0x1201`/`0x1202`: the hex digits read as a decimal number, over
/// 100 (`0x0319` → "3.19"). `None` for 0 or a hex digit above 9.
fn decimal_version(data: u32) -> Option<String> {
    let text = format!("{data:x}");
    if data == 0 || text.chars().any(|c| !c.is_ascii_digit()) {
        return None;
    }
    let n: u64 = text.parse().ok()?;
    Some(format!("{}.{:02}", n / 100, n % 100))
}

/// The UAC 1 and UAC 2 versions in `0x8105` (official): "16.19" and "23.19" for `0x23191619`.
fn uac_parts(data: u32) -> (Option<String>, Option<String>) {
    let (uac2, uac1) = (data >> 16, data & 0xFFFF);
    let part = |v: u32, top: u32| if v & 0xF000 == top { decimal_version(v) } else { None };
    (part(uac1, 0x1000), part(uac2, 0x2000))
}

/// The firmware as the official app shows it, from `0x8105`: "UAC1.UAC2" (`0x23191619` → "16.19.23.19").
fn uac_version(data: u32) -> Option<String> {
    let (uac1, uac2) = uac_parts(data);
    Some(format!("{}.{}", uac1?, uac2?))
}

/// `Math.round` as the official app rounds: halves up (toward +∞), unlike [`f64::round`].
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The official volume quantization (module 34106 `_`): 1 dB steps up to −10 dB (890), 0.5 dB steps above;
/// values between 890 and 895 go down to 890.
fn quantize_volume(value: i64) -> u32 {
    let v = value.clamp(0, i64::from(VOLUME_MAX)) as f64;
    let q = if v <= 890.0 {
        10.0 * js_round(v / 10.0)
    } else if v < 895.0 {
        890.0
    } else {
        895.0 + 5.0 * js_round((v - 895.0) / 5.0)
    };
    q as u32
}

/// A volume value for a level in tenths of a dB, as the official app rounds one (module 34106 `M`): whole dB
/// up to −10 dB, half dB above.
fn volume_value(tenths: i32) -> u32 {
    let db = f64::from(tenths.clamp(-990, 0)) / 10.0;
    let rounded = if db <= -10.0 { js_round(db) } else { js_round(2.0 * db) / 2.0 };
    quantize_volume(js_round((rounded + 99.0) * 10.0) as i64)
}

/// A volume value in tenths of a dB.
fn volume_tenths(value: u32) -> i32 {
    quantize_volume(i64::from(value)) as i32 - VOLUME_MAX as i32
}

/// The snapshot the device keeps of the outputs before fixed 0 dB (frames 8–12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Snapshot {
    mask: u32,
    linked: bool,
    target_opt: bool,
    volumes: [u32; 4],
}

/// The Next output state (official module 39406 `M`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Output {
    /// Capability bits of the block (frame 1, bits 8–15).
    capabilities: u32,
    mask: u32,
    fixed: bool,
    linked: bool,
    target_opt: bool,
    /// PEQ output route: 0 analog, 1 OPT, 2 both.
    route: u32,
    /// HP, LO, LO + HP and OPT volumes.
    volumes: [u32; 4],
    analog_muted: bool,
    opt_muted: bool,
    snapshot: Option<Snapshot>,
}

/// Whether an output mask is valid (official `h`): 1–7, without the headphones at fixed 0 dB.
fn valid_mask(mask: u32, fixed: bool) -> bool {
    (1..=OUT_ALL).contains(&mask) && !(fixed && mask & OUT_HP != 0)
}

fn has_analog(mask: u32) -> bool {
    mask & OUT_ANALOG != 0
}

fn has_opt(mask: u32) -> bool {
    mask & OUT_OPT != 0
}

/// Whether the control target's output is on (official `D`).
fn target_on(mask: u32, target_opt: bool) -> bool {
    if target_opt { has_opt(mask) } else { has_analog(mask) }
}

/// The volume of the analog outputs that are on (official `ev`): HP alone, LO alone, or LO + HP.
fn analog_index(mask: u32) -> usize {
    match mask & OUT_ANALOG {
        OUT_HP => VOL_HP,
        OUT_LO => VOL_LO,
        _ => VOL_LO_HP,
    }
}

impl Output {
    /// The block as the official parser takes it, `None` for one it rejects.
    fn parse(w: &[u32]) -> Option<Output> {
        let (protocol, state, mute, snap) = (w[0], w[1], w[6], w[7]);
        let mask = state & OUT_ALL;
        let fixed = state >> 3 & 1 == 1;
        let route = state >> 6 & 3;
        let volumes_ok = w[2..6].iter().chain(&w[8..12]).all(|&v| v <= VOLUME_MAX);
        if protocol & 0xFF != 2 || !valid_mask(mask, fixed) || route > 2 || state & !0xFF != 0 || !volumes_ok {
            return None;
        }
        if mute & !3 != 0 || snap & !0xFF != 0 {
            return None;
        }
        let snapshot = Snapshot {
            mask: snap >> 1 & OUT_ALL,
            linked: snap >> 4 & 1 == 1,
            target_opt: snap >> 5 & 1 == 1,
            volumes: [w[8], w[9], w[10], w[11]],
        };
        let output = Output {
            capabilities: protocol >> 8 & 0xFF,
            mask,
            fixed,
            linked: state >> 4 & 1 == 1,
            target_opt: state >> 5 & 1 == 1,
            route,
            volumes: [w[2], w[3], w[4], w[5]],
            analog_muted: mute & MUTE_ANALOG != 0,
            opt_muted: mute & MUTE_OPT != 0,
            snapshot: (snap & 1 == 1).then_some(snapshot),
        };
        // The official consistency check: the target's output on (unless fixed), a link only with both kinds
        // of output and without fixed 0 dB, and the same for a valid snapshot.
        let linked_ok = |linked: bool, mask: u32, fixed: bool| !linked || (!fixed && has_analog(mask) && has_opt(mask));
        let snapshot_ok = output.snapshot.is_none_or(|s| {
            valid_mask(s.mask, false) && target_on(s.mask, s.target_opt) && linked_ok(s.linked, s.mask, false)
        });
        let ok = (output.fixed || target_on(mask, output.target_opt))
            && linked_ok(output.linked, mask, output.fixed)
            && snapshot_ok;
        ok.then_some(output)
    }

    /// The state word (official `S`).
    fn state_word(&self) -> u32 {
        (self.mask & OUT_ALL)
            | u32::from(self.fixed) << 3
            | u32::from(self.linked) << 4
            | u32::from(self.target_opt) << 5
            | self.route << 6
    }

    fn mute_bits(&self) -> u32 {
        u32::from(self.analog_muted) | u32::from(self.opt_muted) << 1
    }

    fn analog(&self) -> bool {
        has_analog(self.mask)
    }

    fn opt(&self) -> bool {
        has_opt(self.mask)
    }

    fn both_linked(&self) -> bool {
        self.linked && self.analog() && self.opt()
    }

    fn analog_volume(&self) -> u32 {
        self.volumes[analog_index(self.mask)]
    }

    /// The output the volume acts on (official `eh`): `None` at fixed 0 dB; with a link, the target.
    fn target(&self) -> Option<bool> {
        if self.fixed {
            return None;
        }
        if self.both_linked() {
            return Some(self.target_opt);
        }
        match (self.target_opt, self.analog(), self.opt()) {
            (false, true, _) => Some(false),
            (true, _, true) => Some(true),
            (_, true, _) => Some(false),
            (_, _, true) => Some(true),
            _ => None,
        }
    }

    /// The output whose volume the main dial shows (official `ex`): with a link, the louder one.
    fn shown(&self) -> Option<bool> {
        let target = self.target();
        if self.fixed || !self.both_linked() {
            return target;
        }
        let (analog, opt) = (self.analog_volume(), self.volumes[VOL_OPT]);
        if analog == opt { target } else { Some(analog < opt) }
    }

    /// The main volume (official `ey`): 990 at fixed 0 dB.
    fn main_volume(&self) -> u32 {
        if self.fixed {
            return VOLUME_MAX;
        }
        if self.shown() == Some(true) { self.volumes[VOL_OPT] } else { self.analog_volume() }
    }

    /// Whether the device counts as muted, as the official app shows it (official `eD`).
    fn muted(&self) -> bool {
        if self.fixed {
            (!self.analog() || self.analog_muted) && (!self.opt() || self.opt_muted)
        } else if self.both_linked() {
            self.analog_muted || self.opt_muted
        } else if self.target() == Some(true) {
            self.opt_muted
        } else {
            self.analog_muted
        }
    }

    /// The outputs after muting or unmuting the way the official mute button does (official `toggleMute`).
    fn with_mute(&self, on: bool) -> Output {
        let mut next = *self;
        if self.fixed {
            if self.analog() {
                next.analog_muted = on;
            }
            if self.opt() {
                next.opt_muted = on;
            }
        } else if self.both_linked() {
            (next.analog_muted, next.opt_muted) = (on, on);
        } else {
            match self.target() {
                Some(false) => next.analog_muted = on,
                Some(true) => next.opt_muted = on,
                None => {}
            }
        }
        next
    }

    /// The outputs after setting the main volume to `value` (official `eq`, not at fixed 0 dB): the target's
    /// volume and unmuted, or with a link both moved by the same step within 0–990. `None` when nothing
    /// changes.
    fn with_volume(&self, value: u32) -> Option<Output> {
        let target = self.target()?;
        let value = quantize_volume(i64::from(value));
        let mut next = *self;
        let analog_at = analog_index(self.mask);
        if self.both_linked() {
            let (analog, opt) = (self.analog_volume(), self.volumes[VOL_OPT]);
            let delta = i64::from(value) - i64::from(analog.max(opt));
            let lowest = -i64::from(analog.min(opt));
            let highest = i64::from(VOLUME_MAX - analog.max(opt));
            let step = delta.clamp(lowest, highest);
            if step == 0 {
                return None;
            }
            next.volumes[analog_at] = (i64::from(analog) + step) as u32;
            next.volumes[VOL_OPT] = (i64::from(opt) + step) as u32;
            (next.analog_muted, next.opt_muted) = (false, false);
            return Some(next);
        }
        let at = if target { VOL_OPT } else { analog_at };
        if self.volumes[at] == value {
            return None;
        }
        next.volumes[at] = value;
        if target {
            next.opt_muted = false;
        } else {
            next.analog_muted = false;
        }
        Some(next)
    }

    /// The volume frames a change from `self` to `next` writes (official `tI`): with a link only the analog
    /// one (the device moves the OPT volume along), else every one that changed. Frame numbers and values.
    fn volume_frames(&self, next: &Output) -> Vec<(u8, u32)> {
        let at = analog_index(next.mask);
        let frames: Vec<usize> = if next.linked {
            if self.volumes[at] != next.volumes[at] || self.volumes[VOL_OPT] != next.volumes[VOL_OPT] {
                vec![at]
            } else {
                Vec::new()
            }
        } else {
            (0..4).filter(|&i| self.volumes[i] != next.volumes[i]).collect()
        };
        frames.into_iter().map(|i| (OUT_VOLUME_FRAME + i as u8, next.volumes[i])).collect()
    }

    /// The outputs with another output mask (official `setOutputMask`), or `None` when the official app refuses
    /// it: none, or the headphones at fixed 0 dB.
    fn with_mask(&self, mask: u32) -> Option<Output> {
        if !valid_mask(mask, self.fixed) {
            return None;
        }
        let mut next = Output { mask, ..*self };
        next.linked = self.linked && has_analog(mask) && has_opt(mask);
        if !self.fixed {
            if !self.target_opt && !has_analog(mask) {
                next.target_opt = true;
            } else if self.target_opt && !has_opt(mask) {
                next.target_opt = false;
            }
        }
        Some(next)
    }
}

/// The cycle ranges (official module 39406 `I`): six masks, by frame 2–7.
fn parse_cycle(w: &[u32]) -> Option<[u32; 6]> {
    if w[0] & 0xFF != 1 {
        return None;
    }
    let mut masks = [0; 6];
    for (i, &(_, _, bits)) in CYCLE_RANGES.iter().enumerate() {
        let m = w[i + 1];
        if m < 1 || m & !bits != 0 {
            return None;
        }
        masks[i] = m;
    }
    Some(masks)
}

/// The microphone state (official module 84917 `V`), from its 4 frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mic {
    version: u32,
    capabilities: u32,
    volume: u32,
    muted: bool,
    gain_ready: bool,
    sequence: u32,
    volume_clears_mute: bool,
    opt_blocked: bool,
}

impl Mic {
    fn parse(w: &[u32]) -> Option<Mic> {
        let (head, state, sequence, saved) = (w[0], w[1], w[2], w[3]);
        let volume = state & 0xFF;
        if volume > 100 || state >> 16 & 3 > 2 || (saved > 100 && saved != 255) {
            return None;
        }
        let capabilities = head & 0xFFFF;
        Some(Mic {
            version: head >> 16,
            capabilities,
            volume,
            muted: state & 0x100 != 0,
            gain_ready: state & 0x200 != 0,
            sequence,
            volume_clears_mute: capabilities & 0x20 != 0,
            opt_blocked: capabilities & 0x40 != 0 && state & 0x1000 != 0,
        })
    }

    /// The official app controls the microphone with this state (official `$`).
    fn usable(&self) -> bool {
        self.version == 1 && self.capabilities & 0x1F == 0x1F
    }
}

/// How the official app reaches the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MicMode {
    /// Asking the device for its state (up to [`MIC_PROBES`] times).
    #[default]
    Probing,
    /// The device sent a usable state: it is polled every second.
    Device,
    /// Older firmware, whose microphone the official app controls through a helper app on the computer, not
    /// the device: dacctl leaves it alone.
    Helper,
    /// The device sent a state the official app cannot use, or none at all.
    Unavailable,
}

/// The microphone session (official module 68902): its state frames, collected in order, and how fresh they
/// are.
#[derive(Debug, Default)]
struct MicSession {
    words: Vec<u32>,
    state: Option<Mic>,
    mode: MicMode,
    /// State reads sent while probing (heartbeats that carried one).
    probes: Cell<u32>,
    /// Heartbeat echoes since the last state.
    since_state: u32,
}

impl MicSession {
    /// Takes one `0x8112` frame. Returns whether a whole state arrived.
    fn push(&mut self, frame: &Frame) -> bool {
        if frame.total != 4 {
            self.words.clear();
            return false;
        }
        if frame.cur == 1 {
            self.words.clear();
        }
        if usize::from(frame.cur) != self.words.len() + 1 {
            self.words.clear();
            return false;
        }
        self.words.push(frame.data);
        if self.words.len() < 4 {
            return false;
        }
        let words = std::mem::take(&mut self.words);
        let Some(mic) = Mic::parse(&words) else { return false };
        // Older sequence numbers are stale (official: by 32-bit difference).
        if self.state.is_some_and(|old| mic.sequence.wrapping_sub(old.sequence) >= 0x8000_0000) {
            return false;
        }
        self.state = Some(mic);
        self.since_state = 0;
        if self.mode != MicMode::Helper {
            self.mode = if mic.usable() { MicMode::Device } else { MicMode::Unavailable };
        }
        true
    }

    /// The state the official app would let a user change: usable, fresh, gain ready, not blocked by the OPT
    /// input (official `canWriteMic`).
    fn writable(&self) -> Option<Mic> {
        let mic = self.state?;
        let fresh = self.mode == MicMode::Device && self.since_state < MIC_STALE_BEATS;
        (fresh && mic.gain_ready && !mic.opt_blocked).then_some(mic)
    }

    /// Whether the next heartbeat carries a state read.
    fn polling(&self) -> bool {
        match self.mode {
            MicMode::Device => true,
            MicMode::Probing | MicMode::Unavailable => self.probes.get() < MIC_PROBES,
            MicMode::Helper => false,
        }
    }
}

/// Whether the official app controls this firmware's microphone through its helper app instead of the device
/// (module 77698 `P`): every version it can read is an older one (lines 3, 6, 16, 23 from x.16 on are newer);
/// with none, the older command set.
fn helper_microphone(software: Option<&str>, uac1: Option<&str>, uac2: Option<&str>, legacy_flag: bool) -> bool {
    let parsed: Vec<(u32, u32)> = [(software, &[2, 3, 5, 6][..]), (uac1, &[15, 16][..]), (uac2, &[22, 23][..])]
        .into_iter()
        .filter_map(|(text, lines)| {
            let (major, minor) = text?.split_once('.')?;
            let (major, minor): (u32, u32) = (major.parse().ok()?, minor.parse().ok()?);
            (lines.contains(&major) && minor < 100).then_some((major, minor))
        })
        .collect();
    if parsed.is_empty() {
        return legacy_flag;
    }
    parsed.iter().all(|&(major, minor)| ![3, 6, 16, 23].contains(&major) || minor < 16)
}

/// Driver for the DX1 II.
#[derive(Debug, Default)]
pub struct Dx1IiDriver {
    firmware: Option<String>,
    /// `0x1202` as the official app reads it ("3.19").
    software: Option<String>,
    /// `0x8105` as the official app reads it: the UAC 1 and UAC 2 versions.
    uac: (Option<String>, Option<String>),
    flag: Option<u32>,
    set: Option<CommandSet>,
    /// Set by [`Driver::init_requests`], which sends `0x1101`: a new connect starts with whatever comes next.
    init_pending: Cell<bool>,
    /// The rest of the connect, handed out one request at a time, and the heartbeat clock.
    sequence: Sequence,
    round: Round,
    /// `0x7100`.
    state: Option<u32>,
    /// Last values of the single-value commands, as the device sent them (or dacctl wrote them).
    raw: BTreeMap<u16, u32>,
    output: Option<Output>,
    outputs: hid::Words,
    /// The outputs fixed 0 dB turns on (official `fixedOutputMask`): what the device last reported at fixed
    /// 0 dB, LO + OPT before that.
    fixed_mask: u32,
    /// A volume frame dacctl wrote and its value: the device's reports of other values for it are dropped until
    /// it reports this one, the whole output state comes, or two heartbeats have gone by (the official app
    /// ignores them for 1.3 s).
    volume_guard: Option<(u8, u32, u8)>,
    cycle: Option<[u32; 6]>,
    cycles: hid::Words,
    mic: MicSession,
    eq_enabled: Option<bool>,
    current: Option<u8>,
    configs: Option<Vec<Option<PeqConfig>>>,
    upload: ConfigUpload,
    /// The config last reported as one dacctl cannot show, so that the warning comes once.
    warned_config: Option<u8>,
    /// Values last reported to the platform, to report only changes.
    reported: BTreeMap<SettingId, i32>,
    /// Updates learned outside `handle_input` (when no flag came), reported with the next input. A real
    /// DX1 II sends a report every 16 ms, all-zero ones when it has nothing else (2026-12-07).
    pending: Vec<Update>,
    // TOPPING PEQ
    /// The L/R mask (`0x1112`, official `eqUiMask`): bit n set means config n is edited with separate channels.
    eq_ui_mask: Option<u32>,
    /// The selected config has edits ([`Driver::live_eq`]) not stored yet ([`Driver::save_eq`]).
    eq_dirty: bool,
    /// The config last stored and its slot, so that a save of the same values sends nothing (the official editor
    /// compares with what it saved last, `l8`).
    eq_saved: Option<(u8, PeqConfig)>,
    /// The answer to the `0x8400` read: which knob presses can be made (bit 0 single, bit 1 double).
    knob_events: Option<u32>,
}

impl Dx1IiDriver {
    pub fn new() -> Dx1IiDriver {
        Dx1IiDriver {
            outputs: hid::Words::new(hid::Start::One, Some(OUTPUT_FRAMES)),
            cycles: hid::Words::new(hid::Start::One, Some(CYCLE_FRAMES)),
            fixed_mask: OUT_LO | OUT_OPT,
            ..Dx1IiDriver::default()
        }
    }

    /// Starts a new connect once [`Driver::init_requests`] has handed out `0x1101`: queues the rest of the
    /// connect and forgets what the last one saw. Called first by whichever of `handle_input` and
    /// `take_requests` comes next, so that the echo of `0x1101` counts for this connect.
    fn begin_round_if_pending(&mut self) {
        if self.init_pending.replace(false) {
            self.round = Round::default();
            self.sequence.restart(connect_requests());
        }
    }

    /// A heartbeat went out (or, once the set is known, a write): the official app's timed fallbacks.
    fn tick(&mut self, updates: &mut Vec<Update>) {
        let ticks = self.sequence.ticks();
        // The official app asks for the configs again 1.2 s into the connect when no upload frame has come.
        // Never while an upload is still coming in.
        if !self.round.configs_checked && ticks >= CONFIGS_FALLBACK_TICKS {
            self.round.configs_checked = true;
            if !self.round.upload_seen && !self.upload.in_progress() {
                self.sequence.extend([read(cmd::UPLOAD)]);
            }
        }
        if self.set.is_none() && ticks >= FLAG_BACKSTOP_TICKS {
            self.take_set(CommandSet::Legacy, updates);
        }
        if self.round.next_reads && ticks >= self.round.next_reads_tick + SETTLE_BACKSTOP_TICKS {
            self.round.settled = true;
        }
    }

    /// The device echoed a heartbeat: about a second went by. Ages the volume guard and the microphone state.
    fn beat(&mut self) {
        if let Some((frame, value, beats)) = self.volume_guard {
            self.volume_guard = (beats < 1).then_some((frame, value, beats + 1));
        }
        if self.mic_session_active() {
            self.mic.since_state = self.mic.since_state.saturating_add(1);
        }
    }

    /// An `0x8107` frame the official app accepts: `0xC0` starts the Next session (its reads once per
    /// connect), any other value is the older set (official app).
    fn flag(&mut self, data: u32, updates: &mut Vec<Update>) {
        self.flag = Some(data);
        let set = if data == NEXT_HOME { CommandSet::Next } else { CommandSet::Legacy };
        self.take_set(set, updates);
        if set == CommandSet::Next && !self.round.next_reads {
            self.round.next_reads = true;
            self.round.next_reads_tick = self.sequence.ticks();
            self.sequence.extend(NEXT_READS.map(read));
        }
    }

    fn take_set(&mut self, set: CommandSet, updates: &mut Vec<Update>) {
        if self.set == Some(set) {
            return;
        }
        self.set = Some(set);
        if set == CommandSet::Legacy {
            updates.push(Update::Warning(
                "This DX1 II reports the older command set (or no command set), so dacctl changes only its input, PCM filter, headphone gain and PEQ. Update the firmware to change the rest."
                    .into(),
            ));
        }
    }

    fn next(&self) -> bool {
        self.set == Some(CommandSet::Next)
    }

    /// The device's state as the official app locks controls by it: standby, busy (anything but working,
    /// standby and display off), or `None` when free.
    fn lock(&self) -> Option<u32> {
        self.state.filter(|&s| s != STATE_WORKING && s != STATE_DISPLAY_OFF)
    }

    /// Why a setting cannot change now, the official app's locks (module 77949 `M`, the Next home screen).
    fn lock_reason(&self, id: SettingId) -> Option<&'static str> {
        let Some(set) = self.set else { return Some("the DX1 II has not said yet which commands it speaks") };
        if set == CommandSet::Next && !self.round.settled {
            return Some(SETTLING);
        }
        match self.lock() {
            Some(STATE_STANDBY) if id != SettingId::Power => {
                return Some("the DX1 II is in standby; power it on first");
            }
            Some(STATE_STANDBY) | None => {}
            Some(_) => return Some("Device is busy, controls are temporarily locked"),
        }
        if set == CommandSet::Legacy && !LEGACY_SETTINGS.contains(&id) {
            return Some(
                "this DX1 II firmware uses the older command set, where dacctl changes only the input, PCM filter, headphone gain and PEQ",
            );
        }
        let output = self.output.filter(|_| set == CommandSet::Next);
        match id {
            SettingId::Gain => {
                let hp_off = match set {
                    CommandSet::Next => output.is_some_and(|o| o.mask & OUT_HP == 0),
                    CommandSet::Legacy => self.raw.get(&CMD_OUTPUT_LEGACY) == Some(&1),
                };
                hp_off.then_some("Gain cannot be changed while HP output is off")
            }
            SettingId::Volume => output
                .is_some_and(|o| o.fixed)
                .then_some("the LO and OPT outputs are fixed at 0 dB; turn fixed 0 dB off to change the volume"),
            SettingId::VolumeTarget => output
                .is_some_and(|o| o.fixed || o.linked)
                .then_some("the volume control target is fixed while volume link or fixed 0 dB is on"),
            SettingId::VolumeLink => output
                .is_some_and(|o| o.fixed || !o.analog() || !o.opt())
                .then_some("Linking requires analog and OPT outputs with fixed 0 dB off"),
            SettingId::MicVolume | SettingId::MicMute => match self.mic.mode {
                MicMode::Helper => Some("this DX1 II firmware's microphone is set through the official helper app"),
                _ if self.mic.state.is_some_and(|m| m.opt_blocked) => Some("the microphone is off on the OPT input"),
                _ if self.mic.state.is_some() && self.mic.writable().is_none() => {
                    Some("the microphone is not ready; wait for the DX1 II to report it again")
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        if self.set.is_none() {
            return Err(Error::NotReady(id));
        }
        match self.lock_reason(id) {
            Some(reason) => Err(Error::NotAllowed { id, reason }),
            None => Ok(()),
        }
    }

    fn raw(&self, cmd: u16, max: u32) -> Option<i32> {
        self.raw.get(&cmd).copied().filter(|&v| v <= max).map(|v| v as i32)
    }

    /// The sample rate as the official Next screen shows it: only while the selected input is locked (an
    /// unknown lock counts as locked), `0` otherwise and with no signal.
    fn sample_rate(&self) -> Option<i32> {
        let rate = *self.raw.get(&CMD_SAMPLING)?;
        let lock = if self.raw.get(&CMD_INPUT) == Some(&1) { CMD_OPT_LOCK } else { CMD_USB_LOCK };
        let locked = self.raw.get(&lock).is_none_or(|&l| l == 1);
        Some(if locked { i32::try_from(rate).unwrap_or(0) } else { 0 })
    }

    /// A setting's value from what the device sent, read as the current command set reads it.
    fn computed(&self, id: SettingId) -> Option<i32> {
        let next = self.next();
        let output = self.output.filter(|_| next);
        let cycle = |id: SettingId| {
            let i = CYCLE_RANGES.iter().position(|(c, _, _)| *c == id)?;
            self.cycle.filter(|_| next).map(|m| m[i] as i32)
        };
        let mic = self.mic.state.filter(|m| m.usable() && self.mic.mode == MicMode::Device);
        match id {
            SettingId::EqEnabled => self.eq_enabled.map(i32::from),
            SettingId::EqPreset => self.current.map(i32::from),
            SettingId::Input => self.raw(CMD_INPUT, 1),
            SettingId::DigitalFilter => self.raw(CMD_FILTER, 7),
            SettingId::Gain => self.raw(CMD_GAIN, 1),
            SettingId::ResidentDisplay => self.raw(CMD_DISPLAY_MODE, 1),
            SettingId::RemoteControl => self.raw(CMD_REMOTE_DISABLE, 1).map(|v| 1 - v),
            _ if !next => None,
            SettingId::Power => self.state.map(|s| i32::from(s != STATE_STANDBY)),
            SettingId::Mute => output.map(|o| i32::from(o.muted())),
            SettingId::Volume => output.map(|o| volume_tenths(o.main_volume())),
            SettingId::SampleRate => self.sample_rate(),
            SettingId::VolumeTarget => output.map(|o| i32::from(o.target_opt)),
            SettingId::VolumeLink => output.map(|o| i32::from(o.linked)),
            SettingId::LineOutMode => output.map(|o| i32::from(o.fixed)),
            SettingId::Output => output.map(|o| o.mask as i32),
            SettingId::PeqOutputRoute => output.map(|o| o.route as i32),
            SettingId::Balance => self.raw.get(&CMD_ANALOG_BALANCE).and_then(|&c| balance_tenths(c)),
            SettingId::OptBalance => self.raw.get(&CMD_OPT_BALANCE).and_then(|&c| balance_tenths(c)),
            SettingId::OptInputMode => self.raw(CMD_OPT_MODE, 1),
            SettingId::ScreenBrightness => self.raw(CMD_BRIGHTNESS, 2),
            SettingId::ScreenTimeout => self.raw(CMD_AUTO_SCREEN_OFF, 4).map(|i| SCREEN_OFF_SECONDS[i as usize]),
            SettingId::AutoStandby => {
                let code = self.raw.get(&CMD_AUTO_STANDBY)?;
                AUTO_STANDBY_CODES.iter().find(|(_, c)| c == code).map(|&(m, _)| m)
            }
            SettingId::RemoteLrMode => self.raw(CMD_REMOTE_ARROW, 1),
            SettingId::RemoteMuteMode => self.raw(CMD_REMOTE_MUTE, 2).filter(|&v| v != 1),
            SettingId::KnobFunction | SettingId::KnobDoubleFunction => {
                let cmd = if id == SettingId::KnobFunction { CMD_KNOB_SINGLE } else { CMD_KNOB_DOUBLE };
                let function = (self.raw.get(&cmd)? >> 16) as i32;
                KNOB_FUNCTIONS.iter().any(|c| c.value == function).then_some(function)
            }
            SettingId::OutputOptions
            | SettingId::FixedOutputOptions
            | SettingId::PeqOutputRouteOptions
            | SettingId::PcmFilterOptions
            | SettingId::PeqOptions
            | SettingId::SceneOptions => cycle(id),
            SettingId::MicVolume => mic.map(|m| m.volume as i32),
            SettingId::MicMute => mic.map(|m| i32::from(m.muted)),
            _ => None,
        }
    }

    /// Reports the settings whose values changed.
    fn refresh(&mut self, updates: &mut Vec<Update>) {
        for spec in DX1_II_SETTINGS {
            if let Some(value) = self.computed(spec.id)
                && self.reported.insert(spec.id, value) != Some(value)
            {
                updates.push(Update::Setting { id: spec.id, value });
            }
        }
    }

    /// `0x1202`, shown until the UAC versions (`0x8105`) give the full firmware name. It queues nothing: the
    /// device sends it by itself on connect too.
    fn version(&mut self, data: u32, updates: &mut Vec<Update>) {
        let Some(text) = decimal_version(data) else { return };
        self.software = Some(text.clone());
        if self.firmware.is_none() {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text));
        }
        self.check_helper_microphone();
    }

    fn uac_versions(&mut self, data: u32, updates: &mut Vec<Update>) {
        self.uac = uac_parts(data);
        self.check_helper_microphone();
        let Some(text) = uac_version(data) else { return };
        if self.firmware.as_deref() != Some(&text) {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text));
        }
    }

    /// Whether the official app reaches this firmware's microphone through its helper app, once a version is
    /// known.
    fn check_helper_microphone(&mut self) {
        let legacy_flag = self.flag.is_some_and(|f| LEGACY_FLAGS.contains(&f));
        let helper =
            helper_microphone(self.software.as_deref(), self.uac.0.as_deref(), self.uac.1.as_deref(), legacy_flag);
        if helper {
            self.mic.mode = MicMode::Helper;
        } else if self.mic.mode == MicMode::Helper {
            self.mic.mode = MicMode::Probing;
            self.mic.probes.set(0);
        }
    }

    /// The official microphone session runs once connected and, on Next firmware, while the device is neither
    /// in standby nor busy.
    fn mic_session_active(&self) -> bool {
        self.set.is_some() && self.mic.mode != MicMode::Helper && !(self.next() && self.lock().is_some())
    }

    fn output_frame(&mut self, frame: &Frame) {
        if frame.total != OUTPUT_FRAMES {
            return;
        }
        // Volume and mute frames also come alone, when the knob or a button changes them (official `C`).
        if frame.cur >= OUT_VOLUME_FRAME
            && frame.cur <= OUT_MUTE_FRAME
            && let Some(output) = &mut self.output
        {
            let guarded = self.volume_guard.is_some_and(|(cur, value, _)| cur == frame.cur && value != frame.data);
            if frame.cur == OUT_MUTE_FRAME {
                if frame.data & !3 == 0 {
                    output.analog_muted = frame.data & MUTE_ANALOG != 0;
                    output.opt_muted = frame.data & MUTE_OPT != 0;
                }
            } else if frame.data <= VOLUME_MAX && !guarded {
                output.volumes[usize::from(frame.cur - OUT_VOLUME_FRAME)] = frame.data;
                if self.volume_guard.is_some_and(|(cur, _, _)| cur == frame.cur) {
                    self.volume_guard = None;
                }
            }
        }
        if let Some(words) = self.outputs.push(frame)
            && let Some(output) = Output::parse(&words)
        {
            if output.fixed {
                self.fixed_mask = output.mask;
            }
            self.output = Some(output);
            self.volume_guard = None;
        }
    }

    /// The EQ updates after the configs or the selected slot changed, with a warning when the selected
    /// config is one dacctl cannot show.
    fn eq_changed(&mut self, updates: &mut Vec<Update>) {
        updates.push(Update::Eq);
        let (Some(configs), Some(current)) = (&self.configs, self.current) else { return };
        let Some(config) = configs.get(usize::from(current)) else { return };
        if config.as_ref().is_some_and(|c| shown_eq(c, current).is_some()) {
            self.warned_config = None;
            return;
        }
        if self.warned_config != Some(current) {
            self.warned_config = Some(current);
            let n = current + 1;
            updates.push(Update::Warning(match config {
                None => format!("The DX1 II's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                // TOPPING PEQ: configs with separate channels show now; these are what the official editor would change.
                Some(_) => format!(
                    "The DX1 II's PEQ config EQ{n} uses an 11th band or a filter type dacctl does not know, so dacctl only shows its number. Edit it in the official app."
                ),
            }));
        }
    }

    fn select(&mut self, slot: u32, updates: &mut Vec<Update>) {
        let Ok(slot) = u8::try_from(slot) else { return };
        if usize::from(slot) >= SLOTS {
            return;
        }
        if self.current != Some(slot) {
            self.current = Some(slot);
            // TOPPING PEQ: the official editor starts over on another config (`l8` = "", `editor.js:4985–4995`).
            self.eq_dirty = false;
            self.eq_saved = None;
            self.eq_changed(updates);
        }
    }

    // TOPPING PEQ

    /// The selected config, as the official editor shows it, and its slot.
    fn current_stereo(&self) -> Option<(u8, StereoEq)> {
        let current = self.current?;
        let config = self.configs.as_ref()?.get(usize::from(current))?.as_ref()?;
        Some((current, shown_stereo(config, current, self.eq_ui_mask)?))
    }

    /// Why the PEQ cannot be written now: the official locks, PEQ off (dacctl edits only the config in use, so that a
    /// write never turns the PEQ on behind the user's back), a sample rate the PEQ does not run at (the official
    /// editor's `ok`), or the config not read.
    fn peq_lock(&self) -> Option<&'static str> {
        if let Some(reason) = self.lock_reason(SettingId::EqPreset) {
            return Some(reason);
        }
        if self.eq_enabled != Some(true) {
            return Some("turn the PEQ on first");
        }
        let rate = self.raw.get(&CMD_SAMPLING).copied().unwrap_or(0);
        if PEQ_UNSUPPORTED_RATES.contains(&rate) || rate > 768_000 {
            return Some(PEQ_RATE_UNAVAILABLE);
        }
        None
    }

    /// The selected config for a write: its slot and config, or why not.
    fn peq_target(&self) -> Result<(u8, PeqConfig), Error> {
        self.check_writable(SettingId::EqPreset)?;
        if let Some(reason) = self.peq_lock() {
            return Err(Error::NotAllowed { id: SettingId::EqPreset, reason });
        }
        let current = self.current.ok_or(Error::EqNotReady)?;
        let config = self.configs.as_ref().and_then(|c| c.get(usize::from(current))).and_then(Option::as_ref);
        let config = config.ok_or(Error::EqNotReady)?;
        if shown_stereo(config, current, self.eq_ui_mask).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config uses an 11th band or a filter type dacctl does not know; edit it in the official app"
                    .into(),
            ));
        }
        Ok((current, config.clone()))
    }

    /// Keeps `config` as the selected one's.
    fn store_config(&mut self, slot: u8, config: PeqConfig) {
        if let Some(stored) = self.configs.as_mut().and_then(|c| c.get_mut(usize::from(slot))) {
            *stored = Some(config);
        }
    }

    /// The official save into the selected slot of `config`, which becomes the stored one.
    fn save(&mut self, slot: u8, config: PeqConfig, select: bool) -> Vec<Request> {
        let (requests, mask) = save_requests(slot, &config, self.eq_ui_mask, select);
        self.eq_ui_mask = mask;
        self.eq_saved = Some((slot, config.clone()));
        self.eq_dirty = false;
        self.store_config(slot, config);
        requests
    }

    /// `0x1204`: the official app takes bit 1 when bit 2 says it is valid, bit 0 otherwise.
    fn eq_state(&mut self, data: u32) {
        self.eq_enabled = Some(if data & 4 != 0 { data & 2 != 0 } else { data & 1 != 0 });
    }

    fn eq_requests(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let next = self.next();
        let off = self.eq_enabled != Some(true);
        let slot = match (id, value) {
            (SettingId::EqEnabled, 0) => {
                self.eq_enabled = Some(false);
                if next {
                    // Official `t_`: off, its echo, then the PEQ state.
                    return Ok(vec![echoed(cmd::SWITCH_MCU_CONFIG, u32::MAX), read_answered(cmd::MCU_EQ_ENABLE_STATE)]);
                }
                let read_back = send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, 90);
                return Ok(vec![write(cmd::SWITCH_MCU_CONFIG, u32::MAX, 90), read_back]);
            }
            (SettingId::EqEnabled, _) => self.current.ok_or(Error::NotReady(id))?,
            _ => {
                if self.configs.as_ref().is_some_and(|c| value as usize >= c.len()) {
                    return Err(Error::NotAllowed { id, reason: "the DX1 II has no PEQ config in that slot" });
                }
                value as u8
            }
        };
        // Choosing a slot turns the PEQ on, as the official selector (OFF, EQ1–EQ3) does.
        self.eq_enabled = Some(true);
        self.current = Some(slot);
        let slot = u32::from(slot);
        if next {
            // Official `t_`: the slot, its echo, the PEQ state, then the slot read back.
            let slot_back = Frame::write(cmd::MCU_EQ_CURRENT_CONFIG, slot);
            return Ok(vec![
                echoed(cmd::MCU_EQ_CURRENT_CONFIG, slot),
                read_answered(cmd::MCU_EQ_ENABLE_STATE),
                confirmed(Frame::read(cmd::MCU_EQ_CURRENT_CONFIG).packet(LAYOUT), echo_of(slot_back), ECHO_MS, 0),
            ]);
        }
        // The older set sends the selection twice when the PEQ was off.
        let mut out = Vec::new();
        if off {
            out.push(write(cmd::SWITCH_MCU_CONFIG, slot, 140));
        }
        let wait = if id == SettingId::EqEnabled { 170 } else { 240 };
        out.extend([
            write(cmd::SWITCH_MCU_CONFIG, slot, wait),
            send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, 120),
        ]);
        Ok(out)
    }

    /// The writes of an output state change (official `tA`): the state word, waiting for the device to send
    /// the 12 frames again; the mute bits after it when they change too; then the official read 180 ms later.
    fn output_requests(&mut self, next: Output) -> Vec<Request> {
        let old = self.output.replace(next);
        let mut out =
            vec![group_write(CMD_OUTPUT_STATE, OUTPUT_FRAMES, OUT_STATE_FRAME, next.state_word(), OUTPUT_REREAD_MS)];
        if old.is_some_and(|o| o.mute_bits() != next.mute_bits()) {
            out.push(group_write(CMD_OUTPUT_STATE, OUTPUT_FRAMES, OUT_MUTE_FRAME, next.mute_bits(), OUTPUT_REREAD_MS));
        }
        out.push(read(CMD_OUTPUT_STATE));
        out
    }

    /// The writes of a volume or mute change (official `tR`): the volume frames, then the mute bits when they
    /// change, without waiting, 100 ms apart from the next change.
    fn level_requests(&mut self, old: Output, next: Output) -> Vec<Request> {
        let mut frames = old.volume_frames(&next);
        if let Some(&(cur, value)) = frames.first() {
            self.volume_guard = Some((cur, value, 0));
        }
        if old.mute_bits() != next.mute_bits() {
            frames.push((OUT_MUTE_FRAME, next.mute_bits()));
        }
        self.output = Some(next);
        let count = frames.len();
        frames
            .into_iter()
            .enumerate()
            .map(|(i, (cur, data))| {
                let settle = if i + 1 == count { VOLUME_MS } else { 0 };
                send(Frame::write(CMD_OUTPUT_STATE, data).at(OUTPUT_FRAMES, cur), LAYOUT, settle)
            })
            .collect()
    }

    fn output_change(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let output = self.output.ok_or(Error::NotReady(id))?;
        let next = match id {
            SettingId::Output => output
                .with_mask(value as u32)
                .ok_or(Error::NotAllowed { id, reason: "HP is unavailable at fixed 0 dB" })?,
            SettingId::VolumeTarget => {
                if !target_on(output.mask, value == 1) {
                    return Err(Error::NotAllowed { id, reason: "that output is off" });
                }
                Output { target_opt: value == 1, ..output }
            }
            SettingId::VolumeLink => {
                let mut next = Output { linked: value == 1, ..output };
                // Linking while either output is muted mutes both (official `setVolumeLinked`).
                if value == 1 && (output.analog_muted || output.opt_muted) {
                    (next.analog_muted, next.opt_muted) = (true, true);
                }
                next
            }
            SettingId::PeqOutputRoute => Output { route: value as u32, ..output },
            SettingId::LineOutMode if value == 1 => {
                if output.fixed {
                    return Ok(Vec::new());
                }
                // Official `setFixed0Db(true)`: the outputs last used at fixed 0 dB (never the headphones), no
                // link. The device keeps the snapshot to go back to.
                let mask = if valid_mask(self.fixed_mask, true) { self.fixed_mask } else { OUT_LO | OUT_OPT };
                Output { fixed: true, mask, linked: false, ..output }
            }
            SettingId::LineOutMode => {
                if !output.fixed {
                    return Ok(Vec::new());
                }
                // Official `setFixed0Db(false)`: back to the device's snapshot, or every output.
                let snap = output.snapshot;
                let mask = snap.map_or(OUT_ALL, |s| if s.mask == 0 { OUT_ALL } else { s.mask });
                let linked = snap.is_some_and(|s| s.linked) && has_analog(mask) && has_opt(mask);
                let target_opt = snap.is_some_and(|s| s.target_opt);
                let volumes = snap.map_or(output.volumes, |s| s.volumes);
                Output { fixed: false, mask, linked, target_opt, volumes, ..output }
            }
            _ => return Err(Error::Unsupported(id)),
        };
        if next.state_word() == output.state_word() && next.mute_bits() == output.mute_bits() {
            return Ok(Vec::new());
        }
        Ok(self.output_requests(next))
    }

    fn cycle_request(&mut self, id: SettingId, value: i32) -> Result<Request, Error> {
        let i = CYCLE_RANGES.iter().position(|(c, _, _)| *c == id).ok_or(Error::Unsupported(id))?;
        let masks = self.cycle.as_mut().ok_or(Error::NotReady(id))?;
        let (_, cur, bits) = CYCLE_RANGES[i];
        let data = value as u32;
        // The official writer refuses an empty range or unknown bits (module 39406 `k`); `accepts` checked both.
        debug_assert!(data != 0 && data & !bits == 0);
        masks[i] = data;
        Ok(group_write(CMD_CYCLE_RANGE, CYCLE_FRAMES, cur, data, 0))
    }

    fn mic_requests(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let mut mic = self.mic.writable().ok_or(Error::NotReady(id))?;
        let (cmd, data) = match id {
            SettingId::MicVolume => {
                mic.volume = value as u32;
                if mic.volume_clears_mute {
                    mic.muted = false;
                }
                (CMD_MIC_VOLUME, value as u32)
            }
            _ => {
                mic.muted = value == 1;
                (CMD_MIC_MUTE, value as u32)
            }
        };
        self.mic.state = Some(mic);
        // The official controller waits up to 1 s for the state the device sends and reads it when none comes;
        // dacctl reads it right away.
        Ok(vec![send_crc(Frame::write(cmd, data), LAYOUT, 0), mic_read()])
    }

    fn setting_request(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let next = self.next();
        let mut single = |cmd: u16, data: u32| {
            self.raw.insert(cmd, data);
            vec![if next { echoed(cmd, data) } else { write(cmd, data, 0) }]
        };
        Ok(match id {
            SettingId::Input => single(CMD_INPUT, value as u32),
            SettingId::DigitalFilter => single(CMD_FILTER, value as u32),
            SettingId::Gain => single(CMD_GAIN, value as u32),
            SettingId::ScreenBrightness => single(CMD_BRIGHTNESS, value as u32),
            SettingId::ScreenTimeout => {
                let index =
                    SCREEN_OFF_SECONDS.iter().position(|&s| s == value).ok_or(Error::OutOfRange { id, value })?;
                single(CMD_AUTO_SCREEN_OFF, index as u32)
            }
            SettingId::ResidentDisplay => single(CMD_DISPLAY_MODE, value as u32),
            SettingId::AutoStandby => {
                let code =
                    AUTO_STANDBY_CODES.iter().find(|(m, _)| *m == value).ok_or(Error::OutOfRange { id, value })?.1;
                single(CMD_AUTO_STANDBY, code)
            }
            SettingId::RemoteControl => single(CMD_REMOTE_DISABLE, 1 - value as u32),
            SettingId::Balance => single(CMD_ANALOG_BALANCE, balance_code(value)),
            SettingId::OptBalance => single(CMD_OPT_BALANCE, balance_code(value)),
            SettingId::OptInputMode => single(CMD_OPT_MODE, value as u32),
            SettingId::KnobFunction => single(CMD_KNOB_SINGLE, (value as u32) << 16),
            SettingId::KnobDoubleFunction => single(CMD_KNOB_DOUBLE, (value as u32) << 16),
            SettingId::RemoteLrMode | SettingId::RemoteMuteMode => {
                let cmd = if id == SettingId::RemoteLrMode { CMD_REMOTE_ARROW } else { CMD_REMOTE_MUTE };
                self.raw.insert(cmd, value as u32);
                vec![answered(cmd, value as u32)]
            }
            SettingId::Power => {
                let waking = value == 1 && self.state == Some(STATE_STANDBY);
                let state = if value == 1 { STATE_WORKING } else { STATE_STANDBY };
                self.state = Some(state);
                // A real DX1 II drops off USB at once on waking and sends no answer (2026-12-08): send it only,
                // and let the platform reconnect (`reconnect_after`). Standby is echoed (twice) as the official
                // controller waits for.
                vec![if waking { write(CMD_STATE, state, 0) } else { answered(CMD_STATE, state) }]
            }
            SettingId::Mute => {
                let output = self.output.ok_or(Error::NotReady(id))?;
                let next = output.with_mute(value == 1);
                if next.target().is_none() && !next.fixed {
                    return Err(Error::NotAllowed { id, reason: "no output is on" });
                }
                self.level_requests(output, next)
            }
            SettingId::Volume => {
                let output = self.output.ok_or(Error::NotReady(id))?;
                match output.with_volume(volume_value(value)) {
                    Some(next) => self.level_requests(output, next),
                    None => Vec::new(),
                }
            }
            SettingId::Output
            | SettingId::VolumeTarget
            | SettingId::VolumeLink
            | SettingId::PeqOutputRoute
            | SettingId::LineOutMode => self.output_change(id, value)?,
            SettingId::OutputOptions
            | SettingId::FixedOutputOptions
            | SettingId::PeqOutputRouteOptions
            | SettingId::PcmFilterOptions
            | SettingId::PeqOptions
            | SettingId::SceneOptions => vec![self.cycle_request(id, value)?],
            SettingId::MicVolume | SettingId::MicMute => self.mic_requests(id, value)?,
            _ => return Err(Error::Unsupported(id)),
        })
    }
}

impl Driver for Dx1IiDriver {
    fn model(&self) -> &'static DeviceModel {
        &DX1_II
    }

    /// `0x1101` = 1, the first frame of the official connect sequence (`legacy-8750`). The rest follows one
    /// request at a time from [`Driver::take_requests`], each sent without waiting for an answer.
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
        // A real DX1 II fills the time between frames with all-zero reports, which are no frame.
        let Some(frame) = hid::parse(report) else { return updates };
        let single = frame.total == 1 && frame.cur <= 1;
        match frame.cmd {
            // The echo comes first in the connect dump; what comes before it may be an earlier session's.
            cmd::CONNECT_STATE if single && frame.data == 1 => self.round.echoed = true,
            cmd::HEARTBEAT if single && frame.data == 1 => self.beat(),
            cmd::SOFTWARE_VERSION if single => self.version(frame.data, &mut updates),
            CMD_UAC_VERSIONS if single => self.uac_versions(frame.data, &mut updates),
            CMD_WEB_FEATURE_FLAG => {
                // Only a single frame numbered 1 counts, as in the official app.
                if frame.total == 1 && frame.cur == 1 && FLAG_TYPES.contains(&frame.protocol_type) {
                    self.flag(frame.data, &mut updates);
                    self.check_helper_microphone();
                }
            }
            // The answer to the `0x8400` read: the official app tells it from other `0x8400` frames by a read
            // protocol type. It never comes in the connect dump, and the device answers reads in order, so the
            // answer to the `0x8107` read, sent before, would have come first.
            CMD_KNOB_EVENT if single && frame.protocol_type < hid::WRITE_NACK => {
                // TOPPING PEQ: what the official app keeps as `dx1KnobEventCapabilities` (`3er7i7q7qs1tw.js:5898–5902`).
                self.knob_events = Some(frame.data);
                if self.round.echoed && self.set.is_none() {
                    self.take_set(CommandSet::Legacy, &mut updates);
                }
            }
            // TOPPING PEQ: the L/R mask, low 16 bits (official handler `3er7i7q7qs1tw.js:3726–3733`).
            cmd::EQ_UI if single => {
                let mask = frame.data & 0xFFFF;
                if self.eq_ui_mask != Some(mask) {
                    self.eq_ui_mask = Some(mask);
                    updates.push(Update::Eq);
                }
            }
            // The older set's handler ignores 0.
            CMD_STATE if single && frame.data != 0 => self.state = Some(frame.data),
            CMD_OUTPUT_STATE => self.output_frame(&frame),
            CMD_CYCLE_RANGE => {
                if let Some(words) = self.cycles.push(&frame)
                    && let Some(masks) = parse_cycle(&words)
                {
                    self.cycle = Some(masks);
                }
            }
            // The official microphone controller takes only frames with a valid CRC.
            CMD_MIC_STATE if hid::crc_ok(report) => {
                self.mic.push(&frame);
            }
            cmd::UPLOAD => {
                self.round.upload_seen = true;
                if let Some(upload) = self.upload.push(&frame) {
                    // The header's second value is not the slot in use on this model (official app):
                    // the slot comes from `0x1206`.
                    self.configs = Some(upload.configs);
                    // TOPPING PEQ: the device's configs replace any edits.
                    self.eq_dirty = false;
                    self.eq_saved = None;
                    self.eq_changed(&mut updates);
                }
            }
            cmd::MCU_EQ_ENABLE_STATE if single => self.eq_state(frame.data),
            cmd::MCU_EQ_CURRENT_CONFIG if single => {
                // The answer to the last Next read (a read answer, unlike the dump's): the connect traffic is over.
                if self.round.next_reads && frame.protocol_type < hid::WRITE_NACK {
                    self.round.settled = true;
                }
                self.select(frame.data, &mut updates)
            }
            cmd::SWITCH_MCU_CONFIG if single => {
                if frame.data == u32::MAX {
                    self.eq_enabled = Some(false);
                } else if frame.data < SLOTS as u32 {
                    self.eq_enabled = Some(true);
                    self.select(frame.data, &mut updates);
                }
            }
            CMD_INPUT | CMD_FILTER | CMD_GAIN | CMD_OUTPUT_LEGACY | CMD_AUTO_STANDBY | CMD_BRIGHTNESS
            | CMD_AUTO_SCREEN_OFF | CMD_REMOTE_DISABLE | CMD_DISPLAY_MODE | CMD_ANALOG_BALANCE | CMD_OPT_BALANCE
            | CMD_OPT_MODE | CMD_REMOTE_ARROW | CMD_REMOTE_MUTE | CMD_KNOB_SINGLE | CMD_KNOB_DOUBLE | CMD_SAMPLING
            | CMD_OPT_LOCK | CMD_USB_LOCK
                if single =>
            {
                self.raw.insert(frame.cmd, frame.data);
            }
            _ => {}
        }
        self.refresh(&mut updates);
        updates
    }

    /// The connect, one request at a time. Calls that follow a heartbeat drive the timed fallbacks; what they
    /// learn (the older set's warning) is reported with the next input.
    fn take_requests(&mut self) -> Vec<Request> {
        self.begin_round_if_pending();
        if self.sequence.note_call() {
            let mut updates = Vec::new();
            self.tick(&mut updates);
            self.pending.extend(updates);
        }
        self.sequence.hand_out()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = DX1_II.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        if self.choice_unavailable(id, value) {
            return Err(Error::NotAllowed { id, reason: "that choice is not available now" });
        }
        let requests = match id {
            SettingId::EqEnabled | SettingId::EqPreset => self.eq_requests(id, value)?,
            _ => self.setting_request(id, value)?,
        };
        // The new value is assumed to apply; report it as known so that it is not reported again.
        for spec in DX1_II_SETTINGS {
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
        let current = self.current?;
        shown_eq(self.configs.as_ref()?.get(usize::from(current))?.as_ref()?, current)
    }

    /// Writes the selected slot the way the official app saves one (`savePeqConfigToDevice`): select it (which also
    /// turns the PEQ on), then every value with its own frame, both channels alike, then the L/R mask if it changes.
    /// The 11th band is written back as read. Refused while the PEQ is off, so that saving never turns it on behind
    /// the user's back. The EQ panel writes as the user edits instead ([`Driver::live_eq`]).
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        DX1_II_EQ.validate(eq).map_err(Error::InvalidEq)?;
        let (current, old) = self.peq_target()?;
        let mut config = old.with_eq_filters(&DX1_II_EQ.quantize(eq), true).map_err(Error::InvalidEq)?;
        config.bands_l[BANDS] = old.bands_l[BANDS];
        config.bands_r[BANDS] = old.bands_r[BANDS];
        config.filter_num = old.filter_num;
        Ok(self.save(current, config, true))
    }

    /// The heartbeat, and, while the official microphone session would be polling, a microphone state read
    /// (the official session reads it every second).
    fn eq_preset_name(&self, preset: u8) -> Option<String> {
        Some(self.configs.as_ref()?.get(usize::from(preset))?.as_ref()?.name.clone())
    }

    fn eq_preset_name_max(&self) -> Option<usize> {
        Some(NAME_MAX)
    }

    /// The official rename of its PEQ editor (`oD`, `editor.js:5206–5273`, then the store's `renamePeqConfig`,
    /// `3er7i7q7qs1tw.js:4481–4512`): the name cleaned up and made unique among the configs, the config's own name
    /// aside ([`peq::unique_name`]); an empty one becomes "Config n" (the editor's fallback, which the store then keeps:
    /// its own `devconfig{n}` fallback is for an empty name only). Then `0x110C` and `0x110D`.
    fn rename_eq_preset(&mut self, preset: u8, name: &str) -> Result<Vec<Request>, Error> {
        self.check_writable(SettingId::EqPreset)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let names: Vec<String> = configs.iter().flatten().map(|c| c.name.clone()).collect();
        let config = configs.get_mut(usize::from(preset)).and_then(Option::as_mut).ok_or(Error::EqNotReady)?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let name = peq::unique_name(name, &names, Some(&config.name), &format!("Config {}", preset + 1));
        config.name = name.clone();
        Ok(rename_requests(preset, &name))
    }

    fn creates_eq_presets(&self) -> bool {
        true
    }

    fn create_eq_preset_unavailable(&self) -> Option<&'static str> {
        if let Some(reason) = self.lock_reason(SettingId::EqPreset) {
            return Some(reason);
        }
        match &self.configs {
            None => Some("the DX1 II's PEQ configs have not arrived yet"),
            Some(c) if c.len() >= MAX_CONFIGS => {
                Some("the DX1 II keeps up to 3 PEQ configs and cannot delete one; overwrite one of them instead")
            }
            Some(_) if self.current.is_none() => Some("the DX1 II has not reported its PEQ config yet"),
            Some(_) => None,
        }
    }

    /// The official create (`createPeqConfig`): a copy of the selected config named "devconfigN" (made unique),
    /// its 74 words (`0x110B`, `total 74`, 20 ms after every tenth, 120 ms at the end), the new slot selected
    /// (`0x110E`, 120 ms, which turns the PEQ on), then its name written as a rename.
    fn create_eq_preset(&mut self) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.create_eq_preset_unavailable() {
            return Err(Error::NotAllowed { id: SettingId::EqPreset, reason });
        }
        let current = usize::from(self.current.ok_or(Error::EqNotReady)?);
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let source = configs.get(current).and_then(Option::as_ref).ok_or(Error::EqNotReady)?;
        let slot = configs.len();
        let names: Vec<&str> = configs.iter().flatten().map(|c| c.name.as_str()).collect();
        let name = peq::unique_name(&format!("devconfig{}", slot + 1), &names, None, "devconfig");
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
        let slot = slot as u8;
        out.push(write(cmd::SWITCH_MCU_CONFIG, u32::from(slot), 120));
        out.extend(rename_requests(slot, &name));
        configs.push(Some(config));
        self.current = Some(slot);
        self.eq_enabled = Some(true);
        Ok(out)
    }

    /// The microphone state read with every heartbeat comes back with a new sequence number (and so a new CRC)
    /// each time: a log compares the third state frame without them, so that an idle device stays quiet while a
    /// change of volume, mute, gain or OPT block still shows.
    fn log_key(&self, report_id: u8, report: &[u8]) -> Option<Vec<u8>> {
        let frame = hid::parse(report).filter(|_| report_id == 0 && report.get(..2) == Some(&[0x22, 0x33]))?;
        if (frame.cmd, frame.total, frame.cur) != (CMD_MIC_STATE, 4, 3) {
            return None;
        }
        let mut key = report.to_vec();
        key[7..13].fill(0);
        Some(key)
    }

    fn keepalive(&self) -> Option<Keepalive> {
        let mut requests = vec![write(cmd::HEARTBEAT, 1, 0)];
        if self.mic_session_active() && self.mic.polling() {
            if self.mic.mode != MicMode::Device {
                self.mic.probes.set(self.mic.probes.get() + 1);
            }
            requests.push(send_crc(Frame::read(CMD_MIC_STATE), LAYOUT, 0));
        }
        Some(Keepalive { interval_ms: HEARTBEAT_MS, requests })
    }

    fn actions(&self) -> &'static [ActionSpec] {
        DX1_II_ACTIONS
    }

    /// Scenes (official `sceneCall`, `sceneSave`): the scene number 1–3 and its echo; after a recall, the output
    /// state read 140 ms later.
    fn act(&mut self, id: ActionId, value: i32) -> Result<Vec<Request>, Error> {
        if let Some(reason) = self.action_unavailable(id) {
            return Err(Error::ActionNotAllowed { id, reason });
        }
        // TOPPING PEQ: the knob press of the official product picture (Next controller `triggerKnobAction`,
        // `3er7i7q7qs1tw.js:1376–1377`, `1758–1760`): `0x8400` = 1 single or 2 double, sent without waiting, 140 ms,
        // then the output state read and its 12 frames. Only a press the device said it takes (the `0x8400` read, as
        // the older home's `triggerDx1KnobEvent` checks, `5954–5957`) and whose function is known, so that the question
        // before it can name what it does.
        if id == ActionId::KnobPress {
            let bit = match value {
                1 => 1,
                2 => 2,
                _ => return Err(Error::ActionNotAllowed { id, reason: "the knob is pressed once or twice" }),
            };
            if self.knob_events.unwrap_or(0) & bit == 0 {
                return Err(Error::ActionNotAllowed {
                    id,
                    reason: "this DX1 II does not take that knob press from an app",
                });
            }
            if self.action_confirmation(id, value).is_none() {
                return Err(Error::ActionNotAllowed { id, reason: "the DX1 II has not said yet what its knob does" });
            }
            return Ok(vec![
                write(CMD_KNOB_EVENT, value as u32, KNOB_REREAD_MS),
                confirmed(Frame::read(CMD_OUTPUT_STATE).packet(LAYOUT), frame_of(CMD_OUTPUT_STATE, 12, 12), ECHO_MS, 0),
            ]);
        }
        if !(0..3).contains(&value) {
            return Err(Error::ActionNotAllowed { id, reason: "the DX1 II has scenes C1–C3 only" });
        }
        let scene = value as u32 + 1;
        Ok(match id {
            ActionId::KnobPress => unreachable!("handled above"),
            ActionId::SceneRecall => {
                let recall = Frame::write(CMD_SCENE_RECALL, scene);
                vec![
                    confirmed(recall.packet(LAYOUT), echo_of(recall), ECHO_MS, SCENE_REREAD_MS),
                    confirmed(
                        Frame::read(CMD_OUTPUT_STATE).packet(LAYOUT),
                        frame_of(CMD_OUTPUT_STATE, 12, 12),
                        ECHO_MS,
                        0,
                    ),
                ]
            }
            ActionId::SceneSave => vec![echoed(CMD_SCENE_SAVE, scene)],
        })
    }

    fn sections(&self) -> &'static [Section] {
        DX1_II_SECTIONS
    }

    /// Waking from standby makes a real DX1 II drop off USB and come back (2026-12-08).
    fn reconnect_after(&self, id: SettingId, value: i32) -> Option<Reconnect> {
        (id == SettingId::Power && value == 1 && self.state == Some(STATE_STANDBY)).then_some(WAKE_RECONNECT)
    }

    /// The official warnings before fixed 0 dB goes on or off.
    fn confirmation(&self, id: SettingId, value: i32) -> Option<&'static Confirm> {
        match (id, value) {
            (SettingId::LineOutMode, 1) => Some(&FIXED_ON),
            (SettingId::LineOutMode, _) => Some(&FIXED_OFF),
            _ => None,
        }
    }

    fn action_confirmation(&self, id: ActionId, value: i32) -> Option<&'static Confirm> {
        match id {
            ActionId::SceneSave if self.output.is_some_and(|o| o.fixed) => Some(&SCENE_SAVE_FIXED),
            ActionId::SceneSave => Some(&SCENE_SAVE),
            ActionId::SceneRecall => None,
            // TOPPING PEQ: names the function the knob is set to for that press (`0x8200` / `0x8300`, upper 16 bits).
            ActionId::KnobPress => {
                let cmd = match value {
                    1 => CMD_KNOB_SINGLE,
                    2 => CMD_KNOB_DOUBLE,
                    _ => return None,
                };
                let function = (self.raw.get(&cmd)? >> 16) as i32;
                KNOB_PRESS_CONFIRMS.iter().find(|(f, _)| *f == function).map(|(_, c)| c)
            }
        }
    }

    fn unavailable(&self, id: SettingId) -> Option<&'static str> {
        self.lock_reason(id)
    }

    /// The official selectors' disabled choices: the outputs with HP at fixed 0 dB, a volume target whose
    /// output is off.
    fn choice_unavailable(&self, id: SettingId, value: i32) -> bool {
        let Some(output) = self.output.filter(|_| self.next()) else { return false };
        match id {
            SettingId::Output => output.fixed && value as u32 & OUT_HP != 0,
            SettingId::VolumeTarget => !target_on(output.mask, value == 1),
            _ => false,
        }
    }

    fn action_unavailable(&self, id: ActionId) -> Option<&'static str> {
        match self.set {
            None => return Some("the DX1 II has not said yet which commands it speaks"),
            Some(CommandSet::Legacy) if id == ActionId::KnobPress => {
                return Some("this DX1 II firmware uses the older command set, where dacctl does not press the knob");
            }
            Some(CommandSet::Legacy) => {
                return Some("this DX1 II firmware uses the older command set, which has no scenes in dacctl");
            }
            Some(CommandSet::Next) if !self.round.settled => return Some(SETTLING),
            Some(CommandSet::Next) => {}
        }
        match self.lock() {
            Some(STATE_STANDBY) => return Some("the DX1 II is in standby; power it on first"),
            Some(_) => return Some("Device is busy, controls are temporarily locked"),
            None => {}
        }
        // TOPPING PEQ: a knob press needs the device's answer to the `0x8400` read and the functions it is set to.
        if id == ActionId::KnobPress {
            if self.knob_events.unwrap_or(0) & 3 == 0 {
                return Some("this DX1 II does not take knob presses from an app");
            }
            if !self.raw.contains_key(&CMD_KNOB_SINGLE) && !self.raw.contains_key(&CMD_KNOB_DOUBLE) {
                return Some("the DX1 II has not said yet what its knob does");
            }
        }
        None
    }

    /// The official −/+ steps of the volume (module 77949 `stepMainVolume`): 1 dB up to −10 dB (and from −10 dB
    /// down), 0.5 dB above.
    fn step(&self, id: SettingId, value: i32, up: bool) -> Option<i32> {
        if id != SettingId::Volume {
            return None;
        }
        let db = f64::from(volume_tenths(volume_value(value))) / 10.0;
        let step = if db < -10.0 || (db == -10.0 && !up) { 1.0 } else { 0.5 };
        let next = if up { db + step } else { db - step };
        Some(volume_tenths(volume_value((next * 10.0).round() as i32)))
    }

    // TOPPING PEQ: the official PEQ editor (docs/protocols/topping/dx1-ii.md "PEQ 편집기").

    /// Both channels apart (the L/R mask `0x1112`), band switches, writes as the user edits with the official
    /// editor's timing, and its clipping warning (`devicePeqClippingWarningMessage`, `editor.js:6371`). Choosing EQ1–EQ3
    /// while the PEQ is off turns it on, as the official Local PEQ selector (OFF, EQ1–EQ3: `t_`, `0x1206` = slot) does.
    fn eq_editing(&self) -> EqEditing {
        EqEditing {
            channels: true,
            band_switches: true,
            live: Some(EDITOR_LIVE),
            clipping_warning: true,
            preset_turns_on: true,
        }
    }

    fn eq_unavailable(&self) -> Option<&'static str> {
        self.peq_lock()
    }

    fn stereo_eq(&self) -> Option<StereoEq> {
        self.current_stereo().map(|(_, eq)| eq)
    }

    /// The official editor's writes for edits of the selected config (`oB` with the store's `setDevicePeq*`): each
    /// value with its band's switch, left then right for the channels the edit covers (L+R both), as
    /// [`peq::live_frames`]; a preamp with the channel's on flag 1. A flow of band edits ends as the official one does
    /// (`refreshRuntimePeqConfig`): `0x9E01` = 0, 20 ms. Nothing waits for an answer. The switches sent are the
    /// config's after all the edits, as the official store already holds them when it sends.
    fn live_eq(&mut self, edits: &[EqEdit]) -> Result<Vec<Request>, Error> {
        let (slot, old) = self.peq_target()?;
        for edit in edits {
            validate_edit(edit).map_err(Error::InvalidEq)?;
        }
        let mut eq = shown_stereo(&old, slot, self.eq_ui_mask).ok_or(Error::EqNotReady)?;
        for edit in edits {
            eq.apply(edit).map_err(Error::InvalidEq)?;
        }
        let config = old.with_stereo(&eq).map_err(Error::InvalidEq)?;
        let mut out: Vec<Request> = edits
            .iter()
            .flat_map(|edit| peq::live_frames(&config, edit, true))
            .map(|(cmd, data)| write(cmd, data, 0))
            .collect();
        if edits.iter().any(|e| matches!(e, EqEdit::Band { .. })) {
            out.push(write(CMD_CONFIG_SWITCH, 0, FLOW_END_MS));
        }
        if !edits.is_empty() {
            self.eq_dirty = true;
        }
        self.store_config(slot, config);
        Ok(out)
    }

    /// The official store's read of the PEQ state 150 ms after its last value write (`scheduleEqEnableStateRefresh`).
    fn live_eq_refresh(&mut self) -> Vec<Request> {
        if self.set.is_none() {
            return Vec::new();
        }
        vec![read(cmd::MCU_EQ_ENABLE_STATE)]
    }

    /// The official editor's saves (`oX` 1.2 s after the last change, without selecting; `oY` when leaving the config,
    /// selecting it): the whole config ([`save_requests`]). Nothing when nothing was edited since the config was read or
    /// stored, or when it is what was stored last (the official editor compares it with that, `l8`). The official one
    /// also stores a config it did not change when the user leaves it; dacctl does not (no flash write for nothing).
    fn save_eq(&mut self, select: bool) -> Result<Vec<Request>, Error> {
        if !self.eq_dirty {
            return Ok(Vec::new());
        }
        let (slot, config) = self.peq_target()?;
        if self.eq_saved.as_ref().is_some_and(|(s, saved)| *s == slot && *saved == config) {
            self.eq_dirty = false;
            return Ok(Vec::new());
        }
        Ok(self.save(slot, config, select))
    }

    /// The official reset (`o_`, `editor.js:5274–5362`) and any whole config: both channels and their switches stored
    /// with the slot selected first.
    fn set_stereo_eq(&mut self, eq: &StereoEq) -> Result<Vec<Request>, Error> {
        validate_stereo(eq)?;
        let (slot, old) = self.peq_target()?;
        let config = old.with_stereo(eq).map_err(Error::InvalidEq)?;
        Ok(self.save(slot, config, true))
    }

    /// The official L+R / L/R switch (`oZ`, `editor.js:5817–5903`, with the store's `setDeviceEqUiMode`,
    /// `3er7i7q7qs1tw.js:5035–5054`): `0x1112` with the slot's bit set (L/R) or cleared (L+R). Going back to L+R while
    /// the channels differ (`tQ`: preamps and the 10 bands) copies the left channel's switch, preamp and bands over the
    /// right, stores the config with the slot selected first (its save sends the mask), then sends the mask again, as
    /// the official one does. Needs the mask the device reported (the official store refuses without it).
    fn set_eq_separate(&mut self, separate: bool) -> Result<Vec<Request>, Error> {
        let (slot, config) = self.peq_target()?;
        let mask = self.eq_ui_mask.ok_or(Error::NotAllowed {
            id: SettingId::EqPreset,
            reason: "Failed to read device config. Click refresh and try again.",
        })?;
        let bit = 1u32 << slot;
        if separate {
            self.eq_ui_mask = Some(mask | bit);
            return Ok(vec![write(cmd::EQ_UI, mask | bit, 0)]);
        }
        let eq = shown_stereo(&config, slot, Some(mask)).ok_or(Error::EqNotReady)?;
        let mut out = Vec::new();
        if eq.channels_differ() {
            let mut linked = eq.clone();
            linked.link();
            let mut merged = config.with_stereo(&linked).map_err(Error::InvalidEq)?;
            merged.enabled_r = merged.enabled_l;
            out = self.save(slot, merged, true);
        }
        let next = self.eq_ui_mask.unwrap_or(mask) & !bit;
        self.eq_ui_mask = Some(next);
        out.push(write(cmd::EQ_UI, next, 0));
        Ok(out)
    }

    /// The official app does not let the DX1 II delete a config (`canDelete` false, `3er7i7q7qs1tw.js:2313–2315`): the
    /// editor hides the command and refuses it with this text.
    fn delete_eq_preset_unavailable(&self, _preset: u8) -> Option<&'static str> {
        Some(DELETE_UNAVAILABLE)
    }

    fn delete_eq_preset(&mut self, _preset: u8) -> Result<Vec<Request>, Error> {
        Err(Error::NotAllowed { id: SettingId::EqPreset, reason: DELETE_UNAVAILABLE })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::topping::testing::{self, Device, Wire, device_frame, hex, log_reports, real_frame, sent};
    use crate::eq::FilterType;

    /// What the user's DX1 II (firmware 16.19.23.19) sent after dacctl's `0x1101`, verbatim from its Protocol log
    /// of 2026-12-07: the connect dump.
    const CONNECT_LOG: &str = include_str!("testdata/dx1-ii-connect-2026-12-07.log");
    /// This driver's connect, run against the same DX1 II through node-hid (2026-12-07): what it sent, and
    /// everything the device sent meanwhile, also to another app that had it open.
    const SEND_ONLY_LOG: &str = include_str!("testdata/dx1-ii-send-only-connect-2026-12-07.log");

    const CMD_PREVIEW: u16 = 0x111C;

    // What the user's DX1 II reported (2026-12-07).
    const HARDWARE: u32 = 0x0500;
    const SOFTWARE: u32 = 0x0319;
    const DEVICE_ID: u32 = 0x5450_5460;
    const UAC_VERSIONS: u32 = 0x2319_1619;
    /// The upload header's second value; also among the words after the last config (bytes `54 50 44 5A`).
    const UPLOAD_MARK: u32 = 0x5450_445A;
    /// The `0x8400` answer: both knob presses.
    const KNOB_EVENTS: u32 = 3;
    /// Words the device keeps per config. It sends 78 from where each starts, so the last 4 are the next one's.
    const STORED_WORDS: usize = 74;
    /// The microphone state the user's DX1 II sent to another app's microphone session, verbatim from the
    /// node-hid run of 2026-12-07 (`SEND_ONLY_LOG`, 2.727 s): version 1, capabilities `0x7F`, volume 30, not
    /// muted, gain ready, saved (1), sequence 2, saved volume 30.
    const MIC_LOG: [&str; 4] = [
        "22 33 10 04 01 81 12 00 01 00 7F 31 60 66 77 00",
        "22 33 10 04 02 81 12 00 01 02 1E B9 93 66 77 00",
        "22 33 10 04 03 81 12 00 00 00 02 10 D2 66 77 00",
        "22 33 10 04 04 81 12 00 00 00 1E 19 A5 66 77 00",
    ];
    const MIC_WORDS: [u32; 4] = [0x0001_007F, 0x0001_021E, 2, 0x1E];

    /// A hand-made device frame, numbered 1 as the official Next handler requires.
    fn one(cmd: u16, data: u32) -> Vec<u8> {
        device_frame(cmd, 1, 1, data)
    }

    /// A frame the device sends by itself: everything in its dump has protocol type 0x20.
    fn own(cmd: u16, data: u32) -> Vec<u8> {
        real_frame(hid::WRITE_NACK, 1, 1, cmd, data)
    }

    fn group(protocol_type: u8, cmd: u16, words: &[u32], base: u8) -> Vec<Vec<u8>> {
        let total = words.len() as u8;
        words.iter().enumerate().map(|(i, &w)| real_frame(protocol_type, total, i as u8 + base, cmd, w)).collect()
    }

    /// The PEQ configs in the logged dump, as the device stores them: "Bass 1", "Airy" and "Dynamic".
    fn logged_configs() -> Vec<Vec<u32>> {
        let words: Vec<u32> = log_reports(CONNECT_LOG)
            .iter()
            .filter_map(|r| hid::parse(r))
            .filter(|f| f.cmd == cmd::UPLOAD && f.total == 78)
            .map(|f| f.data)
            .collect();
        words.chunks(78).map(|c| c[..STORED_WORDS].to_vec()).collect()
    }

    /// A simulated DX1 II that behaves as the user's did (2026-12-07 and 2026-12-08). `0x1101` makes it send
    /// its whole state (the connect dump, in the logged order); it answers reads only after what it is sending,
    /// in order, with the protocol types the real one used; a `0x1106` read makes it send the PEQ configs again;
    /// and it sends an all-zero report whenever it has nothing else. Writes it answers as the real one did
    /// (2026-12-08, `docs/protocols/topping/dx1-ii.md`): a single value with its echo twice, a group with the
    /// whole group again as type 0x21, standby with the outputs, a scene recall with what it changed; waking
    /// from standby makes it drop off USB ([`Sim::gone`]). Its values are the real device's, cross-checked with
    /// the official app's screen; tests change them.
    struct Sim {
        /// `0x8107`; `None` sends none, neither in the dump nor as an answer.
        flag: Option<u32>,
        /// Whether the dump carries the flag, as the real one's does.
        flag_in_dump: bool,
        /// Whether `0x1101` makes it send the dump.
        dumps: bool,
        /// Whether it answers reads.
        answers: bool,
        /// `0x1106` reads to ignore.
        ignore_uploads: u32,
        state: u32,
        /// The single values, in the order the dump sends them.
        values: Vec<(u16, u32)>,
        output: [u32; 12],
        cycle: [u32; 7],
        configs: Vec<Vec<u32>>,
        current: u32,
        /// `0x1204` as a read answers it. The dump sends it with bits 6 and 7 set as well (unexplained).
        eq_bits: u32,
        eq_ui: u32,
        preview: [u32; 3],
        sample_rate: u32,
        heartbeats: u32,
        /// Whether the next heartbeat's echo is followed by the sample rate (the first after `0x1101`).
        sampling_after_heartbeat: bool,
        /// The microphone state's 4 words; `None` sends none.
        mic: Option<[u32; 4]>,
        /// Scenes stored with 0x7700: the output state and [`SCENE_VALUES`].
        scenes: [Option<([u32; 12], [u32; 6])>; 3],
        /// Whether it echoes setting writes (the real one echoes each twice, 2026-12-08).
        echoes: bool,
        /// It dropped off USB on waking from standby, as the real one did (2026-12-08): it takes and sends
        /// nothing more. The platform reconnects to it (a new session).
        gone: bool,
        /// Idle polls until it reports a microphone change saved ([`MIC_SAVE_POLLS`]).
        mic_saved_in: Option<u32>,
        /// Frames it sends at its next idle polls.
        later: std::collections::VecDeque<Vec<u8>>,
    }

    /// About 2 s of polls: the real one reported a microphone change saved (state bits 16–17 back to 1, the
    /// sequence counted up again) 2.06 s after the write (2026-12-08 p2).
    const MIC_SAVE_POLLS: u32 = 125;

    /// What a scene recall sent besides the outputs and the preview (the real one, 2026-12-08 p5): input, OPT
    /// mode, PCM filter, gain, then analog and OPT balance. That a scene keeps exactly these is assumed.
    const SCENE_VALUES: [u16; 6] = [CMD_INPUT, CMD_OPT_MODE, CMD_FILTER, CMD_GAIN, CMD_ANALOG_BALANCE, CMD_OPT_BALANCE];

    /// A single value's echo as the real one sends it: twice, about 16 ms apart (2026-12-08).
    fn twice(echo: Vec<u8>) -> Vec<Vec<u8>> {
        vec![echo.clone(), echo]
    }

    impl Sim {
        /// The user's DX1 II as it was on 2026-12-07.
        fn new() -> Sim {
            Sim {
                flag: Some(NEXT_HOME),
                flag_in_dump: true,
                dumps: true,
                answers: true,
                ignore_uploads: 0,
                state: STATE_DISPLAY_OFF,
                values: vec![
                    (CMD_FILTER, 4),             // F-5
                    (CMD_GAIN, 1),               // high
                    (CMD_AUTO_STANDBY, 4),       // never
                    (CMD_BRIGHTNESS, 0),         // low
                    (CMD_AUTO_SCREEN_OFF, 1),    // 10 s
                    (CMD_INPUT, 0),              // USB
                    (CMD_OPT_MODE, 0),           // mode 1
                    (CMD_DISPLAY_MODE, 0),       // volume
                    (CMD_ANALOG_BALANCE, 0),     // centre
                    (CMD_OPT_BALANCE, 0),        // centre
                    (CMD_REMOTE_DISABLE, 0),     // remote on
                    (CMD_REMOTE_ARROW, 0),       // input switch
                    (CMD_REMOTE_MUTE, 0),        // mute
                    (CMD_KNOB_SINGLE, 9 << 16),  // mute
                    (CMD_KNOB_DOUBLE, 10 << 16), // none
                    (CMD_OPT_LOCK, 0),
                    (CMD_USB_LOCK, 1),
                ],
                // Protocol 2 (capabilities 0x0F); LO + HP + OPT with the PEQ on both; volumes HP −32, LO −32,
                // LO + HP −40, OPT 0 dB; nothing muted.
                output: [0x0F02, 0x87, 670, 670, 590, 990, 0, 0, 0, 0, 0, 0],
                cycle: [0x0301, 0x70, 7, 7, 0xFF, 0x0F, 7],
                configs: logged_configs(),
                current: 2,
                eq_bits: 4,
                eq_ui: 0,
                preview: [0x0000_FF00, 0, 0],
                sample_rate: 0,
                heartbeats: 0,
                sampling_after_heartbeat: false,
                mic: Some(MIC_WORDS),
                scenes: [None; 3],
                echoes: true,
                gone: false,
                mic_saved_in: None,
                later: Default::default(),
            }
        }

        /// The microphone state as the device answers a read: 4 CRC frames numbered from 1.
        fn mic_frames(&self) -> Vec<Vec<u8>> {
            self.mic.map(|w| group(hid::READ_NACK, CMD_MIC_STATE, &w, 1)).unwrap_or_default()
        }

        fn value(&self, cmd: u16) -> Option<u32> {
            self.values.iter().find(|(c, _)| *c == cmd).map(|&(_, v)| v)
        }

        fn config(&self, slot: usize) -> PeqConfig {
            PeqConfig::parse(&self.configs[slot]).unwrap()
        }

        fn set_config(&mut self, slot: usize, config: &PeqConfig) {
            self.configs[slot] = config.words()[..STORED_WORDS].to_vec();
        }

        /// `0x1206`, the upload header and every config: 78 frames read from where the config starts in the
        /// device's storage, so the last 4 are the next config's first words, or what follows the last one.
        fn upload(&self) -> Vec<Vec<u8>> {
            let count = self.configs.len() as u32;
            let mut stored = self.configs.concat();
            stored.extend([count, UPLOAD_MARK, UPLOAD_MARK, 0]);
            let mut out = vec![own(cmd::MCU_EQ_CURRENT_CONFIG, self.current)];
            out.extend(group(hid::WRITE_NACK, cmd::UPLOAD, &[count, UPLOAD_MARK], 0));
            for k in 0..self.configs.len() {
                let start = k * STORED_WORDS;
                out.extend(group(hid::WRITE_NACK, cmd::UPLOAD, &stored[start..start + 78], 0));
            }
            out
        }

        /// What `0x1101` makes it send after the echo, in the logged order.
        fn dump(&self) -> Vec<Vec<u8>> {
            let mut out = vec![
                own(cmd::HARDWARE_VERSION, HARDWARE),
                own(cmd::SOFTWARE_VERSION, SOFTWARE),
                own(cmd::MCU_EQ_ENABLE_STATE, self.eq_bits | 0xC0),
                own(CMD_SAMPLING, self.sample_rate),
            ];
            out.extend(self.upload());
            out.extend([own(CMD_DEVICE_ID, DEVICE_ID), own(cmd::EQ_UI, self.eq_ui), own(CMD_STATE, self.state)]);
            out.extend(self.values.iter().map(|&(c, v)| own(c, v)));
            out.push(own(CMD_UAC_VERSIONS, UAC_VERSIONS));
            if let Some(flag) = self.flag.filter(|_| self.flag_in_dump) {
                out.push(own(CMD_WEB_FEATURE_FLAG, flag));
            }
            out.extend(group(hid::WRITE_NACK, CMD_OUTPUT_STATE, &self.output, 1));
            out.extend(group(hid::WRITE_NACK, CMD_CYCLE_RANGE, &self.cycle, 1));
            out.extend(group(hid::WRITE_NACK, CMD_PREVIEW, &self.preview, 0));
            out
        }

        /// The answer to a read, with the protocol type the real one used for it.
        fn answer(&mut self, f: Frame) -> Vec<Vec<u8>> {
            const READ: u8 = hid::READ_NACK;
            let reply = |protocol_type: u8, data: u32| vec![real_frame(protocol_type, 1, 1, f.cmd, data)];
            match f.cmd {
                cmd::UPLOAD if self.ignore_uploads > 0 => {
                    self.ignore_uploads -= 1;
                    Vec::new()
                }
                cmd::UPLOAD => self.upload(),
                cmd::HARDWARE_VERSION => reply(READ, HARDWARE),
                cmd::SOFTWARE_VERSION => reply(READ, SOFTWARE),
                CMD_DEVICE_ID => reply(READ, DEVICE_ID),
                cmd::MCU_EQ_ENABLE_STATE => reply(READ, self.eq_bits),
                cmd::MCU_EQ_CURRENT_CONFIG => reply(READ, self.current),
                CMD_STATE => reply(hid::WRITE_NACK, self.state),
                CMD_UAC_VERSIONS => reply(hid::WRITE_ACK, UAC_VERSIONS),
                CMD_WEB_FEATURE_FLAG => self.flag.map(|v| reply(READ, v)).unwrap_or_default(),
                CMD_KNOB_EVENT => reply(READ, KNOB_EVENTS),
                CMD_OUTPUT_STATE => group(READ, f.cmd, &self.output, 1),
                CMD_CYCLE_RANGE => group(READ, f.cmd, &self.cycle, 1),
                CMD_REMOTE_ARROW | CMD_REMOTE_MUTE => reply(READ, self.value(f.cmd).unwrap_or(0)),
                CMD_MIC_STATE => self.mic_frames(),
                c => self.value(c).map(|v| reply(hid::WRITE_NACK, v)).unwrap_or_default(),
            }
        }

        fn write(&mut self, f: Frame) -> Vec<Vec<u8>> {
            let echo = real_frame(hid::WRITE_NACK, f.total, f.cur, f.cmd, f.data);
            let own_value = |s: &Sim, c: u16| own(c, s.value(c).unwrap_or(0));
            let slot = self.current as usize;
            match f.cmd {
                cmd::CONNECT_STATE => {
                    self.sampling_after_heartbeat = true;
                    let mut out = vec![echo];
                    if self.dumps {
                        out.extend(self.dump());
                    }
                    out
                }
                cmd::AGREEMENT_CONFIG => Vec::new(),
                // The echo; after the first heartbeat of a connect, then the sample rate (logged twice,
                // 2026-12-07; the later heartbeats got the echo alone).
                cmd::HEARTBEAT => {
                    self.heartbeats += 1;
                    let mut out = vec![echo];
                    if std::mem::take(&mut self.sampling_after_heartbeat) {
                        out.push(own(CMD_SAMPLING, self.sample_rate));
                    }
                    out
                }
                cmd::SWITCH_MCU_CONFIG | cmd::MCU_EQ_CURRENT_CONFIG => {
                    if f.data == u32::MAX {
                        self.eq_bits = 4;
                    } else {
                        self.current = f.data;
                        self.eq_bits = 7;
                    }
                    vec![echo]
                }
                CMD_OUTPUT_STATE => self.write_output(f),
                // The whole group again, as type 0x21 (2026-12-08 p2).
                CMD_CYCLE_RANGE if f.total == 7 && (2..=7).contains(&f.cur) => {
                    self.cycle[usize::from(f.cur) - 1] = f.data;
                    group(hid::WRITE_ACK, f.cmd, &self.cycle, 1)
                }
                // Standby: the echo twice, the outputs (type 0x20), the state once more (2026-12-08 p4).
                CMD_STATE if f.data == STATE_STANDBY => {
                    self.state = f.data;
                    let mut out = twice(echo.clone());
                    out.extend(group(hid::WRITE_NACK, CMD_OUTPUT_STATE, &self.output, 1));
                    out.push(echo);
                    out
                }
                // Waking from standby: no answer, it drops off USB about 37 ms later and comes back working a
                // few seconds later (2026-12-08 p4).
                CMD_STATE if f.data == STATE_WORKING && self.state == STATE_STANDBY => {
                    self.state = STATE_WORKING;
                    self.gone = true;
                    Vec::new()
                }
                CMD_STATE if f.data == STATE_WORKING => twice(echo),
                // Saving: the echo twice (2026-12-08 p5).
                CMD_SCENE_SAVE if (1..=3).contains(&f.data) => {
                    let values = SCENE_VALUES.map(|c| self.value(c).unwrap_or(0));
                    self.scenes[f.data as usize - 1] = Some((self.output, values));
                    twice(echo)
                }
                // Recalling: the echo, the preview, the echo again, what the scene set, in this order (2026-12-08
                // p5, C3). An empty slot (not seen) is taken as recalling what is set now.
                CMD_SCENE_RECALL if (1..=3).contains(&f.data) => {
                    if let Some((output, values)) = self.scenes[f.data as usize - 1] {
                        self.output = output;
                        for (c, v) in SCENE_VALUES.into_iter().zip(values) {
                            self.values.iter_mut().filter(|(k, _)| *k == c).for_each(|e| e.1 = v);
                        }
                    }
                    let mut out = vec![echo.clone()];
                    out.extend(group(hid::WRITE_NACK, CMD_PREVIEW, &self.preview, 0));
                    out.push(echo);
                    out.extend(SCENE_VALUES[..4].iter().map(|&c| own_value(self, c)));
                    out.extend(group(hid::WRITE_NACK, CMD_OUTPUT_STATE, &self.output, 1));
                    out.extend(SCENE_VALUES[4..].iter().map(|&c| own_value(self, c)));
                    out.push(own(cmd::MCU_EQ_ENABLE_STATE, self.eq_bits | 0xC0));
                    out
                }
                // The microphone: the echo once, then its state (type 0x20) with the sequence counted up and the
                // saved state (bits 16–17) 0; about 2 s later the state again, saved (1), the sequence counted up
                // once more (2026-12-08 p2).
                CMD_MIC_VOLUME | CMD_MIC_MUTE => {
                    let Some(words) = &mut self.mic else { return Vec::new() };
                    if f.cmd == CMD_MIC_VOLUME {
                        words[1] = words[1] & !0x1FF | f.data.min(100);
                    } else {
                        words[1] = words[1] & !0x100 | (f.data & 1) << 8;
                    }
                    words[1] &= !0x3_0000;
                    words[2] += 1;
                    let words = *words;
                    self.mic_saved_in = Some(MIC_SAVE_POLLS);
                    let mut out = vec![echo];
                    out.extend(group(hid::WRITE_NACK, CMD_MIC_STATE, &words, 1));
                    out
                }
                // L preamp, L on, R preamp, R on. TOPPING PEQ: echoed twice like a single value (assumed: no real
                // device's answer to a PEQ value write is on record), as are the bands, the end of a flow and the mask.
                c @ 0x9C01..=0x9C04 => {
                    self.configs[slot][[5, 4, 7, 6][usize::from(c - 0x9C01)]] = f.data;
                    twice(echo)
                }
                c @ 0x9101..=0x9B0A => {
                    let (band, param) = (usize::from((c >> 8) as u8 & 0x0F) - 1, usize::from(c as u8));
                    let at = if param <= 5 { 8 } else { 41 } + 3 * band;
                    let words = &mut self.configs[slot];
                    let byte = |word: u32, shift: u32, value: u32| word & !(0xFF << shift) | (value & 0xFF) << shift;
                    match (param - 1) % 5 {
                        0 => words[at] = byte(words[at], 8, f.data),
                        1 => words[at + 1] = f.data,
                        2 => words[at] = byte(words[at], 16, f.data),
                        3 => words[at + 2] = f.data,
                        _ => words[at] = byte(words[at], 0, f.data),
                    }
                    twice(echo)
                }
                CMD_CONFIG_SWITCH => twice(echo),
                cmd::EQ_UI => {
                    self.eq_ui = f.data & 0xFFFF;
                    twice(echo)
                }
                // A knob press (assumed): the echo twice, then what the knob is set to do; here only mute, which
                // toggles the analog mute and sends the output state.
                CMD_KNOB_EVENT => {
                    let function =
                        self.value(if f.data == 2 { CMD_KNOB_DOUBLE } else { CMD_KNOB_SINGLE }).unwrap_or(0) >> 16;
                    let mut out = twice(echo);
                    if function == 9 {
                        self.output[6] ^= MUTE_ANALOG;
                        out.extend(group(hid::WRITE_NACK, CMD_OUTPUT_STATE, &self.output, 1));
                    }
                    out
                }
                c => match self.values.iter_mut().find(|(v, _)| *v == c) {
                    Some(value) => {
                        value.1 = f.data;
                        if self.echoes { twice(echo) } else { Vec::new() }
                    }
                    None => Vec::new(),
                },
            }
        }

        /// An output state frame: it applies and the 12 frames come again as type 0x21 (2026-12-08 p3). Fixed
        /// 0 dB on sets every volume to 0 dB (990) and keeps a snapshot of the outputs, link, target and mute
        /// (word 8, `0x0F` for the real one's) and of the volumes (words 9–12); off restores the volumes and
        /// clears the snapshot (2026-12-08 p6). With a link the OPT volume moves by the analog volume's step
        /// (assumed).
        fn write_output(&mut self, f: Frame) -> Vec<Vec<u8>> {
            if f.total != 12 || !(2..=7).contains(&f.cur) {
                return Vec::new();
            }
            let o = &mut self.output;
            if f.cur == 2 {
                let (was_fixed, fixed) = (o[1] & 8 != 0, f.data & 8 != 0);
                if fixed && !was_fixed {
                    o[7] = 1 | (o[1] & 7) << 1 | (o[1] >> 4 & 1) << 4 | (o[1] >> 5 & 1) << 5 | (o[6] & 3) << 6;
                    o.copy_within(2..6, 8);
                    o[2..6].fill(990);
                } else if !fixed && was_fixed && o[7] & 1 == 1 {
                    o.copy_within(8..12, 2);
                    o[7..12].fill(0);
                }
                o[1] = f.data;
                return group(hid::WRITE_ACK, f.cmd, &self.output, 1);
            }
            let at = usize::from(f.cur) - 1;
            if (3..=5).contains(&f.cur) && o[1] & 16 != 0 {
                let step = i64::from(f.data) - i64::from(o[at]);
                o[5] = (i64::from(o[5]) + step).clamp(0, 990) as u32;
            }
            o[at] = f.data;
            group(hid::WRITE_ACK, f.cmd, &self.output, 1)
        }
    }

    impl Device for Sim {
        fn receive(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(report).expect("a TOPPING frame");
            if self.gone {
                Vec::new()
            } else if f.protocol_type == hid::WRITE_NACK {
                self.write(f)
            } else if self.answers {
                self.answer(f)
            } else {
                Vec::new()
            }
        }

        /// The real one sent an all-zero report whenever it had nothing else, also with nothing sent in the
        /// session (2026-12-07).
        fn idle(&mut self) -> Option<Vec<u8>> {
            if self.gone {
                return None;
            }
            match self.mic_saved_in {
                Some(0) => {
                    self.mic_saved_in = None;
                    if let Some(words) = &mut self.mic {
                        words[1] = words[1] & !0x3_0000 | 0x1_0000;
                        words[2] += 1;
                        let words = *words;
                        self.later.extend(group(hid::WRITE_NACK, CMD_MIC_STATE, &words, 1));
                    }
                }
                Some(polls) => self.mic_saved_in = Some(polls - 1),
                None => {}
            }
            Some(self.later.pop_front().unwrap_or_else(|| vec![0; 16]))
        }
    }

    /// Connects as the web runner does and lets the heartbeats run until the device has sent everything: the
    /// dump, the configs again for the `0x1106` read, and the answers (about 9 s on the real device).
    fn connect(sim: Sim) -> Wire<Sim> {
        let mut wire = Wire::new(DX1_II.open(), sim);
        assert_eq!(wire.init(), 0);
        wire.heartbeats(12);
        // The last heartbeat's echo.
        wire.wait(100);
        assert!(wire.quiet());
        wire
    }

    /// Sends what a change needs, and lets the device answer.
    fn apply(wire: &mut Wire<Sim>, requests: Vec<Request>) {
        wire.run(requests);
        wire.wait(500);
    }

    /// What goes out with the heartbeats: the heartbeat, and the microphone state read once the set is known.
    const KEEPALIVE: [u16; 2] = [cmd::HEARTBEAT, CMD_MIC_STATE];

    /// Command and value of every frame sent but the keepalive ones, in order.
    fn connect_frames(wire: &Wire<Sim>) -> Vec<(u16, u32)> {
        wire.frames().into_iter().filter(|f| !KEEPALIVE.contains(&f.cmd)).map(|f| (f.cmd, f.data)).collect()
    }

    fn frames(requests: &[Request]) -> Vec<(u16, u32)> {
        requests.iter().map(sent).map(|f| (f.cmd, f.data)).collect()
    }

    fn warnings(updates: &[Update]) -> Vec<&str> {
        updates.iter().filter_map(|u| if let Update::Warning(w) = u { Some(w.as_str()) } else { None }).collect()
    }

    fn uploads(wire: &Wire<Sim>) -> usize {
        wire.frames().iter().filter(|f| f.cmd == cmd::UPLOAD).count()
    }

    /// For unit checks of the config rules.
    fn config(name: &str, gain: i8) -> PeqConfig {
        let mut bands = [peq::RawBand::OFF; peq::BANDS];
        bands[0] = peq::RawBand { enabled: gain != 0, filter: 1, gain, freq_hz: 1000, q: 14100 };
        PeqConfig {
            name: name.into(),
            filter_num: 10,
            enabled_l: true,
            enabled_r: true,
            preamp_l: peq::PREAMP_UNITY,
            preamp_r: peq::PREAMP_UNITY,
            bands_l: bands,
            bands_r: bands,
        }
    }

    /// The official connect sequence, the basic reads and the Next session reads.
    const NEXT_CONNECT: [(u16, u32); 23] = [
        (0x1101, 1),
        (0x1120, 1),
        (0x1204, 0),
        (0x1106, 0),
        (0x1201, 0),
        (0x1202, 0),
        (0x7100, 0),
        (0x8105, 0),
        (0x8107, 0),
        (0x8103, 0),
        (0x8104, 0),
        (0x8400, 0),
        (0x1203, 0),
        (0x1204, 0),
        (0x810A, 0),
        (0x810D, 0),
        (0x7100, 0),
        (0x810E, 0),
        (0x810F, 0),
        (0x8200, 0),
        (0x8300, 0),
        (0x1204, 0),
        (0x1206, 0),
    ];

    /// The simulated device sends what the real one sent, byte for byte (protocol types and CRCs included).
    #[test]
    fn the_simulated_dump_is_the_logged_one() {
        let logged: Vec<Vec<u8>> = log_reports(CONNECT_LOG).into_iter().filter(|r| r.iter().any(|&b| b != 0)).collect();
        assert_eq!(logged.len(), 286);
        let mut sim = Sim::new();
        assert_eq!(sim.receive(write(cmd::CONNECT_STATE, 1, 0).packet.data()), logged);
        // Asking for the configs sends them again, as at 22:19:45.324 in the log.
        assert_eq!(sim.receive(read(cmd::UPLOAD).packet.data()), logged[5..242]);
    }

    /// The real device run (2026-12-07): fed what the device sent, in order, the driver sends what was logged,
    /// and ends up with the values the official app showed. The run began with the tail of a dump the device
    /// was sending for the other app (its flag came at 2.36 s, so the Next reads went out after the heartbeat
    /// at 2.66 s); this connect's own dump followed from 2.92 s, byte for byte the one of the user's log.
    #[test]
    fn replays_a_real_send_only_connect() {
        let mut d = DX1_II.open();
        let replay = testing::replay(d.as_mut(), SEND_ONLY_LOG);
        assert!(replay.pending.is_empty());
        assert_eq!(warnings(&replay.updates), Vec::<&str>::new());
        let tx: Vec<(u16, u32)> = SEND_ONLY_LOG
            .lines()
            .filter(|l| !l.starts_with('#') && l.contains(" TX "))
            .filter_map(|l| hid::parse(&hex(l.split(" TX ").nth(1).unwrap())))
            .filter(|f| f.cmd != cmd::HEARTBEAT)
            .map(|f| (f.cmd, f.data))
            .collect();
        assert_eq!(tx, NEXT_CONNECT);
        let own_dump: Vec<Vec<u8>> = log_reports(SEND_ONLY_LOG)
            .into_iter()
            .skip_while(|r| r != &own(cmd::CONNECT_STATE, 1))
            .filter(|r| r.iter().any(|&b| b != 0))
            .take(286)
            .collect();
        let logged: Vec<Vec<u8>> = log_reports(CONNECT_LOG).into_iter().filter(|r| r.iter().any(|&b| b != 0)).collect();
        assert_eq!(own_dump, logged);
        let values: Vec<_> = DX1_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        // As the official app showed the user's DX1 II; the microphone from another app's session.
        assert_eq!(
            values,
            [
                (SettingId::Power, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::Volume, Some(-400)),
                (SettingId::SampleRate, Some(0)),
                (SettingId::VolumeTarget, Some(0)),
                (SettingId::VolumeLink, Some(0)),
                (SettingId::Input, Some(0)),
                (SettingId::Gain, Some(1)),
                (SettingId::OptInputMode, Some(0)),
                (SettingId::LineOutMode, Some(0)),
                (SettingId::Output, Some(7)),
                (SettingId::PeqOutputRoute, Some(2)),
                (SettingId::DigitalFilter, Some(4)),
                (SettingId::EqEnabled, Some(0)),
                (SettingId::EqPreset, Some(2)),
                (SettingId::Balance, Some(0)),
                (SettingId::OptBalance, Some(0)),
                (SettingId::ScreenBrightness, Some(0)),
                (SettingId::ScreenTimeout, Some(10)),
                (SettingId::ResidentDisplay, Some(0)),
                (SettingId::AutoStandby, Some(0)),
                (SettingId::RemoteControl, Some(1)),
                (SettingId::RemoteLrMode, Some(0)),
                (SettingId::RemoteMuteMode, Some(0)),
                (SettingId::KnobFunction, Some(9)),
                (SettingId::KnobDoubleFunction, Some(10)),
                (SettingId::OutputOptions, Some(0x70)),
                (SettingId::FixedOutputOptions, Some(7)),
                (SettingId::PeqOutputRouteOptions, Some(7)),
                (SettingId::PcmFilterOptions, Some(0xFF)),
                (SettingId::PeqOptions, Some(0x0F)),
                (SettingId::SceneOptions, Some(7)),
                (SettingId::MicVolume, Some(30)),
                (SettingId::MicMute, Some(0)),
            ]
        );
        assert_eq!(d.firmware(), Some("16.19.23.19"));
        assert_eq!(d.eq().map(|eq| eq.preset), Some(Some(2)));
    }

    /// Connecting to the user's DX1 II (2026-12-07): every request goes out in the official order without
    /// waiting, and the values come from its dump, as the official app showed them.
    #[test]
    fn connects_to_a_real_dx1_ii_without_waiting_for_answers() {
        let mut wire = connect(Sim::new());
        assert!(wire.sent.iter().all(|(_, r)| r.reply.is_none()));
        assert_eq!(wire.unanswered, 0);
        assert_eq!(connect_frames(&wire), NEXT_CONNECT);
        let requests: Vec<&Request> = wire.sent.iter().map(|(_, r)| r).collect();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00"));
        assert_eq!(requests[1].packet.data(), hex("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00"));
        assert_eq!(requests[2].packet.data(), hex("22 33 10 01 01 12 04 00 00 00 00 00 00 66 77 00"));
        assert_eq!(requests[3].packet.data(), hex("22 33 10 01 01 11 06 00 00 00 00 00 00 66 77 00"));
        assert_eq!(requests[8].packet.data(), hex("22 33 10 01 01 81 07 00 00 00 00 00 00 66 77 00"));
        assert_eq!(requests[..4].iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [100, 100, 250, 0]);
        // The connect takes 0.7 s. The dump brings the flag at 4.3 s; the Next reads follow the next heartbeat.
        let at = |cmd: u16| wire.sent.iter().find(|(_, r)| sent(r).cmd == cmd).map(|&(t, _)| t).unwrap();
        assert!(at(cmd::AGREEMENT_CONFIG) < 200 && at(CMD_DEVICE_ID) < 800);
        assert!((4300..5400).contains(&at(CMD_OUTPUT_STATE)), "{}", at(CMD_OUTPUT_STATE));
        // The configs were coming in (the dump) at the first heartbeat: not asked for again.
        assert_eq!(uploads(&wire), 1);
        let d = &wire.driver;
        let values: Vec<_> = DX1_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::Power, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::Volume, Some(-400)),
                (SettingId::SampleRate, Some(0)),
                (SettingId::VolumeTarget, Some(0)),
                (SettingId::VolumeLink, Some(0)),
                (SettingId::Input, Some(0)),
                (SettingId::Gain, Some(1)),
                (SettingId::OptInputMode, Some(0)),
                (SettingId::LineOutMode, Some(0)),
                (SettingId::Output, Some(7)),
                (SettingId::PeqOutputRoute, Some(2)),
                (SettingId::DigitalFilter, Some(4)),
                (SettingId::EqEnabled, Some(0)),
                (SettingId::EqPreset, Some(2)),
                (SettingId::Balance, Some(0)),
                (SettingId::OptBalance, Some(0)),
                (SettingId::ScreenBrightness, Some(0)),
                (SettingId::ScreenTimeout, Some(10)),
                (SettingId::ResidentDisplay, Some(0)),
                (SettingId::AutoStandby, Some(0)),
                (SettingId::RemoteControl, Some(1)),
                (SettingId::RemoteLrMode, Some(0)),
                (SettingId::RemoteMuteMode, Some(0)),
                (SettingId::KnobFunction, Some(9)),
                (SettingId::KnobDoubleFunction, Some(10)),
                (SettingId::OutputOptions, Some(0x70)),
                (SettingId::FixedOutputOptions, Some(7)),
                (SettingId::PeqOutputRouteOptions, Some(7)),
                (SettingId::PcmFilterOptions, Some(0xFF)),
                (SettingId::PeqOptions, Some(0x0F)),
                (SettingId::SceneOptions, Some(7)),
                (SettingId::MicVolume, Some(30)),
                (SettingId::MicMute, Some(0)),
            ]
        );
        assert!(wire.updates.contains(&Update::Firmware("3.19".into())));
        assert_eq!(d.firmware(), Some("16.19.23.19"));
        // EQ3 "Dynamic": filter type 4 at 150 Hz +3 dB and type 5 at 4 kHz +2 dB, preamp −3 dB.
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db, eq.bands.len()), (Some(2), -3.0, 10));
        assert_eq!(eq.bands[0], EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(150.0, 0.707, 3.0) });
        assert_eq!(eq.bands[1], EqBand { filter: FilterType::HighShelf, ..EqBand::peaking(4000.0, 0.5, 2.0) });
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
        // The Next set, with the display off: writable.
        assert!(wire.driver.set(SettingId::ScreenBrightness, 1).is_ok());
        assert_eq!(wire.device.heartbeats, 12);
    }

    /// A device whose dump lacks the flag: Next from the answer to the `0x8107` read, which comes after the
    /// dump and the configs, without the older set's warning in between.
    #[test]
    fn takes_the_flag_from_a_late_answer() {
        let mut wire = Wire::new(DX1_II.open(), Sim { flag_in_dump: false, ..Sim::new() });
        assert_eq!(wire.init(), 0);
        wire.heartbeats(6);
        assert_eq!(wire.driver.set(SettingId::DigitalFilter, 1), Err(Error::NotReady(SettingId::DigitalFilter)));
        wire.heartbeats(8);
        assert_eq!(connect_frames(&wire), NEXT_CONNECT);
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
        assert_eq!(wire.driver.value(SettingId::ScreenTimeout), Some(10));
    }

    /// No flag at all: the older set once the answer to the `0x8400` read (sent after the `0x8107` read and
    /// answered after it) has come, well before the backstop.
    #[test]
    fn no_flag_means_the_older_command_set() {
        let mut wire = connect(Sim { flag: None, ..Sim::new() });
        assert!(wire.now < FLAG_BACKSTOP_TICKS * HEARTBEAT_MS);
        assert_eq!(connect_frames(&wire), NEXT_CONNECT[..14]);
        let w = warnings(&wire.updates);
        assert!(w.len() == 1 && w[0].contains("older command set"), "{w:?}");
        assert!(matches!(wire.driver.set(SettingId::ScreenBrightness, 1), Err(Error::NotAllowed { .. })));
        assert!(wire.driver.set(SettingId::DigitalFilter, 1).is_ok());
    }

    /// A device that answers no read: the older set after the backstop, not before. A flag that comes later
    /// still switches to Next and starts the Next reads.
    #[test]
    fn a_late_flag_switches_a_silent_device_to_next() {
        let mut wire = Wire::new(DX1_II.open(), Sim { dumps: false, answers: false, ..Sim::new() });
        assert_eq!(wire.init(), 0);
        wire.heartbeats(FLAG_BACKSTOP_TICKS - 1);
        assert_eq!(wire.driver.set(SettingId::Input, 0), Err(Error::NotReady(SettingId::Input)));
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
        wire.heartbeat();
        // The warning goes out with the next report the device sends.
        wire.wait(50);
        assert!(warnings(&wire.updates).iter().any(|w| w.contains("older command set")));
        assert!(matches!(wire.driver.set(SettingId::ScreenBrightness, 1), Err(Error::NotAllowed { .. })));
        // No upload frame by the first heartbeat: the configs were asked for once more (official fallback).
        assert_eq!(uploads(&wire), 2);
        let before = wire.sent.len();
        let updates = wire.driver.handle_input(0, &real_frame(hid::READ_NACK, 1, 1, CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        assert_eq!(warnings(&updates), Vec::<&str>::new());
        wire.heartbeat();
        let after: Vec<u16> =
            wire.frames()[before..].iter().map(|f| f.cmd).filter(|&c| !KEEPALIVE.contains(&c)).collect();
        assert_eq!(after, NEXT_READS);
        // Writes wait for the answer to the last of them (or the settle backstop: this device answers none).
        assert!(matches!(wire.driver.set(SettingId::ScreenBrightness, 1), Err(Error::NotAllowed { .. })));
        wire.heartbeats(SETTLE_BACKSTOP_TICKS);
        assert!(wire.driver.set(SettingId::ScreenBrightness, 1).is_ok());
    }

    /// A real DX1 II goes on sending what it queued for an earlier session before answering a new one
    /// (2026-12-07). An `0x8400` answer left from one does not decide this connect's set.
    #[test]
    fn frames_left_from_an_earlier_session_do_not_decide_the_set() {
        let mut wire = Wire::new(DX1_II.open(), Sim::new());
        // The answer to an 0x8400 read, as logged at 22:19:44.444 (2026-12-07).
        wire.preload([hex("22 33 10 01 01 84 00 00 00 00 03 79 48 66 77 00")]);
        assert_eq!(wire.init(), 0);
        wire.heartbeats(12);
        assert_eq!(connect_frames(&wire), NEXT_CONNECT);
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
    }

    /// Re-read sends the connect again: the device dumps again, and nothing is unanswered.
    #[test]
    fn reading_again_repeats_the_connect() {
        let mut wire = connect(Sim::new());
        let before = wire.sent.len();
        assert_eq!(wire.init(), 0);
        wire.heartbeats(12);
        let again: Vec<(u16, u32)> =
            wire.frames()[before..].iter().filter(|f| !KEEPALIVE.contains(&f.cmd)).map(|f| (f.cmd, f.data)).collect();
        assert_eq!(again, NEXT_CONNECT);
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
        assert_eq!(wire.driver.value(SettingId::EqPreset), Some(2));
    }

    #[test]
    fn asks_for_the_peq_configs_again_when_none_came() {
        // A device without the connect dump that ignores the first 0x1106 read.
        let mut wire = Wire::new(DX1_II.open(), Sim { dumps: false, ignore_uploads: 1, ..Sim::new() });
        assert_eq!(wire.init(), 0);
        assert_eq!(uploads(&wire), 1);
        // The official app asks again after 1.2 s; dacctl at the first heartbeat, once.
        wire.heartbeat();
        assert_eq!(uploads(&wire), 2);
        wire.heartbeats(6);
        assert_eq!(uploads(&wire), 2);
        assert_eq!(wire.driver.eq().map(|eq| eq.preset), Some(Some(2)));
    }

    #[test]
    fn keeps_a_heartbeat_every_second() {
        let d = DX1_II.open();
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 1000);
        assert_eq!(keepalive.requests.len(), 1);
        assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 01 11 1A 00 00 00 01 00 00 66 77 00"));
        assert!(keepalive.requests[0].reply.is_none());
    }

    /// The one request a setting write builds, checked against the official bytes, and whether it waits for an
    /// answer.
    fn only(d: &mut Box<dyn Driver>, id: SettingId, value: i32) -> Request {
        let requests = d.set(id, value).unwrap();
        assert_eq!(requests.len(), 1, "{id:?} = {value}: {requests:?}");
        requests.into_iter().next().unwrap()
    }

    /// A setting write as the official Next controller sends it (`th`): one frame, then up to 1.8 s for the
    /// device's echo of the same command and value.
    fn assert_echoed(request: &Request, bytes: &str) {
        assert_eq!(request.packet.data(), hex(bytes));
        assert_eq!(request.timeout_ms, ECHO_MS);
        assert_eq!(request.retries, 0);
        let mut echo = hex(bytes);
        echo[11..13].copy_from_slice(&[0xAB, 0xCD]);
        assert!(request.is_reply(0, &echo), "the echo of {bytes}");
        let mut other = hex(bytes);
        other[10] ^= 1;
        assert!(!request.is_reply(0, &other), "another value than {bytes}");
    }

    /// Writes as the official Next setters send them: one frame each, waiting for the device's echo.
    #[test]
    fn writes_next_settings_with_their_own_commands() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        let cases: [(SettingId, i32, &str); 20] = [
            (SettingId::Input, 1, "22 33 20 01 01 7B 00 00 00 00 01 00 00 66 77 00"),
            (SettingId::DigitalFilter, 7, "22 33 20 01 01 73 00 00 00 00 07 00 00 66 77 00"),
            (SettingId::Gain, 0, "22 33 20 01 01 75 00 00 00 00 00 00 00 66 77 00"),
            (SettingId::Balance, -95, "22 33 20 01 01 81 0B 00 00 00 13 00 00 66 77 00"),
            (SettingId::Balance, 25, "22 33 20 01 01 81 0B 00 00 00 18 00 00 66 77 00"),
            (SettingId::Balance, 0, "22 33 20 01 01 81 0B 00 00 00 00 00 00 66 77 00"),
            (SettingId::OptBalance, -95, "22 33 20 01 01 81 0C 00 00 00 13 00 00 66 77 00"),
            (SettingId::OptBalance, 5, "22 33 20 01 01 81 0C 00 00 00 14 00 00 66 77 00"),
            (SettingId::OptInputMode, 1, "22 33 20 01 01 7C 00 00 00 00 01 00 00 66 77 00"),
            (SettingId::ScreenBrightness, 2, "22 33 20 01 01 7A 00 00 00 00 02 00 00 66 77 00"),
            (SettingId::ScreenTimeout, 5, "22 33 20 01 01 7D 00 00 00 00 00 00 00 66 77 00"),
            (SettingId::ScreenTimeout, 0, "22 33 20 01 01 7D 00 00 00 00 04 00 00 66 77 00"),
            (SettingId::ResidentDisplay, 1, "22 33 20 01 01 81 09 00 00 00 01 00 00 66 77 00"),
            (SettingId::AutoStandby, 1, "22 33 20 01 01 79 00 00 00 00 05 00 00 66 77 00"),
            (SettingId::AutoStandby, 10, "22 33 20 01 01 79 00 00 00 00 01 00 00 66 77 00"),
            (SettingId::AutoStandby, 0, "22 33 20 01 01 79 00 00 00 00 04 00 00 66 77 00"),
            (SettingId::RemoteControl, 0, "22 33 20 01 01 81 02 00 00 00 01 00 00 66 77 00"),
            // Knob functions: the function in the upper 16 bits (official `W`), switch input and no function.
            (SettingId::KnobFunction, 1, "22 33 20 01 01 82 00 00 01 00 00 00 00 66 77 00"),
            (SettingId::KnobDoubleFunction, 10, "22 33 20 01 01 83 00 00 0A 00 00 00 00 66 77 00"),
            (SettingId::KnobFunction, 17, "22 33 20 01 01 82 00 00 11 00 00 00 00 66 77 00"),
        ];
        for (id, value, bytes) in cases {
            assert_echoed(&only(d, id, value), bytes);
        }
        // The remote button functions wait for the next frame of their command, whatever its value
        // (official `enqueueWrite` with the remoteArrow / remoteMute groups).
        let request = only(d, SettingId::RemoteLrMode, 1);
        assert_eq!(request.packet.data(), hex("22 33 20 01 01 81 0E 00 00 00 01 00 00 66 77 00"));
        assert!(request.is_reply(0, &hex("22 33 20 01 01 81 0E 00 00 00 00 00 00 66 77 00")));
        let request = only(d, SettingId::RemoteMuteMode, 2);
        assert_eq!(request.packet.data(), hex("22 33 20 01 01 81 0F 00 00 00 02 00 00 66 77 00"));
        // The official selector never writes play / pause (1).
        assert_eq!(
            d.set(SettingId::RemoteMuteMode, 1),
            Err(Error::OutOfRange { id: SettingId::RemoteMuteMode, value: 1 })
        );
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(
            d.set(SettingId::ScreenTimeout, 20),
            Err(Error::OutOfRange { id: SettingId::ScreenTimeout, value: 20 })
        );
        assert_eq!(
            d.set(SettingId::KnobFunction, 18),
            Err(Error::OutOfRange { id: SettingId::KnobFunction, value: 18 })
        );
        assert_eq!(d.set(SettingId::SampleRate, 0), Err(Error::OutOfRange { id: SettingId::SampleRate, value: 0 }));
        // Against the simulated device: every write is echoed, nothing is unanswered.
        let mut wire = connect(Sim::new());
        for (id, value) in [(SettingId::DigitalFilter, 2), (SettingId::OptInputMode, 1), (SettingId::KnobFunction, 3)] {
            let requests = wire.driver.set(id, value).unwrap();
            assert_eq!(wire.run(requests), 0, "{id:?}");
        }
        assert_eq!(wire.device.value(CMD_FILTER), Some(2));
        assert_eq!(wire.device.value(CMD_KNOB_SINGLE), Some(3 << 16));
        assert_eq!(wire.driver.value(SettingId::KnobFunction), Some(3));
        // A device that does not echo: the write counts as unanswered after 1.8 s, as the official app's fails.
        let mut wire = connect(Sim { echoes: false, ..Sim::new() });
        let requests = wire.driver.set(SettingId::DigitalFilter, 2).unwrap();
        let before = wire.now;
        assert_eq!(wire.run(requests), 1);
        assert!(wire.now - before >= ECHO_MS);
    }

    /// The volume as the official dial and −/+ buttons set it: the control target's frame, 1 dB steps up to
    /// −10 dB and 0.5 dB above, unmuting what it changes, without waiting for an echo.
    #[test]
    fn sets_the_volume_of_the_control_target() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        // LO + HP + OPT, target analog: the LO + HP volume (frame 5), −40 dB as the official app showed it.
        assert_eq!(d.value(SettingId::Volume), Some(-400));
        let request = only(d, SettingId::Volume, -355);
        // −35.5 dB rounds as JavaScript does, to −35 dB: 640.
        assert_eq!(request.packet.data(), hex("22 33 20 0C 05 81 0A 00 00 02 80 00 00 66 77 00"));
        assert_eq!((request.reply.is_none(), request.settle_ms), (true, VOLUME_MS));
        assert_eq!(d.value(SettingId::Volume), Some(-350));
        // Above −10 dB, half dB steps.
        let request = only(d, SettingId::Volume, -95);
        assert_eq!(request.packet.data(), hex("22 33 20 0C 05 81 0A 00 00 03 7F 00 00 66 77 00"));
        assert_eq!(d.value(SettingId::Volume), Some(-95));
        // The official −/+ steps.
        let steps: Vec<_> =
            [(-400, true), (-100, true), (-100, false), (-95, false), (-5, true), (0, true), (-990, false)]
                .iter()
                .map(|&(v, up)| d.step(SettingId::Volume, v, up))
                .collect();
        assert_eq!(steps, [-390, -95, -110, -100, 0, 0, -990].map(Some));
        assert_eq!(d.step(SettingId::Balance, 0, true), None);
        // The same value writes nothing.
        assert_eq!(d.set(SettingId::Volume, -95), Ok(vec![]));
        // Muted: the volume unmutes it, with the mute frame after the volume frame.
        let mute = only(d, SettingId::Mute, 1);
        assert_eq!(mute.packet.data(), hex("22 33 20 0C 07 81 0A 00 00 00 01 00 00 66 77 00"));
        let requests = d.set(SettingId::Volume, -100).unwrap();
        assert_eq!(frames(&requests), [(CMD_OUTPUT_STATE, 890), (CMD_OUTPUT_STATE, 0)]);
        assert_eq!(requests.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [0, VOLUME_MS]);
        assert_eq!(d.value(SettingId::Mute), Some(0));
        // OPT as the target: the OPT volume (frame 6).
        let mut sim = Sim::new();
        sim.output[1] = 0x87 | 1 << 5;
        let mut wire = connect(sim);
        assert_eq!(wire.driver.value(SettingId::Volume), Some(0));
        let request = only(&mut wire.driver, SettingId::Volume, -200);
        assert_eq!(request.packet.data(), hex("22 33 20 0C 06 81 0A 00 00 03 16 00 00 66 77 00"));
    }

    /// With the volume link on, the louder output's volume shows and both move by the same step; only the
    /// analog frame is written (official `tI`) and the device moves the OPT volume along.
    #[test]
    fn linked_volumes_move_together() {
        let mut sim = Sim::new();
        sim.output[1] = 0x87 | 1 << 4;
        let mut wire = connect(sim);
        // Analog −40 dB, OPT 0 dB: the dial shows OPT's.
        assert_eq!(wire.driver.value(SettingId::Volume), Some(0));
        let requests = wire.driver.set(SettingId::Volume, -100).unwrap();
        assert_eq!(frames(&requests), [(CMD_OUTPUT_STATE, 490)]);
        assert_eq!(sent(&requests[0]).cur, 5);
        apply(&mut wire, requests);
        assert_eq!(wire.device.output[4..6], [490, 890]);
        assert_eq!(wire.driver.value(SettingId::Volume), Some(-100));
        // At the top already: nothing to write.
        let mut sim = Sim::new();
        sim.output[1] = 0x87 | 1 << 4;
        sim.output[5] = 990;
        let mut wire = connect(sim);
        assert_eq!(wire.driver.set(SettingId::Volume, 0), Ok(vec![]));
    }

    /// A volume report from the device that differs from what dacctl just wrote is dropped until the written
    /// value comes back, the whole output state comes, or two heartbeats have gone by.
    #[test]
    fn ignores_stale_volume_reports_after_a_write() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        d.set(SettingId::Volume, -300).unwrap();
        assert!(d.handle_input(0, &own_group_frame(5, 590)).is_empty());
        assert_eq!(d.value(SettingId::Volume), Some(-300));
        d.handle_input(0, &own_group_frame(5, 690));
        d.handle_input(0, &own_group_frame(5, 600));
        assert_eq!(d.value(SettingId::Volume), Some(-390));
        // Two heartbeats after a write, the device's reports count again.
        d.set(SettingId::Volume, -300).unwrap();
        d.handle_input(0, &own(cmd::HEARTBEAT, 1));
        d.handle_input(0, &own(cmd::HEARTBEAT, 1));
        d.handle_input(0, &own_group_frame(5, 600));
        assert_eq!(d.value(SettingId::Volume), Some(-390));
    }

    /// One frame of the output state, as the device sends a volume or mute change by itself.
    fn own_group_frame(cur: u8, data: u32) -> Vec<u8> {
        real_frame(hid::WRITE_NACK, 12, cur, CMD_OUTPUT_STATE, data)
    }

    /// Output selection, the control target, the link and the PEQ route: the state word (frame 2), with the
    /// other bits as read, then up to 1.8 s for the 12 frames, and the official read 180 ms later.
    #[test]
    fn writes_the_output_state_word() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        let requests = d.set(SettingId::Output, 6).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 0C 02 81 0A 00 00 00 86 00 00 66 77 00"));
        assert_eq!((requests[0].timeout_ms, requests[0].settle_ms), (ECHO_MS, OUTPUT_REREAD_MS));
        assert!(requests[0].is_reply(0, &own_group_frame(12, 0)));
        assert!(!requests[0].is_reply(0, &own_group_frame(11, 0)));
        assert_eq!(requests[1].packet.data(), hex("22 33 10 01 01 81 0A 00 00 00 00 00 00 66 77 00"));
        assert_eq!(requests.len(), 2);
        assert_eq!(wire.run(requests), 0);
        assert_eq!(wire.device.output[1], 0x86);
        let d = &mut wire.driver;
        assert_eq!(d.value(SettingId::Output), Some(6));
        // HP + OPT: the HP volume, −32 dB.
        assert_eq!(d.value(SettingId::Volume), Some(-320));
        // The control target, the link (both need analog and OPT outputs), the PEQ route.
        assert_eq!(sent(&d.set(SettingId::VolumeTarget, 1).unwrap()[0]).data, 0x86 | 1 << 5);
        assert_eq!(sent(&d.set(SettingId::VolumeTarget, 0).unwrap()[0]).data, 0x86);
        assert_eq!(sent(&d.set(SettingId::VolumeLink, 1).unwrap()[0]).data, 0x86 | 1 << 4);
        assert_eq!(sent(&d.set(SettingId::PeqOutputRoute, 0).unwrap()[0]).data, 0x06 | 1 << 4);
        // With the link, the target is fixed; the link goes off with the OPT output (official `setOutputMask`).
        assert!(d.unavailable(SettingId::VolumeTarget).is_some());
        assert_eq!(sent(&d.set(SettingId::Output, 2).unwrap()[0]).data, 0x02);
        assert!(d.unavailable(SettingId::VolumeLink).is_some());
        // An OPT target follows to the analog output when OPT goes off.
        let mut sim = Sim::new();
        sim.output[1] = 0x87 | 1 << 5;
        let mut wire = connect(sim);
        assert_eq!(sent(&wire.driver.set(SettingId::Output, 3).unwrap()[0]).data, 0x83);
        assert!(wire.driver.choice_unavailable(SettingId::VolumeTarget, 1));
        assert_eq!(wire.driver.value(SettingId::VolumeTarget), Some(0));
    }

    /// Linking while one output is muted mutes both (official `setVolumeLinked`): the state word, then the mute
    /// bits, each waiting for the 12 frames.
    #[test]
    fn linking_a_muted_output_mutes_both() {
        let mut sim = Sim::new();
        sim.output[6] = MUTE_OPT;
        let mut wire = connect(sim);
        let requests = wire.driver.set(SettingId::VolumeLink, 1).unwrap();
        assert_eq!(frames(&requests), [(CMD_OUTPUT_STATE, 0x97), (CMD_OUTPUT_STATE, 3), (CMD_OUTPUT_STATE, 0)]);
        assert_eq!(requests.iter().map(|r| sent(r).cur).collect::<Vec<_>>(), [2, 7, 1]);
        assert!(requests[1].reply.is_some());
        assert_eq!(wire.run(requests), 0);
        assert_eq!(wire.driver.value(SettingId::Mute), Some(1));
    }

    /// LO / OPT fixed 0 dB as the official switch does it: on, the outputs last used at fixed 0 dB (LO + OPT
    /// at first, never HP) without a link; off, the device's snapshot. One state word each; the device keeps the
    /// snapshot (simulated here).
    #[test]
    fn fixed_zero_db_goes_on_and_off_as_the_official_switch_does() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        assert_eq!(d.value(SettingId::LineOutMode), Some(0));
        // The official warnings.
        assert!(d.confirmation(SettingId::LineOutMode, 1).unwrap().body.contains("disables headphone output"));
        assert!(d.confirmation(SettingId::LineOutMode, 0).unwrap().body.contains("may re-enable headphone output"));
        assert_eq!(d.confirmation(SettingId::Gain, 1), None);
        let requests = d.set(SettingId::LineOutMode, 1).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 0C 02 81 0A 00 00 00 8D 00 00 66 77 00"));
        assert_eq!(wire.run(requests), 0);
        let d = &mut wire.driver;
        assert_eq!(
            [SettingId::LineOutMode, SettingId::Output, SettingId::Volume].map(|id| d.value(id)),
            [Some(1), Some(5), Some(0)]
        );
        // At fixed 0 dB: no volume, no HP, no target or link; the outputs without HP stay.
        assert!(matches!(d.set(SettingId::Volume, -300), Err(Error::NotAllowed { .. })));
        assert!(d.unavailable(SettingId::Volume).is_some());
        assert!(d.unavailable(SettingId::VolumeTarget).is_some() && d.unavailable(SettingId::VolumeLink).is_some());
        assert!(
            (d.choice_unavailable(SettingId::Output, 2), d.choice_unavailable(SettingId::Output, 4)) == (true, false)
        );
        assert!(matches!(d.set(SettingId::Output, 7), Err(Error::NotAllowed { .. })));
        assert_eq!(sent(&d.set(SettingId::Output, 4).unwrap()[0]).data, 0x8C);
        // Mute at fixed 0 dB: every output that is on.
        assert_eq!(sent(&d.set(SettingId::Mute, 1).unwrap()[0]).data, MUTE_OPT);
        assert_eq!(sent(&d.set(SettingId::Mute, 0).unwrap()[0]).data, 0);
        // Off: the snapshot's LO + HP + OPT, target analog, no link, and its volumes back.
        let mut wire = connect(Sim::new());
        let requests = wire.driver.set(SettingId::LineOutMode, 1).unwrap();
        wire.run(requests);
        let requests = wire.driver.set(SettingId::LineOutMode, 0).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 0C 02 81 0A 00 00 00 87 00 00 66 77 00"));
        assert_eq!(wire.run(requests), 0);
        assert_eq!([SettingId::Output, SettingId::Volume].map(|id| wire.driver.value(id)), [Some(7), Some(-400)]);
        // The next time, the outputs last used at fixed 0 dB.
        let mut sim = Sim::new();
        sim.output[1] = 0x84 | 8;
        sim.output[7] = 1 | 7 << 1;
        let mut wire = connect(sim);
        let requests = wire.driver.set(SettingId::LineOutMode, 0).unwrap();
        wire.run(requests);
        assert_eq!(sent(&wire.driver.set(SettingId::LineOutMode, 1).unwrap()[0]).data, 0x8C);
        // Without a snapshot: every output, target analog.
        let mut sim = Sim::new();
        sim.output[1] = 0x85 | 8;
        let mut wire = connect(sim);
        assert_eq!(sent(&wire.driver.set(SettingId::LineOutMode, 0).unwrap()[0]).data, 0x87);
    }

    /// The cycle ranges: one frame of the 7 (`total 7`, its number), waiting for the 7 frames again; never an
    /// empty range.
    #[test]
    fn writes_cycle_ranges() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        let values: Vec<_> = CYCLE_RANGES.iter().map(|&(id, _, _)| d.value(id)).collect();
        assert_eq!(values, [0x70, 7, 7, 0xFF, 0x0F, 7].map(Some));
        let request = only(d, SettingId::OutputOptions, 0x71);
        assert_eq!(request.packet.data(), hex("22 33 20 07 02 81 0D 00 00 00 71 00 00 66 77 00"));
        assert!(request.is_reply(0, &real_frame(hid::WRITE_NACK, 7, 7, CMD_CYCLE_RANGE, 7)));
        assert_eq!(
            only(d, SettingId::SceneOptions, 1).packet.data(),
            hex("22 33 20 07 07 81 0D 00 00 00 01 00 00 66 77 00")
        );
        assert_eq!(
            only(d, SettingId::PcmFilterOptions, 0x10).packet.data(),
            hex("22 33 20 07 05 81 0D 00 00 00 10 00 00 66 77 00")
        );
        for (id, value) in
            [(SettingId::PeqOptions, 0), (SettingId::FixedOutputOptions, 8), (SettingId::OutputOptions, 0x80)]
        {
            assert_eq!(d.set(id, value), Err(Error::OutOfRange { id, value }));
        }
        let requests = wire.driver.set(SettingId::PeqOutputRouteOptions, 3).unwrap();
        assert_eq!(wire.run(requests), 0);
        assert_eq!(wire.device.cycle[3], 3);
    }

    // What the real one sent for writes (사용자의 DX1 II, 2026-12-08, node-hid 하네스 p2–p6): the heartbeats, the
    // microphone keepalive reads and the all-zero reports are left out.

    /// p2: the knob's double press set to 9; a single value, echoed twice.
    const P2_KNOB: &str = "
         10.662  TX  22 33 20 01 01 83 00 00 09 00 00 00 00 66 77 00
         10.688  RX  22 33 20 01 01 83 00 00 09 00 00 CC 8D 66 77 00
         10.704  RX  22 33 20 01 01 83 00 00 09 00 00 CC 8D 66 77 00
";

    /// p2: the scenes the knob cycles set to C1 + C2; the whole group again as type 0x21.
    const P2_SCENE_OPTIONS: &str = "
         20.821  TX  22 33 20 07 07 81 0D 00 00 00 03 00 00 66 77 00
         20.863  RX  22 33 21 07 01 81 0D 00 00 03 01 67 3D 66 77 00
         20.879  RX  22 33 21 07 02 81 0D 00 00 00 70 B3 CE 66 77 00
         20.895  RX  22 33 21 07 03 81 0D 00 00 00 07 55 9E 66 77 00
         20.911  RX  22 33 21 07 04 81 0D 00 00 00 07 95 E8 66 77 00
         20.927  RX  22 33 21 07 05 81 0D 00 00 00 FF D7 F9 66 77 00
         20.943  RX  22 33 21 07 06 81 0D 00 00 00 0F 93 CA 66 77 00
         20.959  RX  22 33 21 07 07 81 0D 00 00 00 03 56 DA 66 77 00
";

    /// p2: the microphone volume set to 31, and its state read right after (the official write); the echo once,
    /// the state as type 0x20 with the sequence counted up, then the read's answer as type 0x10.
    const P2_MIC: &str = "
         36.308  TX  22 33 20 01 01 81 10 00 00 00 1F 27 DC 66 77 00
         36.319  TX  22 33 10 01 01 81 12 00 00 00 00 2E B0 66 77 00
         36.350  RX  22 33 20 01 01 81 10 00 00 00 1F 27 DC 66 77 00
         36.366  RX  22 33 20 04 01 81 12 00 01 00 7F 30 34 66 77 00
         36.382  RX  22 33 20 04 02 81 12 00 00 02 1F B8 57 66 77 00
         36.398  RX  22 33 20 04 03 81 12 00 00 00 03 D1 47 66 77 00
         36.414  RX  22 33 20 04 04 81 12 00 00 00 1E 18 F1 66 77 00
         36.430  RX  22 33 10 04 01 81 12 00 01 00 7F 31 60 66 77 00
         36.446  RX  22 33 10 04 02 81 12 00 00 02 1F B9 03 66 77 00
         36.462  RX  22 33 10 04 03 81 12 00 00 00 03 D0 13 66 77 00
         36.478  RX  22 33 10 04 04 81 12 00 00 00 1E 19 A5 66 77 00
";

    /// p3: mute on; the output group again as type 0x21.
    const P3_MUTE: &str = "
         10.665  TX  22 33 20 0C 07 81 0A 00 00 00 01 00 00 66 77 00
         10.710  RX  22 33 21 0C 01 81 0A 00 00 0F 02 15 8C 66 77 00
         10.726  RX  22 33 21 0C 02 81 0A 00 00 00 87 46 7B 66 77 00
         10.742  RX  22 33 21 0C 03 81 0A 00 00 02 9E 2C AB 66 77 00
         10.758  RX  22 33 21 0C 04 81 0A 00 00 02 9E EC DD 66 77 00
         10.774  RX  22 33 21 0C 05 81 0A 00 00 02 4E B0 CC 66 77 00
         10.790  RX  22 33 21 0C 06 81 0A 00 00 03 DE 4C FE 66 77 00
         10.806  RX  22 33 21 0C 07 81 0A 00 00 00 01 E4 AF 66 77 00
         10.822  RX  22 33 21 0C 08 81 0A 00 00 00 00 24 91 66 77 00
         10.838  RX  22 33 21 0C 09 81 0A 00 00 00 00 E4 81 66 77 00
         10.854  RX  22 33 21 0C 0A 81 0A 00 00 00 00 E4 B2 66 77 00
         10.870  RX  22 33 21 0C 0B 81 0A 00 00 00 00 24 A2 66 77 00
         10.886  RX  22 33 21 0C 0C 81 0A 00 00 00 00 E4 D4 66 77 00
";

    /// p4: standby; the echo twice, the outputs as type 0x20, the state once more.
    const P4_STANDBY: &str = "
         17.065  TX  22 33 20 01 01 71 00 00 00 00 02 00 00 66 77 00
         17.086  RX  22 33 20 01 01 71 00 00 00 00 02 1D C9 66 77 00
         17.102  RX  22 33 20 01 01 71 00 00 00 00 02 1D C9 66 77 00
         17.118  RX  22 33 20 0C 01 81 0A 00 00 0F 02 85 81 66 77 00
         17.134  RX  22 33 20 0C 02 81 0A 00 00 00 87 D6 76 66 77 00
         17.150  RX  22 33 20 0C 03 81 0A 00 00 02 9E BC A6 66 77 00
         17.166  RX  22 33 20 0C 04 81 0A 00 00 02 9E 7C D0 66 77 00
         17.182  RX  22 33 20 0C 05 81 0A 00 00 02 4E 20 C1 66 77 00
         17.198  RX  22 33 20 0C 06 81 0A 00 00 03 DE DC F3 66 77 00
         17.214  RX  22 33 20 0C 07 81 0A 00 00 00 00 B4 63 66 77 00
         17.230  RX  22 33 20 0C 08 81 0A 00 00 00 00 B4 9C 66 77 00
         17.246  RX  22 33 20 0C 09 81 0A 00 00 00 00 74 8C 66 77 00
         17.262  RX  22 33 20 0C 0A 81 0A 00 00 00 00 74 BF 66 77 00
         17.278  RX  22 33 20 0C 0B 81 0A 00 00 00 00 B4 AF 66 77 00
         17.294  RX  22 33 20 0C 0C 81 0A 00 00 00 00 74 D9 66 77 00
         17.310  RX  22 33 20 01 01 71 00 00 00 00 02 1D C9 66 77 00
";

    /// p4: waking; no answer, the device dropped off USB 37 ms later.
    const P4_WAKE: &str = "
         20.088  TX  22 33 20 01 01 71 00 00 00 00 01 00 00 66 77 00
";

    /// p5: saving C3; echoed twice.
    const P5_SAVE: &str = "
         10.672  TX  22 33 20 01 01 77 00 00 00 00 03 00 00 66 77 00
         10.698  RX  22 33 20 01 01 77 00 00 00 00 03 BB 08 66 77 00
         10.714  RX  22 33 20 01 01 77 00 00 00 00 03 BB 08 66 77 00
";

    /// p5: recalling C3; the echo, the preview, the echo again, input, OPT mode, filter, gain, the outputs
    /// (type 0x20), both balances and the PEQ state, then the answer to the output read.
    const P5_RECALL: &str = "
         13.706  TX  22 33 20 01 01 78 00 00 00 00 03 00 00 66 77 00
         13.802  RX  22 33 20 01 01 78 00 00 00 00 03 44 08 66 77 00
         13.818  RX  22 33 20 03 00 11 1C 00 00 FF 00 57 40 66 77 00
         13.834  RX  22 33 20 03 01 11 1C 00 00 00 00 67 11 66 77 00
         13.850  RX  22 33 20 03 02 11 1C 00 00 00 00 67 22 66 77 00
         13.866  RX  22 33 20 01 01 78 00 00 00 00 03 44 08 66 77 00
         13.882  RX  22 33 20 01 01 7B 00 00 00 00 00 76 48 66 77 00
         13.898  RX  22 33 20 01 01 7C 00 00 00 00 00 C1 49 66 77 00
         13.914  RX  22 33 20 01 01 73 00 00 00 00 04 FD 48 66 77 00
         13.930  RX  22 33 20 01 01 75 00 00 00 00 00 58 49 66 77 00
         13.943  TX  22 33 10 01 01 81 0A 00 00 00 00 00 00 66 77 00
         13.946  RX  22 33 20 0C 01 81 0A 00 00 0F 02 85 81 66 77 00
         13.962  RX  22 33 20 0C 02 81 0A 00 00 00 87 D6 76 66 77 00
         13.978  RX  22 33 20 0C 03 81 0A 00 00 02 9E BC A6 66 77 00
         13.994  RX  22 33 20 0C 04 81 0A 00 00 02 9E 7C D0 66 77 00
         14.010  RX  22 33 20 0C 05 81 0A 00 00 02 4E 20 C1 66 77 00
         14.026  RX  22 33 20 0C 06 81 0A 00 00 03 DE DC F3 66 77 00
         14.042  RX  22 33 20 0C 07 81 0A 00 00 00 00 B4 63 66 77 00
         14.058  RX  22 33 20 0C 08 81 0A 00 00 00 00 B4 9C 66 77 00
         14.074  RX  22 33 20 0C 09 81 0A 00 00 00 00 74 8C 66 77 00
         14.090  RX  22 33 20 0C 0A 81 0A 00 00 00 00 74 BF 66 77 00
         14.106  RX  22 33 20 0C 0B 81 0A 00 00 00 00 B4 AF 66 77 00
         14.122  RX  22 33 20 0C 0C 81 0A 00 00 00 00 74 D9 66 77 00
         14.138  RX  22 33 20 01 01 81 0B 00 00 00 00 ED F9 66 77 00
         14.154  RX  22 33 20 01 01 81 0C 00 00 00 00 2D 4C 66 77 00
         14.170  RX  22 33 20 01 01 12 04 00 00 00 C4 1C B1 66 77 00
         14.186  RX  22 33 10 0C 01 81 0A 00 00 0F 02 84 D5 66 77 00
         14.202  RX  22 33 10 0C 02 81 0A 00 00 00 87 D7 22 66 77 00
         14.218  RX  22 33 10 0C 03 81 0A 00 00 02 9E BD F2 66 77 00
         14.234  RX  22 33 10 0C 04 81 0A 00 00 02 9E 7D 84 66 77 00
         14.250  RX  22 33 10 0C 05 81 0A 00 00 02 4E 21 95 66 77 00
         14.266  RX  22 33 10 0C 06 81 0A 00 00 03 DE DD A7 66 77 00
         14.282  RX  22 33 10 0C 07 81 0A 00 00 00 00 B5 37 66 77 00
         14.298  RX  22 33 10 0C 08 81 0A 00 00 00 00 B5 C8 66 77 00
         14.314  RX  22 33 10 0C 09 81 0A 00 00 00 00 75 D8 66 77 00
         14.330  RX  22 33 10 0C 0A 81 0A 00 00 00 00 75 EB 66 77 00
         14.346  RX  22 33 10 0C 0B 81 0A 00 00 00 00 B5 FB 66 77 00
         14.362  RX  22 33 10 0C 0C 81 0A 00 00 00 00 75 8D 66 77 00
";

    /// p6: fixed 0 dB on; every volume at 990 and the snapshot in words 8–12 (`0x0F`, 670, 670, 590, 990).
    const P6_FIXED_ON: &str = "
         10.672  TX  22 33 20 0C 02 81 0A 00 00 00 8D 00 00 66 77 00
         10.715  RX  22 33 21 0C 01 81 0A 00 00 0F 02 15 8C 66 77 00
         10.731  RX  22 33 21 0C 02 81 0A 00 00 00 8D 41 FB 66 77 00
         10.747  RX  22 33 21 0C 03 81 0A 00 00 03 DE 4C AB 66 77 00
         10.763  RX  22 33 21 0C 04 81 0A 00 00 03 DE 8C DD 66 77 00
         10.779  RX  22 33 21 0C 05 81 0A 00 00 03 DE 4C CD 66 77 00
         10.795  RX  22 33 21 0C 06 81 0A 00 00 03 DE 4C FE 66 77 00
         10.811  RX  22 33 21 0C 07 81 0A 00 00 00 00 24 6E 66 77 00
         10.827  RX  22 33 21 0C 08 81 0A 00 00 00 0F 20 D1 66 77 00
         10.843  RX  22 33 21 0C 09 81 0A 00 00 02 9E 2C 01 66 77 00
         10.859  RX  22 33 21 0C 0A 81 0A 00 00 02 9E 2C 32 66 77 00
         10.875  RX  22 33 21 0C 0B 81 0A 00 00 02 4E 70 23 66 77 00
         10.891  RX  22 33 21 0C 0C 81 0A 00 00 03 DE 4C 54 66 77 00
         11.073  TX  22 33 10 01 01 81 0A 00 00 00 00 00 00 66 77 00
         11.099  RX  22 33 10 0C 01 81 0A 00 00 0F 02 84 D5 66 77 00
         11.115  RX  22 33 10 0C 02 81 0A 00 00 00 8D D0 A2 66 77 00
         11.131  RX  22 33 10 0C 03 81 0A 00 00 03 DE DD F2 66 77 00
         11.147  RX  22 33 10 0C 04 81 0A 00 00 03 DE 1D 84 66 77 00
         11.163  RX  22 33 10 0C 05 81 0A 00 00 03 DE DD 94 66 77 00
         11.179  RX  22 33 10 0C 06 81 0A 00 00 03 DE DD A7 66 77 00
         11.195  RX  22 33 10 0C 07 81 0A 00 00 00 00 B5 37 66 77 00
         11.211  RX  22 33 10 0C 08 81 0A 00 00 00 0F B1 88 66 77 00
         11.227  RX  22 33 10 0C 09 81 0A 00 00 02 9E BD 58 66 77 00
         11.243  RX  22 33 10 0C 0A 81 0A 00 00 02 9E BD 6B 66 77 00
         11.259  RX  22 33 10 0C 0B 81 0A 00 00 02 4E E1 7A 66 77 00
         11.275  RX  22 33 10 0C 0C 81 0A 00 00 03 DE DD 0D 66 77 00
";

    /// p6: fixed 0 dB off; the volumes back and the snapshot cleared.
    const P6_FIXED_OFF: &str = "
         14.085  TX  22 33 20 0C 02 81 0A 00 00 00 87 00 00 66 77 00
         14.123  RX  22 33 21 0C 01 81 0A 00 00 0F 02 15 8C 66 77 00
         14.139  RX  22 33 21 0C 02 81 0A 00 00 00 87 46 7B 66 77 00
         14.155  RX  22 33 21 0C 03 81 0A 00 00 02 9E 2C AB 66 77 00
         14.171  RX  22 33 21 0C 04 81 0A 00 00 02 9E EC DD 66 77 00
         14.187  RX  22 33 21 0C 05 81 0A 00 00 02 4E B0 CC 66 77 00
         14.203  RX  22 33 21 0C 06 81 0A 00 00 03 DE 4C FE 66 77 00
         14.219  RX  22 33 21 0C 07 81 0A 00 00 00 00 24 6E 66 77 00
         14.235  RX  22 33 21 0C 08 81 0A 00 00 00 00 24 91 66 77 00
         14.251  RX  22 33 21 0C 09 81 0A 00 00 00 00 E4 81 66 77 00
         14.267  RX  22 33 21 0C 0A 81 0A 00 00 00 00 E4 B2 66 77 00
         14.283  RX  22 33 21 0C 0B 81 0A 00 00 00 00 24 A2 66 77 00
         14.299  RX  22 33 21 0C 0C 81 0A 00 00 00 00 E4 D4 66 77 00
         14.480  TX  22 33 10 01 01 81 0A 00 00 00 00 00 00 66 77 00
         14.507  RX  22 33 10 0C 01 81 0A 00 00 0F 02 84 D5 66 77 00
         14.523  RX  22 33 10 0C 02 81 0A 00 00 00 87 D7 22 66 77 00
         14.539  RX  22 33 10 0C 03 81 0A 00 00 02 9E BD F2 66 77 00
         14.555  RX  22 33 10 0C 04 81 0A 00 00 02 9E 7D 84 66 77 00
         14.571  RX  22 33 10 0C 05 81 0A 00 00 02 4E 21 95 66 77 00
         14.587  RX  22 33 10 0C 06 81 0A 00 00 03 DE DD A7 66 77 00
         14.603  RX  22 33 10 0C 07 81 0A 00 00 00 00 B5 37 66 77 00
         14.619  RX  22 33 10 0C 08 81 0A 00 00 00 00 B5 C8 66 77 00
         14.635  RX  22 33 10 0C 09 81 0A 00 00 00 00 75 D8 66 77 00
         14.651  RX  22 33 10 0C 0A 81 0A 00 00 00 00 75 EB 66 77 00
         14.667  RX  22 33 10 0C 0B 81 0A 00 00 00 00 B5 FB 66 77 00
         14.683  RX  22 33 10 0C 0C 81 0A 00 00 00 00 75 8D 66 77 00
";

    /// Plays a logged exchange on a connected driver: each `TX` line must be the next of `requests` (or of what
    /// the driver asks for after them), a request that waits for a reply must get it from an `RX` line before
    /// the next `TX`, as the web runner takes it, and every `RX` line goes to the driver.
    fn exchange(d: &mut dyn Driver, requests: Vec<Request>, log: &str) -> Vec<Update> {
        let mut queue: std::collections::VecDeque<Request> = requests.into();
        let mut waiting: Option<Request> = None;
        let mut updates = Vec::new();
        let unanswered =
            |w: &Option<Request>| w.as_ref().filter(|r| r.reply.is_some()).map(|r| r.packet.data().to_vec());
        for (kind, bytes) in log.lines().filter_map(testing::log_line) {
            if kind == "RX" {
                if waiting.as_ref().is_some_and(|r| r.is_reply(0, &bytes)) {
                    waiting = None;
                }
                updates.extend(d.handle_input(0, &bytes));
            } else {
                assert_eq!(unanswered(&waiting), None, "no reply before the next request");
                let next = queue.pop_front().expect("a request for every TX line");
                assert_eq!(testing::hex_string(next.packet.data()), testing::hex_string(&bytes));
                waiting = Some(next);
            }
            for r in d.take_requests().into_iter().rev() {
                queue.push_front(r);
            }
        }
        assert_eq!(unanswered(&waiting), None, "no reply");
        assert!(queue.is_empty(), "{} requests not sent", queue.len());
        updates
    }

    /// Writes as the real one answered them (사용자의 DX1 II, 2026-12-08, node-hid 하네스): a single value echoed
    /// twice, a group answered by the whole group as type 0x21, the microphone echoed once with its state after,
    /// mute; each from the state that run started in, which is the simulated device's.
    #[test]
    fn takes_the_answers_the_real_one_sent() {
        let mut wire = connect(Sim::new());
        let d = &mut *wire.driver;
        let requests = d.set(SettingId::KnobDoubleFunction, 9).unwrap();
        assert!(warnings(&exchange(d, requests, P2_KNOB)).is_empty());
        assert_eq!(d.value(SettingId::KnobDoubleFunction), Some(9));
        let requests = d.set(SettingId::SceneOptions, 3).unwrap();
        exchange(d, requests, P2_SCENE_OPTIONS);
        assert_eq!(d.value(SettingId::SceneOptions), Some(3));
        let requests = d.set(SettingId::MicVolume, 31).unwrap();
        exchange(d, requests, P2_MIC);
        assert_eq!(d.value(SettingId::MicVolume), Some(31));
        assert_eq!(d.unavailable(SettingId::MicVolume), None);

        let mut wire = connect(Sim::new());
        let d = &mut *wire.driver;
        let volume = d.value(SettingId::Volume);
        let requests = d.set(SettingId::Mute, 1).unwrap();
        exchange(d, requests, P3_MUTE);
        assert_eq!([SettingId::Mute, SettingId::Volume].map(|id| d.value(id)), [Some(1), volume]);
    }

    /// Standby and waking as the real one answered (2026-12-08 p4): standby is echoed (twice) and the outputs
    /// come as well; waking is sent only, as the device drops off USB without an answer, and the platform is
    /// told to reconnect.
    #[test]
    fn stands_by_and_wakes_as_the_real_one_did() {
        let mut wire = connect(Sim::new());
        let d = &mut *wire.driver;
        let requests = d.set(SettingId::Power, 0).unwrap();
        exchange(d, requests, P4_STANDBY);
        assert_eq!(d.value(SettingId::Power), Some(0));
        assert_eq!(d.unavailable(SettingId::Volume), Some("the DX1 II is in standby; power it on first"));
        assert_eq!(d.reconnect_after(SettingId::Power, 1), Some(WAKE_RECONNECT));
        let requests = d.set(SettingId::Power, 1).unwrap();
        exchange(d, requests, P4_WAKE);
    }

    /// Scenes as the real one answered (2026-12-08 p5): saving C3 is echoed twice; recalling it sends the
    /// preview, the settings it set and the outputs, and the output read is answered after them.
    #[test]
    fn saves_and_recalls_scenes_as_the_real_one_did() {
        // The gain was low that day (p5's dump); the simulated device's is the 2026-12-07 one.
        let mut sim = Sim::new();
        sim.values.iter_mut().filter(|(c, _)| *c == CMD_GAIN).for_each(|v| v.1 = 0);
        let mut wire = connect(sim);
        let d = &mut *wire.driver;
        let before: Vec<_> = DX1_II_SETTINGS.iter().map(|s| d.value(s.id)).collect();
        let requests = d.act(ActionId::SceneSave, 2).unwrap();
        exchange(d, requests, P5_SAVE);
        let requests = d.act(ActionId::SceneRecall, 2).unwrap();
        assert!(warnings(&exchange(d, requests, P5_RECALL)).is_empty());
        // C3 held what was set, so nothing changed.
        assert_eq!(DX1_II_SETTINGS.iter().map(|s| d.value(s.id)).collect::<Vec<_>>(), before);
    }

    /// Fixed 0 dB as the real one answered (2026-12-08 p6): on, every volume reads 990 and the device keeps
    /// the outputs and volumes before (words 8–12); off, it restores them and clears that.
    #[test]
    fn fixes_the_line_outputs_as_the_real_one_did() {
        let mut wire = connect(Sim::new());
        let d = &mut *wire.driver;
        let volume = d.value(SettingId::Volume);
        let requests = d.set(SettingId::LineOutMode, 1).unwrap();
        exchange(d, requests, P6_FIXED_ON);
        assert_eq!(d.value(SettingId::LineOutMode), Some(1));
        assert!(d.unavailable(SettingId::Volume).is_some_and(|r| r.contains("fixed at 0 dB")));
        let requests = d.set(SettingId::LineOutMode, 0).unwrap();
        exchange(d, requests, P6_FIXED_OFF);
        assert_eq!([SettingId::LineOutMode, SettingId::Volume].map(|id| d.value(id)), [Some(0), volume]);
        assert_eq!(d.unavailable(SettingId::Volume), None);
        // The simulated device does the same.
        let mut wire = connect(Sim::new());
        let requests = wire.driver.set(SettingId::LineOutMode, 1).unwrap();
        apply(&mut wire, requests);
        assert_eq!(wire.device.output, [0x0F02, 0x8D, 990, 990, 990, 990, 0, 0x0F, 670, 670, 590, 990]);
        let requests = wire.driver.set(SettingId::LineOutMode, 0).unwrap();
        apply(&mut wire, requests);
        assert_eq!(wire.device.output, Sim::new().output);
    }

    /// The first ~9 s after a connect the device sends its dump, the configs again and the answers to the Next
    /// reads, the last of which (`0x1206`) answers at 9.07 s on the real one (2026-12-08 p1). A write's echo
    /// would come only after all that, so Next writes wait for that answer (or the backstop).
    #[test]
    fn holds_writes_until_the_connect_traffic_is_done() {
        let mut d = DX1_II.open();
        d.handle_input(0, &one(CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        let reason = Some("the DX1 II is still sending its state after connecting; wait a few seconds");
        assert_eq!(d.unavailable(SettingId::DigitalFilter), reason);
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.act(ActionId::SceneRecall, 0), Err(Error::ActionNotAllowed { .. })));
        // The dump's own `0x1206` (type 0x20) is not the answer (p1 4.655); the read answer is (p1 9.071).
        d.handle_input(0, &hex("22 33 20 01 01 12 06 00 00 00 02 8E 48 66 77 00"));
        assert_eq!(d.unavailable(SettingId::DigitalFilter), reason);
        d.handle_input(0, &hex("22 33 10 01 01 12 06 00 00 00 02 8F 1C 66 77 00"));
        assert_eq!(d.unavailable(SettingId::DigitalFilter), None);
        // Through a connect the simulated device answers it after its dump and the configs.
        let mut wire = Wire::new(DX1_II.open(), Sim::new());
        assert_eq!(wire.init(), 0);
        wire.heartbeats(4);
        assert_eq!(wire.driver.unavailable(SettingId::DigitalFilter), reason);
        wire.heartbeats(8);
        wire.wait(100);
        assert_eq!(wire.driver.unavailable(SettingId::DigitalFilter), None);
    }

    /// The power button: standby (`0x7100` = 2) waits for its echo; waking (1) is sent only and the platform
    /// reconnects; in standby nothing else changes, and a busy device takes nothing.
    #[test]
    fn powers_off_to_standby_and_on_again() {
        let mut wire = connect(Sim::new());
        assert_eq!(wire.driver.value(SettingId::Power), Some(1));
        let request = only(&mut wire.driver, SettingId::Power, 0);
        assert_eq!(request.packet.data(), hex("22 33 20 01 01 71 00 00 00 00 02 00 00 66 77 00"));
        assert!(request.is_reply(0, &real_frame(hid::WRITE_NACK, 1, 1, CMD_STATE, 1)));
        apply(&mut wire, vec![request]);
        assert_eq!(wire.unanswered, 0);
        let d = &mut wire.driver;
        assert_eq!(d.value(SettingId::Power), Some(0));
        for id in [SettingId::DigitalFilter, SettingId::Volume, SettingId::Output, SettingId::MicVolume] {
            assert!(d.unavailable(id).is_some(), "{id:?}");
        }
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.act(ActionId::SceneRecall, 0), Err(Error::ActionNotAllowed { .. })));
        assert_eq!(d.unavailable(SettingId::Power), None);
        assert_eq!(d.reconnect_after(SettingId::Power, 0), None);
        // Waking: the real one drops off USB at once and answers nothing (2026-12-08 p4), so the request is sent
        // only, and the platform is told to wait for it to come back.
        assert_eq!(d.reconnect_after(SettingId::Power, 1), Some(WAKE_RECONNECT));
        let request = only(d, SettingId::Power, 1);
        assert_eq!(request.packet.data(), hex("22 33 20 01 01 71 00 00 00 00 01 00 00 66 77 00"));
        assert_eq!(request.reply, None);
        assert_eq!(wire.run(vec![request]), 0);
        assert!(wire.device.gone);
        // Already working: no reconnect, and the echo is waited for.
        assert_eq!(wire.driver.reconnect_after(SettingId::Power, 1), None);
        let mut wire = connect(Sim::new());
        assert_eq!(wire.driver.reconnect_after(SettingId::Power, 1), None);
        // The device menu (3): everything locked, the power button too.
        wire.driver.handle_input(0, &one(CMD_STATE, 3));
        assert_eq!(wire.driver.unavailable(SettingId::Power), Some("Device is busy, controls are temporarily locked"));
        assert!(matches!(wire.driver.set(SettingId::Power, 0), Err(Error::NotAllowed { .. })));
    }

    /// Scenes C1–C3: recall (`0x7800` = n) and its echo, then the output state 140 ms later; save (`0x7700` = n)
    /// and its echo, with the official confirmation.
    #[test]
    fn recalls_and_saves_scenes() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        assert_eq!(
            d.actions().iter().map(|a| a.id).collect::<Vec<_>>(),
            [ActionId::SceneRecall, ActionId::SceneSave, ActionId::KnobPress]
        );
        assert_eq!(d.action_confirmation(ActionId::SceneRecall, 0), None);
        assert_eq!(d.action_confirmation(ActionId::SceneSave, 0), Some(&SCENE_SAVE));
        let save = d.act(ActionId::SceneSave, 0).unwrap();
        assert_eq!(save.len(), 1);
        assert_echoed(&save[0], "22 33 20 01 01 77 00 00 00 00 01 00 00 66 77 00");
        assert_eq!(wire.run(save), 0);
        // Change the input and the outputs, then recall C1.
        let requests = wire.driver.set(SettingId::Input, 1).unwrap();
        wire.run(requests);
        let requests = wire.driver.set(SettingId::Output, 6).unwrap();
        wire.run(requests);
        let recall = wire.driver.act(ActionId::SceneRecall, 0).unwrap();
        assert_echoed(&recall[0], "22 33 20 01 01 78 00 00 00 00 01 00 00 66 77 00");
        assert_eq!(recall[0].settle_ms, SCENE_REREAD_MS);
        assert_eq!(recall[1].packet.data(), hex("22 33 10 01 01 81 0A 00 00 00 00 00 00 66 77 00"));
        assert!(recall[1].is_reply(0, &own_group_frame(12, 0)));
        assert_eq!(wire.run(recall), 0);
        wire.wait(500);
        assert_eq!([SettingId::Input, SettingId::Output].map(|id| wire.driver.value(id)), [Some(0), Some(7)]);
        assert!(matches!(wire.driver.act(ActionId::SceneSave, 3), Err(Error::ActionNotAllowed { .. })));
        // At fixed 0 dB the official confirmation warns that the scene will restore full volume.
        let mut sim = Sim::new();
        sim.output[1] = 0x85 | 8;
        let wire = connect(sim);
        assert_eq!(wire.driver.action_confirmation(ActionId::SceneSave, 1), Some(&SCENE_SAVE_FIXED));
        // Not with the older command set.
        let mut wire = connect(Sim { flag: Some(0x80), ..Sim::new() });
        assert!(wire.driver.action_unavailable(ActionId::SceneRecall).is_some());
        assert!(matches!(wire.driver.act(ActionId::SceneRecall, 0), Err(Error::ActionNotAllowed { .. })));
    }

    /// The sample rate as the official Next screen shows it: only while the selected input is locked.
    #[test]
    fn shows_the_sample_rate_of_a_locked_input() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        // The user's DX1 II: no playback (0).
        assert_eq!(d.value(SettingId::SampleRate), Some(0));
        d.handle_input(0, &own(CMD_SAMPLING, 44_100));
        assert_eq!(d.value(SettingId::SampleRate), Some(44_100));
        // USB is the input and locked (the dump's 0x8104 = 1); OPT is not.
        d.handle_input(0, &own(CMD_INPUT, 1));
        assert_eq!(d.value(SettingId::SampleRate), Some(0));
        d.handle_input(0, &own(CMD_OPT_LOCK, 1));
        d.handle_input(0, &own(CMD_SAMPLING, 2_822_400));
        assert_eq!(d.value(SettingId::SampleRate), Some(2_822_400));
    }

    /// The microphone, as the official session controls it on current firmware: the 4-frame state (CRC
    /// checked) read with every heartbeat once it answers, and the volume and mute as CRC frames.
    #[test]
    fn controls_the_microphone_with_crc_frames() {
        let mut wire = connect(Sim::new());
        // The state read went out with the heartbeats; the real device's state (another app's, logged).
        let polls = wire.frames().iter().filter(|f| f.cmd == CMD_MIC_STATE).count();
        assert!(polls >= 1, "{polls}");
        let keepalive = wire.driver.keepalive().unwrap().requests;
        assert_eq!(keepalive.len(), 2);
        assert_eq!(keepalive[1].packet.data(), hex("22 33 10 01 01 81 12 00 00 00 00 2E B0 66 77 00"));
        let d = &mut wire.driver;
        assert_eq!([SettingId::MicVolume, SettingId::MicMute].map(|id| d.value(id)), [Some(30), Some(0)]);
        let requests = d.set(SettingId::MicVolume, 45).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 81 10 00 00 00 2D F2 5D 66 77 00"));
        assert_eq!(requests[1].packet.data(), hex("22 33 10 01 01 81 12 00 00 00 00 2E B0 66 77 00"));
        assert_eq!(requests[1].timeout_ms, MIC_MS);
        assert!(requests[1].is_reply(0, &hex(MIC_LOG[3])) && !requests[1].is_reply(0, &hex(MIC_LOG[2])));
        assert_eq!(wire.run(requests), 0);
        // The state the write brought, then the read's.
        wire.wait(200);
        let d = &mut wire.driver;
        assert_eq!(d.value(SettingId::MicVolume), Some(45));
        let requests = d.set(SettingId::MicMute, 1).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 81 11 00 00 00 01 EF 61 66 77 00"));
        assert_eq!(wire.run(requests), 0);
        wire.wait(200);
        assert_eq!(wire.driver.value(SettingId::MicMute), Some(1));
        assert_eq!(wire.device.mic.unwrap()[1] & 0x1FF, 0x100 | 45);
    }

    #[test]
    fn reads_the_microphone_state_as_the_official_session_does() {
        let mut d = DX1_II.open();
        d.handle_input(0, &one(CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        // The real frames (another app's session, 2026-12-07).
        for line in MIC_LOG {
            d.handle_input(0, &hex(line));
        }
        assert_eq!([SettingId::MicVolume, SettingId::MicMute].map(|id| d.value(id)), [Some(30), Some(0)]);
        // A frame with a broken CRC is not taken (official `R`), nor frames out of order.
        let mut broken = hex(MIC_LOG[1]);
        broken[10] = 0x2D;
        let mut d = DX1_II.open();
        d.handle_input(0, &one(CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        for report in [hex(MIC_LOG[0]), broken, hex(MIC_LOG[2]), hex(MIC_LOG[3])] {
            d.handle_input(0, &report);
        }
        assert_eq!(d.value(SettingId::MicVolume), None);
        // Blocked by the OPT input (capability bit 6 and state bit 12): shown, not writable.
        let mut d = DX1_II.open();
        d.handle_input(0, &one(CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        d.handle_input(0, &one(cmd::MCU_EQ_CURRENT_CONFIG, 0));
        for frame in group(hid::READ_NACK, CMD_MIC_STATE, &[0x0001_007F, 0x0001_121E, 3, 30], 1) {
            d.handle_input(0, &frame);
        }
        assert_eq!(d.value(SettingId::MicVolume), Some(30));
        assert_eq!(d.unavailable(SettingId::MicVolume), Some("the microphone is off on the OPT input"));
        // Older firmware whose microphone the official app sets through its helper app: no state reads.
        assert!(helper_microphone(Some("3.15"), Some("16.15"), Some("23.15"), false));
        assert!(!helper_microphone(Some("3.19"), Some("16.19"), Some("23.19"), false));
        assert!(helper_microphone(Some("2.92"), None, None, false));
        assert!(helper_microphone(None, None, None, true) && !helper_microphone(None, None, None, false));
        let mut d = DX1_II.open();
        d.handle_input(0, &one(cmd::SOFTWARE_VERSION, 0x0292));
        d.handle_input(0, &one(CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        assert_eq!(d.keepalive().unwrap().requests.len(), 1);
        assert!(d.unavailable(SettingId::MicMute).is_some());
    }

    /// The log compares the microphone's sequence frame without the sequence and its CRC; every other frame, and
    /// every other microphone frame, as it is.
    #[test]
    fn masks_the_microphone_sequence_for_the_log() {
        let d = DX1_II.open();
        let seq = hex(MIC_LOG[2]);
        let masked = d.log_key(0, &seq).unwrap();
        assert_eq!(masked, hex("22 33 10 04 03 81 12 00 00 00 00 00 00 66 77 00"));
        let later = real_frame(hid::READ_NACK, 4, 3, CMD_MIC_STATE, 3);
        assert_eq!(d.log_key(0, &later), Some(masked));
        for other in [hex(MIC_LOG[1]), hex(MIC_LOG[3]), own(cmd::HEARTBEAT, 1), vec![0; 16]] {
            assert_eq!(d.log_key(0, &other), None);
        }
        assert_eq!(d.log_key(1, &seq), None);
    }

    /// A device that never answers the microphone read: three reads with the heartbeats, then none (the
    /// official session gives up after three).
    #[test]
    fn stops_asking_a_silent_microphone() {
        let mut wire = connect(Sim { mic: None, ..Sim::new() });
        wire.heartbeats(5);
        let polls = wire.frames().iter().filter(|f| f.cmd == CMD_MIC_STATE).count();
        assert_eq!(polls, MIC_PROBES as usize);
        assert_eq!(wire.driver.value(SettingId::MicVolume), None);
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut wire = connect(Sim { eq_bits: 7, ..Sim::new() });
        let d = &mut wire.driver;
        let updates = d.handle_input(0, &one(CMD_FILTER, 2));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::DigitalFilter, value: 2 }]);
        let updates = d.handle_input(0, &one(CMD_ANALOG_BALANCE, 3));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Balance, value: -15 }]);
        // Values the official app ignores.
        assert_eq!(d.handle_input(0, &one(CMD_ANALOG_BALANCE, 39)), vec![]);
        assert_eq!(d.handle_input(0, &one(CMD_AUTO_STANDBY, 2)), vec![]);
        // The device's mute button: the mute frame alone.
        let updates = d.handle_input(0, &device_frame(CMD_OUTPUT_STATE, 12, 7, 1));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Mute, value: 1 }]);
        // The PEQ switch and slot.
        let updates = d.handle_input(0, &one(cmd::SWITCH_MCU_CONFIG, u32::MAX));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &one(cmd::MCU_EQ_CURRENT_CONFIG, 0));
        assert_eq!(updates[0], Update::Eq);
        assert_eq!(d.value(SettingId::EqPreset), Some(0));
        // EQ1 "Bass 1": +3 dB at 150 Hz.
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 3.0);
        // 0x1204: bit 1 when bit 2 says it is valid, bit 0 otherwise.
        d.handle_input(0, &one(cmd::MCU_EQ_ENABLE_STATE, 4 | 2));
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));
        d.handle_input(0, &one(cmd::MCU_EQ_ENABLE_STATE, 4 | 1));
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        d.handle_input(0, &one(cmd::MCU_EQ_ENABLE_STATE, 1));
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));
        // The dump's 0x1204 (bits 6 and 7 set, PEQ off), as logged at 22:19:39.789 (2026-12-07).
        d.handle_input(0, &hex("22 33 20 01 01 12 04 00 00 00 C4 1C B1 66 77 00"));
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        // Another report id, not a frame, or the device's all-zero filler.
        assert_eq!(d.handle_input(1, &one(CMD_FILTER, 1)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
        assert_eq!(d.handle_input(0, &[0; 16]), vec![]);
    }

    /// An output state block with the user's volumes (HP −32, LO −32, LO + HP −40, OPT 0 dB).
    fn block(state: u32, mute: u32) -> [u32; 12] {
        [0x0F02, state, 670, 670, 590, 990, mute, 0, 0, 0, 0, 0]
    }

    #[test]
    fn mutes_what_the_official_mute_button_mutes() {
        let out = |state: u32, mute: u32| Output::parse(&block(state, mute)).unwrap();
        // Analog target with analog outputs: the analog bit, OPT kept.
        assert_eq!(out(OUT_HP | OUT_OPT, MUTE_OPT).with_mute(true).mute_bits(), MUTE_ANALOG | MUTE_OPT);
        assert!(!out(OUT_HP | OUT_OPT, MUTE_OPT).muted());
        // OPT target.
        assert_eq!(out(OUT_LO | OUT_OPT | 1 << 5, 0).with_mute(true).mute_bits(), MUTE_OPT);
        // Volume link with both: both bits; muted when either is.
        assert_eq!(out(OUT_HP | OUT_OPT | 1 << 4, 0).with_mute(true).mute_bits(), 3);
        assert!(out(OUT_HP | OUT_OPT | 1 << 4, MUTE_OPT).muted());
        // Fixed 0 dB: the bits of the outputs that are on; muted when all of them are.
        assert_eq!(out(OUT_LO | 1 << 3, 0).with_mute(true).mute_bits(), MUTE_ANALOG);
        assert!(out(OUT_LO | 1 << 3, MUTE_ANALOG).muted());
        // The parser takes what the official one takes (module 39406 `M`).
        let parse = |w: [u32; 12]| Output::parse(&w).is_some();
        assert!(parse(block(OUT_HP, 0)));
        let rejected = [
            block(OUT_HP | 1 << 3, 0),                    // HP at fixed 0 dB
            block(0, 0),                                  // no output
            block(OUT_LO | 3 << 6, 0),                    // PEQ route 3
            block(OUT_LO | 1 << 4, 0),                    // a link without OPT
            block(OUT_LO | OUT_OPT | 1 << 3 | 1 << 4, 0), // a link at fixed 0 dB
            block(OUT_LO | 1 << 5, 0),                    // the OPT target without OPT
            block(OUT_LO, 4),                             // unknown mute bits
            block(OUT_LO | 1 << 8, 0),                    // state bits above 7
        ];
        for bad in rejected {
            assert!(!parse(bad), "{bad:?}");
        }
        let mut loud = block(OUT_LO, 0);
        loud[3] = 991;
        assert!(!parse(loud));
        let mut protocol = block(OUT_LO, 0);
        protocol[0] = 0x0F01;
        assert!(!parse(protocol));
        // A valid snapshot needs a valid output mask with its target on.
        let mut snapshot = block(OUT_LO | 1 << 3, 0);
        snapshot[7] = 1;
        assert!(!parse(snapshot));
        snapshot[7] = 1 | 7 << 1;
        assert_eq!(Output::parse(&snapshot).unwrap().snapshot.map(|s| s.mask), Some(7));
        // The user's DX1 II (2026-12-07): protocol 2 with capability bits 0x0F, LO + HP + OPT, PEQ on both.
        let real = Output::parse(&Sim::new().output).unwrap();
        assert_eq!((real.capabilities, real.mask, real.route, real.state_word()), (0x0F, 7, 2, 0x87));
        assert!(!real.muted());
        assert_eq!((real.main_volume(), volume_tenths(real.main_volume())), (590, -400));
    }

    #[test]
    fn quantizes_volumes_as_the_official_app_does() {
        // Module 34106 `_`: whole dB up to 890, 890 between 890 and 895, half dB above.
        let raw = [0, 4, 5, 884, 885, 893, 894, 895, 897, 898, 990, 1000].map(quantize_volume);
        assert_eq!(raw, [0, 0, 10, 880, 890, 890, 890, 895, 895, 900, 990, 990]);
        // `M`: tenths of a dB, rounded as JavaScript rounds.
        let values = [-990, -455, -101, -100, -99, -97, -5, 0, 5].map(volume_value);
        assert_eq!(values, [0, 540, 890, 890, 890, 895, 985, 990, 990]);
        assert_eq!([0, 890, 895, 990].map(volume_tenths), [-990, -100, -95, 0]);
    }

    #[test]
    fn high_gain_waits_for_the_headphone_output() {
        let mut sim = Sim::new();
        sim.output[1] = OUT_LO | OUT_OPT;
        let mut wire = connect(sim);
        assert!(matches!(wire.driver.set(SettingId::Gain, 1), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn selects_peq_slots_as_the_next_selector_does() {
        let mut wire = connect(Sim { eq_bits: 7, ..Sim::new() });
        let requests = wire.driver.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00"));
        assert_eq!(frames(&requests), [(0x110E, u32::MAX), (0x1204, 0)]);
        apply(&mut wire, requests);
        assert_eq!((wire.driver.value(SettingId::EqEnabled), wire.device.eq_bits), (Some(0), 4));
        let requests = wire.driver.set(SettingId::EqPreset, 1).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 12 06 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frames(&requests), [(0x1206, 1), (0x1204, 0), (0x1206, 0)]);
        apply(&mut wire, requests);
        // Choosing a slot turns the PEQ on, as the official selector does.
        let d = &mut wire.driver;
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(1), Some(1)));
        assert_eq!((wire.device.current, wire.device.eq_bits), (1, 7));
        assert_eq!(frames(&wire.driver.set(SettingId::EqEnabled, 1).unwrap())[0], (0x1206, 1));
    }

    #[test]
    fn applies_an_eq_to_the_selected_slot_as_the_official_app_saves_it() {
        let mut sim = Sim { current: 1, eq_bits: 7, ..Sim::new() };
        let mut airy = sim.config(1);
        airy.bands_l[0] = peq::RawBand { enabled: true, filter: 4, gain: -10, freq_hz: 105, q: 7070 };
        airy.bands_r[0] = airy.bands_l[0];
        // The 11th band, off, with values of its own: written back as read.
        airy.bands_l[10] = peq::RawBand { freq_hz: 16000, ..peq::RawBand::OFF };
        airy.bands_r[10] = airy.bands_l[10];
        sim.set_config(1, &airy);
        let mut wire = connect(sim);
        let mut eq = wire.driver.eq().unwrap();
        assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
        eq.preamp_db = -3.5;
        eq.bands[0].gain_db = -2.5;
        eq.bands[1] = EqBand::peaking(1000.0, 1.41, 3.0);
        let requests = wire.driver.set_eq(&eq).unwrap();
        assert_eq!(sent(&requests[0]), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        assert_eq!(requests.len(), 1 + 4 + 10 * peq::BANDS);
        // The official timing for this model: 60 ms after the slot, 10 ms after every second band, 20 ms
        // at the end, then 30 ms and (the L/R mask staying) 35 ms (`iH`, `savePeqConfigToDevice`).
        let settles: Vec<u32> = requests.iter().map(|r| r.settle_ms).filter(|&s| s > 0).collect();
        assert_eq!(settles, [vec![60], vec![10; 5], vec![20 + 30 + 35]].concat());
        apply(&mut wire, requests);
        let stored = wire.device.config(1);
        assert_eq!(stored.preamp_l, 0x0156310D);
        assert_eq!(stored.bands_l[0], peq::RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
        assert_eq!(stored.bands_r[1], peq::RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 });
        assert_eq!(stored.bands_r[2], peq::RawBand::OFF);
        assert_eq!(stored.bands_l[10], peq::RawBand { freq_hz: 16000, ..peq::RawBand::OFF });
        assert_eq!(stored.name, "Airy");
        let shown = wire.driver.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db, shown.bands[1].gain_db), (Some(1), -3.5, 3.0));
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut wire = connect(Sim { eq_bits: 7, ..Sim::new() });
        let d = &mut wire.driver;
        let eq = d.eq().unwrap();
        let mut loud = eq.clone();
        loud.preamp_db = 12.5;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        // The official editor stops at Q 15.
        let mut wide = eq.clone();
        wide.bands[3].q = 16.0;
        assert!(matches!(d.set_eq(&wide), Err(Error::InvalidEq(_))));
        let mut eleven = eq.clone();
        eleven.bands.push(EMPTY);
        assert!(matches!(d.set_eq(&eleven), Err(Error::InvalidEq(_))));
        // Every filter type of the official editor; the frames carry its number (4: low shelf).
        let mut shelf = eq.clone();
        shelf.bands[3] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(80.0, 0.7, 4.0) };
        let requests = d.set_eq(&shelf).unwrap();
        assert!(requests.iter().map(sent).any(|f| (f.cmd, f.data) == (peq::band_cmd(4, 1), 4)));
        assert!(requests.iter().map(sent).any(|f| (f.cmd, f.data) == (peq::band_cmd(4, 6), 4)));
        // Saving selects the slot, which turns the PEQ on: refused while it is off.
        d.set(SettingId::EqEnabled, 0).unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::NotAllowed { reason: "turn the PEQ on first", .. })));
    }

    /// Config names as the official app keeps and writes them: printable ASCII, 14 bytes, unique.
    #[test]
    fn renames_configs_as_the_official_app_does() {
        // The rules themselves: `peq::unique_name` and its tests.
        let mut wire = connect(Sim { eq_bits: 7, ..Sim::new() });
        let d = &mut wire.driver;
        assert_eq!([0, 1, 2].map(|n| d.eq_preset_name(n)), ["Bass 1", "Airy", "Dynamic"].map(|n| Some(n.to_owned())));
        assert_eq!(d.eq_preset_name_max(), Some(14));
        let requests = d.rename_eq_preset(1, "Air Wide").unwrap();
        let bytes: Vec<String> = requests.iter().map(|r| testing::hex_string(r.packet.data())).collect();
        assert_eq!(
            bytes,
            [
                "22 33 20 01 01 11 0C 00 00 00 01 00 00 66 77 00",
                "22 33 20 04 00 11 0D 20 72 69 41 00 00 66 77 00",
                "22 33 20 04 01 11 0D 65 64 69 57 00 00 66 77 00",
                "22 33 20 04 02 11 0D 00 00 00 00 00 00 66 77 00",
                "22 33 20 04 03 11 0D 00 00 00 00 00 00 66 77 00",
            ]
        );
        assert_eq!(requests.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [50, 0, 0, 0, 80]);
        assert!(requests.iter().all(|r| r.reply.is_none()));
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("Air Wide"));
        // The config's own name is not a clash; another config's is; an empty name is the editor's "Config n".
        d.rename_eq_preset(1, "air wide ").unwrap();
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("air wide"));
        d.rename_eq_preset(1, "DYNAMIC").unwrap();
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("DYNAMIC(1)"));
        d.rename_eq_preset(1, " \u{1} ").unwrap();
        assert_eq!(d.eq_preset_name(1).as_deref(), Some("Config 2"));
        // Three configs: the DX1 II cannot have a fourth (and cannot delete one).
        assert!(d.create_eq_preset_unavailable().is_some_and(|r| r.contains("up to 3")));
        assert!(matches!(d.create_eq_preset(), Err(Error::NotAllowed { .. })));
    }

    /// With fewer than three configs, a new one: a copy of the selected config, as the official app creates one.
    #[test]
    fn creates_a_config_as_the_official_app_does() {
        let mut sim = Sim { eq_bits: 7, current: 0, ..Sim::new() };
        sim.configs.truncate(2);
        let mut wire = connect(sim);
        let d = &mut wire.driver;
        assert_eq!(d.create_eq_preset_unavailable(), None);
        let requests = d.create_eq_preset().unwrap();
        let frames: Vec<Frame> = requests.iter().map(sent).collect();
        assert_eq!(frames.len(), 74 + 1 + 5);
        assert!(frames[..74].iter().enumerate().all(|(i, f)| (f.cmd, f.total, f.cur) == (0x110B, 74, i as u8)));
        // The copy of "Bass 1" under its new name, as the device stores configs (74 words).
        let copy = PeqConfig { name: "devconfig3".into(), ..PeqConfig::parse(&logged_configs()[0]).unwrap() };
        assert_eq!(frames[..74].iter().map(|f| f.data).collect::<Vec<_>>(), copy.words()[..74]);
        let settles: Vec<u32> = requests.iter().map(|r| r.settle_ms).collect();
        assert_eq!(settles[9], 20);
        assert_eq!(settles[69], 20);
        assert_eq!(settles[73], 120);
        assert_eq!((frames[74].cmd, frames[74].data, settles[74]), (0x110E, 2, 120));
        assert_eq!(frames[75].cmd, 0x110C);
        assert_eq!(d.value(SettingId::EqPreset), Some(2));
        assert_eq!(d.eq_preset_name(2).as_deref(), Some("devconfig3"));
        assert!(d.create_eq_preset_unavailable().is_some());
    }

    #[test]
    fn shows_configs_it_cannot_edit_read_only() {
        let mut sim = Sim { current: 2, eq_bits: 7, ..Sim::new() };
        let mut airy = sim.config(1);
        airy.bands_r[0].gain = 10;
        sim.set_config(1, &airy);
        let mut dynamic = sim.config(2);
        dynamic.bands_l[10] = peq::RawBand { enabled: true, gain: 20, ..peq::RawBand::OFF };
        dynamic.bands_r[10] = dynamic.bands_l[10];
        sim.set_config(2, &dynamic);
        let mut wire = connect(sim);
        // An 11th band in use.
        assert_eq!(wire.driver.eq(), None);
        assert_eq!(wire.driver.stereo_eq(), None);
        // Once, though the configs came twice.
        let w = warnings(&wire.updates);
        assert!(w.len() == 1 && w[0].contains("EQ3") && w[0].contains("11th band"), "{w:?}");
        let d = &mut wire.driver;
        assert!(matches!(d.set_eq(&DX1_II_EQ.default_eq()), Err(Error::InvalidEq(_))));
        assert!(matches!(d.save_eq(true), Ok(r) if r.is_empty()));
        // Separate channels show (TOPPING PEQ): the left one as the EQ, both in the two-channel EQ.
        d.set(SettingId::EqPreset, 1).unwrap();
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 2.0);
        let stereo = d.stereo_eq().unwrap();
        assert_eq!((stereo.right.bands[0].gain_db, stereo.separate), (1.0, false));
        d.set(SettingId::EqPreset, 0).unwrap();
        assert!(d.eq().is_some());
        // 11 as the stored band count is shown too.
        let mut eleven = config("x", 10);
        eleven.filter_num = 11;
        assert!(shown_eq(&eleven, 0).is_some());
        eleven.filter_num = 5;
        assert!(shown_eq(&eleven, 0).is_none());
    }

    /// With the older command set, only what both sets write alike is changed.
    #[test]
    fn the_older_command_set_changes_only_shared_settings() {
        let mut sim = Sim { flag: Some(0x80), ..Sim::new() };
        sim.values.push((CMD_OUTPUT_LEGACY, 0));
        let mut wire = connect(sim);
        assert_eq!(connect_frames(&wire), NEXT_CONNECT[..14]);
        assert!(warnings(&wire.updates).iter().any(|w| w.contains("older command set")));
        let d = &mut wire.driver;
        assert_eq!(d.value(SettingId::DigitalFilter), Some(4));
        assert_eq!(d.value(SettingId::ResidentDisplay), Some(0));
        // Read differently by the two sets: not shown.
        for id in [SettingId::ScreenBrightness, SettingId::ScreenTimeout, SettingId::AutoStandby, SettingId::Balance] {
            assert_eq!(d.value(id), None, "{id:?}");
        }
        for (id, value) in [
            (SettingId::ScreenBrightness, 1),
            (SettingId::ScreenTimeout, 10),
            (SettingId::AutoStandby, 5),
            (SettingId::Balance, 0),
            (SettingId::RemoteControl, 1),
            (SettingId::ResidentDisplay, 0),
            (SettingId::Mute, 1),
        ] {
            assert!(matches!(d.set(id, value), Err(Error::NotAllowed { .. })), "{id:?}");
        }
        assert_eq!(sent(&d.set(SettingId::Input, 1).unwrap()[0]), Frame::write(CMD_INPUT, 1));
        // The older selector: the slot twice when the PEQ was off.
        assert_eq!(frames(&d.set(SettingId::EqEnabled, 0).unwrap()), [(0x110E, u32::MAX), (0x1204, 0)]);
        let requests = d.set(SettingId::EqPreset, 0).unwrap();
        assert_eq!(requests.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [140, 240, 120]);
        assert_eq!(frames(&requests), [(0x110E, 0), (0x110E, 0), (0x1204, 0)]);
        assert_eq!(frames(&d.set(SettingId::EqPreset, 2).unwrap()), [(0x110E, 2), (0x1204, 0)]);
        // High gain is off on the line out.
        d.handle_input(0, &one(CMD_OUTPUT_LEGACY, 1));
        assert!(matches!(d.set(SettingId::Gain, 1), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn nothing_is_written_before_the_command_set_is_known() {
        let mut d = DX1_II.open();
        for id in [SettingId::Input, SettingId::DigitalFilter, SettingId::EqEnabled] {
            assert_eq!(d.set(id, 0), Err(Error::NotReady(id)));
        }
        assert_eq!(d.set_eq(&DX1_II_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        // Values the device sends before the flag: kept, and read once the set is known.
        d.handle_input(0, &one(CMD_BRIGHTNESS, 2));
        assert_eq!(d.value(SettingId::ScreenBrightness), None);
        let updates = d.handle_input(0, &one(CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::ScreenBrightness, value: 2 }]);
        // A flag frame not numbered 1 does not count (official app).
        let mut d = DX1_II.open();
        d.handle_input(0, &device_frame(CMD_WEB_FEATURE_FLAG, 1, 0, NEXT_HOME));
        assert_eq!(d.set(SettingId::Input, 0), Err(Error::NotReady(SettingId::Input)));
        // Nor does an answer to the 0x8400 read before this connect's echo.
        d.handle_input(0, &device_frame(CMD_KNOB_EVENT, 1, 1, KNOB_EVENTS));
        assert_eq!(d.set(SettingId::Input, 0), Err(Error::NotReady(SettingId::Input)));
    }

    #[test]
    fn standby_and_the_device_menu_block_writes() {
        let mut wire = connect(Sim { state: 2, ..Sim::new() });
        let d = &mut wire.driver;
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotAllowed { .. })));
        d.handle_input(0, &one(CMD_STATE, STATE_WORKING));
        assert!(d.set(SettingId::DigitalFilter, 1).is_ok());
        d.handle_input(0, &one(CMD_STATE, 3));
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn reads_versions_and_balance_as_the_official_app_does() {
        assert_eq!(decimal_version(0x0319).as_deref(), Some("3.19"));
        assert_eq!(decimal_version(0x0500).as_deref(), Some("5.00"));
        assert_eq!(decimal_version(0x1_0319).as_deref(), Some("103.19"));
        assert_eq!(decimal_version(0x031A), None);
        assert_eq!(decimal_version(0), None);
        assert_eq!(uac_version(0x2319_1619).as_deref(), Some("16.19.23.19"));
        assert_eq!(uac_version(0x2292_1592).as_deref(), Some("15.92.22.92"));
        assert_eq!(uac_version(0x1619_2319), None);
        assert_eq!((balance_code(-5), balance_code(95)), (1, 38));
        assert_eq!((balance_tenths(20), balance_tenths(19), balance_tenths(39)), (Some(5), Some(-95), None));
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut wire = connect(Sim { eq_bits: 7, ..Sim::new() });
        let mut all: Vec<Request> = wire.sent.iter().map(|(_, r)| r.clone()).collect();
        let d = &mut wire.driver;
        for spec in DX1_II.settings {
            let values: Vec<i32> = match spec.kind {
                SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
                SettingKind::Toggle => vec![1, 0, 1],
                SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).collect(),
                SettingKind::Mask { bits, .. } => {
                    bits.iter().map(|b| b.value).chain([spec.kind.mask_bits() as i32, 0, -1]).collect()
                }
                SettingKind::Status(_) => vec![0, 1],
            };
            for v in values {
                if let Ok(r) = d.set(spec.id, v) {
                    all.extend(r);
                }
            }
        }
        for action in d.actions() {
            for choice in action.choices.iter().map(|c| c.value).chain([3, -1]) {
                if let Ok(r) = d.act(action.id, choice) {
                    all.extend(r);
                }
            }
        }
        d.set(SettingId::EqPreset, 0).unwrap();
        all.extend(d.set_eq(&DX1_II_EQ.default_eq()).unwrap());
        all.extend(d.keepalive().unwrap().requests);
        // TOPPING PEQ: the official editor's writes.
        let gain = |channel, gain_db| EqEdit::Band {
            channel,
            band: 0,
            change: crate::eq::BandChange { gain_db: Some(gain_db), ..Default::default() },
        };
        all.extend(d.live_eq(&[gain(crate::eq::EqChannel::Both, 3.0)]).unwrap());
        all.extend(d.live_eq(&[EqEdit::Preamp { channel: crate::eq::EqChannel::Right, db: 6.0 }]).unwrap());
        all.extend(d.live_eq_refresh());
        all.extend(d.save_eq(false).unwrap());
        all.extend(d.set_eq_separate(true).unwrap());
        all.extend(d.live_eq(&[gain(crate::eq::EqChannel::Left, -3.0)]).unwrap());
        all.extend(d.set_eq_separate(false).unwrap());
        all.extend(d.set_stereo_eq(&StereoEq::linked(&DX1_II_EQ.default_eq())).unwrap());
        assert!(d.delete_eq_preset(0).is_err());
        // Factory resets, firmware update, shutdown, the older line mode, volume, output, mute and balance, PEQ
        // create, delete, rename and the older saving, temporary preview, other models' commands.
        let forbidden = [
            0x7F00, 0x8106, 0x712E, 0x710B, 0x7139, 0x7138, 0x7109, 0x7127, 0x7101, 0x7111, 0x7112, 0x7135, 0x7136,
            0x1111, 0x8101, 0x7200, 0x7400, 0x7601, 0x7602, 0x7603, 0x8108, 0x110A, 0x110B, 0x110C, 0x110D, 0x110F,
            0x1110, 0x111B, 0x111C,
        ];
        for f in all.iter().map(sent) {
            if f.protocol_type == hid::WRITE_NACK {
                assert!(!forbidden.contains(&f.cmd), "wrote {:04X}", f.cmd);
                // TOPPING PEQ: the end of a flow only (never 1, the official temporary preview's start); a knob press
                // once or twice; the L/R mask of the three configs.
                assert!(f.cmd != CMD_CONFIG_SWITCH || f.data == 0, "{f:?}");
                assert!(f.cmd != CMD_KNOB_EVENT || matches!(f.data, 1 | 2), "{f:?}");
                assert!(f.cmd != cmd::EQ_UI || f.data <= 7, "{f:?}");
                // Of the output state, the state word, volumes and mutes; of the cycle ranges, the ranges.
                assert!(f.cmd != CMD_OUTPUT_STATE || (f.total, (2..=7).contains(&f.cur)) == (12, true), "{f:?}");
                assert!(f.cmd != CMD_CYCLE_RANGE || (f.total, (2..=7).contains(&f.cur)) == (7, true), "{f:?}");
                // Only the power button's values.
                assert!(f.cmd != CMD_STATE || matches!(f.data, 1 | 2), "{f:?}");
            } else {
                // No level meter reads (0x1120 is only ever the connect's write), no microphone writes as reads.
                assert!(
                    !(0x8110..=0x8111).contains(&f.cmd) && !(0x111E..=0x1120).contains(&f.cmd),
                    "read {:04X}",
                    f.cmd
                );
            }
        }
        // Microphone frames carry the CRC, as the official app sends them; no other frame does.
        for r in &all {
            let data = r.packet.data();
            let mic = (0x8110..=0x8112).contains(&sent(r).cmd);
            assert_eq!(data[11..13] != [0, 0], mic, "{data:02X?}");
        }
    }

    // TOPPING PEQ: the official PEQ editor (docs/protocols/topping/dx1-ii.md "PEQ 편집기").

    use crate::eq::{BandChange, EqChannel};

    fn band_edit(channel: EqChannel, band: usize, f: impl FnOnce(&mut BandChange)) -> EqEdit {
        let mut change = BandChange::default();
        f(&mut change);
        EqEdit::Band { channel, band, change }
    }

    /// Sent without waiting, as the official store's `sendRawCommand`.
    fn assert_sent_only(requests: &[Request]) {
        assert!(requests.iter().all(|r| r.reply.is_none() && r.retries == 0), "{requests:?}");
    }

    /// "Bass 1" selected and the PEQ on.
    fn editing() -> Wire<Sim> {
        connect(Sim { current: 0, eq_bits: 7, ..Sim::new() })
    }

    /// What one drag, its release and the save a while later send (`oG`/`oO`, `oV`/`o$`, `oX`): the value with its
    /// band's switch on both channels and the end of the flow; then the queued change with the switch; then the whole
    /// config without selecting the slot.
    #[test]
    fn writes_as_the_official_editor_edits() {
        let mut wire = editing();
        let d = &mut wire.driver;
        assert_eq!(
            d.eq_editing(),
            EqEditing {
                channels: true,
                band_switches: true,
                live: Some(EDITOR_LIVE),
                clipping_warning: true,
                preset_turns_on: true
            }
        );
        assert_eq!(EDITOR_LIVE, LiveEq { drag_ms: 30, settle_ms: 80, save_ms: 1200, refresh_ms: 150 });
        assert_eq!(d.eq_unavailable(), None);
        let stereo = d.stereo_eq().unwrap();
        assert!(!stereo.separate && !stereo.channels_differ());
        assert_eq!((stereo.left_on[..3].to_vec(), stereo.left.bands[1]), (vec![true, true, false], EMPTY));
        // A drag of band 2's gain (the editor's preview): value and switch, left then right, then `0x9E01` = 0.
        let preview = d.live_eq(&[band_edit(EqChannel::Both, 1, |c| c.gain_db = Some(3.0))]).unwrap();
        assert_eq!(frames(&preview), [(0x9203, 30), (0x9205, 1), (0x9208, 30), (0x920A, 1), (0x9E01, 0)]);
        assert_eq!(preview[0].packet.data(), hex("22 33 20 01 01 92 03 00 00 00 1E 00 00 66 77 00"));
        assert_eq!(preview[4].packet.data(), hex("22 33 20 01 01 9E 01 00 00 00 00 00 00 66 77 00"));
        assert_eq!(preview.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [0, 0, 0, 0, FLOW_END_MS]);
        assert_sent_only(&preview);
        // The release: the change the editor queued, with the band switched on (`o1`), and the end of the flow.
        let flush = band_edit(EqChannel::Both, 1, |c| {
            c.gain_db = Some(3.5);
            c.on = Some(true);
        });
        let flush = d.live_eq(&[flush]).unwrap();
        assert_eq!(
            frames(&flush),
            [(0x9203, 35), (0x9205, 1), (0x9208, 35), (0x920A, 1), (0x9205, 1), (0x920A, 1), (0x9E01, 0)]
        );
        // A band switched on alone; a value of a band that is off switches it on (its switch frame says 1).
        let on = d.live_eq(&[band_edit(EqChannel::Both, 2, |c| c.on = Some(true))]).unwrap();
        assert_eq!(frames(&on), [(0x9305, 1), (0x930A, 1), (0x9E01, 0)]);
        let freq = d.live_eq(&[band_edit(EqChannel::Both, 3, |c| c.freq_hz = Some(8000.0))]).unwrap();
        assert_eq!(frames(&freq), [(0x9402, 8000), (0x9405, 1), (0x9407, 8000), (0x940A, 1), (0x9E01, 0)]);
        // The preamp, above 0 dB: value and on flag per channel, no end of flow.
        let preamp = d.live_eq(&[EqEdit::Preamp { channel: EqChannel::Both, db: 3.0 }]).unwrap();
        assert_eq!(frames(&preamp), [(0x9C01, 0x02D3380C), (0x9C02, 1), (0x9C03, 0x02D3380C), (0x9C04, 1)]);
        assert_eq!(preamp[0].packet.data(), hex("22 33 20 01 01 9C 01 02 D3 38 0C 00 00 66 77 00"));
        // 150 ms after the last value: the PEQ state read.
        assert_eq!(frames(&d.live_eq_refresh()), [(cmd::MCU_EQ_ENABLE_STATE, 0)]);
        let all: Vec<Request> = [preview, flush, on, freq, preamp].concat();
        apply(&mut wire, all);
        let stored = wire.device.config(0);
        assert_eq!(stored.bands_l[1], peq::RawBand { enabled: true, filter: 1, gain: 35, freq_hz: 632, q: 7070 });
        assert_eq!(stored.bands_r[3], peq::RawBand { enabled: true, filter: 1, gain: 0, freq_hz: 8000, q: 7070 });
        assert_eq!((stored.preamp_l, stored.preamp_r), (0x02D3380C, 0x02D3380C));
        // The save 1.2 s after the last change (`oX`): no slot selection, the preamps and 11 bands, then 30 ms and
        // (the mask staying) 35 ms.
        let d = &mut wire.driver;
        let save = d.save_eq(false).unwrap();
        assert_eq!(save.len(), 4 + 10 * peq::BANDS);
        assert_eq!(
            frames(&save[..5]),
            [(0x9C01, 0x02D3380C), (0x9C02, 1), (0x9C03, 0x02D3380C), (0x9C04, 1), (0x9101, 4)]
        );
        let settles: Vec<u32> = save.iter().map(|r| r.settle_ms).filter(|&s| s > 0).collect();
        assert_eq!(settles, [vec![10; 5], vec![20 + 30 + 35]].concat());
        assert_sent_only(&save);
        // Nothing to store again, and none when leaving either.
        assert_eq!(d.save_eq(false), Ok(Vec::new()));
        assert_eq!(d.save_eq(true), Ok(Vec::new()));
        // An edit and the save when leaving the config (`oY`): the slot selected first.
        d.live_eq(&[band_edit(EqChannel::Both, 4, |c| c.q = Some(2.0))]).unwrap();
        let leave = d.save_eq(true).unwrap();
        assert_eq!((frames(&leave[..1]), leave[0].settle_ms), (vec![(cmd::SWITCH_MCU_CONFIG, 0)], 60));
        assert_eq!(leave.len(), 1 + 4 + 10 * peq::BANDS);
    }

    /// The official L+R / L/R switch (`oZ` with `setDeviceEqUiMode`) and the save's mask (`X2`).
    #[test]
    fn edits_the_channels_apart_with_the_l_r_mask() {
        let mut wire = editing();
        let d = &mut wire.driver;
        // L/R: the slot's bit of the mask.
        let apart = d.set_eq_separate(true).unwrap();
        assert_eq!(apart.len(), 1);
        assert_eq!(apart[0].packet.data(), hex("22 33 20 01 01 11 12 00 00 00 01 00 00 66 77 00"));
        assert!(d.stereo_eq().unwrap().separate);
        // The left channel alone.
        let left = d.live_eq(&[band_edit(EqChannel::Left, 0, |c| c.gain_db = Some(-2.0))]).unwrap();
        assert_eq!(frames(&left), [(0x9103, 0xFFFF_FFEC), (0x9105, 1), (0x9E01, 0)]);
        let right = d.live_eq(&[EqEdit::Preamp { channel: EqChannel::Right, db: -6.0 }]).unwrap();
        assert_eq!(frames(&right), [(0x9C03, 0x01009B95), (0x9C04, 1)]);
        let stereo = d.stereo_eq().unwrap();
        assert_eq!((stereo.left.bands[0].gain_db, stereo.right.bands[0].gain_db), (-2.0, 3.0));
        assert_eq!((stereo.left.preamp_db, stereo.right.preamp_db), (-3.0, -6.0));
        // The save keeps the bit (the channels differ): no mask frame.
        let save = d.save_eq(false).unwrap();
        assert!(frames(&save).iter().all(|&(c, _)| c != cmd::EQ_UI));
        apply(&mut wire, [apart, left, right, save].concat());
        assert_eq!(wire.device.eq_ui, 1);
        // Back to L+R while they differ: the left channel over the right, stored with the slot selected (the save sends
        // the mask), then the mask once more.
        let d = &mut wire.driver;
        let merge = d.set_eq_separate(false).unwrap();
        let sent_frames = frames(&merge);
        assert_eq!(sent_frames[0], (cmd::SWITCH_MCU_CONFIG, 0));
        assert_eq!(sent_frames[1..5], [(0x9C01, 0x016A77C4), (0x9C02, 1), (0x9C03, 0x016A77C4), (0x9C04, 1)]);
        assert_eq!(
            sent_frames[5 + 5..5 + 10],
            [(0x9106, 4), (0x9107, 150), (0x9108, 0xFFFF_FFEC), (0x9109, 7070), (0x910A, 1)]
        );
        assert_eq!(sent_frames[sent_frames.len() - 2..], [(cmd::EQ_UI, 0), (cmd::EQ_UI, 0)]);
        assert_eq!(merge[merge.len() - 2].settle_ms, SAVE_END_MS);
        apply(&mut wire, merge);
        assert_eq!(wire.device.eq_ui, 0);
        let stored = wire.device.config(0);
        assert_eq!((stored.bands_r[0], stored.preamp_r), (stored.bands_l[0], stored.preamp_l));
        let stereo = wire.driver.stereo_eq().unwrap();
        assert!(!stereo.separate && !stereo.channels_differ());
        // While they are alike: the mask alone.
        let d = &mut wire.driver;
        d.set_eq_separate(true).unwrap();
        assert_eq!(frames(&d.set_eq_separate(false).unwrap()), [(cmd::EQ_UI, 0)]);
    }

    #[test]
    fn writes_the_peq_only_when_the_official_editor_would() {
        let mut wire = connect(Sim { current: 0, ..Sim::new() });
        let d = &mut wire.driver;
        // The PEQ off: dacctl edits only the config in use.
        assert_eq!(d.eq_unavailable(), Some("turn the PEQ on first"));
        assert!(matches!(d.live_eq(&[]), Err(Error::NotAllowed { .. })));
        d.set(SettingId::EqEnabled, 1).unwrap();
        assert_eq!(d.eq_unavailable(), None);
        // PCM above 192 kHz and DSD: the official editor writes nothing (module 89198 `M`).
        for (rate, free) in [(192_000, true), (384_000, false), (2_822_400, false), (0, true)] {
            d.handle_input(0, &one(CMD_SAMPLING, rate));
            assert_eq!(d.eq_unavailable().is_none(), free, "{rate}");
        }
        // The official editor's ranges.
        let edit = |f: fn(&mut BandChange)| [band_edit(EqChannel::Left, 0, f)];
        assert!(matches!(d.live_eq(&edit(|c| c.q = Some(15.5))), Err(Error::InvalidEq(_))));
        assert!(matches!(d.live_eq(&edit(|c| c.freq_hz = Some(19.0))), Err(Error::InvalidEq(_))));
        assert!(matches!(
            d.live_eq(&[EqEdit::Preamp { channel: EqChannel::Both, db: 12.5 }]),
            Err(Error::InvalidEq(_))
        ));
        assert!(matches!(
            d.live_eq(&[band_edit(EqChannel::Both, 10, |c| c.on = Some(true))]),
            Err(Error::InvalidEq(_))
        ));
        assert!(d.live_eq(&[EqEdit::Preamp { channel: EqChannel::Both, db: 12.0 }]).is_ok());
        // No delete on this model (official `canDelete`).
        assert!(!d.deletes_eq_presets());
        assert_eq!(d.delete_eq_preset_unavailable(0), Some(DELETE_UNAVAILABLE));
        assert!(matches!(d.delete_eq_preset(0), Err(Error::NotAllowed { reason: DELETE_UNAVAILABLE, .. })));
        // The L/R switch needs the mask the device reported.
        let mut quiet = DX1_II.open();
        assert_eq!(quiet.set_eq_separate(true), Err(Error::NotReady(SettingId::EqPreset)));
    }

    /// The official product picture's knob (`triggerKnobAction`): `0x8400` = 1 or 2, 140 ms, the output state read.
    #[test]
    fn presses_the_knob_as_the_official_product_picture_does() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        assert_eq!(d.action_unavailable(ActionId::KnobPress), None);
        // The question names what the knob is set to: single press mute, double press nothing (the user's DX1 II).
        assert_eq!(d.action_confirmation(ActionId::KnobPress, 1).map(|c| c.title), Some("{choice}: Mute"));
        assert_eq!(d.action_confirmation(ActionId::KnobPress, 2).map(|c| c.title), Some("{choice}: No Function"));
        let press = d.act(ActionId::KnobPress, 1).unwrap();
        assert_eq!(press[0].packet.data(), hex("22 33 20 01 01 84 00 00 00 00 01 00 00 66 77 00"));
        assert_eq!((press[0].reply.is_none(), press[0].settle_ms), (true, KNOB_REREAD_MS));
        assert_eq!(sent(&press[1]), Frame::read(CMD_OUTPUT_STATE));
        assert!(press[1].is_reply(0, &real_frame(hid::READ_NACK, 12, 12, CMD_OUTPUT_STATE, 0)));
        assert_eq!(wire.run(press), 0);
        wire.wait(200);
        assert_eq!(wire.driver.value(SettingId::Mute), Some(1));
        let d = &mut wire.driver;
        assert_eq!(frames(&d.act(ActionId::KnobPress, 2).unwrap())[0], (CMD_KNOB_EVENT, 2));
        assert!(d.act(ActionId::KnobPress, 3).is_err());
        // Every function the official selector offers has its question.
        for choice in KNOB_FUNCTIONS {
            assert!(KNOB_PRESS_CONFIRMS.iter().any(|(f, c)| *f == choice.value && c.title.ends_with(choice.label)));
        }
        // A device that takes no press from an app, or whose knob functions are unknown.
        let mut d = DX1_II.open();
        d.handle_input(0, &one(CMD_WEB_FEATURE_FLAG, NEXT_HOME));
        assert!(d.action_unavailable(ActionId::KnobPress).is_some());
    }
}
