//! TOPPING DX1 II.
//!
//! Spec: `docs/protocols/topping/dx1-ii.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app's `legacy-8750` profile: announce the PC session, the protocol
//! agreement, read the PEQ switch and ask for the PEQ configs, then read the versions, the device state
//! and the web feature flag (`0x8107`). The flag picks one of two command sets: `0xC0` is the "Next" set
//! of current firmware; anything else, or no answer within 1.2 s, is the older set. Some command numbers
//! mean different things in the two sets, so nothing is written before the flag is known, and with the
//! older set only the settings both sets share (input, PCM filter, headphone gain) and the PEQ change.
//! A heartbeat goes out every second ([`Driver::keepalive`]); nothing is sent on disconnect.
//!
//! Most settings are not read by the official app: the device sends them by itself (what makes it do so
//! is unconfirmed), so a value shows once its frame has come.
//!
//! Supported with the Next set: input, mute, PCM filter, headphone gain, LO / HP balance, screen
//! brightness, auto screen-off, resident display, auto standby, remote control, the PEQ switch, the PEQ
//! slot (EQ1–EQ3), and writing the selected slot's 10 bands and preamp the way the official app saves one.
//! Left out: volume, output selection and PEQ routing, LO / OPT fixed 0 dB, OPT balance and input mode,
//! volume link and control target, scenes, standby, remote and knob button functions, cycle ranges, the
//! microphone and factory reset (docs/protocols/topping/dx1-ii.md).

use std::collections::{BTreeMap, VecDeque};

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, cmd, query, send};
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
/// How long the official app waits for the `0x8107` answer before taking the older set.
const FLAG_TIMEOUT_MS: u32 = 1200;
/// How long the official app waits for a Next group (`0x810A`) to arrive.
const GROUP_TIMEOUT_MS: u32 = 1800;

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

/// A queued step: a request, or a decision made when its turn comes.
#[derive(Debug)]
enum Step {
    Send(Request),
    /// After the `0x8107` read: take the older set if no flag came, then queue the reads of the set.
    ResolveFlag,
    /// Ask for the PEQ configs again unless they came (the official app's fallback after 1.2 s).
    AskForConfigs,
}

fn read(cmd: u16, settle_ms: u32) -> Step {
    Step::Send(send(Frame::read(cmd), LAYOUT, settle_ms))
}

fn ask(cmd: u16, timeout_ms: u32, retries: u8) -> Step {
    Step::Send(query(Frame::read(cmd), LAYOUT, cmd, timeout_ms, retries, 0))
}

fn write(cmd: u16, data: u32, settle_ms: u32) -> Request {
    send(Frame::write(cmd, data), LAYOUT, settle_ms)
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
    /// Whether a flag came since the `0x8107` read went out.
    flag_seen: bool,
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
    /// Updates learned outside `handle_input` (when no flag came), reported with the next input.
    pending: Vec<Update>,
    steps: VecDeque<Step>,
}

impl Dx1IiDriver {
    pub fn new() -> Dx1IiDriver {
        Dx1IiDriver { outputs: hid::Words::new(hid::Start::One, Some(OUTPUT_FRAMES)), ..Dx1IiDriver::default() }
    }

    /// The official app's reads after the software version: device state, firmware, the flag.
    fn queue_reads(&mut self) {
        self.flag_seen = false;
        self.steps.extend([
            ask(CMD_STATE, 1000, 1),
            ask(CMD_UAC_VERSIONS, 1000, 1),
            ask(CMD_WEB_FEATURE_FLAG, FLAG_TIMEOUT_MS, 0),
            Step::ResolveFlag,
        ]);
    }

