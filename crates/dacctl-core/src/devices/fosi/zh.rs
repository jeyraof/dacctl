//! Fosi Audio ZH3 and ZH1, as the official Fosi Audio Control Center drives them: with the frames of the
//! Fosi XMOS HID protocol ([`super::hid`]), in the order and with the reply handling of the official ZH
//! pages, which differ from the DS3's. The ZH1 also takes PARAMETER frames in a second framing (`55 AA`) for
//! its settings and EQ mode; see [`param_frame`].
//!
//! Spec: `docs/protocols/fosi/hid.md`, `docs/protocols/fosi/zh3.md`, `docs/protocols/fosi/zh1.md`. Everything
//! here follows the official web app; none of it has been tried on a real device by dacctl.
//!
//! Requests are handed out one at a time ([`Driver::take_requests`]): what comes next depends on replies (the
//! selected mode, the band read-back), and the official app stops a change when a read-back does not match.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use crate::driver::{Driver, Error, Update};
use crate::eq::{Eq, EqBand, EqSpec};
use crate::model::{DeviceModel, SettingId, SettingKind};
use crate::transport::{Packet, ReplyMatch, Request};

use super::hid::{
    BYPASS, FILTER_CODES, FRAME_LEN, READ_RETRIES, REPLY_TIMEOUT_MS, REPORT_ID, RawBand, SYNC, bcd, cmd, frame,
    js_round,
};

/// Commands of the ZH tables that the DS3's table lacks.
pub mod zh_cmd {
    /// A reply with this command says that the device is in its boot (firmware update) state.
    pub const BOOT_STATUS: u8 = 0x0F;
    /// `→ [pid u16, vid u16, product, vendor, serial (16 bytes each)]`. Read at connect; dacctl keeps nothing.
    pub const GET_DEVICE_INFO: u8 = 0x8F;
}

/// Bands of every EQ mode (official `ka`).
pub const BANDS: usize = 8;
/// `GET_EQ_MODE` index that asks for the selected mode.
const CURRENT_MODE: u8 = 0xFF;
/// ZH3: the mode number past the device's modes that the official app also accepts (`ra`). It has no bands
/// and is never stored as the last preset; dacctl takes it as "no preset".
pub const NO_PRESET: u8 = 9;
/// ZH3: the most modes the official app takes (`D3`); it cuts off more.
const ZH3_MAX_MODES: u8 = 9;
/// ZH1: the most custom modes the official app takes after the built-in ones (`DU`).
const ZH1_MAX_CUSTOM: u8 = 6;
/// The official app's pause between the steps of its sequences (`runSequence`).
const STEP_GAP_MS: u32 = 20;
/// The pause the official pages give between choosing an EQ mode and reading it back (`readbackDelayMs`).
const MODE_READBACK_MS: u32 = 50;
/// How long the official app waits for a PARAMETER reply (`fm`).
const PARAM_REPLY_TIMEOUT_MS: u32 = 5000;

/// Which official ZH page drives the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// `zh3Store`: EQ only; the mode is chosen with `SET_EQ_MODE` and read with `GET_EQ_MODE FF`.
    Zh3,
    /// `zh1Store`: settings and the EQ mode in PARAMETER frames (`55 AA`), bands with `77` frames.
    Zh1,
}

/// How a ZH model speaks the protocol. Each model file defines one.
#[derive(Debug)]
pub struct ZhProfile {
    pub family: Family,
    /// Built-in modes the device must report for the model's `eq_preset` choices to be right.
    pub built_in_modes: u8,
    /// Mode counts (built-in and custom) the choices fit, `(min, max)`. Otherwise the driver leaves the EQ alone.
    pub total_modes: (u8, u8),
    /// Modes whose bands and gain the official app lets the user change.
    pub custom_modes: &'static [u8],
    /// Band frequencies and Q of the official reset, shown for bands that are off and have none.
    pub default_freqs: [f64; BANDS],
    pub default_q: f64,
}

/// The ZH1's PARAMETER addresses that dacctl reads and writes (official `rn`). The LED addresses of the same
/// table and the LED colour addresses are left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Param {
    RcaGain = 0,
    Output = 1,
    /// Index into 25, 50, 75, 100 %.
    Brightness = 2,
    /// Index into 5 s, 15 s, 30 s, 60 s, 2 min, 30 min, 60 min.
    ScreenTimeout = 3,
    Volume = 4,
    FilterMode = 5,
    /// `0` EQ off, `1`..`9` EQ on with mode `0`..`8`.
    PeqMode = 8,
}

impl Param {
    pub const ALL: [Param; 7] = [
        Param::RcaGain,
        Param::Output,
        Param::Brightness,
        Param::ScreenTimeout,
        Param::Volume,
        Param::FilterMode,
        Param::PeqMode,
    ];

    pub fn from_address(address: u8) -> Option<Param> {
        Param::ALL.into_iter().find(|p| *p as u8 == address)
    }

    /// The highest value the official page writes. Every lower value is one it writes too.
    pub const fn max(self) -> u8 {
        match self {
            Param::RcaGain => 1,
            Param::Output => 3,
            Param::Brightness => 3,
            Param::ScreenTimeout => 6,
            // The page's knob and slider: 0 to 99.
            Param::Volume => 99,
            Param::FilterMode => 7,
            Param::PeqMode => 9,
        }
    }

    /// The official page's pause between writing and reading back.
    const fn readback_ms(self) -> u32 {
        match self {
            Param::Volume | Param::RcaGain | Param::Output => 1000,
            Param::PeqMode => MODE_READBACK_MS,
            Param::Brightness | Param::ScreenTimeout | Param::FilterMode => 0,
        }
    }

    /// The setting a model shows for it.
    const fn setting(self) -> Option<SettingId> {
        match self {
            Param::RcaGain => Some(SettingId::Gain),
            Param::Output => Some(SettingId::Output),
            Param::Brightness => Some(SettingId::ScreenBrightness),
            Param::ScreenTimeout => Some(SettingId::ScreenTimeout),
            Param::Volume => Some(SettingId::Volume),
            Param::FilterMode => Some(SettingId::DigitalFilter),
            Param::PeqMode => None,
        }
    }

    fn of_setting(id: SettingId) -> Option<Param> {
        Param::ALL.into_iter().find(|p| p.setting() == Some(id))
    }

    /// The value the device takes for a setting's value: the brightness as the index of its step, the others
    /// as they are. `None` for a value the official page does not write.
    fn to_wire(self, value: i32) -> Option<u8> {
        let wire = match self {
            Param::Brightness if value % BRIGHTNESS_STEP == 0 => value / BRIGHTNESS_STEP - 1,
            Param::Brightness => return None,
            _ => value,
        };
        u8::try_from(wire).ok().filter(|&v| v <= self.max())
    }

    /// The setting's value for what the device reports.
    fn value_of(self, wire: u8) -> Option<i32> {
        let value = i32::from(wire);
        (wire <= self.max()).then_some(if self == Param::Brightness { (value + 1) * BRIGHTNESS_STEP } else { value })
    }
}

/// The official brightness steps are 25, 50, 75 and 100 %.
const BRIGHTNESS_STEP: i32 = 25;

/// The `55 AA` framing (official `zh1OtaStore`, which carries the ZH1's PARAMETER frames and its firmware
/// updates). dacctl builds PARAMETER frames only.
pub mod param {
    pub const HEAD: [u8; 2] = [0x55, 0xAA];
    /// Byte 2: the frame is for the XMOS (XU316) side (official `APP_VERSION`).
    pub const TARGET: u8 = 0x00;
    /// Bytes 3 and 4 of every frame of this framing.
    pub const COMMAND: u8 = 0xEE;
    pub const DATA_LENGTH: u8 = 0x39;
    /// Byte 5: the payload command. The framing's others (0x00 version, 0x01 to 0x03 update) are never sent.
    pub const PARAMETER: u8 = 0x10;
    /// Byte 6.
    pub const GET: u8 = 0;
    pub const SET: u8 = 1;
    /// The byte sum of bytes 0 to 61.
    pub const CHECKSUM_AT: usize = 62;
}

/// Byte sum, as the official app checks the `55 AA` frames.
pub fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |sum, &b| sum.wrapping_add(b))
}

/// The only `55 AA` frame dacctl builds: a PARAMETER GET of one value, or a SET of one value, at one of the
/// addresses of [`Param`]: `55 AA 00 EE 39 10 <00 GET | 01 SET> <address> 01 [value]`, zero-filled, the byte
/// sum of bytes 0 to 61 in byte 62. `None` for a value above what the official page writes.
pub fn param_frame(p: Param, set: Option<u8>) -> Option<Vec<u8>> {
    if set.is_some_and(|v| v > p.max()) {
        return None;
    }
    let mut data = vec![0; FRAME_LEN];
    data[..5].copy_from_slice(&[param::HEAD[0], param::HEAD[1], param::TARGET, param::COMMAND, param::DATA_LENGTH]);
    data[5] = param::PARAMETER;
    data[6] = if set.is_some() { param::SET } else { param::GET };
    data[7] = p as u8;
    data[8] = 1;
    if let Some(value) = set {
        data[9] = value;
    }
    data[param::CHECKSUM_AT] = checksum(&data[..param::CHECKSUM_AT]);
    Some(data)
}

/// A PARAMETER GET reply in the `55 AA` framing as the official app reads it: `(address, value)`. A value
/// of two bytes is one of them where the other is zero. `None` for anything else (a bad checksum, a SET
/// reply, a block of several values, another address).
pub fn parse_param(r: &[u8]) -> Option<(Param, u8)> {
    let head = [param::HEAD[0], param::HEAD[1]];
    if r.len() < FRAME_LEN || r[..2] != head || r[3] != param::COMMAND || r[4] != param::DATA_LENGTH {
        return None;
    }
    if r[param::CHECKSUM_AT] != checksum(&r[..param::CHECKSUM_AT]) || r[5] != param::PARAMETER || r[6] != param::GET {
        return None;
    }
    let p = Param::from_address(r[7])?;
    let value = match (p, r[8]) {
        (_, 1) => r[9],
        (Param::PeqMode, _) => return None,
        (_, 2) if r[9] == 0 => r[10],
        (_, 2) => r[9],
        _ => return None,
    };
    Some((p, value))
}

