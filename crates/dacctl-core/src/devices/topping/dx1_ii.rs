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
//! Supported with the Next set: input, mute, PCM filter, headphone gain, LO / HP balance, screen
//! brightness, auto screen-off, resident display, auto standby, remote control, the PEQ switch, the PEQ
//! slot (EQ1–EQ3), and writing the selected slot's 10 bands and preamp the way the official app saves one.
//! Left out: volume, output selection and PEQ routing, LO / OPT fixed 0 dB, OPT balance and input mode,
//! volume link and control target, scenes, standby, remote and knob button functions, cycle ranges, the
//! microphone and factory reset (docs/protocols/topping/dx1-ii.md).

use std::cell::Cell;
use std::collections::BTreeMap;

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Sequence, cmd, send};
use super::peq::{self, ConfigUpload, PeqConfig};

const LAYOUT: Layout = Layout::Shifted;

// DX1 II commands (official constant tables: module 2833, and the Next controller's in module 39406).
// The 0x71xx–0x84xx numbers are this model's own.
const CMD_DEVICE_ID: u16 = 0x1203;
/// Device state (working, standby, menu …). dacctl reads it and never writes it (a write is standby).
const CMD_STATE: u16 = 0x7100;
const CMD_FILTER: u16 = 0x7300;
/// Older set: the output (0 headphone, 1 line out, 2 all). Read only, to know when high gain is off.
const CMD_OUTPUT_LEGACY: u16 = 0x7400;
const CMD_GAIN: u16 = 0x7500;
/// Means different things in the two sets.
const CMD_AUTO_STANDBY: u16 = 0x7900;
/// Means different things in the two sets.
const CMD_BRIGHTNESS: u16 = 0x7A00;
const CMD_INPUT: u16 = 0x7B00;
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
const CMD_CYCLE_RANGE: u16 = 0x810D;
const CMD_REMOTE_ARROW: u16 = 0x810E;
const CMD_REMOTE_MUTE: u16 = 0x810F;
const CMD_KNOB_SINGLE: u16 = 0x8200;
const CMD_KNOB_DOUBLE: u16 = 0x8300;
/// Read: which knob presses the firmware can report. A write would press the knob; never sent.
const CMD_KNOB_EVENT: u16 = 0x8400;

/// `0x8107` value of firmware that speaks the Next set (official "nextHome").
const NEXT_HOME: u32 = 0xC0;
/// Protocol types the official app accepts for the `0x8107` answer.
const FLAG_TYPES: [u8; 4] = [hid::READ_NACK, hid::READ_ACK, hid::R_ACK, hid::WRITE_NACK];
/// Device states in which the official app allows changes: working, display off.
const STATE_WORKING: u32 = 1;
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

/// Output state frames (Next, numbered from 1).
const OUTPUT_FRAMES: u8 = 12;
const OUT_PROTOCOL: usize = 0;
const OUT_STATE: usize = 1;
const OUT_MUTE: usize = 6;
/// The frame number of the mute bits, for a write.
const OUT_MUTE_FRAME: u8 = 7;
/// Output mask bits of the state word.
const OUT_LO: u32 = 1;
const OUT_HP: u32 = 2;
const OUT_OPT: u32 = 4;
const OUT_FIXED_0DB: u32 = 1 << 3;
const OUT_LINKED: u32 = 1 << 4;
const OUT_TARGET_OPT: u32 = 1 << 5;
/// Mute bits.
const MUTE_ANALOG: u32 = 1;
const MUTE_OPT: u32 = 2;

/// PEQ slots (EQ1–EQ3) and the bands dacctl edits in each (the product's 10; configs keep 11 slots).
const SLOTS: usize = 3;
const BANDS: usize = 10;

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

/// The official app's names (English), F-1 to F-8.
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

/// The PEQ slots, as the official app and the device's display name them.
const CONFIGS: &[Choice] = &[choice(0, "eq1", "EQ1"), choice(1, "eq2", "EQ2"), choice(2, "eq3", "EQ3")];

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const DX1_II_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    spec(SettingId::Input, "Input", SettingKind::Choice(INPUTS)),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    spec(SettingId::DigitalFilter, "PCM Filter", SettingKind::Choice(PCM_FILTERS)),
    spec(SettingId::Gain, "Headphone Gain", SettingKind::Choice(GAINS)),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5dB" … "R 9.5dB"). The
    // LO / HP balance; the OPT output has its own, left out.
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Choice(BRIGHTNESS)),
    spec(SettingId::ScreenTimeout, "Auto Screen-off Time", SettingKind::Choice(SCREEN_TIMEOUTS)),
    spec(SettingId::ResidentDisplay, "Resident Display", SettingKind::Choice(RESIDENT_DISPLAYS)),
    spec(SettingId::AutoStandby, "Auto Standby", SettingKind::Choice(AUTO_STANDBY)),
    spec(SettingId::RemoteControl, "Remote Control", SettingKind::Toggle),
];

