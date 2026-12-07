//! Fosi Audio XMOS HID protocol: the DS3, and the ZH3, ZH1, C1 and C3 that the official app drives with
//! the same frames (to be added as profiles).
//!
//! Spec: `docs/protocols/fosi/hid.md`, model docs under `docs/protocols/fosi/`. Everything here follows
//! the official Fosi Audio Control Center web app; none of it has been tried on a real device by dacctl.
//!
//! Every frame is a 63-byte output report `0x01`, `[0x77, command, payload…]`, zero-filled. The device
//! answers in feature report `0x01` with the same layout, which the official app reads right after sending
//! (WebHID `receiveFeatureReport`); input reports on report `0x01` use it too. A reply is told apart by its
//! command byte, and for EQ modes and bands also by the mode and band bytes.
//!
//! Settings are one byte each. The EQ has numbered modes, each with a gain (a whole number of dB) and
//! bands of float32 values; the official app lets the custom modes be edited and changes one band at a
//! time. Writes take effect at once. Choosing a mode is also saved (`SET_AND_SAVE_EQ_MODE`), as in the
//! official app; band writes are not followed by a save, as in the official app.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use crate::driver::{Driver, Error, Update};
use crate::eq::{Eq, EqBand, EqSpec, FilterType};
use crate::model::{DeviceModel, SettingId};
use crate::transport::{Packet, ReplyMatch, Request};

/// Output and feature report id.
pub const REPORT_ID: u8 = 0x01;
/// Byte 0 of every frame.
pub const SYNC: u8 = 0x77;
/// Output report payload size. The official app zero-fills every frame to it.
pub const FRAME_LEN: usize = 63;

/// Command bytes (byte 1) that dacctl sends or reads, as the official app's DS3 table names them. The
/// other models' tables give the shared ones the same numbers (`docs/protocols/fosi/hid.md`).
pub mod cmd {
    pub const SET_UPSAMPLE: u8 = 0x80;
    pub const GET_UPSAMPLE: u8 = 0x81;
    pub const SET_EQ_MODE: u8 = 0x8A;
    pub const GET_EQ_MODE: u8 = 0x8B;
    pub const SET_MODE_GAIN_AND_NAME: u8 = 0x8C;
    pub const SET_EQ_PARAMS: u8 = 0x8D;
    pub const GET_EQ_PARAMS: u8 = 0x8E;
    pub const GET_EQ_MODE_COUNT: u8 = 0x91;
    pub const SET_AND_SAVE_EQ_MODE: u8 = 0x92;
    pub const SET_VOLUME: u8 = 0x93;
    pub const GET_VOLUME: u8 = 0x94;
    pub const SET_LED_SWITCH: u8 = 0x96;
    pub const GET_LED_SWITCH: u8 = 0x97;
    pub const GET_LED_STATUS: u8 = 0x98;
    pub const GET_CURRENT_UAC_MODE: u8 = 0x9C;
    pub const SET_EQ_ENABLE: u8 = 0x9D;
    pub const GET_EQ_ENABLE: u8 = 0x9E;
    pub const GET_SAMPLE_FORMAT: u8 = 0x9F;
    pub const SET_GAIN_MODE: u8 = 0xA0;
    pub const GET_GAIN_MODE: u8 = 0xA1;
    pub const SET_FILTER_MODE: u8 = 0xA2;
    pub const GET_FILTER_MODE: u8 = 0xA3;
    pub const GET_GAME_MODE: u8 = 0xA5;
    pub const GET_FIRMWARE_VERSION: u8 = 0xA6;
}

/// `GET_EQ_MODE` index that asks for the selected mode.
const CURRENT_MODE: u8 = 0xFF;
/// The feature report is read right away; the device has this long to put the reply there.
pub(super) const REPLY_TIMEOUT_MS: u32 = 100;
/// Reads are sent once more without a reply. Writes are not: the official app sends nothing twice, and
/// choosing a mode writes the device's flash.
pub(super) const READ_RETRIES: u8 = 1;
/// The official app's pause between the steps of a change (`runSequence`). Its connect reads have none.
const STEP_GAP_MS: u32 = 20;

/// One read of the official app's sequences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A read without payload.
    Read(u8),
    /// A read with one payload byte, which the reply repeats in byte 2 (an LED index).
    ReadAt(u8, u8),
    /// The gain and name of every EQ mode (`GET_EQ_MODE` 0, 1, …), once the mode count is known.
    AllModes,
    /// The selected EQ mode (`GET_EQ_MODE FF`).
    CurrentMode,
    /// Every band of the selected EQ mode (`GET_EQ_PARAMS`).
    Bands,
    /// In a [`ByteSetting::after_set`] only: reads the setting back with its own read command (and index),
    /// as an official app does that never reads the reply to the write. A write followed by this is sent
    /// without waiting for a reply (Fosi Audio C1).
    ReadBack,
    /// Like [`Step::ReadBack`], but reads again, `gap_ms` apart and `tries` times at most, until the device
    /// reports the value just written (the official C1 page's microphone volume).
    ReadBackUntil { tries: u8, gap_ms: u32 },
}

/// When a setting may be shown and changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Always,
    /// Only in this USB audio mode (`GET_CURRENT_UAC_MODE`: DS3 0 = UAC 2.0, 1 = UAC 1.0).
    UacMode(u8),
    /// Only in this USB audio mode and from this firmware version on.
    UacModeFrom(u8, [u8; 3]),
}

/// A setting of one byte with its own read and write commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteSetting {
    pub id: SettingId,
    /// Read command. Its reply has the value in byte 2, or byte 3 after an `index`.
    pub get: u8,
    /// Write command, with the value (after an `index`) as payload.
    pub set: u8,
    /// Payload byte before the value in reads and writes (the LED index), if any.
    pub index: Option<u8>,
    /// Whether the write's reply has the value where the read's has it, as the official app reads it.
    pub set_reply_has_value: bool,
    /// Reads after a write, in the official app's order.
    pub after_set: &'static [Step],
    pub gate: Gate,
}

/// How many bands a custom EQ mode has. Built-in modes always have [`BandCount::base`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandCount {
    pub base: usize,
    /// More bands from a firmware version on: `(bands, version)`.
    pub extended: Option<(usize, [u8; 3])>,
}

/// How a model speaks the protocol, as the official app treats it. Each model file defines one and opens
/// [`FosiDriver`] with it.
#[derive(Debug)]
pub struct Profile {
    /// The official app's reads after connecting, in its order. The first is a [`Step::Read`].
    pub init: &'static [Step],
    /// The one-byte settings the model offers (others than the EQ switch and mode).
    pub settings: &'static [ByteSetting],
    /// Reads after writing the EQ switch, in the official app's order.
    pub eq_switch_after: &'static [Step],
    /// A setting that cannot be on together with the EQ (DS3 upsampling): turning either on while the
    /// other is on is refused. The official app asks and turns the other off first.
    pub excludes_eq: Option<SettingId>,
    /// EQ modes the device must report, `(total, built-in)`, for the model's `eq_preset` choices to be
    /// right. Otherwise the driver leaves the EQ alone.
    pub eq_modes: (u8, u8),
    /// Modes whose bands and gain can be changed, as the official app allows it. The official app names
    /// them `Custom1`, `Custom2`, … in this order and writes that name with the gain.
    pub custom_modes: &'static [u8],
    pub bands: BandCount,
    /// Band frequencies of the official app's reset, used where a band is off and has no frequency.
    pub default_freqs: &'static [f64],
    /// The official app warns once the volume goes from at most this to above it.
    pub volume_warning_above: Option<u8>,
}

/// What the official app shows when the volume goes above [`Profile::volume_warning_above`].
pub const VOLUME_WARNING: &str = "Excessive volume may cause hearing loss. Please protect your ears.";