/// One step of the official sequences. Steps are turned into requests just before they are sent.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// A `77` read without payload.
    Read(u8),
    /// The gain and name of every mode, once the mode count is known.
    AllModes,
    Mode(u8),
    /// ZH3: `GET_EQ_MODE FF`, and the mode it must report after a change.
    CurrentMode(Option<u8>),
    /// Every band of the selected mode, if it has bands. With `verify`, the read-back that the official app
    /// compares with what it wrote before saving.
    Bands {
        verify: bool,
    },
    Band(u8, u8),
    /// ZH3: `SET_EQ_ENABLE`.
    EqSwitch(u8),
    /// ZH3: `SET_EQ_MODE`, without a reply.
    ChooseMode(u8),
    /// `SET_MODE_GAIN_AND_NAME` with the device's name for the mode, without a reply.
    Gain(u8, i32),
    /// `SET_EQ_PARAMS` with the band to write, without a reply.
    WriteBand(u8, u8),
    /// ZH3: `SET_AND_SAVE_EQ_MODE`.
    Save(u8),
    /// ZH1: PARAMETER GET, and the value it must report after a change.
    ParamGet(Param, Option<u8>),
    /// ZH1: PARAMETER SET, without a reply.
    ParamSet(Param, u8),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Pending {
    step: Step,
    settle_ms: u32,
}

const fn pending(step: Step, settle_ms: u32) -> Pending {
    Pending { step, settle_ms }
}

/// Gain and name of one EQ mode.
#[derive(Debug, Clone, PartialEq)]
struct ModeInfo {
    gain: i32,
    /// As the official app keeps it: UTF-8, without trailing zero bytes, trimmed. Written back with the gain.
    name: String,
}

fn feature_request(data: Vec<u8>, also: &[(usize, u8)], retries: u8, settle_ms: u32) -> Request {
    let mut bytes = vec![(0, SYNC), (1, data[1])];
    bytes.extend_from_slice(also);
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data },
        reply: Some(ReplyMatch::Feature { report_id: REPORT_ID, bytes }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries,
        settle_ms,
    }
}

/// A frame whose reply the official app does not read.
fn unanswered(data: Vec<u8>, settle_ms: u32) -> Request {
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data },
        reply: None,
        timeout_ms: 0,
        retries: 0,
        settle_ms,
    }
}

fn read(command: u8, payload: &[u8], also: &[(usize, u8)], settle_ms: u32) -> Request {
    feature_request(frame(command, payload), also, READ_RETRIES, settle_ms)
}

/// A PARAMETER GET, answered in an input report that names the address.
fn param_get(p: Param, settle_ms: u32) -> Request {
    let data = param_frame(p, None).expect("a GET has no value");
    let bytes = vec![
        (0, param::HEAD[0]),
        (1, param::HEAD[1]),
        (3, param::COMMAND),
        (4, param::DATA_LENGTH),
        (5, param::PARAMETER),
        (6, param::GET),
        (7, p as u8),
    ];
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data },
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes }),
        timeout_ms: PARAM_REPLY_TIMEOUT_MS,
        retries: 0,
        settle_ms,
    }
}

/// The device's band as written with [`cmd::SET_EQ_PARAMS`]: `[mode, band, type, freq, Q, bandwidth, gain]`.
fn band_payload(mode: u8, band: u8, b: &RawBand) -> Vec<u8> {
    let mut payload = vec![mode, band, b.filter_type];
    for v in [b.freq_hz, b.q, b.bandwidth, b.gain_db] {
        payload.extend_from_slice(&v.to_le_bytes());
    }
    payload
}

/// Whether a band read back is the band written, within the official app's tolerances.
fn read_back_matches(read: &RawBand, written: &RawBand) -> bool {
    let near = |a: f32, b: f32, tolerance: f32| (a - b).abs() <= tolerance;
    read.filter_type == written.filter_type
        && near(read.freq_hz, written.freq_hz, 1.0)
        && near(read.gain_db, written.gain_db, 0.11)
        && near(read.q, written.q, 0.11)
        && near(read.bandwidth, written.bandwidth, 0.01)
}

/// Driver for the Fosi Audio ZH3 and ZH1.
#[derive(Debug)]
pub struct ZhDriver {
    model: &'static DeviceModel,
    profile: &'static ZhProfile,
    pending: RefCell<VecDeque<Pending>>,
    /// Set when `GET_EQ_MODE FF` was handed out, until a `GET_EQ_MODE` reply answers it: the mode it must report.
    awaiting_current: Cell<Option<Option<u8>>>,
    /// Set when a PARAMETER read-back was handed out: the value it must report.
    awaiting_param: Cell<Option<(Param, u8)>>,
    /// A read-back did not match: the rest of the change is dropped.
    stop: bool,
    firmware: Option<String>,
    /// `(total, built-in)` as the official app keeps them.
    mode_count: Option<(u8, u8)>,
    modes: Vec<Option<ModeInfo>>,
    eq_on: Option<bool>,
    current_mode: Option<u8>,
    /// ZH1: the mode the EQ comes back with when it is turned on.
    last_mode: Option<u8>,
    bands: [Option<RawBand>; BANDS],
    bands_mode: Option<u8>,
    /// The bands of the change being applied, and the gain the device must report back (ZH3).
    targets: Option<(u8, [RawBand; BANDS])>,
    expect_gain: Option<(u8, i32)>,
    /// ZH3: the EQ switch the device must report after writing it.
    expect_switch: Option<bool>,
    /// ZH3: bands of the final read-back seen so far, as a bit set, while it is checked.
    verifying: Option<u8>,
    /// ZH1: PARAMETER values by address.
    params: [Option<u8>; 9],
    /// ZH1: the output the device last reported, for the warning about LO.
    heard_output: Option<u8>,
    boot_warned: bool,
}

impl ZhDriver {
    pub fn new(model: &'static DeviceModel, profile: &'static ZhProfile) -> Self {
        ZhDriver {
            model,
            profile,
            pending: RefCell::new(VecDeque::new()),
            awaiting_current: Cell::new(None),
            awaiting_param: Cell::new(None),
            stop: false,
            firmware: None,
            mode_count: None,
            modes: Vec::new(),
            eq_on: None,
            current_mode: None,
            last_mode: None,
            bands: [None; BANDS],
            bands_mode: None,
            targets: None,
            expect_gain: None,
            expect_switch: None,
            verifying: None,
            params: [None; 9],
            heard_output: None,
            boot_warned: false,
        }
    }

    fn zh1(&self) -> bool {
        self.profile.family == Family::Zh1
    }

    /// The device's mode count, if the model's choices fit it.
    fn total(&self) -> Option<u8> {
        let (total, built_in) = self.mode_count?;
        let (min, max) = self.profile.total_modes;
        (built_in == self.profile.built_in_modes && (min..=max).contains(&total)).then_some(total)
    }

    fn mode_label(&self, mode: u8) -> String {
        let choices = match self.model.setting(SettingId::EqPreset).map(|s| s.kind) {
            Some(SettingKind::Choice(choices)) => choices,
            _ => &[],
        };
        choices.iter().find(|c| c.value == i32::from(mode)).map_or_else(|| format!("mode {mode}"), |c| c.label.into())
    }

    /// The selected mode, when the model's choices have it (and on the ZH1, while the EQ is on).
    fn selected(&self) -> Option<u8> {
        let total = self.total()?;
        let mode = self.current_mode.filter(|&m| m < total)?;
        let offered = self.model.setting(SettingId::EqPreset).is_some_and(|s| s.accepts(i32::from(mode)));
        (offered && (!self.zh1() || self.eq_on == Some(true))).then_some(mode)
    }

    /// The selected mode and its bands, once all are read.
    fn current_raw(&self) -> Option<(u8, [RawBand; BANDS])> {
        let mode = self.selected()?;
        if self.bands_mode != Some(mode) {
            return None;
        }
        let mut out = [RawBand { filter_type: BYPASS, freq_hz: 0.0, q: 0.0, bandwidth: 0.0, gain_db: 0.0 }; BANDS];
        for (slot, band) in out.iter_mut().zip(self.bands) {
            *slot = band?;
        }
        Some((mode, out))
    }

    /// The bands dacctl shows: bands that are off as flat peaking bands, the others when their filter is one
    /// the official page offers and their values are in its ranges. `None` otherwise.
    fn shown_bands(&self, spec: &EqSpec, raw: &[RawBand; BANDS]) -> Option<Vec<EqBand>> {
        raw.iter()
            .enumerate()
            .map(|(i, b)| {
                let (freq, q, gain) = (f64::from(b.freq_hz), f64::from(b.q), f64::from(b.gain_db));
                if b.filter_type == BYPASS {
                    let freq = if spec.freq_hz.contains(freq) { freq } else { self.profile.default_freqs[i] };
                    let q = if spec.q.contains(q) { q } else { self.profile.default_q };
                    return Some(EqBand::peaking(freq, q, 0.0));
                }
                let filter = FILTER_CODES.iter().find(|(code, _)| *code == b.filter_type)?.1;
                let band = EqBand { freq_hz: freq, q, gain_db: gain, filter };
                let fits = spec.filter_types.contains(&filter)
                    && spec.freq_hz.contains(freq)
                    && spec.q.contains(q)
                    && spec.gain_db.contains(gain);
                fits.then_some(band)
            })
            .collect()
    }

    /// The EQ changed: [`Update::Eq`], and after a read of every band of a custom mode that dacctl cannot
    /// show, a warning.
    fn eq_updates(&self, read_done: bool) -> Vec<Update> {
        let mut out = vec![Update::Eq];
        if let (true, Some(spec), Some((mode, raw))) = (read_done, self.model.eq, self.current_raw())
            && self.profile.custom_modes.contains(&mode)
            && self.shown_bands(spec, &raw).is_none()
        {
            out.push(Update::Warning(format!(
                "The {}'s {} has bands dacctl cannot edit (filters or values outside the official ranges), so dacctl \
                 leaves its EQ alone. Please report this.",
                self.model.name,
                self.mode_label(mode)
            )));
        }
        out
    }

    fn setting_update(&self, id: SettingId) -> Vec<Update> {
        self.value(id).map(|value| vec![Update::Setting { id, value }]).unwrap_or_default()
    }

    fn preset_updates(&self) -> Vec<Update> {
        let mut out = self.setting_update(SettingId::EqEnabled);
        out.extend(self.setting_update(SettingId::EqPreset));
        out.push(Update::Eq);
        out
    }