/// What dacctl changes on firmware with the older command set: what both sets write the same way.
const LEGACY_SETTINGS: [SettingId; 5] =
    [SettingId::Input, SettingId::DigitalFilter, SettingId::Gain, SettingId::EqEnabled, SettingId::EqPreset];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official app clamps them. dacctl writes no positive preamp and lets users choose peaking
/// bands only (filter types 2–5 are kept as read, see [`peq::FILTER_CODES`]). The device computes its own
/// coefficients; the sample rate is for drawing only.
static DX1_II_EQ: EqSpec = EqSpec {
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

fn open_dx1_ii() -> Box<dyn Driver> {
    Box::new(Dx1IiDriver::new())
}

/// TOPPING DX1 II (`docs/protocols/topping/dx1-ii.md`).
pub static DX1_II: DeviceModel = DeviceModel {
    id: "topping.dx1-ii",
    vendor: "TOPPING",
    name: "DX1 II",
    verified: false,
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
    /// The Next session reads were queued.
    next_reads: bool,
}

/// The official app's PEQ save timing for this model: 60 ms after selecting the slot, nothing after the
/// preamps, 10 ms after every second band and 20 ms at the end. The frames are the shared writer's.
fn retime_save(requests: &mut [Request]) {
    for (i, request) in requests.iter_mut().enumerate() {
        request.settle_ms = match i {
            0 => 60,
            1..=4 => 0,
            _ => {
                let (band, param) = ((i - 5) / 10, (i - 5) % 10);
                match (param, band) {
                    (9, b) if b == peq::BANDS - 1 => 20,
                    (9, b) if b % 2 == 1 => 10,
                    _ => 0,
                }
            }
        };
    }
}

/// A config as the 10-band EQ dacctl edits, when it can show one: both channels on and identical, a band
/// count of 10 or 11, and the 11th band off. `None` otherwise.
fn shown_eq(config: &PeqConfig, slot: u8) -> Option<Eq> {
    let tenth_free = !config.bands_l[BANDS].enabled && !config.bands_r[BANDS].enabled;
    if !matches!(config.filter_num, 10 | 11) || !tenth_free {
        return None;
    }
    PeqConfig { filter_num: BANDS as u8, ..config.clone() }.linked_eq(BANDS, slot)
}

/// Balance as the device stores it: 0 centre, 1–19 left, 20–38 right, in 0.5 dB steps.
fn balance_code(tenths: i32) -> u32 {
    let steps = tenths / 5;
    match steps {
        0 => 0,
        s if s < 0 => s.unsigned_abs(),
        s => 19 + s as u32,
    }
}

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

/// The firmware as the official app shows it, from `0x8105`: "UAC1.UAC2" (`0x23191619` → "16.19.23.19").
fn uac_version(data: u32) -> Option<String> {
    let (uac2, uac1) = (data >> 16, data & 0xFFFF);
    if uac2 & 0xF000 != 0x2000 || uac1 & 0xF000 != 0x1000 {
        return None;
    }
    Some(format!("{}.{}", decimal_version(uac1)?, decimal_version(uac2)?))
}

/// The Next output state block: the state word and the mute bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OutputState {
    state: u32,
    mute: u32,
}

impl OutputState {
    /// The block as the official parser checks it: protocol version 2, a state word with outputs and a
    /// PEQ route of 0–2, no headphone output with fixed 0 dB, and mute bits only.
    fn parse(words: &[u32]) -> Option<OutputState> {
        let (protocol, state, mute) = (words[OUT_PROTOCOL], words[OUT_STATE], words[OUT_MUTE]);
        let mask = state & 7;
        let valid = protocol & 0xFF == 2
            && state & !0xFF == 0
            && mask != 0
            && (state >> 6) & 3 <= 2
            && !(state & OUT_FIXED_0DB != 0 && mask & OUT_HP != 0)
            && mute & !3 == 0;
        valid.then_some(OutputState { state, mute })
    }

    fn analog_out(&self) -> bool {
        self.state & (OUT_LO | OUT_HP) != 0
    }

    fn opt_out(&self) -> bool {
        self.state & OUT_OPT != 0
    }