/// One EQ band as the device stores it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawBand {
    pub filter_type: u8,
    pub freq_hz: f32,
    pub q: f32,
    /// Stored with the band and written back as read, as the official app does.
    pub bandwidth: f32,
    pub gain_db: f32,
}

/// Filter type codes of the official app's list that dacctl can show. `0` is bypass (the band is off),
/// `6` band stop, `7` notch and `8` constant Q have no [`FilterType`].
pub(super) const FILTER_CODES: [(u8, FilterType); 7] = [
    (1, FilterType::AllPass),
    (2, FilterType::Peaking),
    (3, FilterType::LowPass),
    (4, FilterType::HighPass),
    (5, FilterType::BandPass),
    (9, FilterType::LowShelf),
    (10, FilterType::HighShelf),
];
pub(super) const BYPASS: u8 = 0;
const PEAKING: u8 = 2;
/// Peaking, constant Q and the shelves do nothing at 0 dB.
const GAIN_TYPES: [u8; 4] = [2, 8, 9, 10];

/// Q of the official app's reset bands, for bands that are off and have no Q.
const DEFAULT_Q: f64 = 0.71;

impl RawBand {
    pub(super) fn parse(b: &[u8]) -> Option<RawBand> {
        let f = |at: usize| Some(f32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
        Some(RawBand { filter_type: *b.get(4)?, freq_hz: f(5)?, q: f(9)?, bandwidth: f(13)?, gain_db: f(17)? })
    }

    /// Whether the band leaves the sound as it is: off, or a gain filter at 0 dB.
    fn is_transparent(self) -> bool {
        self.filter_type == BYPASS || (GAIN_TYPES.contains(&self.filter_type) && self.gain_db == 0.0)
    }
}

/// JavaScript's `Math.round`: halves round up, also below zero.
pub(super) fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// A value as the official app writes it: rounded to three decimals, then stored as float32.
fn wire(value: f64) -> f32 {
    (js_round(value * 1000.0) / 1000.0) as f32
}

/// Firmware bytes as the official app reads them: a byte whose two nibbles are digits is a two-digit
/// decimal number (`0x15` is 15), any other byte its value.
pub(super) fn bcd(byte: u8) -> u8 {
    let (hi, lo) = (byte >> 4, byte & 0x0F);
    if hi <= 9 && lo <= 9 { hi * 10 + lo } else { byte }
}

/// A frame: `[0x77, command, payload…]`, zero-filled to [`FRAME_LEN`].
pub fn frame(command: u8, payload: &[u8]) -> Vec<u8> {
    let mut data = vec![0; FRAME_LEN];
    data[0] = SYNC;
    data[1] = command;
    data[2..2 + payload.len()].copy_from_slice(payload);
    data
}

/// A frame whose reply is the feature report with the same command and these bytes.
fn request(command: u8, payload: &[u8], also: &[(usize, u8)], retries: u8, settle_ms: u32) -> Request {
    let mut bytes = vec![(0, SYNC), (1, command)];
    bytes.extend_from_slice(also);
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data: frame(command, payload) },
        reply: Some(ReplyMatch::Feature { report_id: REPORT_ID, bytes }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries,
        settle_ms,
    }
}

fn read(command: u8, payload: &[u8], also: &[(usize, u8)], settle_ms: u32) -> Request {
    request(command, payload, also, READ_RETRIES, settle_ms)
}

fn write(command: u8, payload: &[u8], settle_ms: u32) -> Request {
    request(command, payload, &[], 0, settle_ms)
}

/// A write sent without waiting for a reply, for settings the official app reads back instead
/// ([`Step::ReadBack`]).
fn unanswered_write(command: u8, payload: &[u8], settle_ms: u32) -> Request {
    Request { reply: None, ..request(command, payload, &[], 0, settle_ms) }
}

fn band_read(mode: u8, band: u8, settle_ms: u32) -> Request {
    read(cmd::GET_EQ_PARAMS, &[mode, band], &[(2, mode), (3, band)], settle_ms)
}

/// Reads still to hand out at connect, one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Step(Step),
    Mode(u8),
    Band(u8, u8),
}

/// Driver for Fosi Audio's XMOS HID devices.
///
/// The connect reads depend on earlier replies (the mode count, the selected mode, the firmware's band
/// count), so they are handed out one at a time: [`Driver::init_requests`] returns the first and each
/// [`Driver::take_requests`] call the next.
#[derive(Debug)]
pub struct FosiDriver {
    model: &'static DeviceModel,
    profile: &'static Profile,
    pending: RefCell<VecDeque<Pending>>,
    /// Set when the selected-mode read was handed out, until a `GET_EQ_MODE` reply answers it.
    awaiting_current_mode: Cell<bool>,
    firmware: Option<[u8; 3]>,
    firmware_text: Option<String>,
    uac_mode: Option<u8>,
    /// `(total, built-in)` as the device reported them.
    mode_count: Option<(u8, u8)>,
    eq_on: Option<bool>,
    /// Gain of each mode in dB, by mode number.
    mode_gains: Vec<Option<i32>>,
    current_mode: Option<u8>,
    /// The bands of `bands_mode`, one entry per band read or being read.
    bands: Vec<Option<RawBand>>,
    bands_mode: Option<u8>,
    /// Values of the profile's one-byte settings, in its order.
    values: Vec<Option<u8>>,
    /// The volume the device last reported, for the official app's warning.
    heard_volume: Option<u8>,
}

impl FosiDriver {
    pub fn new(model: &'static DeviceModel, profile: &'static Profile) -> Self {
        debug_assert!(matches!(profile.init.first(), Some(Step::Read(_))), "{}: init must start with a read", model.id);
        for s in profile.settings {
            debug_assert!(model.setting(s.id).is_some(), "{}: no spec for {:?}", model.id, s.id);
        }
        FosiDriver {
            model,
            profile,
            pending: RefCell::new(VecDeque::new()),
            awaiting_current_mode: Cell::new(false),
            firmware: None,
            firmware_text: None,
            uac_mode: None,
            mode_count: None,
            eq_on: None,
            mode_gains: Vec::new(),
            current_mode: None,
            bands: Vec::new(),
            bands_mode: None,
            values: vec![None; profile.settings.len()],
            heard_volume: None,
        }
    }

    /// The bands of the mode last read, `None` where not read yet.
    pub fn bands(&self) -> &[Option<RawBand>] {
        &self.bands
    }

    /// Whether the device reported the mode count the model's choices are made for.
    fn modes_known(&self) -> bool {
        self.mode_count == Some(self.profile.eq_modes)
    }

    fn is_custom(&self, mode: u8) -> bool {
        self.profile.custom_modes.contains(&mode)
    }

    fn firmware_from(&self, version: [u8; 3]) -> bool {
        self.firmware.is_some_and(|f| f >= version)
    }

    /// How many bands the official app reads for a mode: the base count for built-in modes, and for
    /// custom modes the firmware's (the base count while the firmware is not known, as in the official app).
    fn band_count(&self, mode: u8) -> usize {
        let BandCount { base, extended } = self.profile.bands;
        match extended {
            Some((more, from)) if mode >= self.profile.eq_modes.1 && self.firmware_from(from) => more,
            _ => base,
        }
    }

    fn open(&self, gate: Gate) -> bool {
        match gate {
            Gate::Always => true,
            Gate::UacMode(mode) => self.uac_mode == Some(mode),
            Gate::UacModeFrom(mode, version) => self.uac_mode == Some(mode) && self.firmware_from(version),
        }
    }

    fn byte_setting(&self, id: SettingId) -> Option<(usize, &'static ByteSetting)> {
        self.profile.settings.iter().enumerate().find(|(_, s)| s.id == id)
    }