    /// Drops the rest of the change, as the official app stops when a read-back does not match.
    fn stop_change(&mut self, why: String) -> Vec<Update> {
        self.stop = true;
        self.targets = None;
        self.expect_gain = None;
        self.expect_switch = None;
        self.verifying = None;
        vec![Update::Warning(why)]
    }

    fn mismatch(&mut self) -> Vec<Update> {
        let name = self.model.name;
        self.stop_change(format!(
            "The {name} reads back other values than dacctl wrote, so dacctl stopped the change. Please report this."
        ))
    }

    fn refused(&mut self, status: u8) -> Vec<Update> {
        let name = self.model.name;
        self.stop_change(format!(
            "The {name} answered with status {status} instead of 0, so dacctl stopped the change. Please report this."
        ))
    }

    /// Starts a new sequence, dropping what is left of one that stopped early.
    fn begin(&mut self, steps: impl IntoIterator<Item = Pending>) -> Vec<Request> {
        self.stop = false;
        self.awaiting_current.set(None);
        self.awaiting_param.set(None);
        *self.pending.get_mut() = steps.into_iter().collect();
        self.next_pending().into_iter().collect()
    }

    /// The request of one step that needs no expansion.
    fn build(&self, step: Step, settle_ms: u32) -> Option<Request> {
        Some(match step {
            Step::Read(command) => read(command, &[], &[], settle_ms),
            Step::Mode(mode) => read(cmd::GET_EQ_MODE, &[mode], &[(2, mode)], settle_ms),
            Step::CurrentMode(expect) => {
                self.total()?;
                self.awaiting_current.set(Some(expect));
                read(cmd::GET_EQ_MODE, &[CURRENT_MODE], &[], settle_ms)
            }
            Step::Band(mode, band) => read(cmd::GET_EQ_PARAMS, &[mode, band], &[(2, mode), (3, band)], settle_ms),
            Step::EqSwitch(on) => feature_request(frame(cmd::SET_EQ_ENABLE, &[on]), &[], 0, settle_ms),
            Step::ChooseMode(mode) => unanswered(frame(cmd::SET_EQ_MODE, &[mode]), settle_ms),
            Step::Gain(mode, gain) => {
                let info = self.modes.get(usize::from(mode))?.as_ref()?;
                let mut payload = vec![mode];
                payload.extend_from_slice(&gain.to_le_bytes());
                let mut name = [0u8; 16];
                let bytes = info.name.as_bytes();
                let n = bytes.len().min(16);
                name[..n].copy_from_slice(&bytes[..n]);
                payload.extend_from_slice(&name);
                unanswered(frame(cmd::SET_MODE_GAIN_AND_NAME, &payload), settle_ms)
            }
            Step::WriteBand(mode, band) => {
                let (target_mode, targets) = self.targets.as_ref()?;
                let b = targets.get(usize::from(band)).filter(|_| *target_mode == mode)?;
                unanswered(frame(cmd::SET_EQ_PARAMS, &band_payload(mode, band, b)), settle_ms)
            }
            Step::Save(mode) => feature_request(frame(cmd::SET_AND_SAVE_EQ_MODE, &[mode]), &[], 0, settle_ms),
            Step::ParamGet(p, expect) => {
                self.awaiting_param.set(expect.map(|v| (p, v)));
                param_get(p, settle_ms)
            }
            Step::ParamSet(p, value) => unanswered(param_frame(p, Some(value))?, settle_ms),
            Step::AllModes | Step::Bands { .. } => return None,
        })
    }

    /// The next request, expanding the steps that depend on earlier replies.
    fn next_pending(&mut self) -> Option<Request> {
        loop {
            if self.stop {
                self.pending.get_mut().clear();
                self.stop = false;
                return None;
            }
            let Pending { step, settle_ms } = self.pending.get_mut().pop_front()?;
            match step {
                Step::AllModes => {
                    let Some(total) = self.total() else { continue };
                    let steps = (0..total).map(|m| pending(Step::Mode(m), if m + 1 == total { settle_ms } else { 0 }));
                    self.push_front(steps.collect());
                }
                Step::Bands { verify } => {
                    let Some(mode) = self.band_mode() else { continue };
                    if self.bands_mode != Some(mode) {
                        self.bands = [None; BANDS];
                        self.bands_mode = Some(mode);
                    }
                    self.verifying = verify.then_some(0);
                    let gap = if self.zh1() { 0 } else { STEP_GAP_MS };
                    let steps = (0..BANDS as u8).map(|b| {
                        pending(Step::Band(mode, b), if usize::from(b) + 1 == BANDS { settle_ms } else { gap })
                    });
                    self.push_front(steps.collect());
                }
                step => {
                    if let Some(request) = self.build(step, settle_ms) {
                        return Some(request);
                    }
                }
            }
        }
    }

    fn push_front(&mut self, steps: Vec<Pending>) {
        let pending = self.pending.get_mut();
        for step in steps.into_iter().rev() {
            pending.push_front(step);
        }
    }

    /// The mode whose bands the official app reads: the selected one, if it has bands (and on the ZH1, while
    /// the EQ is on).
    fn band_mode(&self) -> Option<u8> {
        let total = self.total()?;
        let mode = self.current_mode.filter(|&m| m < total)?;
        (!self.zh1() || self.eq_on == Some(true)).then_some(mode)
    }

    fn on_mode_info(&mut self, command: u8, r: &[u8]) -> Vec<Update> {
        let (Some(gain), Some(name)) = (r.get(3..7), r.get(7..23)) else { return Vec::new() };
        let gain = i32::from_le_bytes(gain.try_into().unwrap());
        let mode = r[2];
        if command == cmd::GET_EQ_MODE
            && let Some(expect) = self.awaiting_current.take()
        {
            return self.on_current_mode(mode, expect);
        }
        let name = String::from_utf8_lossy(name).trim_end_matches('\0').trim().to_string();
        let Some(slot) = self.modes.get_mut(usize::from(mode)) else { return Vec::new() };
        *slot = Some(ModeInfo { gain, name });
        if let Some((m, expected)) = self.expect_gain
            && m == mode
        {
            self.expect_gain = None;
            if expected != gain {
                return self.mismatch();
            }
        }
        if self.current_mode == Some(mode) { vec![Update::Eq] } else { Vec::new() }
    }

    /// ZH3: the reply to `GET_EQ_MODE FF`, which names the selected mode.
    fn on_current_mode(&mut self, mode: u8, expect: Option<u8>) -> Vec<Update> {
        if mode > NO_PRESET {
            return Vec::new();
        }
        self.current_mode = Some(mode);
        let mut out = self.preset_updates();
        if expect.is_some_and(|m| m != mode) {
            out.extend(self.mismatch());
        }
        out
    }

    fn on_band(&mut self, command: u8, r: &[u8]) -> Vec<Update> {
        let (mode, band) = (r[2], r.get(3).copied().unwrap_or(u8::MAX));
        let Some(raw) = RawBand::parse(r) else { return Vec::new() };
        if self.bands_mode != Some(mode) || usize::from(band) >= BANDS {
            return Vec::new();
        }
        self.bands[usize::from(band)] = Some(raw);
        let mut out = Vec::new();
        if command == cmd::GET_EQ_PARAMS
            && let Some(seen) = self.verifying
        {
            let seen = seen | 1 << band;
            self.verifying = Some(seen);
            if seen == u8::MAX {
                self.verifying = None;
                let matches = self.targets.as_ref().is_some_and(|(m, targets)| {
                    *m == mode
                        && targets.iter().zip(&self.bands).all(|(t, b)| b.is_some_and(|b| read_back_matches(&b, t)))
                });
                if !matches {
                    out.extend(self.mismatch());
                }
            }
        }
        let read_done = command == cmd::GET_EQ_PARAMS && usize::from(band) + 1 == BANDS;
        if self.current_raw().is_some() {
            out.extend(self.eq_updates(read_done));
        }
        out
    }

    fn on_param(&mut self, r: &[u8]) -> Vec<Update> {
        let Some((p, value)) = parse_param(r) else { return Vec::new() };
        let expected = self.awaiting_param.get().filter(|(q, _)| *q == p);
        if expected.is_some() {
            self.awaiting_param.set(None);
        }
        let mut out = Vec::new();
        if p == Param::PeqMode {
            if value > Param::PeqMode.max() {
                return Vec::new();
            }
            self.eq_on = Some(value > 0);
            self.current_mode = value.checked_sub(1);
            if self.current_mode.is_some() {
                self.last_mode = self.current_mode;
            }
            out.extend(self.preset_updates());
        } else {
            self.params[p as usize] = Some(value);
            if p == Param::Output {
                const LO: u8 = 3;
                if self.heard_output.is_some_and(|before| before != LO) && value == LO {
                    out.push(Update::Warning("In LO mode the RCA output is at maximum volume.".into()));
                }
                self.heard_output = Some(value);
            }
            if let Some(id) = p.setting() {
                out.extend(self.setting_update(id));
            }
        }
        if expected.is_some_and(|(_, v)| v != value) {
            out.extend(self.mismatch());
        }
        out
    }

    fn check(&self, id: SettingId, value: i32) -> Result<(), Error> {
        let spec = self.model.setting(id).ok_or(Error::Unsupported(id))?;
        if spec.accepts(value) { Ok(()) } else { Err(Error::OutOfRange { id, value }) }
    }

    fn set_eq_switch(&mut self, on: bool) -> Result<Vec<Request>, Error> {
        if self.eq_on == Some(on) {
            return Ok(Vec::new());
        }
        let steps = match self.profile.family {
            Family::Zh3 => {
                // The reply says whether it took; the official page reads on only when it did.
                self.expect_switch = Some(on);
                let mut steps = vec![pending(Step::EqSwitch(u8::from(on)), 0)];
                if on {
                    steps.push(pending(Step::CurrentMode(None), 0));
                    steps.push(pending(Step::Bands { verify: false }, STEP_GAP_MS));
                }
                steps
            }
            Family::Zh1 => {
                // As the official page: back to the last mode it saw (the first without one), or off.
                let value = if on { self.last_mode.unwrap_or(0) + 1 } else { 0 };
                self.eq_on = Some(on);
                self.current_mode = value.checked_sub(1);
                let mut steps = vec![
                    pending(Step::ParamSet(Param::PeqMode, value), Param::PeqMode.readback_ms()),
                    pending(Step::ParamGet(Param::PeqMode, Some(value)), 0),
                ];
                if on {
                    // The official page reads no bands here; dacctl does, as after choosing a mode.
                    steps.push(pending(Step::Bands { verify: false }, 0));
                }
                steps
            }
        };
        Ok(self.begin(steps))
    }