    fn linked_both(&self) -> bool {
        self.state & OUT_LINKED != 0 && self.analog_out() && self.opt_out()
    }

    /// The mute bit the volume knob and mute button act on (official app): the control target if its
    /// output is on, otherwise the output that is on.
    fn target_bit(&self) -> Option<u32> {
        let opt_target = self.state & OUT_TARGET_OPT != 0;
        match (opt_target, self.analog_out(), self.opt_out()) {
            (false, true, _) => Some(MUTE_ANALOG),
            (true, _, true) => Some(MUTE_OPT),
            (_, true, _) => Some(MUTE_ANALOG),
            (_, _, true) => Some(MUTE_OPT),
            _ => None,
        }
    }

    /// Whether the device counts as muted, as the official app shows it.
    fn muted(&self) -> bool {
        let analog = self.mute & MUTE_ANALOG != 0;
        let opt = self.mute & MUTE_OPT != 0;
        if self.state & OUT_FIXED_0DB != 0 {
            (!self.analog_out() || analog) && (!self.opt_out() || opt)
        } else if self.linked_both() {
            analog || opt
        } else {
            self.target_bit().is_some_and(|bit| self.mute & bit != 0)
        }
    }

    /// The mute bits after muting or unmuting the way the official mute button does.
    fn with_mute(&self, on: bool) -> Option<u32> {
        let set = |bits: u32, bit: u32, apply: bool| match (apply, on) {
            (false, _) => bits,
            (true, true) => bits | bit,
            (true, false) => bits & !bit,
        };
        if self.state & OUT_FIXED_0DB != 0 {
            let bits = set(self.mute, MUTE_ANALOG, self.analog_out());
            return Some(set(bits, MUTE_OPT, self.opt_out()));
        }
        if self.linked_both() {
            return Some(if on { MUTE_ANALOG | MUTE_OPT } else { 0 });
        }
        let bit = self.target_bit()?;
        Some(set(self.mute, bit, true))
    }
}

/// Driver for the DX1 II.
#[derive(Debug, Default)]
pub struct Dx1IiDriver {
    firmware: Option<String>,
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
    output: Option<OutputState>,
    outputs: hid::Words,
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
}

impl Dx1IiDriver {
    pub fn new() -> Dx1IiDriver {
        Dx1IiDriver { outputs: hid::Words::new(hid::Start::One, Some(OUTPUT_FRAMES)), ..Dx1IiDriver::default() }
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
    }

    /// An `0x8107` frame the official app accepts: `0xC0` starts the Next session (its reads once per
    /// connect), any other value is the older set (official app).
    fn flag(&mut self, data: u32, updates: &mut Vec<Update>) {
        let set = if data == NEXT_HOME { CommandSet::Next } else { CommandSet::Legacy };
        self.take_set(set, updates);
        if set == CommandSet::Next && !self.round.next_reads {
            self.round.next_reads = true;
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

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        let Some(set) = self.set else { return Err(Error::NotReady(id)) };
        if self.state.is_some_and(|s| s != STATE_WORKING && s != STATE_DISPLAY_OFF) {
            return Err(Error::NotAllowed {
                id,
                reason: "the DX1 II is in standby, busy, or showing its menu; wake it or leave the menu first",
            });
        }
        if set == CommandSet::Legacy && !LEGACY_SETTINGS.contains(&id) {
            return Err(Error::NotAllowed {
                id,
                reason: "this DX1 II firmware uses the older command set, where dacctl changes only the input, PCM filter, headphone gain and PEQ",
            });
        }
        Ok(())
    }

    fn raw(&self, cmd: u16, max: u32) -> Option<i32> {
        self.raw.get(&cmd).copied().filter(|&v| v <= max).map(|v| v as i32)
    }

    /// A setting's value from what the device sent, read as the current command set reads it.
    fn computed(&self, id: SettingId) -> Option<i32> {
        let next = self.set == Some(CommandSet::Next);
        match id {
            SettingId::EqEnabled => self.eq_enabled.map(i32::from),
            SettingId::EqPreset => self.current.map(i32::from),
            SettingId::Input => self.raw(CMD_INPUT, 1),
            SettingId::DigitalFilter => self.raw(CMD_FILTER, 7),
            SettingId::Gain => self.raw(CMD_GAIN, 1),
            SettingId::ResidentDisplay => self.raw(CMD_DISPLAY_MODE, 1),
            SettingId::RemoteControl => self.raw(CMD_REMOTE_DISABLE, 1).map(|v| 1 - v),
            _ if !next => None,
            SettingId::Mute => self.output.map(|o| i32::from(o.muted())),
            SettingId::Balance => self.raw.get(&CMD_ANALOG_BALANCE).and_then(|&c| balance_tenths(c)),
            SettingId::ScreenBrightness => self.raw(CMD_BRIGHTNESS, 2),
            SettingId::ScreenTimeout => self.raw(CMD_AUTO_SCREEN_OFF, 4).map(|i| SCREEN_OFF_SECONDS[i as usize]),
            SettingId::AutoStandby => {
                let code = self.raw.get(&CMD_AUTO_STANDBY)?;
                AUTO_STANDBY_CODES.iter().find(|(_, c)| c == code).map(|&(m, _)| m)
            }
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
        if self.firmware.is_none()
            && let Some(text) = decimal_version(data)
        {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text));
        }
    }