    fn byte_value(&self, id: SettingId) -> Option<u8> {
        let (i, _) = self.byte_setting(id)?;
        self.values[i]
    }

    fn step_request(&self, step: Step, settle_ms: u32) -> Option<Request> {
        match step {
            Step::Read(command) => Some(read(command, &[], &[], settle_ms)),
            Step::ReadAt(command, index) => Some(read(command, &[index], &[(2, index)], settle_ms)),
            Step::CurrentMode if self.modes_known() => {
                self.awaiting_current_mode.set(true);
                Some(read(cmd::GET_EQ_MODE, &[CURRENT_MODE], &[], settle_ms))
            }
            Step::AllModes | Step::CurrentMode | Step::Bands | Step::ReadBack | Step::ReadBackUntil { .. } => None,
        }
    }

    /// The write of a one-byte setting: without waiting for a reply when the official app reads the setting
    /// back instead ([`Step::ReadBack`]).
    fn setting_write(s: &ByteSetting, payload: &[u8]) -> Request {
        match s.after_set.first() {
            Some(Step::ReadBack | Step::ReadBackUntil { .. }) => unanswered_write(s.set, payload, STEP_GAP_MS),
            _ => write(s.set, payload, STEP_GAP_MS),
        }
    }

    /// The reads after writing `value` to a one-byte setting, in the official app's order.
    fn after_set_reads(&self, s: &ByteSetting, value: u8) -> Vec<Request> {
        let index: Vec<u8> = s.index.into_iter().collect();
        let index_byte: Vec<(usize, u8)> = s.index.map(|i| (2, i)).into_iter().collect();
        let at = 2 + index.len();
        s.after_set
            .iter()
            .filter_map(|&step| match step {
                Step::ReadBack => Some(read(s.get, &index, &index_byte, STEP_GAP_MS)),
                Step::ReadBackUntil { tries, gap_ms } => {
                    let mut until = index_byte.clone();
                    until.push((at, value));
                    let mut r = request(s.get, &index, &until, tries.saturating_sub(1), STEP_GAP_MS);
                    r.timeout_ms = gap_ms;
                    Some(r)
                }
                _ => self.step_request(step, STEP_GAP_MS),
            })
            .collect()
    }

    /// The next connect read, expanding the steps that depend on earlier replies.
    fn next_pending(&mut self) -> Option<Request> {
        loop {
            let next = self.pending.borrow_mut().pop_front()?;
            match next {
                Pending::Step(Step::AllModes) => {
                    if self.modes_known() {
                        let total = self.profile.eq_modes.0;
                        let mut pending = self.pending.borrow_mut();
                        for mode in (0..total).rev() {
                            pending.push_front(Pending::Mode(mode));
                        }
                    }
                }
                Pending::Step(Step::Bands) => {
                    let Some(mode) = self.current_mode.filter(|_| self.modes_known()) else { continue };
                    let count = self.band_count(mode);
                    self.bands = vec![None; count];
                    self.bands_mode = Some(mode);
                    let mut pending = self.pending.borrow_mut();
                    for band in (0..count as u8).rev() {
                        pending.push_front(Pending::Band(mode, band));
                    }
                }
                Pending::Step(step) => {
                    if let Some(r) = self.step_request(step, 0) {
                        return Some(r);
                    }
                }
                Pending::Mode(mode) => return Some(read(cmd::GET_EQ_MODE, &[mode], &[(2, mode)], 0)),
                Pending::Band(mode, band) => return Some(band_read(mode, band, 0)),
            }
        }
    }

    /// The reads after a change, in the official app's order.
    fn reads(&self, steps: &[Step]) -> Vec<Request> {
        steps.iter().filter_map(|&s| self.step_request(s, STEP_GAP_MS)).collect()
    }

    /// Reads every band of `mode` (after choosing it or writing to it), starting a fresh band list when the
    /// mode changed.
    fn mode_band_reads(&mut self, mode: u8) -> Vec<Request> {
        let count = self.band_count(mode);
        if self.bands_mode != Some(mode) || self.bands.len() != count {
            self.bands = vec![None; count];
            self.bands_mode = Some(mode);
        }
        (0..count as u8).map(|band| band_read(mode, band, 0)).collect()
    }

    /// The model's `eq_preset` label of a mode.
    fn mode_label(&self, mode: u8) -> String {
        let choices = match self.model.setting(SettingId::EqPreset).map(|s| s.kind) {
            Some(crate::model::SettingKind::Choice(choices)) => choices,
            _ => &[],
        };
        choices.iter().find(|c| c.value == i32::from(mode)).map_or_else(|| format!("mode {mode}"), |c| c.label.into())
    }

    /// The bands dacctl shows for the mode read: the first [`EqSpec::bands`], with bands that are off shown
    /// as flat peaking bands. `None` when a band has a filter dacctl cannot show, or a band beyond those
    /// changes the sound.
    fn shown_bands(&self, spec: &EqSpec, raw: &[RawBand]) -> Option<Vec<EqBand>> {
        if raw.len() < spec.bands || !raw[spec.bands..].iter().all(|b| b.is_transparent()) {
            return None;
        }
        raw[..spec.bands]
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (freq, q, gain) = (f64::from(b.freq_hz), f64::from(b.q), f64::from(b.gain_db));
                if b.filter_type == BYPASS {
                    let default = self.profile.default_freqs.get(i).copied().unwrap_or(1000.0);
                    let freq = if spec.freq_hz.contains(freq) { freq } else { default };
                    let q = if spec.q.contains(q) { q } else { DEFAULT_Q };
                    return Some(EqBand::peaking(freq, q, 0.0));
                }
                let filter = FILTER_CODES.iter().find(|(code, _)| *code == b.filter_type)?.1;
                let band = EqBand { freq_hz: freq, q, gain_db: gain, filter };
                (spec.freq_hz.contains(freq) && spec.q.contains(q) && spec.gain_db.contains(gain)).then_some(band)
            })
            .collect()
    }

    /// Every band of the selected mode, once all are read.
    fn current_raw(&self) -> Option<(u8, Vec<RawBand>)> {
        let mode = self.current_mode.filter(|_| self.modes_known())?;
        if self.bands_mode != Some(mode) || self.bands.len() != self.band_count(mode) {
            return None;
        }
        Some((mode, self.bands.iter().copied().collect::<Option<Vec<_>>>()?))
    }

    /// Updates after something the EQ depends on changed: the EQ, and with `read_done` (the last band of a
    /// read of every band arrived) a warning when the mode is a custom one that dacctl cannot show.
    fn eq_updates(&self, read_done: bool) -> Vec<Update> {
        let mut out = vec![Update::Eq];
        if let (true, Some(spec), Some((mode, raw))) = (read_done, self.model.eq, self.current_raw())
            && self.is_custom(mode)
            && self.firmware.is_some()
            && self.shown_bands(spec, &raw).is_none()
        {
            out.push(Update::Warning(format!(
                "The {}'s {} uses filters or more bands than dacctl can edit, so dacctl leaves its EQ alone. Please \
                 report this.",
                self.model.name,
                self.mode_label(mode)
            )));
        }
        out
    }

    fn setting_update(&self, id: SettingId) -> Vec<Update> {
        self.value(id).map(|value| vec![Update::Setting { id, value }]).unwrap_or_default()
    }

    /// Updates after the USB mode or firmware became known: the settings they gate.
    fn gated_updates(&self) -> Vec<Update> {
        self.profile
            .settings
            .iter()
            .filter(|s| s.gate != Gate::Always)
            .flat_map(|s| self.setting_update(s.id))
            .collect()
    }

    fn on_byte_setting(&mut self, command: u8, r: &[u8]) -> Option<Vec<Update>> {
        let (i, s) = self
            .profile
            .settings
            .iter()
            .enumerate()
            .find(|(_, s)| s.get == command || (s.set_reply_has_value && s.set == command))?;
        let at = 2 + usize::from(s.index.is_some());
        if let Some(index) = s.index
            && r.get(2) != Some(&index)
        {
            return Some(Vec::new());
        }
        let value = *r.get(at)?;
        self.values[i] = Some(value);
        let mut out = self.setting_update(s.id);
        if s.id == SettingId::Volume
            && let Some(limit) = self.profile.volume_warning_above
        {
            if self.heard_volume.is_some_and(|v| v <= limit) && value > limit {
                out.push(Update::Warning(VOLUME_WARNING.into()));
            }
            self.heard_volume = Some(value);
        }
        Some(out)
    }

    fn check(&self, id: SettingId, value: i32) -> Result<(), Error> {
        let spec = self.model.setting(id).ok_or(Error::Unsupported(id))?;
        if spec.accepts(value) { Ok(()) } else { Err(Error::OutOfRange { id, value }) }
    }

    /// Refuses turning on the EQ or the setting it excludes while the other is on.
    fn check_exclusion(&self, id: SettingId, value: i32) -> Result<(), Error> {
        let Some(other) = self.profile.excludes_eq else { return Ok(()) };
        if value != 1 {
            return Ok(());
        }
        if id == SettingId::EqEnabled && self.byte_value(other) == Some(1) {
            return Err(Error::NotAllowed {
                id,
                reason: "turn upsampling off first: the device cannot use the EQ and upsampling together",
            });
        }
        if id == other && self.eq_on == Some(true) {
            return Err(Error::NotAllowed {
                id,
                reason: "turn the EQ off first: the device cannot use the EQ and upsampling together",
            });
        }
        Ok(())
    }

    fn set_eq_mode(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        if !self.modes_known() {
            return Err(Error::NotReady(id));
        }
        let mode = value as u8;
        if self.current_mode == Some(mode) {
            return Ok(Vec::new());
        }
        self.current_mode = Some(mode);
        // As the official app: choose the mode, save the choice, then read the mode's bands.
        let mut out = vec![write(cmd::SET_EQ_MODE, &[mode], 0), write(cmd::SET_AND_SAVE_EQ_MODE, &[mode], 0)];
        out.extend(self.mode_band_reads(mode));
        Ok(out)
    }
}