    fn set_eq_mode(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let total = self.total().ok_or(Error::NotReady(id))?;
        let mode = value as u8;
        if mode >= total {
            return Err(Error::NotAllowed { id, reason: "the device has no such EQ preset" });
        }
        let steps = match self.profile.family {
            Family::Zh3 => {
                if self.current_mode == Some(mode) {
                    return Ok(Vec::new());
                }
                vec![
                    pending(Step::ChooseMode(mode), MODE_READBACK_MS),
                    pending(Step::CurrentMode(Some(mode)), 0),
                    pending(Step::Bands { verify: false }, STEP_GAP_MS),
                ]
            }
            Family::Zh1 => {
                if self.eq_on == Some(true) && self.current_mode == Some(mode) {
                    return Ok(Vec::new());
                }
                self.eq_on = Some(true);
                vec![
                    pending(Step::ParamSet(Param::PeqMode, mode + 1), Param::PeqMode.readback_ms()),
                    pending(Step::ParamGet(Param::PeqMode, Some(mode + 1)), 0),
                    pending(Step::Bands { verify: false }, 0),
                ]
            }
        };
        self.current_mode = Some(mode);
        Ok(self.begin(steps))
    }

    fn set_param(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let p = Param::of_setting(id).filter(|_| self.zh1()).ok_or(Error::Unsupported(id))?;
        let value = p.to_wire(value).ok_or(Error::OutOfRange { id, value })?;
        self.params[p as usize] = Some(value);
        Ok(self.begin([pending(Step::ParamSet(p, value), p.readback_ms()), pending(Step::ParamGet(p, None), 0)]))
    }

    /// The bands to write for `eq`, as the official pages write them: every band, with the values of their
    /// editor (rounded to its steps) and bandwidth 1. A band that is off on the device and left as dacctl shows
    /// it stays off.
    fn targets_for(
        &self,
        spec: &EqSpec,
        eq: &Eq,
        shown: &Eq,
        raw: &[RawBand; BANDS],
    ) -> Result<[RawBand; BANDS], Error> {
        let (before, after) = (spec.quantize(shown), spec.quantize(eq));
        let mut out = *raw;
        for (i, (new, old)) in after.bands.iter().zip(&before.bands).enumerate() {
            let code = if new == old && raw[i].filter_type == BYPASS {
                BYPASS
            } else {
                let code = FILTER_CODES.iter().find(|(_, t)| *t == new.filter).map(|(c, _)| *c);
                code.ok_or_else(|| Error::InvalidEq(format!("band {}: filter not supported", i + 1)))?
            };
            out[i] = RawBand {
                filter_type: code,
                freq_hz: new.freq_hz as f32,
                q: new.q as f32,
                bandwidth: 1.0,
                gain_db: new.gain_db as f32,
            };
            let b = out[i];
            if ![b.freq_hz, b.q, b.gain_db].iter().all(|v| v.is_finite()) {
                return Err(Error::InvalidEq(format!("band {}: invalid value", i + 1)));
            }
        }
        Ok(out)
    }
}