    fn uac_versions(&mut self, data: u32, updates: &mut Vec<Update>) {
        let Some(text) = uac_version(data) else { return };
        if self.firmware.as_deref() != Some(&text) {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text));
        }
    }

    fn output_frame(&mut self, frame: &Frame) {
        if frame.total != OUTPUT_FRAMES {
            return;
        }
        // The mute frame also comes alone when the device's mute button is pressed.
        if frame.cur == OUT_MUTE_FRAME
            && frame.data & !3 == 0
            && let Some(output) = &mut self.output
        {
            output.mute = frame.data;
        }
        if let Some(words) = self.outputs.push(frame)
            && let Some(output) = OutputState::parse(&words)
        {
            self.output = Some(output);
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
                Some(_) => format!(
                    "The DX1 II's PEQ config EQ{n} has separate left and right channels or uses an 11th band, so dacctl only shows its number. Edit it in the official app."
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
            self.eq_changed(updates);
        }
    }

    /// `0x1204`: the official app takes bit 1 when bit 2 says it is valid, bit 0 otherwise.
    fn eq_state(&mut self, data: u32) {
        self.eq_enabled = Some(if data & 4 != 0 { data & 2 != 0 } else { data & 1 != 0 });
    }

    fn eq_requests(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let next = self.set == Some(CommandSet::Next);
        let off = self.eq_enabled != Some(true);
        let read_back = |settle| send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, settle);
        let slot = match (id, value) {
            (SettingId::EqEnabled, 0) => {
                self.eq_enabled = Some(false);
                return Ok(vec![write(cmd::SWITCH_MCU_CONFIG, u32::MAX, 90), read_back(90)]);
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
            return Ok(vec![
                write(cmd::MCU_EQ_CURRENT_CONFIG, slot, 100),
                read_back(0),
                send(Frame::read(cmd::MCU_EQ_CURRENT_CONFIG), LAYOUT, 0),
            ]);
        }
        // The older set sends the selection twice when the PEQ was off.
        let mut out = Vec::new();
        if off {
            out.push(write(cmd::SWITCH_MCU_CONFIG, slot, 140));
        }
        let wait = if id == SettingId::EqEnabled { 170 } else { 240 };
        out.extend([write(cmd::SWITCH_MCU_CONFIG, slot, wait), read_back(120)]);
        Ok(out)
    }

    fn setting_request(&mut self, id: SettingId, value: i32) -> Result<Request, Error> {
        let single = |me: &mut Dx1IiDriver, cmd: u16, data: u32| {
            me.raw.insert(cmd, data);
            write(cmd, data, 0)
        };
        Ok(match id {
            SettingId::Input => single(self, CMD_INPUT, value as u32),
            SettingId::DigitalFilter => single(self, CMD_FILTER, value as u32),
            SettingId::Gain => {
                let hp_off = match self.set {
                    Some(CommandSet::Next) => self.output.is_some_and(|o| o.state & OUT_HP == 0),
                    _ => self.raw.get(&CMD_OUTPUT_LEGACY) == Some(&1),
                };
                if hp_off {
                    return Err(Error::NotAllowed { id, reason: "the headphone output is off" });
                }
                single(self, CMD_GAIN, value as u32)
            }
            SettingId::ScreenBrightness => single(self, CMD_BRIGHTNESS, value as u32),
            SettingId::ScreenTimeout => {
                let index =
                    SCREEN_OFF_SECONDS.iter().position(|&s| s == value).ok_or(Error::OutOfRange { id, value })?;
                single(self, CMD_AUTO_SCREEN_OFF, index as u32)
            }
            SettingId::ResidentDisplay => single(self, CMD_DISPLAY_MODE, value as u32),
            SettingId::AutoStandby => {
                let code =
                    AUTO_STANDBY_CODES.iter().find(|(m, _)| *m == value).ok_or(Error::OutOfRange { id, value })?.1;
                single(self, CMD_AUTO_STANDBY, code)
            }
            SettingId::RemoteControl => single(self, CMD_REMOTE_DISABLE, 1 - value as u32),
            SettingId::Balance => single(self, CMD_ANALOG_BALANCE, balance_code(value)),
            SettingId::Mute => {
                let output = self.output.as_mut().ok_or(Error::NotReady(id))?;
                let bits = output.with_mute(value == 1).ok_or(Error::NotAllowed { id, reason: "no output is on" })?;
                output.mute = bits;
                send(Frame::write(CMD_OUTPUT_STATE, bits).at(OUTPUT_FRAMES, OUT_MUTE_FRAME), LAYOUT, 0)
            }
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
            cmd::SOFTWARE_VERSION if single => self.version(frame.data, &mut updates),
            CMD_UAC_VERSIONS if single => self.uac_versions(frame.data, &mut updates),
            CMD_WEB_FEATURE_FLAG => {
                // Only a single frame numbered 1 counts, as in the official app.
                if frame.total == 1 && frame.cur == 1 && FLAG_TYPES.contains(&frame.protocol_type) {
                    self.flag(frame.data, &mut updates);
                }
            }
            // The answer to the `0x8400` read: the official app tells it from other `0x8400` frames by a read
            // protocol type. It never comes in the connect dump, and the device answers reads in order, so the
            // answer to the `0x8107` read, sent before, would have come first.
            CMD_KNOB_EVENT if single && frame.protocol_type < hid::WRITE_NACK => {
                if self.round.echoed && self.set.is_none() {
                    self.take_set(CommandSet::Legacy, &mut updates);
                }
            }
            // The older set's handler ignores 0.
            CMD_STATE if single && frame.data != 0 => self.state = Some(frame.data),
            CMD_OUTPUT_STATE => self.output_frame(&frame),
            cmd::UPLOAD => {
                self.round.upload_seen = true;
                if let Some(upload) = self.upload.push(&frame) {
                    // The header's second value is not the slot in use on this model (official app):
                    // the slot comes from `0x1206`.
                    self.configs = Some(upload.configs);
                    self.eq_changed(&mut updates);
                }
            }
            cmd::MCU_EQ_ENABLE_STATE if single => self.eq_state(frame.data),
            cmd::MCU_EQ_CURRENT_CONFIG if single => self.select(frame.data, &mut updates),
            cmd::SWITCH_MCU_CONFIG if single => {
                if frame.data == u32::MAX {
                    self.eq_enabled = Some(false);
                } else if frame.data < SLOTS as u32 {
                    self.eq_enabled = Some(true);
                    self.select(frame.data, &mut updates);
                }
            }
            CMD_INPUT | CMD_FILTER | CMD_GAIN | CMD_OUTPUT_LEGACY | CMD_AUTO_STANDBY | CMD_BRIGHTNESS
            | CMD_AUTO_SCREEN_OFF | CMD_REMOTE_DISABLE | CMD_DISPLAY_MODE | CMD_ANALOG_BALANCE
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
        let requests = match id {
            SettingId::EqEnabled | SettingId::EqPreset => self.eq_requests(id, value)?,
            _ => vec![self.setting_request(id, value)?],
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

    /// Writes the selected slot the way the official app saves one: select it (which also turns the PEQ
    /// on), then every value with its own frame, both channels alike. The 11th band is written back as
    /// read. Refused while the PEQ is off, so that saving never turns it on behind the user's back.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        DX1_II_EQ.validate(&peq::as_peaking(eq)).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        if self.eq_enabled == Some(false) {
            return Err(Error::NotAllowed { id: SettingId::EqEnabled, reason: "turn the PEQ on first" });
        }
        let current = self.current.ok_or(Error::EqNotReady)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let slot = configs.get_mut(usize::from(current)).ok_or(Error::EqNotReady)?;
        let old = slot.as_ref().ok_or(Error::EqNotReady)?;
        if shown_eq(old, current).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels or uses an 11th band; edit it in the official app"
                    .into(),
            ));
        }
        let mut config = old.with_eq(&DX1_II_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        config.bands_l[BANDS] = old.bands_l[BANDS];
        config.bands_r[BANDS] = old.bands_r[BANDS];
        config.filter_num = old.filter_num;
        let mut requests = peq::runtime_writes(LAYOUT, Some(current), &config);
        retime_save(&mut requests);
        *slot = Some(config);
        Ok(requests)
    }

    fn keepalive(&self) -> Option<Keepalive> {
        Some(Keepalive { interval_ms: HEARTBEAT_MS, requests: vec![write(cmd::HEARTBEAT, 1, 0)] })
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

    const CMD_SAMPLING: u16 = 0x1107;
    const CMD_OPT_MODE: u16 = 0x7C00;
    const CMD_OPT_BALANCE: u16 = 0x810C;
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

    /// A simulated DX1 II that behaves as the user's did (2026-12-07). `0x1101` makes it send its whole state
    /// (the connect dump, in the logged order); it answers reads only after what it is sending, in order, with
    /// the protocol types the real one used; a `0x1106` read makes it send the PEQ configs again; and it sends
    /// an all-zero report whenever it has nothing else. Its values are the real device's, cross-checked with
    /// the official app's screen; tests change them. That it echoes setting writes is assumed (the official
    /// Next controller waits for an echo).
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
            }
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
                c => self.value(c).map(|v| reply(hid::WRITE_NACK, v)).unwrap_or_default(),
            }
        }

        fn write(&mut self, f: Frame) -> Vec<Vec<u8>> {
            let echo = real_frame(hid::WRITE_NACK, f.total, f.cur, f.cmd, f.data);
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
                CMD_OUTPUT_STATE => {
                    self.output[usize::from(f.cur) - 1] = f.data;
                    group(hid::WRITE_NACK, f.cmd, &self.output, 1)
                }
                // L preamp, L on, R preamp, R on.
                c @ 0x9C01..=0x9C04 => {
                    self.configs[slot][[5, 4, 7, 6][usize::from(c - 0x9C01)]] = f.data;
                    Vec::new()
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
                    Vec::new()
                }
                c => match self.values.iter_mut().find(|(v, _)| *v == c) {
                    Some(value) => {
                        value.1 = f.data;
                        vec![echo]
                    }
                    None => Vec::new(),
                },
            }
        }
    }

    impl Device for Sim {
        fn receive(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(report).expect("a TOPPING frame");
            if f.protocol_type == hid::WRITE_NACK {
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
            Some(vec![0; 16])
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
        let values: Vec<_> = DX1_II.settings.iter().map(|s| d.value(s.id)).collect();
        assert_eq!(values, [0, 2, 0, 0, 4, 1, 0, 0, 10, 0, 0, 1].map(Some));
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
        assert_eq!(wire.frames_without(cmd::HEARTBEAT), NEXT_CONNECT);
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
                (SettingId::EqEnabled, Some(0)),
                (SettingId::EqPreset, Some(2)),
                (SettingId::Input, Some(0)),
                (SettingId::Mute, Some(0)),
                (SettingId::DigitalFilter, Some(4)),
                (SettingId::Gain, Some(1)),
                (SettingId::Balance, Some(0)),
                (SettingId::ScreenBrightness, Some(0)),
                (SettingId::ScreenTimeout, Some(10)),
                (SettingId::ResidentDisplay, Some(0)),
                (SettingId::AutoStandby, Some(0)),
                (SettingId::RemoteControl, Some(1)),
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
        assert_eq!(wire.frames_without(cmd::HEARTBEAT), NEXT_CONNECT);
        assert_eq!(warnings(&wire.updates), Vec::<&str>::new());
        assert_eq!(wire.driver.value(SettingId::ScreenTimeout), Some(10));
    }

    /// No flag at all: the older set once the answer to the `0x8400` read (sent after the `0x8107` read and
    /// answered after it) has come, well before the backstop.
    #[test]
    fn no_flag_means_the_older_command_set() {
        let mut wire = connect(Sim { flag: None, ..Sim::new() });
        assert!(wire.now < FLAG_BACKSTOP_TICKS * HEARTBEAT_MS);
        assert_eq!(wire.frames_without(cmd::HEARTBEAT), NEXT_CONNECT[..14]);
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
        let after: Vec<u16> = wire.frames()[before..].iter().map(|f| f.cmd).filter(|&c| c != cmd::HEARTBEAT).collect();
        assert_eq!(after, NEXT_READS);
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
        assert_eq!(wire.frames_without(cmd::HEARTBEAT), NEXT_CONNECT);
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
            wire.frames()[before..].iter().filter(|f| f.cmd != cmd::HEARTBEAT).map(|f| (f.cmd, f.data)).collect();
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

    /// Writes as the official Next setters send them: one frame each, write without acknowledgement.
    #[test]
    fn writes_next_settings_with_their_own_commands() {
        let mut wire = connect(Sim::new());
        let d = &mut wire.driver;
        let frame = |d: &mut Box<dyn Driver>, id, value| {
            let requests = d.set(id, value).unwrap();
            assert_eq!(requests.len(), 1);
            requests[0].packet.data().to_vec()
        };
        assert_eq!(frame(d, SettingId::Input, 1), hex("22 33 20 01 01 7B 00 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::DigitalFilter, 7), hex("22 33 20 01 01 73 00 00 00 00 07 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::Gain, 0), hex("22 33 20 01 01 75 00 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::Balance, -95), hex("22 33 20 01 01 81 0B 00 00 00 13 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::Balance, 25), hex("22 33 20 01 01 81 0B 00 00 00 18 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::Balance, 0), hex("22 33 20 01 01 81 0B 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::ScreenBrightness, 2), hex("22 33 20 01 01 7A 00 00 00 00 02 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::ScreenTimeout, 5), hex("22 33 20 01 01 7D 00 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::ScreenTimeout, 0), hex("22 33 20 01 01 7D 00 00 00 00 04 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::ResidentDisplay, 1), hex("22 33 20 01 01 81 09 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::AutoStandby, 1), hex("22 33 20 01 01 79 00 00 00 00 05 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::AutoStandby, 10), hex("22 33 20 01 01 79 00 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::AutoStandby, 0), hex("22 33 20 01 01 79 00 00 00 00 04 00 00 66 77 00"));
        assert_eq!(frame(d, SettingId::RemoteControl, 0), hex("22 33 20 01 01 81 02 00 00 00 01 00 00 66 77 00"));
        // Mute: the mute frame (7 of 12) of the output state.
        assert_eq!(frame(d, SettingId::Mute, 1), hex("22 33 20 0C 07 81 0A 00 00 00 01 00 00 66 77 00"));
        assert_eq!(d.value(SettingId::Mute), Some(1));
        assert_eq!(d.value(SettingId::Balance), Some(0));
        assert_eq!(d.value(SettingId::AutoStandby), Some(0));
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(
            d.set(SettingId::ScreenTimeout, 20),
            Err(Error::OutOfRange { id: SettingId::ScreenTimeout, value: 20 })
        );
        assert_eq!(d.set(SettingId::Volume, 0), Err(Error::Unsupported(SettingId::Volume)));
        assert_eq!(d.set(SettingId::Output, 1), Err(Error::Unsupported(SettingId::Output)));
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

    #[test]
    fn mutes_what_the_official_mute_button_mutes() {
        let state = |state: u32, mute: u32| OutputState { state, mute };
        // Analog target with analog outputs: the analog bit, OPT kept.
        assert_eq!(state(OUT_HP | OUT_OPT, MUTE_OPT).with_mute(true), Some(MUTE_ANALOG | MUTE_OPT));
        assert!(!state(OUT_HP | OUT_OPT, MUTE_OPT).muted());
        // OPT target.
        assert_eq!(state(OUT_LO | OUT_OPT | OUT_TARGET_OPT, 0).with_mute(true), Some(MUTE_OPT));
        // The target's output off: the output that is on.
        assert_eq!(state(OUT_OPT, 0).with_mute(true), Some(MUTE_OPT));
        // Volume link with both: both bits; muted when either is.
        assert_eq!(state(OUT_HP | OUT_OPT | OUT_LINKED, 0).with_mute(true), Some(3));
        assert!(state(OUT_HP | OUT_OPT | OUT_LINKED, MUTE_OPT).muted());
        // Fixed 0 dB: the bits of the outputs that are on; muted when all of them are.
        assert_eq!(state(OUT_LO | OUT_FIXED_0DB, 0).with_mute(true), Some(MUTE_ANALOG));
        assert!(state(OUT_LO | OUT_FIXED_0DB, MUTE_ANALOG).muted());
        assert_eq!(state(0, 0).with_mute(true), None);
        // The parser takes what the official one takes.
        let mut words = [0u32; 12];
        words[0] = 2;
        words[1] = OUT_HP;
        assert!(OutputState::parse(&words).is_some());
        words[1] = OUT_HP | OUT_FIXED_0DB;
        assert!(OutputState::parse(&words).is_none());
        words[1] = 0;
        assert!(OutputState::parse(&words).is_none());
        words[1] = OUT_LO | 3 << 6;
        assert!(OutputState::parse(&words).is_none());
        // The user's DX1 II (2026-12-07): protocol 2 with capability bits 0x0F, LO + HP + OPT, PEQ on both.
        let real = Sim::new().output;
        assert_eq!(OutputState::parse(&real), Some(state(0x87, 0)));
        assert!(!state(0x87, 0).muted());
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
        // at the end.
        let settles: Vec<u32> = requests.iter().map(|r| r.settle_ms).filter(|&s| s > 0).collect();
        assert_eq!(settles, [vec![60], vec![10; 5], vec![20]].concat());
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
        loud.preamp_db = 1.0;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        let mut eleven = eq.clone();
        eleven.bands.push(EMPTY);
        assert!(matches!(d.set_eq(&eleven), Err(Error::InvalidEq(_))));
        let mut shelf = eq.clone();
        shelf.bands[3].filter = FilterType::LowShelf;
        assert!(matches!(d.set_eq(&shelf), Err(Error::InvalidEq(m)) if m.contains("peaking")));
        // Saving selects the slot, which turns the PEQ on: refused while it is off.
        d.set(SettingId::EqEnabled, 0).unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::NotAllowed { id: SettingId::EqEnabled, .. })));
    }

    #[test]
    fn shows_configs_it_cannot_edit_read_only() {
        let mut sim = Sim { current: 1, eq_bits: 7, ..Sim::new() };
        let mut airy = sim.config(1);
        airy.bands_r[0].gain = 10;
        sim.set_config(1, &airy);
        let mut dynamic = sim.config(2);
        dynamic.bands_l[10] = peq::RawBand { enabled: true, gain: 20, ..peq::RawBand::OFF };
        dynamic.bands_r[10] = dynamic.bands_l[10];
        sim.set_config(2, &dynamic);
        let mut wire = connect(sim);
        assert_eq!(wire.driver.eq(), None);
        // Once, though the configs came twice.
        let w = warnings(&wire.updates);
        assert!(w.len() == 1 && w[0].contains("EQ2"), "{w:?}");
        let d = &mut wire.driver;
        assert!(matches!(d.set_eq(&DX1_II_EQ.default_eq()), Err(Error::InvalidEq(_))));
        // An 11th band in use.
        d.set(SettingId::EqPreset, 2).unwrap();
        assert_eq!(d.eq(), None);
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
        assert_eq!(wire.frames_without(cmd::HEARTBEAT), NEXT_CONNECT[..14]);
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
                SettingKind::Toggle => vec![0, 1],
                SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).collect(),
            };
            for v in values {
                if let Ok(r) = d.set(spec.id, v) {
                    all.extend(r);
                }
            }
        }
        d.set(SettingId::EqPreset, 0).unwrap();
        all.extend(d.set_eq(&DX1_II_EQ.default_eq()).unwrap());
        all.extend(d.keepalive().unwrap().requests);
        // Factory resets, firmware update, scenes, shutdown, line mode, the older volume, output, mute and
        // balance, OPT balance, PEQ create/delete/rename/save, temporary preview, microphone, button
        // functions, other models' commands, and writes to what is only read (state = standby, knob event =
        // a press).
        let forbidden = [
            0x7F00, 0x8106, 0x712E, 0x710B, 0x7139, 0x7138, 0x7109, 0x7127, 0x7101, 0x7111, 0x7112, 0x7135, 0x7136,
            0x7700, 0x7800, 0x1111, 0x8101, 0x7200, 0x7400, 0x7601, 0x7602, 0x7603, 0x8108, 0x810C, 0x110A, 0x110B,
            0x110C, 0x110D, 0x110F, 0x1110, 0x111B, 0x111C, 0x9E01, 0x8110, 0x8111, 0x8112, 0x810D, 0x810E, 0x810F,
            0x8200, 0x8300, 0x7100, 0x8400,
        ];
        for f in all.iter().map(sent) {
            if f.protocol_type == hid::WRITE_NACK {
                assert!(!forbidden.contains(&f.cmd), "wrote {:04X}", f.cmd);
                // Of the output state, only the mute frame.
                assert!(f.cmd != CMD_OUTPUT_STATE || f.cur == OUT_MUTE_FRAME, "wrote 810A frame {}", f.cur);
            } else {
                // No microphone session reads (0x1120 is only ever the connect's write).
                assert!(
                    !(0x8110..=0x8112).contains(&f.cmd) && !(0x111E..=0x1120).contains(&f.cmd),
                    "read {:04X}",
                    f.cmd
                );
            }
        }
    }
}