impl Driver for FosiDriver {
    fn model(&self) -> &'static DeviceModel {
        self.model
    }

    fn init_requests(&self) -> Vec<Request> {
        let mut pending: VecDeque<Pending> = self.profile.init.iter().map(|&s| Pending::Step(s)).collect();
        let first = pending.pop_front().and_then(|p| match p {
            Pending::Step(step) => self.step_request(step, 0),
            _ => None,
        });
        *self.pending.borrow_mut() = pending;
        first.into_iter().collect()
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < 3 || r[0] != SYNC {
            return Vec::new();
        }
        let command = r[1];
        if let Some(updates) = self.on_byte_setting(command, r) {
            return updates;
        }
        match command {
            cmd::GET_FIRMWARE_VERSION => {
                let Some(&[a, b, c]) = r.get(2..5) else { return Vec::new() };
                let version = [bcd(a), bcd(b), bcd(c)];
                let text = format!("{}.{}.{}", version[0], version[1], version[2]);
                self.firmware = Some(version);
                self.firmware_text = Some(text.clone());
                let mut out = vec![Update::Firmware(text)];
                out.extend(self.gated_updates());
                out
            }
            cmd::GET_CURRENT_UAC_MODE => {
                self.uac_mode = Some(r[2]);
                self.gated_updates()
            }
            cmd::GET_EQ_MODE_COUNT => {
                let Some(&[total, predefined]) = r.get(2..4) else { return Vec::new() };
                self.mode_count = Some((total, predefined));
                self.mode_gains = vec![None; usize::from(total)];
                if self.modes_known() {
                    return Vec::new();
                }
                let (want_total, want_predefined) = self.profile.eq_modes;
                vec![Update::Warning(format!(
                    "The device reports {total} EQ modes ({predefined} built-in), but dacctl expects {want_total} \
                     ({want_predefined} built-in) for the {}, so it leaves the EQ alone. Please report this.",
                    self.model.name
                ))]
            }
            cmd::GET_EQ_ENABLE | cmd::SET_EQ_ENABLE => {
                // `GET`: [enable, mode]; `SET`: [status, enable, mode].
                let at = if command == cmd::GET_EQ_ENABLE { 2 } else { 3 };
                let Some(&on) = r.get(at) else { return Vec::new() };
                self.eq_on = Some(on == 1);
                self.setting_update(SettingId::EqEnabled)
            }
            cmd::GET_EQ_MODE | cmd::SET_MODE_GAIN_AND_NAME => {
                // [mode, gain (int32 LE), name (16 bytes)]. Mode info is kept only for known mode counts.
                let Some(gain) = r.get(3..7).map(|g| i32::from_le_bytes(g.try_into().unwrap())) else {
                    return Vec::new();
                };
                let mode = r[2];
                // The reply to the selected-mode read (`FF`) names the selected mode; the others name the
                // mode they were asked for.
                let selected = command == cmd::GET_EQ_MODE && self.awaiting_current_mode.replace(false);
                let Some(slot) = self.mode_gains.get_mut(usize::from(mode)) else { return Vec::new() };
                *slot = Some(gain);
                let mut out = Vec::new();
                if selected && self.modes_known() {
                    self.current_mode = Some(mode);
                    out.extend(self.setting_update(SettingId::EqPreset));
                }
                if self.current_mode == Some(mode) {
                    out.extend(self.eq_updates(false));
                }
                out
            }
            cmd::GET_EQ_PARAMS | cmd::SET_EQ_PARAMS => {
                let (mode, band) = (r[2], r.get(3).copied().unwrap_or(u8::MAX));
                let Some(raw) = RawBand::parse(r) else { return Vec::new() };
                if self.bands_mode != Some(mode) {
                    return Vec::new();
                }
                let Some(slot) = self.bands.get_mut(usize::from(band)) else { return Vec::new() };
                *slot = Some(raw);
                // Bands are read in order, so the last one ends a read of them all.
                let read_done = command == cmd::GET_EQ_PARAMS && usize::from(band) + 1 == self.bands.len();
                if self.current_raw().is_some() { self.eq_updates(read_done) } else { Vec::new() }
            }
            _ => Vec::new(),
        }
    }

    fn take_requests(&mut self) -> Vec<Request> {
        self.next_pending().into_iter().collect()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        self.check(id, value)?;
        self.check_exclusion(id, value)?;
        match id {
            SettingId::EqEnabled => {
                let on = u8::from(value == 1);
                self.eq_on = Some(on == 1);
                let mut out = vec![write(cmd::SET_EQ_ENABLE, &[on], STEP_GAP_MS)];
                out.extend(self.reads(self.profile.eq_switch_after));
                Ok(out)
            }
            SettingId::EqPreset => self.set_eq_mode(id, value),
            _ => {
                let (i, s) = self.byte_setting(id).ok_or(Error::Unsupported(id))?;
                if !self.open(s.gate) {
                    return match (self.uac_mode, self.firmware) {
                        (Some(_), Some(_)) => Err(Error::NotAllowed {
                            id,
                            reason: "the device does not offer this in its current USB mode or firmware",
                        }),
                        _ => Err(Error::NotReady(id)),
                    };
                }
                let value = value as u8;
                self.values[i] = Some(value);
                let payload: Vec<u8> = s.index.into_iter().chain([value]).collect();
                let mut out = vec![Self::setting_write(s, &payload)];
                out.extend(self.after_set_reads(s, value));
                Ok(out)
            }
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.model.setting(id)?;
        match id {
            SettingId::EqEnabled => self.eq_on.map(i32::from),
            SettingId::EqPreset => {
                let mode = i32::from(self.current_mode.filter(|_| self.modes_known())?);
                self.model.setting(id)?.accepts(mode).then_some(mode)
            }
            _ => {
                let (i, s) = self.byte_setting(id)?;
                if !self.open(s.gate) {
                    return None;
                }
                let value = i32::from(self.values[i]?);
                self.model.setting(id)?.accepts(value).then_some(value)
            }
        }
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware_text.as_deref()
    }

    /// The selected mode's bands and gain, once every band was read. `None` while they are not, when a
    /// band has a filter dacctl cannot show, when bands beyond the model's change the sound, and for custom
    /// modes while the firmware (and with it the band count) is not known.
    fn eq(&self) -> Option<Eq> {
        let spec = self.model.eq?;
        let (mode, raw) = self.current_raw()?;
        if self.is_custom(mode) && self.firmware.is_none() {
            return None;
        }
        let bands = self.shown_bands(spec, &raw)?;
        let gain = (*self.mode_gains.get(usize::from(mode))?)?;
        Some(Eq { preamp_db: f64::from(gain), bands, preset: Some(mode) })
    }

    /// Writes the bands that differ from the device's into the selected custom mode, each read back as the
    /// official app does; then the gain, if it changed, with the official app's name for the mode; then
    /// reads every band again. The EQ's preset number is ignored.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.model.eq.ok_or(Error::NoEq)?;
        let (mode, raw) = self.current_raw().ok_or(Error::EqNotReady)?;
        let Some(position) = self.profile.custom_modes.iter().position(|&m| m == mode) else {
            return Err(Error::InvalidEq("built-in presets cannot be changed; choose a custom preset".into()));
        };
        if self.firmware.is_none() {
            // The firmware decides how many bands a custom mode has.
            return Err(Error::EqNotReady);
        }
        let shown = self.eq().ok_or(Error::InvalidEq(
            "this preset uses filters or bands dacctl cannot edit; reset it in the official app first".into(),
        ))?;
        spec.validate(eq).map_err(Error::InvalidEq)?;
        let gain = js_round(eq.preamp_db);
        if gain.fract() != 0.0 || !(-50.0..=0.0).contains(&gain) {
            return Err(Error::InvalidEq("the global gain must be a whole number of dB, at most 0".into()));
        }
        let before = spec.quantize(&shown);
        let after = spec.quantize(eq);
        let mut out = Vec::new();
        for (i, (new, old)) in after.bands.iter().zip(&before.bands).enumerate() {
            if new == old {
                continue;
            }
            let bandwidth = f64::from(raw[i].bandwidth);
            if !bandwidth.is_finite() {
                return Err(Error::InvalidEq(format!("band {}: the device reports an invalid bandwidth", i + 1)));
            }
            let code = FILTER_CODES.iter().find(|(_, t)| *t == new.filter).map_or(PEAKING, |(c, _)| *c);
            let band = &eq.bands[i];
            let mut payload = vec![mode, i as u8, code];
            for v in [band.freq_hz, band.q, bandwidth, band.gain_db] {
                payload.extend_from_slice(&wire(v).to_le_bytes());
            }
            out.push(write(cmd::SET_EQ_PARAMS, &payload, 0));
            out.push(band_read(mode, i as u8, STEP_GAP_MS));
        }
        let current_gain = self.mode_gains.get(usize::from(mode)).copied().flatten();
        if current_gain != Some(gain as i32) {
            let mut payload = vec![mode];
            payload.extend_from_slice(&(gain as i32).to_le_bytes());
            let mut name = [0u8; 16];
            let text = format!("Custom{}", position + 1);
            name[..text.len()].copy_from_slice(text.as_bytes());
            payload.extend_from_slice(&name);
            out.push(write(cmd::SET_MODE_GAIN_AND_NAME, &payload, 0));
            out.push(read(cmd::GET_EQ_MODE, &[mode], &[(2, mode)], STEP_GAP_MS));
        }
        out.extend(self.mode_band_reads(mode));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fosi::ds3::{DS3, DS3_PROFILE};

    // Expected frames below are those the official Fosi Audio Control Center web app (https://cc.fosiaudio.com/,
    // bundle index-BFhAKBy3.js, index.html Last-Modified 2026-12-04, downloaded 2026-12-07) builds; replies
    // follow its parser. Band replies marked "capture" are a real DS3's (devicePEQ community capture
    // tests/captures/fosi_audio_ds3.json, 2026-05-03, product "Fosi Audio DS3", PID 0x889B), as WebHID returned
    // them: report id first. None of this has been checked on hardware by dacctl.

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// A frame as the docs list it, zero-filled to 63 bytes.
    fn f(s: &str) -> Vec<u8> {
        let mut v = hex(s);
        v.resize(FRAME_LEN, 0);
        v
    }

    /// Custom1's bands 0 to 9 (mode 7), capture 2026-05-03. Bands 8 and 9 are all zero.
    const CAPTURE_BANDS: [&str; 10] = [
        "01 77 8E 07 00 02 00 00 A0 41 00 00 80 3F 00 00 00 00 33 33 1B 41",
        "01 77 8E 07 01 02 00 00 B0 42 00 00 80 3F 00 00 00 00 00 00 80 C0",
        "01 77 8E 07 02 02 00 00 96 43 33 33 F3 3F 00 00 00 00 33 33 D3 40",
        "01 77 8E 07 03 02 00 00 C3 43 00 00 00 40 00 00 00 00 66 66 A6 C0",
        "01 77 8E 07 04 02 00 00 11 44 00 00 00 40 00 00 00 00 00 00 C0 40",
        "01 77 8E 07 05 02 00 00 75 44 00 00 00 40 00 00 00 00 33 33 0B C1",
        "01 77 8E 07 06 02 00 80 D4 44 CD CC CC 3F 00 00 00 00 9A 99 99 40",
        "01 77 8E 07 07 02 00 C0 5A 45 00 00 00 40 00 00 00 00 9A 99 09 41",
        "01 77 8E 07 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
        "01 77 8E 07 09 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    ];

    /// Commands that write. Everything else dacctl sends is a read.
    const WRITES: [u8; 10] = [
        cmd::SET_UPSAMPLE,
        cmd::SET_EQ_MODE,
        cmd::SET_MODE_GAIN_AND_NAME,
        cmd::SET_EQ_PARAMS,
        cmd::SET_AND_SAVE_EQ_MODE,
        cmd::SET_VOLUME,
        cmd::SET_LED_SWITCH,
        cmd::SET_EQ_ENABLE,
        cmd::SET_GAIN_MODE,
        cmd::SET_FILTER_MODE,
    ];

    fn band_bytes(filter_type: u8, freq: f32, q: f32, bandwidth: f32, gain: f32) -> Vec<u8> {
        let mut v = vec![filter_type];
        for x in [freq, q, bandwidth, gain] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }

    /// A simulated DS3 that answers as the official app's parser expects. Its state is invented, except
    /// for Custom1's first ten bands (capture).
    struct Sim {
        firmware: [u8; 3],
        modes: (u8, u8),
        eq_on: u8,
        mode: u8,
        gains: [i32; 10],
        /// Per mode, 32 bands as `[type, freq, Q, bandwidth, gain]` bytes (17 each).
        bands: Vec<Vec<Vec<u8>>>,
        uac: u8,
        led: u8,
        volume: u8,
        gain: u8,
        filter: u8,
        upsample: u8,
    }

    impl Sim {
        fn new() -> Sim {
            let freqs = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0];
            let flat: Vec<Vec<u8>> = (0..32).map(|i| band_bytes(2, freqs[i % 8], 0.71, 1.0, 0.0)).collect();
            let mut custom1 = flat.clone();
            for (i, line) in CAPTURE_BANDS.iter().enumerate() {
                custom1[i] = hex(line)[5..22].to_vec();
            }
            for band in custom1.iter_mut().skip(10) {
                *band = vec![0; 17];
            }
            let mut bands = vec![flat; 10];
            bands[7] = custom1;
            Sim {
                firmware: [0x01, 0x05, 0x08],
                modes: (10, 7),
                eq_on: 1,
                mode: 7,
                gains: [0, -2, -3, -4, -2, -1, -5, -6, 0, 0],
                bands,
                uac: 0,
                led: 1,
                volume: 30,
                gain: 1,
                filter: 2,
                upsample: 0,
            }
        }

        /// A reply as WebHID returns the feature report: report id, then the 63-byte frame.
        fn out(&self, bytes: &[u8]) -> Vec<u8> {
            let mut v = vec![REPORT_ID, SYNC];
            v.extend_from_slice(bytes);
            v.resize(FRAME_LEN + 1, 0);
            v
        }

        fn mode_info(&self, command: u8, mode: u8) -> Vec<u8> {
            let mut v = vec![command, mode];
            v.extend_from_slice(&self.gains[usize::from(mode)].to_le_bytes());
            let name = if mode >= 7 { format!("Custom{}", mode - 6) } else { format!("Mode{mode}") };
            let mut padded = [0u8; 16];
            padded[..name.len()].copy_from_slice(name.as_bytes());
            v.extend_from_slice(&padded);
            v
        }

        /// The feature report after the device took `frame`.
        fn answer(&mut self, frame: &[u8]) -> Vec<u8> {
            assert_eq!((frame.len(), frame[0]), (FRAME_LEN, SYNC));
            let (c, p) = (frame[1], &frame[2..]);
            let body = match c {
                cmd::GET_FIRMWARE_VERSION => vec![c, self.firmware[0], self.firmware[1], self.firmware[2]],
                cmd::GET_EQ_MODE_COUNT => vec![c, self.modes.0, self.modes.1],
                cmd::GET_EQ_ENABLE => vec![c, self.eq_on, self.mode],
                cmd::SET_EQ_ENABLE => {
                    self.eq_on = p[0];
                    vec![c, 0, self.eq_on, self.mode]
                }
                cmd::GET_EQ_MODE => self.mode_info(c, if p[0] == CURRENT_MODE { self.mode } else { p[0] }),
                cmd::SET_EQ_MODE => {
                    self.mode = p[0];
                    vec![c, p[0]]
                }
                cmd::SET_AND_SAVE_EQ_MODE => vec![c, 0],
                cmd::GET_EQ_PARAMS => {
                    let mut v = vec![c, p[0], p[1]];
                    v.extend(&self.bands[usize::from(p[0])][usize::from(p[1])]);
                    v
                }
                cmd::SET_EQ_PARAMS => {
                    self.bands[usize::from(p[0])][usize::from(p[1])] = p[2..19].to_vec();
                    [&[c], &p[..19]].concat()
                }
                cmd::SET_MODE_GAIN_AND_NAME => {
                    self.gains[usize::from(p[0])] = i32::from_le_bytes(p[1..5].try_into().unwrap());
                    self.mode_info(c, p[0])
                }
                cmd::GET_CURRENT_UAC_MODE => {
                    let name: &[u8] = if self.uac == 0 { b"UAC2.0\0\0" } else { b"UAC1.0\0\0" };
                    [&[c, self.uac], name].concat()
                }
                cmd::GET_LED_SWITCH => vec![c, p[0], self.led],
                cmd::SET_LED_SWITCH => {
                    self.led = p[1];
                    vec![c, 0]
                }
                cmd::GET_LED_STATUS => vec![c, p[0], 0xFF, 0x4D, 0x00, 1],
                cmd::GET_VOLUME => vec![c, self.volume],
                cmd::SET_VOLUME => {
                    self.volume = p[0];
                    vec![c, self.volume]
                }
                cmd::GET_SAMPLE_FORMAT => [&[c][..], &48_000u32.to_le_bytes(), &[0]].concat(),
                cmd::GET_GAIN_MODE | cmd::SET_GAIN_MODE => {
                    if c == cmd::SET_GAIN_MODE {
                        self.gain = p[0];
                    }
                    vec![c, self.gain]
                }
                cmd::GET_GAME_MODE => vec![c, 0],
                cmd::GET_FILTER_MODE | cmd::SET_FILTER_MODE => {
                    if c == cmd::SET_FILTER_MODE {
                        self.filter = p[0];
                    }
                    vec![c, self.filter]
                }
                cmd::GET_UPSAMPLE | cmd::SET_UPSAMPLE => {
                    if c == cmd::SET_UPSAMPLE {
                        self.upsample = p[0];
                    }
                    vec![c, self.upsample]
                }
                other => panic!("command 0x{other:02X} is not one dacctl may send"),
            };
            self.out(&body)
        }
    }

    fn driver() -> FosiDriver {
        FosiDriver::new(&DS3, &DS3_PROFILE)
    }

    /// Sends `requests` as a platform runner does, answering from `sim`, and returns every frame sent and
    /// every update.
    fn run(d: &mut FosiDriver, sim: &mut Sim, requests: Vec<Request>) -> (Vec<Vec<u8>>, Vec<Update>) {
        let (mut sent, mut updates) = (Vec::new(), Vec::new());
        let mut queue: VecDeque<Request> = requests.into();
        while let Some(request) = queue.pop_front() {
            let data = request.packet.data().to_vec();
            assert!(matches!(request.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
            assert_eq!(request.feature_report_id(), Some(REPORT_ID));
            assert_eq!(request.retries, if WRITES.contains(&data[1]) { 0 } else { 1 }, "{:02X?}", &data[..3]);
            let raw = sim.answer(&data);
            let reply = request.feature_data(REPORT_ID, &raw);
            assert!(request.is_reply(REPORT_ID, reply), "no reply to {:02X?}", &data[..4]);
            updates.extend(d.handle_input(REPORT_ID, reply));
            sent.push(data);
            for next in d.take_requests().into_iter().rev() {
                queue.push_front(next);
            }
        }
        (sent, updates)
    }

    fn init(d: &mut FosiDriver, sim: &mut Sim) -> (Vec<Vec<u8>>, Vec<Update>) {
        let first = d.init_requests();
        run(d, sim, first)
    }

    fn connected(sim: &mut Sim) -> FosiDriver {
        let mut d = driver();
        init(&mut d, sim);
        d
    }

    /// The first `n` bytes of each frame, the rest being zero.
    fn heads(frames: &[Vec<u8>], n: usize) -> Vec<String> {
        frames
            .iter()
            .map(|fr| {
                assert!(fr[n..].iter().all(|&b| b == 0), "{fr:02X?}");
                fr[..n].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
            })
            .collect()
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    const FLAT_FOR_TESTS: [EqBand; 8] = [EqBand::peaking(1000.0, 1.0, 0.0); 8];

    #[test]
    fn connect_reads_like_the_official_app() {
        let mut sim = Sim::new();
        let mut d = driver();
        let (sent, _) = init(&mut d, &mut sim);
        let mut expected: Vec<String> = ["77 A6 00 00", "77 91 00 00", "77 9E 00 00"].map(String::from).to_vec();
        expected.extend((0..10).map(|m| format!("77 8B {m:02X} 00")));
        expected.push("77 8B FF 00".into());
        // Firmware 1.5.8: 32 bands in a custom mode.
        expected.extend((0..32).map(|b| format!("77 8E 07 {b:02X}")));
        let rest = ["9C 00", "97 00", "98 00", "94 00", "9F 00", "A1 00", "A5 00", "A3 00", "81 00"];
        expected.extend(rest.map(|s| format!("77 {s} 00")));
        assert_eq!(heads(&sent, 4), expected);
        assert_eq!(d.firmware(), Some("1.5.8"));
        let values: Vec<_> = DS3.settings.iter().map(|s| d.value(s.id)).collect();
        // Volume, gain, filter, upsampling, LED, EQ, mode.
        assert_eq!(values, [Some(30), Some(1), Some(2), Some(0), Some(1), Some(1), Some(7)]);
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db), (Some(7), -6.0));
        let freqs: Vec<_> = eq.bands.iter().map(|b| b.freq_hz).collect();
        assert_eq!(freqs, [20.0, 88.0, 300.0, 390.0, 580.0, 980.0, 1700.0, 3500.0]);
        assert_eq!(eq.bands[0], EqBand::peaking(20.0, 1.0, f64::from(9.7f32)));
        assert_eq!(d.bands().len(), 32);
    }

    #[test]
    fn capture_replies_parse_with_and_without_the_report_id() {
        let request = band_read(7, 0, 0);
        for raw in [hex(CAPTURE_BANDS[0]), hex(CAPTURE_BANDS[0])[1..].to_vec()] {
            let data = request.feature_data(REPORT_ID, &raw);
            assert!(request.is_reply(REPORT_ID, data));
            let band = RawBand::parse(data).unwrap();
            assert_eq!(band, RawBand { filter_type: 2, freq_hz: 20.0, q: 1.0, bandwidth: 0.0, gain_db: 9.7 });
        }
        // Another band's reply is not this band's.
        assert!(!request.is_reply(REPORT_ID, &hex(CAPTURE_BANDS[1])[1..]));
        assert!(!request.is_reply(2, &hex(CAPTURE_BANDS[0])[1..]));
    }

    #[test]
    fn older_firmware_reads_eight_bands_and_has_no_upsampling() {
        let mut sim = Sim::new();
        sim.firmware = [0x01, 0x04, 0x08];
        let mut d = driver();
        let (sent, _) = init(&mut d, &mut sim);
        assert_eq!(sent.iter().filter(|fr| fr[1] == cmd::GET_EQ_PARAMS).count(), 8);
        assert_eq!(d.firmware(), Some("1.4.8"));
        assert_eq!(d.value(SettingId::Upsampling), None);
        assert!(matches!(d.set(SettingId::Upsampling, 0), Err(Error::NotAllowed { .. })));
        assert_eq!(d.eq().unwrap().bands.len(), 8);
        // Two-digit parts are packed as decimal digits.
        d.handle_input(REPORT_ID, &f("77 A6 01 04 15"));
        assert_eq!(d.firmware(), Some("1.4.15"));
    }

    #[test]
    fn uac1_mode_hides_the_filter_and_upsampling() {
        let mut sim = Sim::new();
        sim.uac = 1;
        let mut d = connected(&mut sim);
        assert_eq!((d.value(SettingId::DigitalFilter), d.value(SettingId::Upsampling)), (None, None));
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotAllowed { .. })));
        assert_eq!(d.value(SettingId::Volume), Some(30));
    }

    #[test]
    fn writes_send_the_official_frames_and_reads() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        let cases: [(SettingId, i32, &[&str]); 5] = [
            (SettingId::Volume, 45, &["77 93 2D"]),
            (SettingId::Gain, 0, &["77 A0 00", "77 98 00", "77 A1 00"]),
            (SettingId::DigitalFilter, 7, &["77 A2 07", "77 A3 00"]),
            (SettingId::Led, 0, &["77 96 00 00", "77 97 00 00"]),
            (SettingId::EqEnabled, 0, &["77 9D 00", "77 81 00", "77 9E 00"]),
        ];
        for (id, value, frames) in cases {
            let requests = d.set(id, value).unwrap();
            assert!(requests.iter().all(|r| r.settle_ms == STEP_GAP_MS));
            let (sent, _) = run(&mut d, &mut sim, requests);
            let n = frames[0].split(' ').count();
            assert_eq!(heads(&sent, n), frames.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{id:?}");
            assert_eq!(d.value(id), Some(value), "{id:?}");
        }
        assert_eq!((sim.volume, sim.gain, sim.filter, sim.led, sim.eq_on), (45, 0, 7, 0, 0));
        // With the EQ off, upsampling can be turned on.
        let requests = d.set(SettingId::Upsampling, 1).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        assert_eq!(heads(&sent, 3), ["77 80 01", "77 9E 00", "77 81 00"]);
        assert_eq!(d.value(SettingId::Upsampling), Some(1));
    }

    #[test]
    fn the_eq_and_upsampling_are_never_turned_on_together() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        assert!(matches!(d.set(SettingId::Upsampling, 1), Err(Error::NotAllowed { .. })));
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        run(&mut d, &mut sim, requests);
        let requests = d.set(SettingId::Upsampling, 1).unwrap();
        run(&mut d, &mut sim, requests);
        assert!(matches!(d.set(SettingId::EqEnabled, 1), Err(Error::NotAllowed { .. })));
        // Turning either off is always allowed.
        assert!(d.set(SettingId::Upsampling, 0).is_ok());
    }

    #[test]
    fn the_volume_warning_follows_the_official_app() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        for (volume, warns) in [(50, false), (51, true), (60, false), (40, false), (52, true)] {
            let requests = d.set(SettingId::Volume, volume).unwrap();
            let (_, updates) = run(&mut d, &mut sim, requests);
            let mut expected = vec![setting(SettingId::Volume, volume)];
            if warns {
                expected.push(Update::Warning(VOLUME_WARNING.into()));
            }
            assert_eq!(updates, expected, "{volume}");
        }
        // Not for the first volume the device reports.
        let mut sim = Sim::new();
        sim.volume = 55;
        let mut d = driver();
        let (_, updates) = init(&mut d, &mut sim);
        assert!(!updates.iter().any(|u| matches!(u, Update::Warning(_))));
        assert!(matches!(d.set(SettingId::Volume, 61), Err(Error::OutOfRange { .. })));
    }

    #[test]
    fn choosing_a_mode_saves_it_and_reads_its_bands() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        let requests = d.set(SettingId::EqPreset, 2).unwrap();
        let (sent, updates) = run(&mut d, &mut sim, requests);
        let mut expected = vec!["77 8A 02 00".to_string(), "77 92 02 00".to_string()];
        // A built-in mode has eight bands.
        expected.extend((0..8).map(|b| format!("77 8E 02 {b:02X}")));
        assert_eq!(heads(&sent, 4), expected);
        assert_eq!(d.value(SettingId::EqPreset), Some(2));
        assert_eq!(d.eq().unwrap().preamp_db, -3.0);
        assert!(updates.contains(&Update::Eq));
        // The same mode again sends nothing.
        assert!(d.set(SettingId::EqPreset, 2).unwrap().is_empty());
        let requests = d.set(SettingId::EqPreset, 9).unwrap();
        assert_eq!(run(&mut d, &mut sim, requests).0.len(), 2 + 32);
    }

    #[test]
    fn eq_writes_changed_bands_and_gain_like_the_official_app() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.bands[1].gain_db = 3.5;
        eq.bands[1].filter = FilterType::LowShelf;
        eq.preamp_db = -4.0;
        let requests = d.set_eq(&eq).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        // Band 1 at 88 Hz, Q 1, bandwidth 0 as read, 3.5 dB, low shelf (9).
        assert_eq!(heads(&sent[..1], 21), ["77 8D 07 01 09 00 00 B0 42 00 00 80 3F 00 00 00 00 00 00 60 40"]);
        assert_eq!(heads(&sent[1..2], 4), ["77 8E 07 01"]);
        // Gain -4 and the official app's name for Custom1.
        assert_eq!(heads(&sent[2..3], 14), ["77 8C 07 FC FF FF FF 43 75 73 74 6F 6D 31"]);
        assert_eq!(heads(&sent[3..4], 3), ["77 8B 07"]);
        assert_eq!(heads(&sent[4..], 4), (0..32).map(|b| format!("77 8E 07 {b:02X}")).collect::<Vec<_>>());
        let back = d.eq().unwrap();
        assert_eq!((back.preamp_db, back.bands[1].gain_db, back.bands[1].filter), (-4.0, 3.5, FilterType::LowShelf));
        assert_eq!(back.bands[0], eq.bands[0]);
    }

    #[test]
    fn eq_band_writes_encode_like_the_capture() {
        // devicePEQ wrote band 0 with these bytes (capture, exchange 13); dacctl writes the same values alike.
        let mut sim = Sim::new();
        sim.bands[7][0] = band_bytes(2, 1000.0, 0.71, 0.0, 0.0);
        let mut d = connected(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.bands[0] = EqBand::peaking(20.0, 1.0, 9.7);
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests[0].packet.data(), f("77 8D 07 00 02 00 00 A0 41 00 00 80 3F 00 00 00 00 33 33 1B 41"));
    }

    #[test]
    fn an_unchanged_eq_is_only_read_back() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        let eq = d.eq().unwrap();
        assert!(d.set_eq(&eq).unwrap().iter().all(|r| r.packet.data()[1] == cmd::GET_EQ_PARAMS));
    }

    #[test]
    fn eq_values_are_checked_before_sending() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        let eq = d.eq().unwrap();
        for bad in [
            Eq { preamp_db: 1.0, ..eq.clone() },
            Eq { preamp_db: -25.0, ..eq.clone() },
            Eq { preamp_db: f64::NAN, ..eq.clone() },
            Eq { bands: eq.bands[..7].to_vec(), ..eq.clone() },
        ] {
            assert!(matches!(d.set_eq(&bad), Err(Error::InvalidEq(_))), "{bad:?}");
        }
        let mut loud = eq.clone();
        loud.bands[3].gain_db = 30.5;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        let mut low = eq;
        low.bands[3].q = 0.05;
        assert!(matches!(d.set_eq(&low), Err(Error::InvalidEq(_))));
    }

    #[test]
    fn built_in_modes_are_read_only() {
        let mut sim = Sim::new();
        sim.mode = 3;
        let mut d = connected(&mut sim);
        let eq = d.eq().unwrap();
        assert_eq!(eq.preset, Some(3));
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))));
    }

    #[test]
    fn bands_that_are_off_show_flat_and_are_not_rewritten() {
        let mut sim = Sim::new();
        sim.firmware = [0x01, 0x04, 0x08];
        sim.bands[7][7] = vec![0; 17];
        let mut d = connected(&mut sim);
        let eq = d.eq().unwrap();
        assert_eq!(eq.bands[7], EqBand::peaking(4000.0, 0.71, 0.0));
        assert!(d.set_eq(&eq).unwrap().iter().all(|r| r.packet.data()[1] == cmd::GET_EQ_PARAMS));
    }

    #[test]
    fn modes_dacctl_cannot_show_are_left_alone() {
        // A notch filter in band 2.
        let mut sim = Sim::new();
        sim.bands[7][2][0] = 7;
        let mut d = driver();
        let warnings = |updates: &[Update]| {
            updates.iter().filter(|u| matches!(u, Update::Warning(w) if w.contains("Custom1"))).count()
        };
        let (_, updates) = init(&mut d, &mut sim);
        assert_eq!(d.eq(), None);
        assert_eq!(warnings(&updates), 1);
        // Once per read of every band, also when the bands are read again.
        assert_eq!(warnings(&init(&mut d, &mut sim).1), 1);
        let eq = Eq { preamp_db: 0.0, bands: FLAT_FOR_TESTS.to_vec(), preset: None };
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))));
        // A band beyond the eighth that changes the sound.
        let mut sim = Sim::new();
        sim.bands[7][20] = band_bytes(2, 8000.0, 1.0, 1.0, 3.0);
        assert_eq!(connected(&mut sim).eq(), None);
        // Flat bands beyond the eighth are fine.
        let mut sim = Sim::new();
        sim.bands[7][20] = band_bytes(9, 8000.0, 1.0, 1.0, 0.0);
        assert!(connected(&mut sim).eq().is_some());
    }

    #[test]
    fn an_unexpected_mode_count_leaves_the_eq_alone() {
        let mut sim = Sim::new();
        sim.modes = (12, 9);
        let mut d = driver();
        let (sent, updates) = init(&mut d, &mut sim);
        assert!(!sent.iter().any(|fr| fr[1] == cmd::GET_EQ_MODE || fr[1] == cmd::GET_EQ_PARAMS));
        assert!(updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("12 EQ modes"))));
        assert_eq!((d.value(SettingId::EqPreset), d.eq()), (None, None));
        assert!(matches!(d.set(SettingId::EqPreset, 7), Err(Error::NotReady(_))));
        assert_eq!(d.value(SettingId::Volume), Some(30));
    }

    #[test]
    fn re_reading_reads_everything_again() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        sim.mode = 8;
        let (sent, _) = init(&mut d, &mut sim);
        assert_eq!(sent.iter().filter(|fr| fr[1] == cmd::GET_EQ_PARAMS && fr[2] == 8).count(), 32);
        assert_eq!(d.value(SettingId::EqPreset), Some(8));
        assert_eq!(d.eq().unwrap().preset, Some(8));
    }

    #[test]
    fn unrelated_reports_are_ignored() {
        let mut d = driver();
        assert!(d.handle_input(REPORT_ID, &f("00 00")).is_empty());
        assert!(d.handle_input(2, &f("77 94 10")).is_empty());
        assert!(d.handle_input(REPORT_ID, &f("78 94 10")).is_empty());
        // An input report with the volume, which the official app parses like a reply.
        assert_eq!(d.handle_input(REPORT_ID, &f("77 94 10")), [setting(SettingId::Volume, 16)]);
    }

    #[test]
    fn writes_need_what_they_depend_on() {
        let mut d = driver();
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::NotReady(_))));
        assert!(matches!(d.set(SettingId::EqPreset, 7), Err(Error::NotReady(_))));
        let eq = Eq { preamp_db: 0.0, bands: FLAT_FOR_TESTS.to_vec(), preset: None };
        assert!(matches!(d.set_eq(&eq), Err(Error::EqNotReady)));
        assert!(matches!(d.set(SettingId::DigitalFilter, 8), Err(Error::OutOfRange { .. })));
        // The volume needs nothing read first.
        let frames: Vec<_> = d.set(SettingId::Volume, 20).unwrap().iter().map(|r| r.packet.data().to_vec()).collect();
        assert_eq!(heads(&frames, 3), ["77 93 14"]);
    }

    #[test]
    fn feature_reads_are_matched_by_command_mode_and_band() {
        let d = driver();
        let first = &d.init_requests()[0];
        assert!(first.is_reply(REPORT_ID, &f("77 A6 01 05 08")));
        assert!(!first.is_reply(REPORT_ID, &f("77 94 01")));
        assert!(!first.is_reply(REPORT_ID, &f("00 00")));
        let mode = read(cmd::GET_EQ_MODE, &[3], &[(2, 3)], 0);
        assert!(mode.is_reply(REPORT_ID, &f("77 8B 03")));
        assert!(!mode.is_reply(REPORT_ID, &f("77 8B 02")));
    }
}