impl Driver for ZhDriver {
    fn model(&self) -> &'static DeviceModel {
        self.model
    }

    /// The official page's connect sequence, one request at a time. The ZH1 page's LED reads and the firmware
    /// update stores' version requests are left out.
    fn init_requests(&self) -> Vec<Request> {
        use Step::*;
        let gap = STEP_GAP_MS;
        let steps: Vec<Pending> = match self.profile.family {
            Family::Zh3 => [
                Read(zh_cmd::GET_DEVICE_INFO),
                Read(cmd::GET_FIRMWARE_VERSION),
                Read(cmd::GET_EQ_MODE_COUNT),
                Read(cmd::GET_EQ_ENABLE),
                AllModes,
                CurrentMode(None),
                Bands { verify: false },
                Read(cmd::GET_VOLUME),
                Read(cmd::GET_SAMPLE_FORMAT),
                Read(cmd::GET_FILTER_MODE),
            ]
            .map(|s| pending(s, gap))
            .to_vec(),
            Family::Zh1 => [
                Read(zh_cmd::GET_DEVICE_INFO),
                Read(cmd::GET_FIRMWARE_VERSION),
                Read(cmd::GET_EQ_MODE_COUNT),
                Read(cmd::GET_EQ_ENABLE),
                AllModes,
                ParamGet(Param::PeqMode, None),
                Bands { verify: false },
                ParamGet(Param::Volume, None),
                Read(cmd::GET_SAMPLE_FORMAT),
                ParamGet(Param::FilterMode, None),
                ParamGet(Param::RcaGain, None),
                ParamGet(Param::Output, None),
                ParamGet(Param::Brightness, None),
                ParamGet(Param::ScreenTimeout, None),
            ]
            .map(|s| pending(s, gap))
            .to_vec(),
        };
        self.awaiting_current.set(None);
        self.awaiting_param.set(None);
        let mut pending = VecDeque::from(steps);
        // The first step is a plain read.
        let first = pending.pop_front().and_then(|p| self.build(p.step, p.settle_ms));
        *self.pending.borrow_mut() = pending;
        first.into_iter().collect()
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < 3 {
            return Vec::new();
        }
        if r[0] == param::HEAD[0] {
            return if self.zh1() { self.on_param(r) } else { Vec::new() };
        }
        if r[0] != SYNC {
            return Vec::new();
        }
        let command = r[1];
        match command {
            zh_cmd::BOOT_STATUS if !self.boot_warned => {
                self.boot_warned = true;
                vec![Update::Warning(format!(
                    "The {} reports that it is in its boot (firmware update) mode. dacctl does not work with it in \
                     that mode.",
                    self.model.name
                ))]
            }
            cmd::GET_FIRMWARE_VERSION => {
                let Some(&[a, b, c]) = r.get(2..5) else { return Vec::new() };
                let text = format!("{}.{}.{}", bcd(a), bcd(b), bcd(c));
                self.firmware = Some(text.clone());
                vec![Update::Firmware(text)]
            }
            cmd::GET_EQ_MODE_COUNT => {
                let Some(&[total, built_in]) = r.get(2..4) else { return Vec::new() };
                // As the official pages keep them: the ZH3 takes at most nine modes; the ZH1 at most six
                // custom ones after the built-in ones.
                let (total, built_in) = match self.profile.family {
                    Family::Zh3 => {
                        let total = total.min(ZH3_MAX_MODES);
                        (total, built_in.min(total))
                    }
                    Family::Zh1 => (total.max(built_in).min(built_in.saturating_add(ZH1_MAX_CUSTOM)), built_in),
                };
                self.mode_count = Some((total, built_in));
                self.modes = vec![None; usize::from(total)];
                if self.total().is_some() {
                    return Vec::new();
                }
                let (min, max) = self.profile.total_modes;
                vec![Update::Warning(format!(
                    "The device reports {total} EQ modes ({built_in} built-in), but dacctl expects {min} to {max} ({} \
                     built-in) for the {}, so it leaves the EQ alone. Please report this.",
                    self.profile.built_in_modes, self.model.name
                ))]
            }
            cmd::GET_EQ_ENABLE if !self.zh1() => match r[2] {
                on @ (0 | 1) => {
                    self.eq_on = Some(on == 1);
                    self.setting_update(SettingId::EqEnabled)
                }
                _ => Vec::new(),
            },
            cmd::SET_EQ_ENABLE if !self.zh1() => {
                // [status, enable]
                let Some(&on) = r.get(3) else { return Vec::new() };
                let expected = self.expect_switch.take();
                if r[2] != 0 {
                    let mut out = self.refused(r[2]);
                    out.extend(self.setting_update(SettingId::EqEnabled));
                    return out;
                }
                self.eq_on = Some(on == 1);
                let mut out = self.setting_update(SettingId::EqEnabled);
                if expected.is_some_and(|e| e != (on == 1)) {
                    out.extend(self.mismatch());
                }
                out
            }
            cmd::GET_EQ_MODE | cmd::SET_MODE_GAIN_AND_NAME => self.on_mode_info(command, r),
            cmd::GET_EQ_PARAMS | cmd::SET_EQ_PARAMS => self.on_band(command, r),
            cmd::SET_AND_SAVE_EQ_MODE if !self.zh1() => {
                if r[2] != 0 {
                    return self.refused(r[2]);
                }
                Vec::new()
            }
            // The ZH1 page also takes the volume from these (an input report when the knob turns, presumably).
            cmd::GET_VOLUME if self.zh1() => {
                if r[2] > Param::Volume.max() {
                    return Vec::new();
                }
                self.params[Param::Volume as usize] = Some(r[2]);
                self.setting_update(SettingId::Volume)
            }
            _ => Vec::new(),
        }
    }

    fn take_requests(&mut self) -> Vec<Request> {
        self.next_pending().into_iter().collect()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        self.check(id, value)?;
        match id {
            SettingId::EqEnabled => self.set_eq_switch(value == 1),
            SettingId::EqPreset => self.set_eq_mode(id, value),
            _ => self.set_param(id, value),
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        let spec = self.model.setting(id)?;
        let value = match id {
            SettingId::EqEnabled => i32::from(self.eq_on?),
            SettingId::EqPreset => i32::from(self.selected()?),
            _ => {
                let p = Param::of_setting(id).filter(|_| self.zh1())?;
                p.value_of(self.params[p as usize]?)?
            }
        };
        spec.accepts(value).then_some(value)
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    /// The selected mode's bands and gain, once every band was read. `None` while they are not, when no
    /// preset is selected (ZH3 mode 9, ZH1 EQ off), and when a band has a filter or value the official page
    /// would not let the user set.
    fn eq(&self) -> Option<Eq> {
        let spec = self.model.eq?;
        let (mode, raw) = self.current_raw()?;
        let bands = self.shown_bands(spec, &raw)?;
        let gain = self.modes.get(usize::from(mode))?.as_ref()?.gain;
        Some(Eq { preamp_db: f64::from(gain), bands, preset: Some(mode) })
    }

    /// Writes the selected custom mode as the official page saves it: the gain with the device's name for the
    /// mode, read back; every band, each read back; every band read again. The ZH3 page then saves the mode
    /// (`SET_AND_SAVE_EQ_MODE`) once the read-back matches and reads the selected mode. The EQ's preset number
    /// is ignored.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.model.eq.ok_or(Error::NoEq)?;
        let (mode, raw) = self.current_raw().ok_or(Error::EqNotReady)?;
        if !self.profile.custom_modes.contains(&mode) {
            return Err(Error::InvalidEq("built-in presets cannot be changed; choose a custom preset".into()));
        }
        if self.eq_on != Some(true) {
            return Err(Error::InvalidEq("turn the EQ on first, as the official app requires".into()));
        }
        let shown = self.eq().ok_or(Error::InvalidEq(
            "this preset has bands dacctl cannot edit; reset it in the official app first".into(),
        ))?;
        spec.validate(eq).map_err(Error::InvalidEq)?;
        let gain = js_round(eq.preamp_db);
        if !spec.preamp_db.contains(gain) {
            return Err(Error::InvalidEq(format!(
                "the global gain must be a whole number of dB from {} to {}",
                spec.preamp_db.min, spec.preamp_db.max
            )));
        }
        let gain = gain as i32;
        let targets = self.targets_for(spec, eq, &shown, &raw)?;
        self.targets = Some((mode, targets));
        let zh3 = !self.zh1();
        self.expect_gain = zh3.then_some((mode, gain));
        let gap = if zh3 { STEP_GAP_MS } else { 0 };
        let mut steps = vec![pending(Step::Gain(mode, gain), gap), pending(Step::Mode(mode), 0)];
        for band in 0..BANDS as u8 {
            steps.push(pending(Step::WriteBand(mode, band), gap));
            steps.push(pending(Step::Band(mode, band), 0));
        }
        steps.push(pending(Step::Bands { verify: zh3 }, gap));
        if zh3 {
            steps.push(pending(Step::Save(mode), 0));
            steps.push(pending(Step::CurrentMode(Some(mode)), 0));
        }
        Ok(self.begin(steps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fosi::zh1::{ZH1, ZH1_PROFILE};
    use crate::devices::fosi::zh3::{ZH3, ZH3_PROFILE};
    use crate::eq::FilterType;

    // Expected frames below are those the official Fosi Audio Control Center web app (https://cc.fosiaudio.com/,
    // bundle index-BFhAKBy3.js and Zh3View-BIHg8HjZ.js, index.html Last-Modified 2026-12-04, downloaded
    // 2026-12-07) builds for the ZH3 and ZH1 pages; replies follow its parsers. No ZH3 or ZH1 reply has been
    // captured: every reply here is shaped after the parsers, with invented values. None of this has been
    // checked on hardware by dacctl.

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn hex_of(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    }

    /// The first `n` bytes of each `77` frame, the rest being zero.
    fn heads(frames: &[Vec<u8>], n: usize) -> Vec<String> {
        frames
            .iter()
            .map(|fr| {
                assert!(fr[n..].iter().all(|&b| b == 0), "{fr:02X?}");
                hex_of(&fr[..n])
            })
            .collect()
    }

    fn band_bytes(filter_type: u8, freq: f32, q: f32, bandwidth: f32, gain: f32) -> Vec<u8> {
        let mut v = vec![filter_type];
        for x in [freq, q, bandwidth, gain] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    /// `77` commands each official page sends; dacctl may send no others.
    const ZH3_COMMANDS: [u8; 14] = [0x8F, 0xA6, 0x91, 0x9E, 0x8B, 0x8E, 0x94, 0x9F, 0xA3, 0x9D, 0x8A, 0x8C, 0x8D, 0x92];
    const ZH1_COMMANDS: [u8; 9] = [0x8F, 0xA6, 0x91, 0x9E, 0x8B, 0x8E, 0x9F, 0x8C, 0x8D];
    /// `77` writes: sent once; the official app reads no reply to the last three.
    const WRITES: [u8; 5] = [0x9D, 0x92, 0x8A, 0x8C, 0x8D];
    const UNANSWERED: [u8; 3] = [0x8A, 0x8C, 0x8D];

    /// What every frame the driver sends must be: a `77` frame with one of the page's commands, or (ZH1 only) a
    /// PARAMETER GET or SET of an allowed address with the official checksum.
    fn assert_allowed(family: Family, request: &Request) {
        let data = request.packet.data();
        assert!(matches!(request.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
        assert_eq!(data.len(), FRAME_LEN);
        match data[0] {
            SYNC => {
                let allowed: &[u8] = if family == Family::Zh3 { &ZH3_COMMANDS } else { &ZH1_COMMANDS };
                assert!(allowed.contains(&data[1]), "command {:02X} on {family:?}", data[1]);
                let write = WRITES.contains(&data[1]);
                assert_eq!(request.retries, if write { 0 } else { READ_RETRIES }, "{:02X?}", &data[..4]);
                assert_eq!(request.reply.is_none(), UNANSWERED.contains(&data[1]), "{:02X?}", &data[..4]);
                if request.reply.is_some() {
                    assert_eq!(request.feature_report_id(), Some(REPORT_ID));
                }
            }
            0x55 => {
                assert_eq!(family, Family::Zh1);
                assert_eq!(&data[..6], &[0x55, 0xAA, 0x00, 0xEE, 0x39, 0x10], "{:02X?}", &data[..9]);
                assert!(data[6] == param::GET || data[6] == param::SET);
                let p = Param::from_address(data[7]).expect("an allowed address");
                assert_eq!(data[8], 1);
                if data[6] == param::SET {
                    assert!(data[9] <= p.max());
                    assert!(request.reply.is_none());
                } else {
                    assert_eq!(data[9], 0);
                    assert!(matches!(request.reply, Some(ReplyMatch::Bytes { report_id: REPORT_ID, .. })));
                    assert_eq!((request.timeout_ms, request.retries), (PARAM_REPLY_TIMEOUT_MS, 0));
                }
                assert!(data[10..param::CHECKSUM_AT].iter().all(|&b| b == 0));
                assert_eq!(data[param::CHECKSUM_AT], checksum(&data[..param::CHECKSUM_AT]));
            }
            other => panic!("frame starting with {other:02X}"),
        }
    }

    /// A simulated ZH3 or ZH1 that answers as the official parsers expect. Its state is invented.
    struct Sim {
        family: Family,
        firmware: [u8; 3],
        modes: (u8, u8),
        eq_on: u8,
        /// The selected mode (ZH3: 9 for none). The ZH1's PEQ mode parameter is this + 1 while the EQ is on.
        mode: u8,
        gains: Vec<i32>,
        names: Vec<String>,
        bands: Vec<Vec<Vec<u8>>>,
        /// ZH1 PARAMETER values by address.
        params: [u8; 9],
        switch_status: u8,
        save_status: u8,
        /// Modes saved with `SET_AND_SAVE_EQ_MODE`.
        saved: Vec<u8>,
        /// Ignores `SET_EQ_MODE` and PEQ mode writes (to test the read-back checks).
        stuck_mode: bool,
        /// Added to every band gain written (to test the read-back check).
        gain_skew: f32,
        /// Added to every mode gain written.
        mode_gain_skew: i32,
    }

    impl Sim {
        fn new(family: Family) -> Sim {
            let freqs = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 4000.0, 16000.0];
            let mut bands: Vec<Vec<Vec<u8>>> = (0..10)
                .map(|m| {
                    let gains = [m as f32 * 0.5, 1.0, 0.0, -1.0, 0.0, 1.5, 2.0, -2.5];
                    (0..8).map(|i| band_bytes(2, freqs[i], 0.7, 1.0, gains[i])).collect()
                })
                .collect();
            // A custom mode with a shelf, and a band that is off.
            bands[6][0] = band_bytes(9, 40.0, 0.7, 1.0, 4.0);
            bands[6][7] = vec![0; 17];
            let names =
                (0..10).map(|m| if m < 6 { format!("Preset{m}") } else { format!("Custom{}", m - 5) }).collect();
            Sim {
                family,
                firmware: [0x01, 0x02, 0x03],
                modes: if family == Family::Zh3 { (7, 6) } else { (9, 6) },
                eq_on: 1,
                mode: if family == Family::Zh3 { 6 } else { 7 },
                gains: vec![0, -1, -2, -3, -1, -2, -4, -5, -6, 0],
                names,
                bands,
                params: [1, 2, 1, 3, 30, 4, 0, 0, 0],
                switch_status: 0,
                save_status: 0,
                saved: Vec::new(),
                stuck_mode: false,
                gain_skew: 0.0,
                mode_gain_skew: 0,
            }
        }

        /// A feature report as WebHID returns it: the report id, then the frame.
        fn feature(body: &[u8]) -> Vec<u8> {
            let mut v = vec![REPORT_ID, SYNC];
            v.extend_from_slice(body);
            v.resize(FRAME_LEN + 1, 0);
            v
        }

        fn param_reply(sub: u8, address: u8, value: u8) -> Vec<u8> {
            let mut v = vec![0x55, 0xAA, 0x00, 0xEE, 0x39, 0x10, sub, address, 1, value];
            v.resize(FRAME_LEN, 0);
            v[param::CHECKSUM_AT] = checksum(&v[..param::CHECKSUM_AT]);
            v
        }

        fn mode_info(&self, command: u8, mode: u8) -> Vec<u8> {
            let mut v = vec![command, mode];
            v.extend_from_slice(&self.gains[usize::from(mode)].to_le_bytes());
            let mut name = [0u8; 16];
            let text = self.names[usize::from(mode)].as_bytes();
            name[..text.len()].copy_from_slice(text);
            v.extend_from_slice(&name);
            v
        }

        /// The feature report and the input report after the device took `frame`.
        fn take(&mut self, frame: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
            if frame[0] == 0x55 {
                assert_eq!(frame[param::CHECKSUM_AT], checksum(&frame[..param::CHECKSUM_AT]));
                let (sub, address, value) = (frame[6], frame[7], frame[9]);
                if address == Param::PeqMode as u8 {
                    if sub == param::SET && !self.stuck_mode {
                        self.eq_on = u8::from(value > 0);
                        if value > 0 {
                            self.mode = value - 1;
                        }
                    }
                    let peq = if self.eq_on == 1 { self.mode + 1 } else { 0 };
                    return (None, Some(Sim::param_reply(sub, address, peq)));
                }
                if sub == param::SET {
                    self.params[usize::from(address)] = value;
                }
                return (None, Some(Sim::param_reply(sub, address, self.params[usize::from(address)])));
            }
            let (c, p) = (frame[1], &frame[2..]);
            let body = match c {
                zh_cmd::GET_DEVICE_INFO => {
                    let pid: u16 = if self.family == Family::Zh3 { 0x889B } else { 0x8989 };
                    let mut v = vec![c];
                    v.extend_from_slice(&pid.to_le_bytes());
                    v.extend_from_slice(&0x152Au16.to_le_bytes());
                    v
                }
                cmd::GET_FIRMWARE_VERSION => vec![c, self.firmware[0], self.firmware[1], self.firmware[2]],
                cmd::GET_EQ_MODE_COUNT => vec![c, self.modes.0, self.modes.1],
                cmd::GET_EQ_ENABLE => vec![c, self.eq_on, self.mode],
                cmd::SET_EQ_ENABLE => {
                    if self.switch_status == 0 {
                        self.eq_on = p[0];
                    }
                    vec![c, self.switch_status, self.eq_on]
                }
                cmd::GET_EQ_MODE => self.mode_info(c, if p[0] == CURRENT_MODE { self.mode } else { p[0] }),
                cmd::SET_EQ_MODE => {
                    if !self.stuck_mode {
                        self.mode = p[0];
                    }
                    vec![c, p[0]]
                }
                cmd::SET_MODE_GAIN_AND_NAME => {
                    let gain = i32::from_le_bytes(p[1..5].try_into().unwrap());
                    self.gains[usize::from(p[0])] = gain + self.mode_gain_skew;
                    self.mode_info(c, p[0])
                }
                cmd::GET_EQ_PARAMS => {
                    let mut v = vec![c, p[0], p[1]];
                    v.extend(&self.bands[usize::from(p[0])][usize::from(p[1])]);
                    v
                }
                cmd::SET_EQ_PARAMS => {
                    let mut band = p[2..19].to_vec();
                    let gain = f32::from_le_bytes(band[13..17].try_into().unwrap()) + self.gain_skew;
                    band[13..17].copy_from_slice(&gain.to_le_bytes());
                    self.bands[usize::from(p[0])][usize::from(p[1])] = band;
                    [&[c], &p[..19]].concat()
                }
                cmd::SET_AND_SAVE_EQ_MODE => {
                    if self.save_status == 0 {
                        self.saved.push(p[0]);
                        self.mode = p[0];
                    }
                    vec![c, self.save_status]
                }
                cmd::GET_VOLUME => vec![c, 40],
                cmd::GET_SAMPLE_FORMAT => [&[c][..], &48_000u32.to_le_bytes(), &[0]].concat(),
                cmd::GET_FILTER_MODE => vec![c, 2],
                other => panic!("command 0x{other:02X} is not one dacctl may send"),
            };
            (Some(Sim::feature(&body)), None)
        }
    }

    fn driver(family: Family) -> ZhDriver {
        match family {
            Family::Zh3 => ZhDriver::new(&ZH3, &ZH3_PROFILE),
            Family::Zh1 => ZhDriver::new(&ZH1, &ZH1_PROFILE),
        }
    }

    /// Sends `requests` as a platform runner does, answering from `sim`, and returns every request sent and
    /// every update.
    fn run(d: &mut ZhDriver, sim: &mut Sim, requests: Vec<Request>) -> (Vec<Request>, Vec<Update>) {
        let (mut sent, mut updates) = (Vec::new(), Vec::new());
        let mut queue: VecDeque<Request> = requests.into();
        while let Some(request) = queue.pop_front() {
            assert_allowed(sim.family, &request);
            let (feature, input) = sim.take(request.packet.data());
            if request.feature_report_id().is_some() {
                let raw = feature.expect("a feature reply");
                let reply = request.feature_data(REPORT_ID, &raw);
                assert!(request.is_reply(REPORT_ID, reply), "no reply to {:02X?}", &request.packet.data()[..4]);
                updates.extend(d.handle_input(REPORT_ID, reply));
            } else if let Some(input) = input {
                if request.reply.is_some() {
                    assert!(request.is_reply(REPORT_ID, &input), "no reply to {:02X?}", &request.packet.data()[..9]);
                }
                updates.extend(d.handle_input(REPORT_ID, &input));
            }
            sent.push(request);
            for next in d.take_requests().into_iter().rev() {
                queue.push_front(next);
            }
        }
        (sent, updates)
    }

    fn frames(sent: &[Request]) -> Vec<Vec<u8>> {
        sent.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    fn init(d: &mut ZhDriver, sim: &mut Sim) -> (Vec<Request>, Vec<Update>) {
        let first = d.init_requests();
        run(d, sim, first)
    }

    fn connected(sim: &mut Sim) -> ZhDriver {
        let mut d = driver(sim.family);
        init(&mut d, sim);
        d
    }

    fn warnings(updates: &[Update]) -> Vec<&str> {
        updates.iter().filter_map(|u| if let Update::Warning(w) = u { Some(w.as_str()) } else { None }).collect()
    }

    /// A PARAMETER frame as the docs list it: the first ten bytes, then the checksum.
    fn param_hex(sub: u8, address: u8, value: u8) -> String {
        let mut v = vec![0x55, 0xAA, 0x00, 0xEE, 0x39, 0x10, sub, address, 0x01, value];
        v.resize(FRAME_LEN, 0);
        format!("{} … {:02X}", hex_of(&v[..10]), checksum(&v[..param::CHECKSUM_AT]))
    }

    /// Frames as the docs list them: `77` frames by their first four bytes, PARAMETER frames as [`param_hex`].
    fn listed(sent: &[Request]) -> Vec<String> {
        frames(sent)
            .iter()
            .map(|fr| {
                if fr[0] == 0x55 {
                    assert!(fr[10..param::CHECKSUM_AT].iter().all(|&b| b == 0));
                    format!("{} … {:02X}", hex_of(&fr[..10]), fr[param::CHECKSUM_AT])
                } else {
                    heads(std::slice::from_ref(fr), 4).remove(0)
                }
            })
            .collect()
    }

    #[test]
    fn parameter_frames_are_built_and_read_like_the_official_app() {
        // GET of the PEQ mode, SET of volume 42.
        let get = param_frame(Param::PeqMode, None).unwrap();
        assert_eq!(&get[..10], &hex("55 AA 00 EE 39 10 00 08 01 00")[..]);
        assert_eq!(get[62], 0x3F);
        let set = param_frame(Param::Volume, Some(42)).unwrap();
        assert_eq!(&set[..10], &hex("55 AA 00 EE 39 10 01 04 01 2A")[..]);
        assert_eq!(set[62], 0x66);
        for p in Param::ALL {
            assert!(param_frame(p, Some(p.max())).is_some());
            assert_eq!(param_frame(p, Some(p.max() + 1)), None, "{p:?}");
        }
        // Replies: one value, or two bytes of which one is zero; nothing else.
        let reply = |s: &str| {
            let mut v = hex(s);
            v.resize(FRAME_LEN, 0);
            v[62] = checksum(&v[..62]);
            v
        };
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 10 00 04 01 2A")), Some((Param::Volume, 42)));
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 10 00 04 02 00 2A")), Some((Param::Volume, 42)));
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 10 00 04 02 2A 00")), Some((Param::Volume, 42)));
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 10 00 08 02 00 01")), None);
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 10 01 04 01 2A")), None);
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 10 00 06 01 2A")), None);
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 10 00 00 04 01 02 03 04")), None);
        assert_eq!(parse_param(&reply("55 AA 00 EE 39 00 00 04 01 2A")), None);
        let mut bad = reply("55 AA 00 EE 39 10 00 04 01 2A");
        bad[62] ^= 1;
        assert_eq!(parse_param(&bad), None);
    }

    #[test]
    fn zh3_connects_like_the_official_page() {
        let mut sim = Sim::new(Family::Zh3);
        let mut d = driver(Family::Zh3);
        let (sent, updates) = init(&mut d, &mut sim);
        let mut expected: Vec<String> =
            ["77 8F 00 00", "77 A6 00 00", "77 91 00 00", "77 9E 00 00"].map(String::from).to_vec();
        expected.extend((0..7).map(|m| format!("77 8B {m:02X} 00")));
        expected.push("77 8B FF 00".into());
        expected.extend((0..8).map(|b| format!("77 8E 06 {b:02X}")));
        expected.extend(["77 94 00 00", "77 9F 00 00", "77 A3 00 00"].map(String::from));
        assert_eq!(listed(&sent), expected);
        // 20 ms after each step, none between the mode reads, 20 ms between band reads.
        let settles: Vec<u32> = sent.iter().map(|r| r.settle_ms).collect();
        assert_eq!(&settles[..12], &[20, 20, 20, 20, 0, 0, 0, 0, 0, 0, 20, 20]);
        assert!(settles[12..].iter().all(|&s| s == 20));
        assert!(warnings(&updates).is_empty());
        assert_eq!(d.firmware(), Some("1.2.3"));
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(1), Some(6)));
        assert_eq!(d.value(SettingId::Volume), None);
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db), (Some(6), -4.0));
        assert_eq!(
            eq.bands[0],
            EqBand { freq_hz: 40.0, q: f64::from(0.7f32), gain_db: 4.0, filter: FilterType::LowShelf }
        );
        // The band that is off shows flat at the reset frequency.
        assert_eq!(eq.bands[7], EqBand::peaking(16000.0, 0.7, 0.0));
    }

    #[test]
    fn zh3_mode_9_has_no_bands() {
        let mut sim = Sim::new(Family::Zh3);
        sim.mode = NO_PRESET;
        let mut d = driver(Family::Zh3);
        let (sent, _) = init(&mut d, &mut sim);
        assert!(!frames(&sent).iter().any(|fr| fr[1] == cmd::GET_EQ_PARAMS));
        assert_eq!((d.value(SettingId::EqPreset), d.eq()), (None, None));
        assert!(matches!(d.set_eq(&Eq { preamp_db: 0.0, bands: Vec::new(), preset: None }), Err(Error::EqNotReady)));
    }

    #[test]
    fn zh3_chooses_a_mode_like_the_official_page_without_saving_it() {
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        let requests = d.set(SettingId::EqPreset, 2).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        let mut expected = vec!["77 8A 02 00".to_string(), "77 8B FF 00".to_string()];
        expected.extend((0..8).map(|b| format!("77 8E 02 {b:02X}")));
        assert_eq!(listed(&sent), expected);
        assert_eq!((sent[0].settle_ms, sent[1].settle_ms), (50, 0));
        assert!(sim.saved.is_empty());
        assert!(warnings(&updates).is_empty());
        assert_eq!(d.value(SettingId::EqPreset), Some(2));
        assert_eq!(d.eq().unwrap().preamp_db, -2.0);
        // The same mode again sends nothing; a mode the model does not offer is refused.
        assert!(d.set(SettingId::EqPreset, 2).unwrap().is_empty());
        assert!(matches!(d.set(SettingId::EqPreset, 7), Err(Error::OutOfRange { .. })));
    }

    #[test]
    fn zh3_stops_when_the_mode_read_back_differs() {
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        sim.stuck_mode = true;
        let requests = d.set(SettingId::EqPreset, 3).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert_eq!(listed(&sent), ["77 8A 03 00", "77 8B FF 00"]);
        assert_eq!(warnings(&updates).len(), 1);
        assert_eq!(d.value(SettingId::EqPreset), Some(6));
        // The next change starts afresh.
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(listed(&run(&mut d, &mut sim, requests).0), ["77 9D 00 00"]);
    }

    #[test]
    fn zh3_switches_the_eq_like_the_official_page() {
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(listed(&run(&mut d, &mut sim, requests).0), ["77 9D 00 00"]);
        assert_eq!((sim.eq_on, d.value(SettingId::EqEnabled)), (0, Some(0)));
        assert!(d.set(SettingId::EqEnabled, 0).unwrap().is_empty());
        // On: the switch, the selected mode, its bands.
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        let mut expected = vec!["77 9D 01 00".to_string(), "77 8B FF 00".to_string()];
        expected.extend((0..8).map(|b| format!("77 8E 06 {b:02X}")));
        assert_eq!(listed(&sent), expected);
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));
        // A refusal stops before the mode read.
        sim.switch_status = 2;
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert_eq!(sent.len(), 1);
        assert!(warnings(&updates)[0].contains("status 2"));
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));
    }

    #[test]
    fn zh3_applies_an_eq_and_saves_it_like_the_official_page() {
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.bands[2] = EqBand { freq_hz: 1000.0, q: 2.0, gain_db: -3.5, filter: FilterType::Peaking };
        eq.preamp_db = -7.0;
        let requests = d.set_eq(&eq).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert!(warnings(&updates).is_empty(), "{updates:?}");
        let fr = frames(&sent);
        // Gain -7 with the name the device gave mode 6 ("Custom1"), then its read-back.
        assert_eq!(heads(&fr[..1], 14), ["77 8C 06 F9 FF FF FF 43 75 73 74 6F 6D 31"]);
        assert_eq!(listed(&sent[1..2]), ["77 8B 06 00"]);
        // Every band, each read back: the changed one with the new values and bandwidth 1, the others as read.
        let mut expected = Vec::new();
        for b in 0..8 {
            expected.push(format!("77 8D 06 {b:02X}"));
            expected.push(format!("77 8E 06 {b:02X}"));
        }
        // Then every band again, the save and the selected mode.
        expected.extend((0..8).map(|b| format!("77 8E 06 {b:02X}")));
        expected.extend(["77 92 06 00".to_string(), "77 8B FF 00".to_string()]);
        let rest: Vec<String> = fr[2..].iter().map(|f| hex_of(&f[..4])).collect();
        assert_eq!(rest, expected);
        assert_eq!(heads(&fr[6..7], 21), ["77 8D 06 02 02 00 00 7A 44 00 00 00 40 00 00 80 3F 00 00 60 C0"]);
        assert_eq!(&fr[2][4..21], &Sim::new(Family::Zh3).bands[6][0][..]);
        // The band that is off stays off, at the frequency and Q dacctl shows for it.
        assert_eq!(&fr[16][4..21], &band_bytes(0, 16000.0, 0.7, 1.0, 0.0)[..]);
        assert_eq!(sim.saved, [6]);
        assert_eq!((sim.gains[6], sent[0].settle_ms, sent[2].settle_ms), (-7, 20, 20));
        let back = d.eq().unwrap();
        assert_eq!((back.preamp_db, back.bands[2]), (-7.0, eq.bands[2]));
        assert_eq!(back.bands[0], eq.bands[0]);
    }

    #[test]
    fn zh3_stops_an_eq_whose_read_back_differs() {
        // The gain read back differs: no band is written.
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.preamp_db = -8.0;
        sim.mode_gain_skew = 1;
        let requests = d.set_eq(&eq).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert_eq!(frames(&sent).iter().map(|f| hex_of(&f[..3])).collect::<Vec<_>>(), ["77 8C 06", "77 8B 06"]);
        assert_eq!(warnings(&updates).len(), 1);
        // The bands read back differ: nothing is saved.
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.bands[1].gain_db = 5.0;
        sim.gain_skew = 0.5;
        let requests = d.set_eq(&eq).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert!(!frames(&sent).iter().any(|f| f[1] == cmd::SET_AND_SAVE_EQ_MODE));
        assert_eq!(frames(&sent).last().unwrap()[..4], hex("77 8E 06 07")[..]);
        assert!(warnings(&updates)[0].contains("reads back other values"));
        assert!(sim.saved.is_empty());
        // A failed save stops before the mode read.
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        sim.save_status = 1;
        let eq = d.eq().unwrap();
        let requests = d.set_eq(&eq).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert_eq!(frames(&sent).last().unwrap()[1], cmd::SET_AND_SAVE_EQ_MODE);
        assert!(warnings(&updates)[0].contains("status 1"));
    }

    #[test]
    fn zh3_eq_writes_are_checked_first() {
        let mut sim = Sim::new(Family::Zh3);
        let mut d = connected(&mut sim);
        let eq = d.eq().unwrap();
        for bad in [
            Eq { preamp_db: 1.0, ..eq.clone() },
            Eq { preamp_db: -51.0, ..eq.clone() },
            Eq { preamp_db: f64::NAN, ..eq.clone() },
            Eq { bands: eq.bands[..7].to_vec(), ..eq.clone() },
        ] {
            assert!(matches!(d.set_eq(&bad), Err(Error::InvalidEq(_))), "{bad:?}");
        }
        let mut loud = eq.clone();
        loud.bands[3].gain_db = 12.5;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        let mut q = eq.clone();
        q.bands[3].q = 12.5;
        assert!(matches!(d.set_eq(&q), Err(Error::InvalidEq(_))));
        let mut all_pass = eq.clone();
        all_pass.bands[3].filter = FilterType::AllPass;
        assert!(matches!(d.set_eq(&all_pass), Err(Error::InvalidEq(_))));
        // Built-in modes are read only, and the page edits only while the EQ is on.
        let requests = d.set(SettingId::EqPreset, 1).unwrap();
        run(&mut d, &mut sim, requests);
        let built_in = d.eq().unwrap();
        assert!(matches!(d.set_eq(&built_in), Err(Error::InvalidEq(m)) if m.contains("built-in")));
        let requests = d.set(SettingId::EqPreset, 6).unwrap();
        run(&mut d, &mut sim, requests);
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        run(&mut d, &mut sim, requests);
        let off = d.eq().unwrap();
        assert!(matches!(d.set_eq(&off), Err(Error::InvalidEq(m)) if m.contains("EQ on")));
    }

    #[test]
    fn unexpected_mode_counts_leave_the_eq_alone() {
        for family in [Family::Zh3, Family::Zh1] {
            let mut sim = Sim::new(family);
            sim.modes = (8, 7);
            let mut d = driver(family);
            let (sent, updates) = init(&mut d, &mut sim);
            let eq_reads = |f: &&Vec<u8>| f[0] == SYNC && (f[1] == cmd::GET_EQ_MODE || f[1] == cmd::GET_EQ_PARAMS);
            assert!(!frames(&sent).iter().any(|f| eq_reads(&f)), "{family:?}");
            assert!(warnings(&updates)[0].contains("expects 7 to 9 (6 built-in)"), "{updates:?}");
            assert_eq!((d.value(SettingId::EqPreset), d.eq()), (None, None));
            assert!(matches!(d.set(SettingId::EqPreset, 1), Err(Error::NotReady(_))));
            assert_eq!(d.value(SettingId::EqEnabled), Some(1));
        }
    }

    #[test]
    fn a_device_in_boot_mode_is_reported_once() {
        let mut d = driver(Family::Zh3);
        let mut boot = hex("77 0F 01");
        boot.resize(FRAME_LEN, 0);
        assert_eq!(warnings(&d.handle_input(REPORT_ID, &boot)).len(), 1);
        assert!(d.handle_input(REPORT_ID, &boot).is_empty());
        // The ZH3 takes no PARAMETER frames.
        assert!(d.handle_input(REPORT_ID, &Sim::param_reply(0, 4, 3)).is_empty());
    }

    #[test]
    fn zh1_connects_like_the_official_page() {
        let mut sim = Sim::new(Family::Zh1);
        let mut d = driver(Family::Zh1);
        let (sent, updates) = init(&mut d, &mut sim);
        let mut expected: Vec<String> =
            ["77 8F 00 00", "77 A6 00 00", "77 91 00 00", "77 9E 00 00"].map(String::from).to_vec();
        expected.extend((0..9).map(|m| format!("77 8B {m:02X} 00")));
        expected.push(param_hex(0, 8, 0));
        expected.extend((0..8).map(|b| format!("77 8E 07 {b:02X}")));
        expected.push(param_hex(0, 4, 0));
        expected.push("77 9F 00 00".into());
        for address in [5, 0, 1, 2, 3] {
            expected.push(param_hex(0, address, 0));
        }
        assert_eq!(listed(&sent), expected);
        // No pause between band reads.
        assert!(sent[14..21].iter().all(|r| r.settle_ms == 0));
        assert!(warnings(&updates).is_empty());
        let values: Vec<_> = ZH1.settings.iter().map(|s| d.value(s.id)).collect();
        // Volume, RCA gain, output, filter, brightness, timeout, EQ, mode.
        assert_eq!(values, [Some(30), Some(1), Some(2), Some(4), Some(50), Some(3), Some(1), Some(7)]);
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db), (Some(7), -5.0));
    }

    #[test]
    fn zh1_with_the_eq_off_reads_no_bands() {
        let mut sim = Sim::new(Family::Zh1);
        sim.eq_on = 0;
        let mut d = driver(Family::Zh1);
        let (sent, _) = init(&mut d, &mut sim);
        assert!(!frames(&sent).iter().any(|f| f[0] == SYNC && f[1] == cmd::GET_EQ_PARAMS));
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset), d.eq()), (Some(0), None, None));
        // Turning it on goes back to the first mode, as the official page does without a last one; dacctl then
        // reads its bands.
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        let mut expected = vec![param_hex(1, 8, 1), param_hex(0, 8, 0)];
        expected.extend((0..8).map(|b| format!("77 8E 00 {b:02X}")));
        assert_eq!(listed(&sent), expected);
        assert_eq!((sent[0].settle_ms, d.value(SettingId::EqPreset)), (50, Some(0)));
        assert!(d.eq().is_some());
    }

    #[test]
    fn zh1_writes_settings_like_the_official_page() {
        let mut sim = Sim::new(Family::Zh1);
        let mut d = connected(&mut sim);
        // Setting, value, value sent, address, pause before the read-back.
        let cases: [(SettingId, i32, u8, u8, u32); 7] = [
            (SettingId::Volume, 42, 42, 4, 1000),
            (SettingId::Gain, 0, 0, 0, 1000),
            (SettingId::Output, 0, 0, 1, 1000),
            (SettingId::ScreenBrightness, 100, 3, 2, 0),
            (SettingId::ScreenBrightness, 25, 0, 2, 0),
            (SettingId::ScreenTimeout, 6, 6, 3, 0),
            (SettingId::DigitalFilter, 7, 7, 5, 0),
        ];
        for (id, value, wire, address, pause) in cases {
            let requests = d.set(id, value).unwrap();
            let (sent, updates) = run(&mut d, &mut sim, requests);
            assert_eq!(listed(&sent), [param_hex(1, address, wire), param_hex(0, address, 0)], "{id:?}");
            assert_eq!(sent[0].settle_ms, pause, "{id:?}");
            assert_eq!(sim.params[usize::from(address)], wire);
            assert_eq!(d.value(id), Some(value));
            assert!(updates.contains(&Update::Setting { id, value }));
        }
        assert!(matches!(d.set(SettingId::Volume, 100), Err(Error::OutOfRange { .. })));
        assert!(matches!(d.set(SettingId::ScreenTimeout, 7), Err(Error::OutOfRange { .. })));
        assert!(matches!(d.set(SettingId::ScreenBrightness, 60), Err(Error::OutOfRange { .. })));
        assert!(matches!(d.set(SettingId::ScreenBrightness, 0), Err(Error::OutOfRange { .. })));
        assert!(matches!(d.set(SettingId::Upsampling, 1), Err(Error::Unsupported(_))));
    }

    #[test]
    fn zh1_warns_when_the_output_becomes_lo() {
        let mut sim = Sim::new(Family::Zh1);
        let mut d = connected(&mut sim);
        let requests = d.set(SettingId::Output, 3).unwrap();
        let (_, updates) = run(&mut d, &mut sim, requests);
        assert_eq!(warnings(&updates), ["In LO mode the RCA output is at maximum volume."]);
        // Not for LO at connect.
        let mut d = driver(Family::Zh1);
        assert!(warnings(&init(&mut d, &mut sim).1).is_empty());
    }

    #[test]
    fn zh1_switches_the_eq_and_chooses_modes_with_the_peq_parameter() {
        let mut sim = Sim::new(Family::Zh1);
        let mut d = connected(&mut sim);
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        assert_eq!(listed(&sent), [param_hex(1, 8, 0), param_hex(0, 8, 0)]);
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset), d.eq()), (Some(0), None, None));
        // Back on with the last mode.
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        assert_eq!(listed(&sent[..2]), [param_hex(1, 8, 8), param_hex(0, 8, 0)]);
        assert_eq!(d.value(SettingId::EqPreset), Some(7));
        // A mode: PEQ mode + 1, read back, its bands.
        let requests = d.set(SettingId::EqPreset, 2).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        let mut expected = vec![param_hex(1, 8, 3), param_hex(0, 8, 0)];
        expected.extend((0..8).map(|b| format!("77 8E 02 {b:02X}")));
        assert_eq!(listed(&sent), expected);
        assert_eq!(d.eq().unwrap().preset, Some(2));
        // A read-back that differs stops before the bands.
        sim.stuck_mode = true;
        let requests = d.set(SettingId::EqPreset, 8).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert_eq!(sent.len(), 2);
        assert_eq!(warnings(&updates).len(), 1);
        assert_eq!(d.value(SettingId::EqPreset), Some(2));
    }

    #[test]
    fn zh1_applies_an_eq_like_the_official_page_without_saving() {
        let mut sim = Sim::new(Family::Zh1);
        // A band of the official reset (Q 0.71) and a bandwidth other than 1.
        sim.bands[7][3] = band_bytes(2, 1000.0, 0.71, 0.5, 1.0);
        let mut d = connected(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.bands[5] = EqBand { freq_hz: 3000.0, q: 1.5, gain_db: 6.5, filter: FilterType::HighShelf };
        eq.preamp_db = -3.0;
        let requests = d.set_eq(&eq).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        assert!(warnings(&updates).is_empty());
        let fr = frames(&sent);
        assert_eq!(heads(&fr[..1], 14), ["77 8C 07 FD FF FF FF 43 75 73 74 6F 6D 32"]);
        assert_eq!(listed(&sent[1..2]), ["77 8B 07 00"]);
        let mut expected = Vec::new();
        for b in 0..8 {
            expected.push(format!("77 8D 07 {b:02X}"));
            expected.push(format!("77 8E 07 {b:02X}"));
        }
        expected.extend((0..8).map(|b| format!("77 8E 07 {b:02X}")));
        let rest: Vec<String> = fr[2..].iter().map(|f| hex_of(&f[..4])).collect();
        assert_eq!(rest, expected);
        assert_eq!(heads(&fr[12..13], 21), ["77 8D 07 05 0A 00 80 3B 45 00 00 C0 3F 00 00 80 3F 00 00 D0 40"]);
        // Every band goes out at the editor's steps with bandwidth 1, as the official page writes it.
        assert_eq!(&fr[8][4..21], &band_bytes(2, 1000.0, 0.7, 1.0, 1.0)[..]);
        assert!(sent.iter().all(|r| r.settle_ms == 0));
        assert!(sim.saved.is_empty());
        let back = d.eq().unwrap();
        assert_eq!((back.preamp_db, back.bands[5]), (-3.0, eq.bands[5]));
    }

    #[test]
    fn zh1_follows_reports_from_the_device() {
        let mut sim = Sim::new(Family::Zh1);
        let mut d = connected(&mut sim);
        assert_eq!(
            d.handle_input(REPORT_ID, &Sim::param_reply(0, 4, 55)),
            [Update::Setting { id: SettingId::Volume, value: 55 }]
        );
        let mut volume = hex("77 94 0C");
        volume.resize(FRAME_LEN, 0);
        assert_eq!(d.handle_input(REPORT_ID, &volume), [Update::Setting { id: SettingId::Volume, value: 12 }]);
        // SET replies, other addresses and other report ids are ignored.
        assert!(d.handle_input(REPORT_ID, &Sim::param_reply(1, 4, 20)).is_empty());
        assert!(d.handle_input(REPORT_ID, &Sim::param_reply(0, 6, 20)).is_empty());
        assert!(d.handle_input(2, &Sim::param_reply(0, 4, 20)).is_empty());
        assert_eq!(d.value(SettingId::Volume), Some(12));
    }

    /// Every frame the ZH1 driver can produce (connect, every setting at its lowest and highest value and every
    /// choice, the EQ off and on, every mode, an EQ write) passes [`assert_allowed`]: `55 AA` frames are
    /// PARAMETER GETs and SETs of allowed addresses with a valid checksum, `77` frames use only the page's
    /// commands.
    #[test]
    fn zh1_frames_are_only_the_allowed_ones() {
        let mut sim = Sim::new(Family::Zh1);
        let mut d = driver(Family::Zh1);
        let mut all = init(&mut d, &mut sim).0;
        for spec in ZH1.settings {
            let values: Vec<i32> = match spec.kind {
                SettingKind::Range { min, max, .. } => vec![min, max],
                SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                SettingKind::Toggle => vec![0, 1],
                SettingKind::Choice(choices) => choices.iter().map(|c| c.value).collect(),
            };
            for value in values {
                let requests = d.set(spec.id, value).unwrap();
                all.extend(run(&mut d, &mut sim, requests).0);
            }
        }
        let requests = d.set(SettingId::EqPreset, 6).unwrap();
        all.extend(run(&mut d, &mut sim, requests).0);
        let mut eq = d.eq().unwrap();
        eq.bands[0].gain_db = 12.0;
        eq.preamp_db = -12.0;
        let requests = d.set_eq(&eq).unwrap();
        all.extend(run(&mut d, &mut sim, requests).0);
        for request in &all {
            assert_allowed(Family::Zh1, request);
        }
        let params: Vec<&[u8]> = all.iter().map(|r| r.packet.data()).filter(|f| f[0] == 0x55).collect();
        assert!(params.iter().all(|f| f[5] == param::PARAMETER));
        assert!(params.iter().any(|f| f[6] == param::SET && f[7] == 8 && f[9] == 9));
        let addresses: std::collections::BTreeSet<u8> = params.iter().map(|f| f[7]).collect();
        assert_eq!(addresses.into_iter().collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 8]);
        let commands: std::collections::BTreeSet<u8> =
            all.iter().map(|r| r.packet.data()).filter(|f| f[0] == SYNC).map(|f| f[1]).collect();
        assert!(commands.iter().all(|c| ZH1_COMMANDS.contains(c)));
    }

    #[test]
    fn zh3_frames_are_only_the_allowed_ones() {
        let mut sim = Sim::new(Family::Zh3);
        let mut d = driver(Family::Zh3);
        let mut all = init(&mut d, &mut sim).0;
        for (id, value) in [(SettingId::EqEnabled, 0), (SettingId::EqEnabled, 1)]
            .into_iter()
            .chain((0..7).map(|m| (SettingId::EqPreset, m)))
        {
            let requests = d.set(id, value).unwrap();
            all.extend(run(&mut d, &mut sim, requests).0);
        }
        let mut eq = d.eq().unwrap();
        eq.bands[0].gain_db = -12.0;
        eq.preamp_db = -50.0;
        let requests = d.set_eq(&eq).unwrap();
        all.extend(run(&mut d, &mut sim, requests).0);
        for request in &all {
            assert_allowed(Family::Zh3, request);
        }
        assert!(all.iter().all(|r| r.packet.data()[0] == SYNC));
    }
}