    /// The rest of the official app's reads, once the command set is known.
    fn queue_set_reads(&mut self) {
        let mut steps = vec![
            read(CMD_OPT_LOCK, 0),
            read(CMD_USB_LOCK, 0),
            read(CMD_KNOB_EVENT, 0),
            read(CMD_DEVICE_ID, 0),
            ask(cmd::MCU_EQ_ENABLE_STATE, 1000, 1),
        ];
        if self.set == Some(CommandSet::Next) {
            steps.extend([
                ask(CMD_OUTPUT_STATE, GROUP_TIMEOUT_MS, 1),
                read(CMD_CYCLE_RANGE, 0),
                read(CMD_STATE, 0),
                read(CMD_REMOTE_ARROW, 0),
                read(CMD_REMOTE_MUTE, 0),
                read(CMD_KNOB_SINGLE, 0),
                read(CMD_KNOB_DOUBLE, 0),
                read(cmd::MCU_EQ_ENABLE_STATE, 0),
                ask(cmd::MCU_EQ_CURRENT_CONFIG, 1000, 1),
            ]);
        }
        steps.push(Step::AskForConfigs);
        for step in steps.into_iter().rev() {
            self.steps.push_front(step);
        }
    }

    fn resolve_flag(&mut self, updates: &mut Vec<Update>) {
        if !self.flag_seen && self.set.is_none() {
            self.take_set(CommandSet::Legacy, updates);
        }
        self.queue_set_reads();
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

    fn version(&mut self, data: u32, updates: &mut Vec<Update>) {
        if self.firmware.is_none()
            && let Some(text) = decimal_version(data)
        {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text));
        }
        // The official app's next reads; once per round, so that a version the device sends again does
        // not queue them twice.
        if self.steps.is_empty() {
            self.queue_reads();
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

    /// The official connect sequence (`legacy-8750`), then the hardware and software versions. The
    /// software version's answer queues the rest ([`Step`]).
    fn init_requests(&self) -> Vec<Request> {
        vec![
            write(cmd::CONNECT_STATE, 1, 100),
            write(cmd::AGREEMENT_CONFIG, 1, 100),
            send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, 250),
            send(Frame::read(cmd::UPLOAD), LAYOUT, 0),
            query(Frame::read(cmd::HARDWARE_VERSION), LAYOUT, cmd::HARDWARE_VERSION, 1000, 1, 0),
            query(Frame::read(cmd::SOFTWARE_VERSION), LAYOUT, cmd::SOFTWARE_VERSION, 1000, 2, 0),
        ]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        let Some(frame) = hid::parse(report) else { return Vec::new() };
        let single = frame.total == 1 && frame.cur <= 1;
        let mut updates = std::mem::take(&mut self.pending);
        match frame.cmd {
            cmd::SOFTWARE_VERSION if single => self.version(frame.data, &mut updates),
            CMD_UAC_VERSIONS if single => self.uac_versions(frame.data, &mut updates),
            CMD_WEB_FEATURE_FLAG => {
                // Only a single frame numbered 1 counts, as in the official app.
                if frame.total == 1 && frame.cur == 1 && FLAG_TYPES.contains(&frame.protocol_type) {
                    let set = match frame.data {
                        NEXT_HOME => Some(CommandSet::Next),
                        0x80 | 0x40 => Some(CommandSet::Legacy),
                        _ => None,
                    };
                    if let Some(set) = set {
                        self.flag_seen = true;
                        self.take_set(set, &mut updates);
                    }
                }
            }
            // The older set's handler ignores 0.
            CMD_STATE if single && frame.data != 0 => self.state = Some(frame.data),
            CMD_OUTPUT_STATE => self.output_frame(&frame),
            cmd::UPLOAD => {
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

    fn take_requests(&mut self) -> Vec<Request> {
        while let Some(step) = self.steps.pop_front() {
            match step {
                Step::Send(request) => return vec![request],
                Step::ResolveFlag => {
                    // What this learns (the older set's warning) goes out with the next input.
                    let mut updates = Vec::new();
                    self.resolve_flag(&mut updates);
                    self.pending.extend(updates);
                }
                Step::AskForConfigs => {
                    if self.configs.is_none() && !self.upload.in_progress() {
                        return vec![query(Frame::read(cmd::UPLOAD), LAYOUT, cmd::UPLOAD, 2000, 0, 0)];
                    }
                }
            }
        }
        Vec::new()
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
    use crate::devices::topping::testing::{Exchange, device_frame, device_words, hex, run, run_init, sent};
    use crate::eq::FilterType;

    /// A device single-value frame, numbered 1 as the official Next handler requires.
    fn one(cmd: u16, data: u32) -> Vec<u8> {
        device_frame(cmd, 1, 1, data)
    }

    /// A simulated DX1 II for flow tests. Its state is invented; replies follow the official parsers'
    /// layouts (docs/protocols/topping/dx1-ii.md). When the device sends its settings is unconfirmed:
    /// this one sends them after the `0x7100` read.
    struct Sim {
        /// `0x8107` answer; `None` answers nothing.
        flag: Option<u32>,
        state: u32,
        settings: BTreeMap<u16, u32>,
        output: [u32; 12],
        configs: Vec<PeqConfig>,
        current: u32,
        eq_bits: u32,
    }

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

    impl Sim {
        fn new() -> Sim {
            let settings = BTreeMap::from([
                (CMD_INPUT, 1),           // OPT
                (CMD_FILTER, 4),          // F-5
                (CMD_GAIN, 1),            // high
                (CMD_BRIGHTNESS, 1),      // L-2
                (CMD_AUTO_SCREEN_OFF, 2), // 30 s
                (CMD_DISPLAY_MODE, 1),    // sample rate
                (CMD_AUTO_STANDBY, 0),    // 5 min
                (CMD_REMOTE_DISABLE, 1),  // remote off
                (CMD_ANALOG_BALANCE, 22), // R 1.5 dB
            ]);
            let mut output = [0u32; 12];
            output[0] = 2; // protocol 2
            output[1] = 7 | 2 << 6; // LO + HP + OPT, PEQ on both
            output[2..6].copy_from_slice(&[690, 690, 690, 990]);
            Sim {
                flag: Some(NEXT_HOME),
                state: STATE_WORKING,
                settings,
                output,
                configs: vec![config("EQ1", 30), config("EQ2", -20), config("EQ3", 0)],
                current: 1,
                eq_bits: 4 | 2 | 1,
            }
        }

        fn upload(&self) -> Vec<Vec<u8>> {
            let mut out =
                vec![device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32), device_frame(cmd::UPLOAD, 2, 1, 0)];
            for c in &self.configs {
                out.extend(device_words(cmd::UPLOAD, &c.words()[..74], 0));
            }
            out
        }

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            if f.protocol_type == hid::WRITE_NACK {
                return self.write(f);
            }
            match f.cmd {
                cmd::MCU_EQ_ENABLE_STATE => vec![one(f.cmd, self.eq_bits)],
                cmd::UPLOAD => self.upload(),
                cmd::HARDWARE_VERSION => vec![one(f.cmd, 0x0100)],
                cmd::SOFTWARE_VERSION => vec![one(f.cmd, 0x0319)],
                CMD_STATE => {
                    let mut out = vec![one(CMD_STATE, self.state)];
                    out.extend(self.settings.iter().map(|(&c, &v)| one(c, v)));
                    out
                }
                CMD_UAC_VERSIONS => vec![one(f.cmd, 0x2319_1619)],
                CMD_WEB_FEATURE_FLAG => self.flag.map(|v| one(f.cmd, v)).into_iter().collect(),
                CMD_OUTPUT_STATE => device_words(f.cmd, &self.output, 1),
                CMD_CYCLE_RANGE => device_words(f.cmd, &[1, 0x70, 7, 7, 0xFF, 0xF, 7], 1),
                cmd::MCU_EQ_CURRENT_CONFIG => vec![one(f.cmd, self.current)],
                _ => vec![one(f.cmd, 0)],
            }
        }

        fn write(&mut self, f: Frame) -> Vec<Vec<u8>> {
            match f.cmd {
                cmd::SWITCH_MCU_CONFIG => {
                    if f.data == u32::MAX {
                        self.eq_bits = 4;
                    } else {
                        self.current = f.data;
                        self.eq_bits = 7;
                    }
                    vec![one(f.cmd, f.data)]
                }
                cmd::MCU_EQ_CURRENT_CONFIG => {
                    self.current = f.data;
                    self.eq_bits = 7;
                    vec![one(f.cmd, f.data)]
                }
                CMD_OUTPUT_STATE => {
                    self.output[usize::from(f.cur) - 1] = f.data;
                    device_words(f.cmd, &self.output, 1)
                }
                c if (0x9101..=0x9B0A).contains(&c) => {
                    let (band, param) = (usize::from((c >> 8) as u8 & 0x0F) - 1, (c & 0xFF) as u8);
                    let config = &mut self.configs[self.current as usize];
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
                peq::CMD_PREAMP_L => {
                    self.configs[self.current as usize].preamp_l = f.data;
                    Vec::new()
                }
                peq::CMD_PREAMP_R => {
                    self.configs[self.current as usize].preamp_r = f.data;
                    Vec::new()
                }
                c if self.settings.contains_key(&c) => {
                    self.settings.insert(c, f.data);
                    vec![one(c, f.data)]
                }
                _ => Vec::new(),
            }
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = DX1_II.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    /// [`run`] without insisting on replies: a query the device does not answer is passed over, as the
    /// runner does after its timeout.
    fn run_lenient(d: &mut dyn Driver, sim: &mut Sim) -> Exchange {
        let mut sent = Vec::new();
        let mut updates = Vec::new();
        let mut queue: VecDeque<Request> = d.init_requests().into();
        while let Some(request) = queue.pop_front() {
            for reply in sim.answer(request.packet.data()) {
                updates.extend(d.handle_input(0, &reply));
            }
            sent.push(request);
            for next in d.take_requests().into_iter().rev() {
                queue.push_front(next);
            }
        }
        Exchange { sent, updates }
    }

    fn frames(requests: &[Request]) -> Vec<(u16, u32)> {
        requests.iter().map(sent).map(|f| (f.cmd, f.data)).collect()
    }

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

    #[test]
    fn connects_in_the_official_order() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), NEXT_CONNECT);
        // Frames as the official app sends them, shifted.
        assert_eq!(ex.sent[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[2].packet.data(), hex("22 33 10 01 01 12 04 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[3].packet.data(), hex("22 33 10 01 01 11 06 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[8].packet.data(), hex("22 33 10 01 01 81 07 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[..4].iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [100, 100, 250, 0]);
        assert_eq!(ex.sent[8].timeout_ms, 1200);
        assert!(ex.updates.contains(&Update::Firmware("3.19".into())));
        assert_eq!(d.firmware(), Some("16.19.23.19"));
        let values: Vec<_> = DX1_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::Input, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::DigitalFilter, Some(4)),
                (SettingId::Gain, Some(1)),
                (SettingId::Balance, Some(15)),
                (SettingId::ScreenBrightness, Some(1)),
                (SettingId::ScreenTimeout, Some(30)),
                (SettingId::ResidentDisplay, Some(1)),
                (SettingId::AutoStandby, Some(5)),
                (SettingId::RemoteControl, Some(0)),
            ]
        );
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.bands.len(), eq.bands[0]), (Some(1), 10, EqBand::peaking(1000.0, 1.41, -2.0)));
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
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
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let frame = |d: &mut Box<dyn Driver>, id, value| {
            let requests = d.set(id, value).unwrap();
            assert_eq!(requests.len(), 1);
            requests[0].packet.data().to_vec()
        };
        assert_eq!(frame(&mut d, SettingId::Input, 0), hex("22 33 20 01 01 7B 00 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::DigitalFilter, 7), hex("22 33 20 01 01 73 00 00 00 00 07 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Gain, 0), hex("22 33 20 01 01 75 00 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, -95), hex("22 33 20 01 01 81 0B 00 00 00 13 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, 25), hex("22 33 20 01 01 81 0B 00 00 00 18 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, 0), hex("22 33 20 01 01 81 0B 00 00 00 00 00 00 66 77 00"));
        assert_eq!(
            frame(&mut d, SettingId::ScreenBrightness, 2),
            hex("22 33 20 01 01 7A 00 00 00 00 02 00 00 66 77 00")
        );
        assert_eq!(frame(&mut d, SettingId::ScreenTimeout, 5), hex("22 33 20 01 01 7D 00 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::ScreenTimeout, 0), hex("22 33 20 01 01 7D 00 00 00 00 04 00 00 66 77 00"));
        assert_eq!(
            frame(&mut d, SettingId::ResidentDisplay, 0),
            hex("22 33 20 01 01 81 09 00 00 00 00 00 00 66 77 00")
        );
        assert_eq!(frame(&mut d, SettingId::AutoStandby, 1), hex("22 33 20 01 01 79 00 00 00 00 05 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::AutoStandby, 10), hex("22 33 20 01 01 79 00 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::AutoStandby, 0), hex("22 33 20 01 01 79 00 00 00 00 04 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::RemoteControl, 1), hex("22 33 20 01 01 81 02 00 00 00 00 00 00 66 77 00"));
        // Mute: the mute frame (7 of 12) of the output state.
        assert_eq!(frame(&mut d, SettingId::Mute, 1), hex("22 33 20 0C 07 81 0A 00 00 00 01 00 00 66 77 00"));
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
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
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
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 3.0);
        // 0x1204: bit 1 when bit 2 says it is valid, bit 0 otherwise.
        d.handle_input(0, &one(cmd::MCU_EQ_ENABLE_STATE, 4 | 2));
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));
        d.handle_input(0, &one(cmd::MCU_EQ_ENABLE_STATE, 4 | 1));
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        d.handle_input(0, &one(cmd::MCU_EQ_ENABLE_STATE, 1));
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));
        // Another report id, or not a frame.
        assert_eq!(d.handle_input(1, &one(CMD_FILTER, 1)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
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
    }

    #[test]
    fn high_gain_waits_for_the_headphone_output() {
        let mut sim = Sim::new();
        sim.output[1] = OUT_LO | OUT_OPT;
        let (mut d, _) = connect(&mut sim);
        assert!(matches!(d.set(SettingId::Gain, 1), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn selects_peq_slots_as_the_next_selector_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00"));
        assert_eq!(frames(&requests), [(0x110E, u32::MAX), (0x1204, 0)]);
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        let requests = d.set(SettingId::EqPreset, 2).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 12 06 00 00 00 02 00 00 66 77 00"));
        assert_eq!(frames(&requests), [(0x1206, 2), (0x1204, 0), (0x1206, 0)]);
        // Choosing a slot turns the PEQ on, as the official selector does.
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(1), Some(2)));
        assert_eq!(frames(&d.set(SettingId::EqEnabled, 1).unwrap())[0], (0x1206, 2));
    }

    #[test]
    fn applies_an_eq_to_the_selected_slot_as_the_official_app_saves_it() {
        let mut sim = Sim::new();
        sim.configs[1].bands_l[0] = peq::RawBand { enabled: true, filter: 4, gain: -10, freq_hz: 105, q: 7070 };
        sim.configs[1].bands_r[0] = sim.configs[1].bands_l[0];
        // The 11th band, off, with values of its own: written back as read.
        sim.configs[1].bands_l[10] = peq::RawBand { freq_hz: 16000, ..peq::RawBand::OFF };
        sim.configs[1].bands_r[10] = sim.configs[1].bands_l[10];
        let (mut d, _) = connect(&mut sim);
        let mut eq = d.eq().unwrap();
        assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
        eq.preamp_db = -3.5;
        eq.bands[0].gain_db = -2.5;
        eq.bands[1] = EqBand::peaking(1000.0, 1.41, 3.0);
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(sent(&requests[0]), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        assert_eq!(requests.len(), 1 + 4 + 10 * peq::BANDS);
        // The official timing for this model: 60 ms after the slot, 10 ms after every second band, 20 ms
        // at the end.
        let settles: Vec<u32> = requests.iter().map(|r| r.settle_ms).filter(|&s| s > 0).collect();
        assert_eq!(settles, [vec![60], vec![10; 5], vec![20]].concat());
        run(d.as_mut(), requests, |data| sim.answer(data));
        let stored = &sim.configs[1];
        assert_eq!(stored.preamp_l, 0x0156310D);
        assert_eq!(stored.bands_l[0], peq::RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
        assert_eq!(stored.bands_r[1], peq::RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 });
        assert_eq!(stored.bands_r[2], peq::RawBand::OFF);
        assert_eq!(stored.bands_l[10], peq::RawBand { freq_hz: 16000, ..peq::RawBand::OFF });
        assert_eq!(stored.name, "EQ2");
        let shown = d.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db, shown.bands[1].gain_db), (Some(1), -3.5, 3.0));
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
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
        let mut sim = Sim::new();
        sim.configs[1].bands_r[0].gain = 10;
        sim.configs[2].bands_l[10] = peq::RawBand { enabled: true, gain: 20, ..peq::RawBand::OFF };
        sim.configs[2].bands_r[10] = sim.configs[2].bands_l[10];
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("EQ2"))));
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
        sim.settings.insert(CMD_OUTPUT_LEGACY, 0);
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), NEXT_CONNECT[..14]);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("older command set"))));
        assert_eq!(d.value(SettingId::DigitalFilter), Some(4));
        assert_eq!(d.value(SettingId::ResidentDisplay), Some(1));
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
        assert_eq!(sent(&d.set(SettingId::Input, 0).unwrap()[0]), Frame::write(CMD_INPUT, 0));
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
    fn no_flag_means_the_older_command_set() {
        let mut sim = Sim { flag: None, ..Sim::new() };
        let mut d = DX1_II.open();
        let ex = run_lenient(d.as_mut(), &mut sim);
        assert_eq!(ex.frames(), NEXT_CONNECT[..14]);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("older command set"))));
        assert!(matches!(d.set(SettingId::ScreenBrightness, 1), Err(Error::NotAllowed { .. })));
        assert!(d.set(SettingId::DigitalFilter, 1).is_ok());
    }

    #[test]
    fn asks_for_the_peq_configs_again_when_none_came() {
        let mut sim = Sim::new();
        let mut d = DX1_II.open();
        let mut first = true;
        let ex = run_init(d.as_mut(), |data| {
            // The device ignores the first upload request.
            if hid::parse(data).unwrap().cmd == cmd::UPLOAD && std::mem::take(&mut first) {
                return Vec::new();
            }
            sim.answer(data)
        });
        assert_eq!(ex.frames().last(), Some(&(cmd::UPLOAD, 0)));
        assert!(d.eq().is_some());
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
    }

    #[test]
    fn standby_and_the_device_menu_block_writes() {
        let mut sim = Sim { state: 2, ..Sim::new() };
        let (mut d, _) = connect(&mut sim);
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotAllowed { .. })));
        d.handle_input(0, &one(CMD_STATE, STATE_DISPLAY_OFF));
        assert!(d.set(SettingId::DigitalFilter, 1).is_ok());
        d.handle_input(0, &one(CMD_STATE, 3));
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn reads_versions_and_balance_as_the_official_app_does() {
        assert_eq!(decimal_version(0x0319).as_deref(), Some("3.19"));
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
        let mut sim = Sim::new();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in DX1_II.settings {
            let values: Vec<i32> = match spec.kind {
                SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
                SettingKind::Toggle => vec![0, 1],
                SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).collect(),
            };
            for v in values {
                if let Ok(r) = d.set(spec.id, v) {
                    ex.sent.extend(r);
                }
            }
        }
        d.set(SettingId::EqPreset, 0).unwrap();
        ex.sent.extend(d.set_eq(&DX1_II_EQ.default_eq()).unwrap());
        ex.sent.extend(d.keepalive().unwrap().requests);
        // Factory resets, firmware update, scenes, shutdown, line mode, the older volume, output, mute and
        // balance, OPT balance, PEQ create/delete/rename/save, temporary preview, microphone, button
        // functions, and writes to what is only read (state = standby, knob event = a press).
        let forbidden = [
            0x7F00, 0x8106, 0x712E, 0x710B, 0x7700, 0x7800, 0x1111, 0x8101, 0x7200, 0x7400, 0x7601, 0x7602, 0x7603,
            0x8108, 0x810C, 0x110A, 0x110B, 0x110C, 0x110D, 0x110F, 0x1110, 0x111B, 0x111C, 0x9E01, 0x8110, 0x8111,
            0x8112, 0x810D, 0x810E, 0x810F, 0x8200, 0x8300, 0x7100, 0x8400,
        ];
        for f in ex.sent.iter().map(sent) {
            if f.protocol_type == hid::WRITE_NACK {
                assert!(!forbidden.contains(&f.cmd), "wrote {:04X}", f.cmd);
                // Of the output state, only the mute frame.
                assert!(f.cmd != CMD_OUTPUT_STATE || f.cur == OUT_MUTE_FRAME, "wrote 810A frame {}", f.cur);
            }
        }
    }
}
