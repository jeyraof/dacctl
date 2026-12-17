//! FiiO HID protocol: FiiO's USB devices (BTR25 and others, and JadeAudio's and SNOWSKY's).
//!
//! Spec: `docs/protocols/fiio/hid.md`, model docs under `docs/protocols/fiio/`.
//!
//! Frames are `[AA 0A | BB 0B, seq_hi, seq_lo, cmd, len, payload…, crc8, EE]`. `AA 0A` writes and `BB 0B`
//! reads; replies start with `BB 0B` and are told apart by the command byte. The official app sends frames
//! in one of two ways, and each model's [`Profile`] says which: zero-padded to the output report, or exactly
//! as long as the frame; writes awaited or not. A BTR15's unnumbered HID interface takes the official `zt()`
//! raw frames verbatim (sequence `00 00`, CRC slot `00`, no padding). A BTR25 answers on report `0x07` with sequence `00 00` and
//! CRC `00`, and echoes each write as an `AA 0A` frame. Its writes wait for that echo and are resent without
//! it: a BTR25 once dropped a band write.
//!
//! Supported: reading the EQ, turning it on and off (models with a switch), choosing a preset, and writing
//! the bands and global gain of a user preset, followed by the official app's save command (`0x19`) on
//! models whose profile asks for it. A BTR25 keeps band writes through a power cycle, so it does not save.

use std::cell::Cell;
use std::collections::VecDeque;

use crate::driver::{Driver, Error, Update};
use crate::eq::{Eq, EqBand, EqSpec, FilterType};
use crate::model::{DeviceModel, SettingId};
use crate::transport::{Packet, ReplyMatch, Request};

/// Output report id of most models (BTR25 and others). The official app uses `0x01` for the KA17 and
/// `0x02` for the JadeAudio JA11 ([`Profile::report_id`]).
pub const REPORT_ID: u8 = 0x07;
/// Output report payload size of a BTR25.
pub const REPORT_LEN: usize = 63;

const SET: [u8; 2] = [0xAA, 0x0A];
const GET: [u8; 2] = [0xBB, 0x0B];
const END: u8 = 0xEE;
/// Header, sequence, command, length, CRC and end byte around the payload.
const FRAME_OVERHEAD: usize = 8;

const CMD_EQ_BAND: u8 = 0x15;
const CMD_EQ_PRESET: u8 = 0x16;
const CMD_EQ_GLOBAL_GAIN: u8 = 0x17;
const CMD_EQ_BAND_COUNT: u8 = 0x18;
const CMD_EQ_SAVE: u8 = 0x19;
const CMD_EQ_SWITCH: u8 = 0x1A;

const REPLY_TIMEOUT_MS: u32 = 1000;
/// A BTR25 sometimes holds a reply back until a later frame (docs/protocols/fiio/hid.md), so reads are
/// resent twice.
const QUERY_RETRIES: u8 = 2;

/// The reads made after connecting, in the official app's order: EQ switch, band count (each band is
/// read right after it, see [`FiioDriver::take_requests`]), preset, global gain.
const INIT_READS: &[u8] = &[CMD_EQ_SWITCH, CMD_EQ_BAND_COUNT, CMD_EQ_PRESET, CMD_EQ_GLOBAL_GAIN];
/// The same without the EQ switch.
const EQ_READS: &[u8] = &[CMD_EQ_BAND_COUNT, CMD_EQ_PRESET, CMD_EQ_GLOBAL_GAIN];
/// The EQ switch alone, for models that read the rest only with the EQ on.
const SWITCH_READ: &[u8] = &[CMD_EQ_SWITCH];
/// Reads that skip the band-count query, for a model whose band count is known but whose device does not
/// answer `0x18` (BTR15): global gain, then preset; the bands are queued from the known count.
const PRESET_GAIN_READS: &[u8] = &[CMD_EQ_GLOBAL_GAIN, CMD_EQ_PRESET];

/// How a model speaks the protocol, as the official app treats it. Each model file defines one and opens
/// [`FiioDriver`] with it.
#[derive(Debug)]
pub struct Profile {
    /// Output report id. The official app chooses it by product: `0x01` KA17, `0x02` JadeAudio JA11,
    /// [`REPORT_ID`] (`0x07`) the others. Replies are taken from any report id, as the official app does.
    pub report_id: u8,
    pub padding: Padding,
    pub write_confirm: WriteConfirm,
    /// Wait after every frame: the official app's queue interval for the model (100 ms, or 200 ms for the
    /// KA17, K13, K13 R2R, BR15 R2R and AIR AMP).
    pub frame_gap_ms: u32,
    pub eq_switch: EqSwitch,
    /// After turning the EQ on, read the band count, the bands, the preset and the global gain again, as
    /// the official app does. `false` reads only the switch back (BTR25, verified that way). Models whose
    /// reads need the EQ on ([`EqSwitch::ToggleReadsNeedOn`]) always read them.
    pub reread_on_enable: bool,
    /// Read every band's filter as peaking, whatever type byte the reply has (official app, BTR13).
    pub filter_read_as_peaking: bool,
    /// End each EQ apply with the official app's "save to device" (`0x19 [preset]`), after the reads that
    /// confirm the values. It writes the device's flash.
    pub save_after_apply: bool,
    /// Wait after choosing a preset before reading its values (official app: 1000 ms).
    pub preset_settle_ms: u32,
}

/// How long the frames sent are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Padding {
    /// Zero-padded to this many bytes ([`REPORT_LEN`] for the BTR25).
    Fixed(usize),
    /// Zero-padded by the platform to the device's output report length from its report descriptor
    /// ([`Packet::HidOutputPadded`]), as the official app's adapter path does.
    ReportSize,
    /// Exactly the frame, `8 + payload` bytes, as the official app's legacy path sends them.
    None,
    /// The official `zt()` raw frame, `8 + payload` bytes: sequence `00 00` and CRC slot `00`, unpadded. Padded
    /// 32-byte frames glitched the USB audio on a tested BTR15; its interface takes these raw frames (report 0).
    Raw,
}

/// How a write is confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteConfirm {
    /// Wait up to 1 s for the device's `AA 0A` echo with the same command, length and first payload
    /// byte, and resend twice without it (BTR25).
    Echo,
    /// Send without waiting for anything, then wait [`Profile::frame_gap_ms`] (or
    /// [`Profile::preset_settle_ms`] after choosing a preset). The reads that follow confirm the values.
    None,
}

/// The EQ switch (`0x1A`) as the official app treats it for the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqSwitch {
    /// The model has the `eq_enabled` setting: the switch is read at connect, and the user turns it on
    /// and off.
    Toggle,
    /// As `Toggle`, but with the EQ off the device may not answer the other reads: they are made only
    /// once the switch reads on, and again when the user turns the EQ on.
    ToggleReadsNeedOn,
    /// No switch: never read or written, and the EQ counts as on. No `eq_enabled` setting.
    Fixed,
    /// No `eq_enabled` setting: the switch is read once at connect and never written. With `require_on`,
    /// a switch that reads off stops the other reads, preset changes and EQ writes are refused, and the
    /// driver reports the state as `eq_enabled`. Without, the value is ignored and the EQ counts as on.
    CheckOnly { require_on: bool },
}

impl EqSwitch {
    /// Whether the model has the `eq_enabled` setting.
    pub const fn is_setting(self) -> bool {
        matches!(self, EqSwitch::Toggle | EqSwitch::ToggleReadsNeedOn)
    }

    /// Whether the driver tracks the switch and reports it as `eq_enabled`.
    const fn reports_state(self) -> bool {
        matches!(self, EqSwitch::Toggle | EqSwitch::ToggleReadsNeedOn | EqSwitch::CheckOnly { require_on: true })
    }

    /// Whether the other reads wait for the switch to read on.
    const fn reads_need_on(self) -> bool {
        matches!(self, EqSwitch::ToggleReadsNeedOn | EqSwitch::CheckOnly { require_on: true })
    }
}

/// CRC-8/MAXIM (Dallas 1-Wire): reflected polynomial `0x31`, initial value 0, no final XOR.
pub fn crc8(data: &[u8]) -> u8 {
    data.iter()
        .fold(0u8, |crc, &byte| (0..8).fold(crc ^ byte, |c, _| if c & 1 != 0 { (c >> 1) ^ 0x8C } else { c >> 1 }))
}

/// One official `zt()` frame, without padding: sequence `00 00` and CRC slot `00`.
fn frame_zero(head: [u8; 2], cmd: u8, payload: &[u8]) -> Vec<u8> {
    let len = u8::try_from(payload.len()).expect("payload too long");
    let mut out = Vec::with_capacity(payload.len() + FRAME_OVERHEAD);
    out.extend_from_slice(&head);
    out.extend([0, 0, cmd, len]);
    out.extend_from_slice(payload);
    out.extend([0, END]);
    out
}

/// One frame, without padding.
fn frame(head: [u8; 2], seq: u16, cmd: u8, payload: &[u8]) -> Vec<u8> {
    let len = u8::try_from(payload.len()).expect("payload too long");
    let mut out = Vec::with_capacity(payload.len() + FRAME_OVERHEAD);
    out.extend_from_slice(&head);
    out.extend_from_slice(&seq.to_be_bytes());
    out.push(cmd);
    out.push(len);
    out.extend_from_slice(payload);
    out.push(crc8(&out));
    out.push(END);
    out
}

/// The command and payload of a reply, or `None` when the report is not a well-formed `BB 0B` frame.
/// The sequence number, CRC and end byte are not checked: a BTR25 sends `00 00` and `00` for them.
fn reply(r: &[u8]) -> Option<(u8, &[u8])> {
    if r.len() < FRAME_OVERHEAD || r[..2] != GET {
        return None;
    }
    let len = usize::from(r[5]);
    let payload = r.get(6..6 + len)?;
    Some((r[4], payload))
}

/// A big-endian unsigned number of up to four bytes.
fn be_uint(bytes: &[u8]) -> Option<u32> {
    (1..=4).contains(&bytes.len()).then(|| bytes.iter().fold(0u32, |n, &b| (n << 8) | u32::from(b)))
}

/// One EQ band as the device reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawBand {
    /// Tenths of a dB.
    pub gain: i16,
    pub freq_hz: u16,
    /// Hundredths.
    pub q: u16,
    pub filter_type: u8,
}

/// Filter type codes, in the protocol's order (`00` peaking … `06` all pass).
const FILTER_CODES: [FilterType; 7] = [
    FilterType::Peaking,
    FilterType::LowShelf,
    FilterType::HighShelf,
    FilterType::BandPass,
    FilterType::LowPass,
    FilterType::HighPass,
    FilterType::AllPass,
];

impl RawBand {
    fn band(self) -> EqBand {
        EqBand {
            freq_hz: f64::from(self.freq_hz),
            q: f64::from(self.q) / 100.0,
            gain_db: f64::from(self.gain) / 10.0,
            // The official app reads unknown codes as peaking.
            filter: FILTER_CODES.get(usize::from(self.filter_type)).copied().unwrap_or_default(),
        }
    }

    /// The band at the device's resolution. `band` must have passed [`EqSpec::validate`].
    fn from_band(band: &EqBand) -> RawBand {
        RawBand {
            gain: (band.gain_db * 10.0).round() as i16,
            freq_hz: band.freq_hz.round() as u16,
            q: (band.q * 100.0).round() as u16,
            filter_type: FILTER_CODES.iter().position(|&t| t == band.filter).unwrap_or(0) as u8,
        }
    }

    /// Payload of a band write: `[band, gain, freq, Q, type]`, 16-bit values big-endian.
    fn payload(self, band: u8) -> [u8; 8] {
        let [g_hi, g_lo] = self.gain.to_be_bytes();
        let [f_hi, f_lo] = self.freq_hz.to_be_bytes();
        let [q_hi, q_lo] = self.q.to_be_bytes();
        [band, g_hi, g_lo, f_hi, f_lo, q_hi, q_lo, self.filter_type]
    }
}

/// Driver for FiiO HID devices.
///
/// The official app numbers frames in the order it sends them. To do the same, reads are handed out one
/// at a time: [`Driver::init_requests`] returns the first and each [`Driver::take_requests`] call the
/// next, so every frame is built just before it is sent.
#[derive(Debug)]
pub struct FiioDriver {
    model: &'static DeviceModel,
    profile: &'static Profile,
    /// Next frame's sequence number. A cell because [`Driver::init_requests`] takes `&self`.
    seq: Cell<u16>,
    /// Reads still to hand out, after the bands.
    reads: Cell<&'static [u8]>,
    /// Set while the next EQ switch reply decides whether to read the rest of the EQ ([`EQ_READS`]): at
    /// connect for models whose reads need the EQ on, and after turning the EQ on.
    reads_after_switch: Cell<bool>,
    /// Bands still to read, after a band count reply or from a known band count.
    band_reads: VecDeque<u8>,
    /// Band count for a model that does not answer the band-count query (BTR15).
    known_band_count: Option<u8>,
    eq_on: Option<bool>,
    preset: Option<u32>,
    /// EQ global gain, tenths of a dB.
    global_gain: Option<i16>,
    /// One entry per band once the device has reported the band count the model expects.
    bands: Vec<Option<RawBand>>,
}

impl FiioDriver {
    pub fn new(model: &'static DeviceModel, profile: &'static Profile) -> Self {
        debug_assert_eq!(
            model.setting(SettingId::EqEnabled).is_some(),
            profile.eq_switch.is_setting(),
            "{}: the `eq_enabled` setting must match the profile's EQ switch",
            model.id
        );
        // Without a switch to read, the EQ counts as on.
        let eq_on = (!profile.eq_switch.reports_state()).then_some(true);
        FiioDriver {
            model,
            profile,
            seq: Cell::new(0),
            reads: Cell::new(&[]),
            reads_after_switch: Cell::new(false),
            band_reads: VecDeque::new(),
            known_band_count: None,
            eq_on,
            preset: None,
            global_gain: None,
            bands: Vec::new(),
        }
    }

    /// Use a band count the model knows, skipping the device's band-count query. For devices that do not
    /// answer `0x18` (BTR15). The bands are read before the preset and global gain, like the normal path
    /// after a band-count reply.
    pub fn with_band_count(mut self, count: u8) -> Self {
        self.known_band_count = Some(count);
        self.bands = vec![None; usize::from(count)];
        self.band_reads = (0..count).collect();
        self
    }

    fn next_seq(&self) -> u16 {
        let seq = self.seq.get();
        self.seq.set(seq.wrapping_add(1));
        seq
    }

    /// The next frame, padded as the profile says.
    fn packet(&self, head: [u8; 2], cmd: u8, payload: &[u8]) -> Packet {
        let report_id = self.profile.report_id;
        match self.profile.padding {
            Padding::Raw => Packet::HidOutput { report_id, data: frame_zero(head, cmd, payload) },
            Padding::Fixed(len) => {
                let mut data = frame(head, self.next_seq(), cmd, payload);
                assert!(data.len() <= len, "frame longer than the report");
                data.resize(len, 0);
                Packet::HidOutput { report_id, data }
            }
            Padding::ReportSize => Packet::HidOutputPadded { report_id, data: frame(head, self.next_seq(), cmd, payload) },
            Padding::None => Packet::HidOutput { report_id, data: frame(head, self.next_seq(), cmd, payload) },
        }
    }

    /// A read. Its reply is the next `BB 0B` frame for the same command; for a band, for the same
    /// band too (the reply's first payload byte), so a late reply to another band is not taken for it.
    fn get(&self, cmd: u8, payload: &[u8]) -> Request {
        let mut bytes = vec![(0, GET[0]), (1, GET[1]), (4, cmd)];
        if cmd == CMD_EQ_BAND {
            bytes.push((6, payload[0]));
        }
        Request {
            packet: self.packet(GET, cmd, payload),
            reply: Some(ReplyMatch::Content { bytes }),
            timeout_ms: REPLY_TIMEOUT_MS,
            retries: QUERY_RETRIES,
            settle_ms: self.profile.frame_gap_ms,
        }
    }

    /// A write, confirmed as the profile says. With [`WriteConfirm::Echo`] the device's echo is an `AA 0A`
    /// frame with the same command, length and first payload byte (the band, for band writes); without
    /// an echo the write is resent, and writing the same value again is harmless.
    fn set_frame(&self, cmd: u8, payload: &[u8], settle_ms: u32) -> Request {
        let packet = self.packet(SET, cmd, payload);
        match self.profile.write_confirm {
            WriteConfirm::Echo => {
                let mut echo = vec![(0, SET[0]), (1, SET[1]), (4, cmd), (5, payload.len() as u8)];
                if let Some(&first) = payload.first() {
                    echo.push((6, first));
                }
                Request {
                    packet,
                    reply: Some(ReplyMatch::Content { bytes: echo }),
                    timeout_ms: REPLY_TIMEOUT_MS,
                    retries: QUERY_RETRIES,
                    settle_ms,
                }
            }
            WriteConfirm::None => Request { packet, reply: None, timeout_ms: 0, retries: 0, settle_ms },
        }
    }

    /// EQ global gain in tenths of a dB, once known.
    pub fn global_gain(&self) -> Option<i16> {
        self.global_gain
    }

    /// The EQ bands, one entry per band the device reported (`None` until read).
    pub fn bands(&self) -> &[Option<RawBand>] {
        &self.bands
    }

    fn eq_spec(&self) -> Option<&'static EqSpec> {
        self.model.eq
    }

    /// `[Update::Eq]` once the whole EQ is known.
    fn eq_updates(&self) -> Vec<Update> {
        if self.eq().is_some() { vec![Update::Eq] } else { Vec::new() }
    }

    /// Why the EQ cannot be changed while it is off: `with_switch` for models with an EQ switch here.
    fn eq_off(&self, with_switch: &'static str) -> &'static str {
        if self.profile.eq_switch.is_setting() { with_switch } else { "the EQ is off on the device" }
    }

    /// The selected preset, when its values may be changed: the EQ is on (as in the official app) and
    /// the preset is one of the model's editable ones.
    fn editable_preset(&self) -> Result<u8, Error> {
        let spec = self.eq_spec().ok_or(Error::NoEq)?;
        let editable = spec.device_presets.as_ref().map_or(&[][..], |p| p.editable);
        let (Some(on), Some(preset)) = (self.eq_on, self.preset) else { return Err(Error::EqNotReady) };
        if !on {
            return Err(Error::InvalidEq(self.eq_off("turn the EQ on first").into()));
        }
        match u8::try_from(preset) {
            Ok(preset) if editable.contains(&preset) => Ok(preset),
            _ => Err(Error::InvalidEq("built-in presets cannot be changed; choose a user preset".into())),
        }
    }

    /// Reads of every band and the global gain, to confirm what the device stored.
    fn eq_reads(&self) -> Vec<Request> {
        let mut out: Vec<_> = (0..self.bands.len() as u8).map(|band| self.get(CMD_EQ_BAND, &[band])).collect();
        out.push(self.get(CMD_EQ_GLOBAL_GAIN, &[]));
        out
    }

    fn check(&self, id: SettingId, value: i32) -> Result<(), Error> {
        let spec = self.model.setting(id).ok_or(Error::Unsupported(id))?;
        if spec.accepts(value) { Ok(()) } else { Err(Error::OutOfRange { id, value }) }
    }
}

impl Driver for FiioDriver {
    fn model(&self) -> &'static DeviceModel {
        self.model
    }

    fn init_requests(&self) -> Vec<Request> {
        let switch = self.profile.eq_switch;
        let reads = if self.known_band_count.is_some() {
            PRESET_GAIN_READS
        } else {
            match switch {
                EqSwitch::Fixed => EQ_READS,
                _ if switch.reads_need_on() => SWITCH_READ,
                _ => INIT_READS,
            }
        };
        self.reads_after_switch.set(self.known_band_count.is_none() && switch.reads_need_on());
        self.reads.set(&reads[1..]);
        vec![self.get(reads[0], &[])]
    }

    fn handle_input(&mut self, _report_id: u8, r: &[u8]) -> Vec<Update> {
        let Some((cmd, payload)) = reply(r) else { return Vec::new() };
        match (cmd, payload) {
            (CMD_EQ_SWITCH, [on, ..]) => {
                let on = *on != 0;
                if self.reads_after_switch.replace(false) && on {
                    self.reads.set(EQ_READS);
                }
                if !self.profile.eq_switch.reports_state() {
                    return Vec::new();
                }
                self.eq_on = Some(on);
                vec![Update::Setting { id: SettingId::EqEnabled, value: i32::from(on) }]
            }
            (CMD_EQ_BAND_COUNT, [count, ..]) => {
                let expected = self.eq_spec().map_or(0, |spec| spec.bands);
                if usize::from(*count) != expected || *count == 0 {
                    // Several models' band counts come from product pages. Rather than read or write bands
                    // the device may not have, leave the EQ alone.
                    self.bands.clear();
                    self.band_reads.clear();
                    let model = self.model.name;
                    return vec![Update::Warning(format!(
                        "The device reports {count} EQ bands, but dacctl expects {expected} for the {model}, so it \
                         leaves the EQ alone. Please report this."
                    ))];
                }
                if self.bands.len() != usize::from(*count) {
                    self.bands = vec![None; usize::from(*count)];
                }
                // Read every band next, unless a read of them is already under way.
                if self.band_reads.is_empty() {
                    self.band_reads.extend(0..*count);
                }
                Vec::new()
            }
            (CMD_EQ_PRESET, bytes) => {
                let Some(preset) = be_uint(bytes) else { return Vec::new() };
                self.preset = Some(preset);
                let mut out = self.eq_updates();
                if let Ok(value) = i32::try_from(preset) {
                    out.insert(0, Update::Setting { id: SettingId::EqPreset, value });
                }
                out
            }
            (CMD_EQ_GLOBAL_GAIN, [hi, lo, ..]) => {
                self.global_gain = Some(i16::from_be_bytes([*hi, *lo]));
                self.eq_updates()
            }
            (CMD_EQ_BAND, [band, g_hi, g_lo, f_hi, f_lo, q_hi, q_lo, filter_type, ..]) => {
                let peaking = self.profile.filter_read_as_peaking;
                let Some(slot) = self.bands.get_mut(usize::from(*band)) else { return Vec::new() };
                *slot = Some(RawBand {
                    gain: i16::from_be_bytes([*g_hi, *g_lo]),
                    freq_hz: u16::from_be_bytes([*f_hi, *f_lo]),
                    q: u16::from_be_bytes([*q_hi, *q_lo]),
                    filter_type: if peaking { 0 } else { *filter_type },
                });
                self.eq_updates()
            }
            _ => Vec::new(),
        }
    }

    /// The next read: a band, if a band count reply asked for them, else the next read of the EQ.
    fn take_requests(&mut self) -> Vec<Request> {
        if let Some(band) = self.band_reads.pop_front() {
            return vec![self.get(CMD_EQ_BAND, &[band])];
        }
        let Some((&cmd, rest)) = self.reads.get().split_first() else { return Vec::new() };
        self.reads.set(rest);
        vec![self.get(cmd, &[])]
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        self.check(id, value)?;
        match id {
            SettingId::EqEnabled if self.profile.eq_switch.is_setting() => {
                let on = u8::from(value == 1);
                // Once the switch reads back on, read the rest of the EQ (handed out by `take_requests`).
                let reread = self.profile.reread_on_enable || self.profile.eq_switch.reads_need_on();
                self.reads_after_switch.set(on == 1 && reread);
                Ok(vec![self.set_frame(CMD_EQ_SWITCH, &[on], self.profile.frame_gap_ms), self.get(CMD_EQ_SWITCH, &[])])
            }
            SettingId::EqPreset => {
                // As the official app: no preset change while the EQ is off.
                match self.eq_on {
                    Some(true) => {}
                    Some(false) => {
                        let reason = self.eq_off("turn the EQ on before choosing a preset");
                        return Err(Error::NotAllowed { id, reason });
                    }
                    None => return Err(Error::NotReady(id)),
                }
                if self.bands.is_empty() {
                    return Err(Error::NotReady(id));
                }
                // Then read back what the official app reads after a preset change: the preset, every
                // band and the global gain.
                let mut out = vec![self.set_frame(CMD_EQ_PRESET, &[value as u8], self.profile.preset_settle_ms)];
                out.push(self.get(CMD_EQ_PRESET, &[]));
                out.extend(self.eq_reads());
                Ok(out)
            }
            _ => Err(Error::Unsupported(id)),
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        match id {
            SettingId::EqEnabled if self.profile.eq_switch.reports_state() => self.eq_on.map(i32::from),
            SettingId::EqPreset => self.preset.and_then(|p| i32::try_from(p).ok()),
            _ => None,
        }
    }

    fn firmware(&self) -> Option<&str> {
        // A BTR25 does not answer the firmware version read (docs/protocols/fiio/hid.md).
        None
    }

    /// The selected preset's values, once the preset, every band and the global gain are known.
    fn eq(&self) -> Option<Eq> {
        self.eq_spec()?;
        let preset = u8::try_from(self.preset?).ok();
        let bands = self.bands.iter().map(|b| b.map(RawBand::band)).collect::<Option<Vec<_>>>()?;
        if bands.is_empty() {
            return None;
        }
        Some(Eq { preamp_db: f64::from(self.global_gain?) / 10.0, bands, preset })
    }

    /// Writes every band and the global gain into the selected user preset and reads them back; then,
    /// if the profile asks for it, saves the preset (`0x19`). The EQ's preset number is ignored: the values
    /// go to the selected preset. A BTR25 keeps them through a power cycle without a save command.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.eq_spec().ok_or(Error::NoEq)?;
        if self.eq_on == Some(false) {
            return Err(Error::InvalidEq(self.eq_off("turn the EQ on first").into()));
        }
        if self.bands.is_empty() {
            return Err(Error::EqNotReady);
        }
        let preset = self.editable_preset()?;
        spec.validate(eq).map_err(Error::InvalidEq)?;
        let gap = self.profile.frame_gap_ms;
        let mut out: Vec<_> = eq
            .bands
            .iter()
            .enumerate()
            .map(|(i, band)| self.set_frame(CMD_EQ_BAND, &RawBand::from_band(band).payload(i as u8), gap))
            .collect();
        let gain = ((eq.preamp_db * 10.0).round() as i16).to_be_bytes();
        out.push(self.set_frame(CMD_EQ_GLOBAL_GAIN, &gain, gap));
        out.extend(self.eq_reads());
        if self.profile.save_after_apply {
            out.push(self.set_frame(CMD_EQ_SAVE, &[preset], gap));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::btr25::{BTR25, BTR25_FLAT, BTR25_PROFILE};

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    /// A frame as listed in the docs, zero-padded to the report size.
    fn padded(head: &[u8]) -> Vec<u8> {
        let mut v = head.to_vec();
        v.resize(REPORT_LEN, 0);
        v
    }

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// Bytes from a log, padded with zeros to the 63-byte report as they appeared there.
    fn real(s: &str) -> Vec<u8> {
        padded(&hex(s))
    }

    // Replies from a real BTR25 (dacctl log, 2026-12-06).
    const REAL_EQ_OFF: &str = "BB 0B 00 00 1A 01 00 00 EE";
    const REAL_BAND_COUNT: &str = "BB 0B 00 00 18 01 0A 00 EE";
    const REAL_BANDS: [&str; 10] = [
        "BB 0B 00 00 15 08 00 00 00 00 20 00 47 00 00 EE",
        "BB 0B 00 00 15 08 01 00 00 00 40 00 47 00 00 EE",
        "BB 0B 00 00 15 08 02 00 00 00 7D 00 47 00 00 EE",
        "BB 0B 00 00 15 08 03 00 00 00 FA 00 47 00 00 EE",
        "BB 0B 00 00 15 08 04 00 00 01 F4 00 47 00 00 EE",
        "BB 0B 00 00 15 08 05 00 00 03 E8 00 47 00 00 EE",
        "BB 0B 00 00 15 08 06 00 00 07 D0 00 47 00 00 EE",
        "BB 0B 00 00 15 08 07 00 00 0F A0 00 47 00 00 EE",
        "BB 0B 00 00 15 08 08 00 00 1F 40 00 47 00 00 EE",
        "BB 0B 00 00 15 08 09 00 00 3E 80 00 47 00 00 EE",
    ];
    const REAL_PRESET_USER10: &str = "BB 0B 00 00 16 01 A9 00 EE";
    const REAL_PRESET_ROCK: &str = "BB 0B 00 00 16 01 02 00 EE";
    /// Bands of the built-in Rock preset (dacctl log, 2026-12-06).
    const REAL_ROCK_BANDS: [&str; 10] = [
        "BB 0B 00 00 15 08 00 00 22 00 20 00 47 00 00 EE",
        "BB 0B 00 00 15 08 01 00 1A 00 40 00 47 00 00 EE",
        "BB 0B 00 00 15 08 02 00 14 00 7D 00 47 00 00 EE",
        "BB 0B 00 00 15 08 03 00 0C 00 FA 00 47 00 00 EE",
        "BB 0B 00 00 15 08 04 FF E8 01 F4 00 47 00 00 EE",
        "BB 0B 00 00 15 08 05 FF F4 03 E8 00 47 00 00 EE",
        "BB 0B 00 00 15 08 06 00 02 07 D0 00 47 00 00 EE",
        "BB 0B 00 00 15 08 07 00 17 0F A0 00 47 00 00 EE",
        "BB 0B 00 00 15 08 08 00 21 1F 40 00 47 00 00 EE",
        "BB 0B 00 00 15 08 09 00 2A 3E 80 00 47 00 00 EE",
    ];
    const REAL_ROCK_GLOBAL_GAIN: &str = "BB 0B 00 00 17 02 FF C4 00 EE";
    /// The device's echo of "EQ on" and of choosing Rock.
    const REAL_ECHO_EQ_ON: &str = "AA 0A 00 00 1A 01 01 00 EE";
    const REAL_ECHO_ROCK: &str = "AA 0A 00 00 16 01 02 00 EE";
    const REAL_GLOBAL_GAIN_0: &str = "BB 0B 00 00 17 02 00 00 00 EE";

    /// The real device's reply to a request, by command (and band).
    fn real_reply(request: &[u8]) -> Option<Vec<u8>> {
        Some(real(match request[4] {
            CMD_EQ_SWITCH => REAL_EQ_OFF,
            CMD_EQ_BAND_COUNT => REAL_BAND_COUNT,
            CMD_EQ_BAND => REAL_BANDS[usize::from(request[6])],
            CMD_EQ_PRESET => REAL_PRESET_USER10,
            CMD_EQ_GLOBAL_GAIN => REAL_GLOBAL_GAIN_0,
            _ => return None,
        }))
    }

    fn driver() -> FiioDriver {
        FiioDriver::new(&BTR25, &BTR25_PROFILE)
    }

    /// Runs the init reads as a platform runner does, answering with `answer`. Returns every request
    /// sent.
    fn run_init(d: &mut FiioDriver, answer: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Vec<Request> {
        let mut sent = Vec::new();
        let mut queue: VecDeque<Request> = d.init_requests().into();
        while let Some(request) = queue.pop_front() {
            if let Some(r) = answer(request.packet.data()) {
                assert!(request.is_reply(REPORT_ID, &r));
                d.handle_input(REPORT_ID, &r);
            }
            sent.push(request);
            for next in d.take_requests().into_iter().rev() {
                queue.push_front(next);
            }
        }
        sent
    }

    /// A driver that has read the real device's state, with the EQ turned on.
    fn connected_with_eq_on() -> FiioDriver {
        let mut d = driver();
        run_init(&mut d, real_reply);
        d.handle_input(REPORT_ID, &real("BB 0B 00 00 1A 01 01 00 EE"));
        d
    }

    // Expected frames and CRCs below are those the official FiiO Control web app builds
    // (docs/protocols/fiio/hid.md).

    #[test]
    fn crc_matches_the_official_app() {
        assert_eq!(crc8(&[0xBB, 0x0B, 0x00, 0x00, 0x1A, 0x00]), 0x84);
        assert_eq!(crc8(&[0xBB, 0x0B, 0x00, 0x01, 0x1A, 0x00]), 0x2F);
        assert_eq!(crc8(&[0xAA, 0x0A, 0x00, 0x00, 0x16, 0x01, 0xA0]), 0xCC);
        let band = [0xAA, 0x0A, 0x00, 0x00, 0x15, 0x08, 0x00, 0xFF, 0xDD, 0x03, 0xE8, 0x00, 0x8D, 0x00];
        assert_eq!(crc8(&band), 0xE8);
        assert_eq!(crc8(&[0xAA, 0x0A, 0x00, 0x00, 0x17, 0x02, 0xFF, 0xC4]), 0xC6);
    }

    #[test]
    fn init_reads_like_the_official_app_and_learns_the_real_state() {
        let mut d = driver();
        let sent = run_init(&mut d, real_reply);
        // The frames dacctl sent to the real device (log, 2026-12-06).
        assert_eq!(
            data(&sent),
            [
                "BB 0B 00 00 1A 00 84 EE",
                "BB 0B 00 01 18 00 BE EE",
                "BB 0B 00 02 15 01 00 71 EE",
                "BB 0B 00 03 15 01 01 A0 EE",
                "BB 0B 00 04 15 01 02 C4 EE",
                "BB 0B 00 05 15 01 03 15 EE",
                "BB 0B 00 06 15 01 04 1E EE",
                "BB 0B 00 07 15 01 05 CF EE",
                "BB 0B 00 08 15 01 06 B7 EE",
                "BB 0B 00 09 15 01 07 66 EE",
                "BB 0B 00 0A 15 01 08 AF EE",
                "BB 0B 00 0B 15 01 09 7E EE",
                "BB 0B 00 0C 16 00 72 EE",
                "BB 0B 00 0D 17 00 1D EE",
            ]
            .map(real)
        );
        for r in &sent {
            assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
        }
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        assert_eq!(d.value(SettingId::EqPreset), Some(0xA9));
        assert_eq!(d.global_gain(), Some(0));
        let freqs: Vec<_> = d.bands().iter().map(|b| b.unwrap().freq_hz).collect();
        assert_eq!(freqs, [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]);
        assert!(d.bands().iter().all(|b| matches!(b, Some(RawBand { gain: 0, q: 71, filter_type: 0, .. }))));
    }

    #[test]
    fn sequence_numbers_wrap_like_the_official_app() {
        let mut d = driver();
        d.seq.set(0xFFFF);
        let sent = run_init(&mut d, real_reply);
        assert_eq!(&sent[0].packet.data()[2..4], &[0xFF, 0xFF]);
        assert_eq!(&sent[1].packet.data()[2..4], &[0x00, 0x00]);
    }

    #[test]
    fn replies_match_by_command_on_any_report() {
        let request = &driver().init_requests()[0];
        assert!(request.is_reply(0x07, &real(REAL_EQ_OFF)));
        assert!(request.is_reply(0x4B, &real(REAL_EQ_OFF)));
        assert!(!request.is_reply(0x07, &real(REAL_PRESET_USER10)));
        // A write frame is not a reply.
        let mut write = real(REAL_EQ_OFF);
        write[..2].copy_from_slice(&[0xAA, 0x0A]);
        assert!(!request.is_reply(0x07, &write));
    }

    #[test]
    fn a_missing_band_count_skips_the_bands_but_not_the_rest() {
        let mut d = driver();
        let sent = run_init(&mut d, |r| if r[4] == CMD_EQ_BAND_COUNT { None } else { real_reply(r) });
        assert!(sent.iter().all(|r| r.packet.data()[4] != CMD_EQ_BAND));
        assert_eq!(sent.len(), INIT_READS.len());
        assert_eq!(d.value(SettingId::EqPreset), Some(0xA9));
    }

    #[test]
    fn re_reading_reads_the_bands_again() {
        let mut d = driver();
        run_init(&mut d, real_reply);
        let again = run_init(&mut d, real_reply);
        assert_eq!(again.iter().filter(|r| r.packet.data()[4] == CMD_EQ_BAND).count(), 10);
        assert_eq!(again.len(), INIT_READS.len() + 10);
    }

    #[test]
    fn implausible_band_counts_are_ignored() {
        for count in [0, 21, 255] {
            let mut d = driver();
            d.handle_input(REPORT_ID, &real(&format!("BB 0B 00 00 18 01 {count:02X} 00 EE")));
            assert!(d.band_reads.is_empty());
            assert!(d.bands().is_empty());
        }
    }

    #[test]
    fn eq_switch_and_preset_replies_are_updates() {
        let mut d = driver();
        assert_eq!(
            d.handle_input(REPORT_ID, &real(REAL_EQ_OFF)),
            vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]
        );
        assert_eq!(
            d.handle_input(REPORT_ID, &real(REAL_PRESET_USER10)),
            vec![Update::Setting { id: SettingId::EqPreset, value: 0xA9 }]
        );
        // Once the bands and global gain are known, a preset reply also reports the EQ.
        let mut d = connected_with_eq_on();
        assert_eq!(
            d.handle_input(REPORT_ID, &real(REAL_PRESET_USER10)),
            vec![Update::Setting { id: SettingId::EqPreset, value: 0xA9 }, Update::Eq]
        );
    }

    #[test]
    fn eq_switch_writes_then_reads_back() {
        let mut d = driver();
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        // The official app's frame for turning the EQ on, at sequence 0.
        assert_eq!(data(&requests[..1]), vec![padded(&[0xAA, 0x0A, 0x00, 0x00, 0x1A, 0x01, 0x01, 0x86, 0xEE])]);
        assert_eq!((requests[0].retries, requests[0].settle_ms), (2, 100));
        // Confirmed by the device's echo (dacctl log, 2026-12-06), not by a read reply.
        assert!(requests[0].is_reply(REPORT_ID, &real(REAL_ECHO_EQ_ON)));
        assert!(!requests[0].is_reply(REPORT_ID, &real("BB 0B 00 00 1A 01 01 00 EE")));
        assert_eq!(requests[1].packet.data()[..6], [0xBB, 0x0B, 0x00, 0x01, 0x1A, 0x00]);
        assert!(requests[1].reply.is_some());
        let off = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(off[0].packet.data()[4..7], [0x1A, 0x01, 0x00]);
        assert_eq!(d.set(SettingId::EqEnabled, 2), Err(Error::OutOfRange { id: SettingId::EqEnabled, value: 2 }));
    }

    #[test]
    fn preset_change_waits_then_reads_the_preset_bands_and_global_gain() {
        let mut d = connected_with_eq_on();
        d.seq.set(0);
        let requests = d.set(SettingId::EqPreset, 0xA0).unwrap();
        // The official app's frame for choosing USER1, at sequence 0.
        assert_eq!(data(&requests[..1]), vec![padded(&[0xAA, 0x0A, 0x00, 0x00, 0x16, 0x01, 0xA0, 0xCC, 0xEE])]);
        assert_eq!(requests[0].settle_ms, 1000);
        assert!(requests[0].is_reply(REPORT_ID, &real("AA 0A 00 00 16 01 A0 00 EE")));
        assert!(!requests[0].is_reply(REPORT_ID, &real(REAL_ECHO_ROCK)));
        let reads: Vec<_> = requests[1..].iter().map(|r| (r.packet.data()[4], r.packet.data()[6])).collect();
        let mut expected = vec![(CMD_EQ_PRESET, crc8(&[0xBB, 0x0B, 0, 1, 0x16, 0]))];
        expected.extend((0..10).map(|band| (CMD_EQ_BAND, band)));
        expected.push((CMD_EQ_GLOBAL_GAIN, crc8(&[0xBB, 0x0B, 0, 12, 0x17, 0])));
        assert_eq!(reads, expected);
        assert!(requests[1..].iter().all(|r| r.reply.is_some()));
    }

    #[test]
    fn preset_change_needs_the_eq_on_and_a_known_preset() {
        let mut d = driver();
        assert_eq!(d.set(SettingId::EqPreset, 0xA0), Err(Error::NotReady(SettingId::EqPreset)));
        run_init(&mut d, real_reply);
        assert!(matches!(d.set(SettingId::EqPreset, 0xA0), Err(Error::NotAllowed { id: SettingId::EqPreset, .. })));
        let mut d = connected_with_eq_on();
        for bad in [7, 0x9F, 0xAA, 0xEF, 0xF1, 256] {
            assert_eq!(d.set(SettingId::EqPreset, bad), Err(Error::OutOfRange { id: SettingId::EqPreset, value: bad }));
        }
        assert!(d.set(SettingId::EqPreset, 0xF0).is_ok());
    }

    #[test]
    fn rock_preset_is_read_from_real_replies() {
        let mut d = connected_with_eq_on();
        let requests = d.set(SettingId::EqPreset, 0x02).unwrap();
        for r in [REAL_PRESET_ROCK].iter().chain(&REAL_ROCK_BANDS).chain([&REAL_ROCK_GLOBAL_GAIN]) {
            let r = real(r);
            assert_eq!(requests.iter().filter(|q| q.is_reply(REPORT_ID, &r)).count(), 1);
            d.handle_input(REPORT_ID, &r);
        }
        assert_eq!(d.value(SettingId::EqPreset), Some(0x02));
        assert_eq!(d.global_gain(), Some(-60));
        let gains: Vec<_> = d.bands().iter().map(|b| b.unwrap().gain).collect();
        assert_eq!(gains, [34, 26, 20, 12, -24, -12, 2, 23, 33, 42]);
    }

    #[test]
    fn a_late_reply_for_another_band_is_not_taken() {
        // A BTR25 once delivered two replies for band 5 seconds late, after a later frame.
        let mut d = connected_with_eq_on();
        let requests = d.set(SettingId::EqPreset, 0x02).unwrap();
        let band6 = requests.iter().find(|r| r.packet.data()[4] == CMD_EQ_BAND && r.packet.data()[6] == 6).unwrap();
        assert!(!band6.is_reply(REPORT_ID, &real(REAL_BANDS[5])));
        assert!(band6.is_reply(REPORT_ID, &real(REAL_ROCK_BANDS[6])));
    }

    #[test]
    fn write_echoes_confirm_writes_but_are_not_read_replies() {
        let mut d = connected_with_eq_on();
        let requests = d.set(SettingId::EqPreset, 0x02).unwrap();
        // The echo confirms the write and nothing else; the state comes from the reads after it.
        let echo = real(REAL_ECHO_ROCK);
        let confirmed: Vec<_> = requests.iter().filter(|r| r.is_reply(REPORT_ID, &echo)).collect();
        assert_eq!(confirmed.len(), 1);
        assert_eq!(confirmed[0].packet.data()[..2], [0xAA, 0x0A]);
        for echo in [REAL_ECHO_EQ_ON, REAL_ECHO_ROCK] {
            assert!(d.handle_input(REPORT_ID, &real(echo)).is_empty());
        }
        assert_eq!(d.value(SettingId::EqPreset), Some(0xA9));
    }

    #[test]
    fn malformed_and_foreign_reports_are_ignored() {
        let mut d = driver();
        // Too short, a write header, a payload longer than the report, and a media key report.
        for r in
            [hex("BB 0B 00 00 1A"), hex("AA 0A 00 00 1A 01 01 00 EE"), hex("BB 0B 00 00 16 C8 01 00"), vec![0x01; 63]]
        {
            assert!(d.handle_input(REPORT_ID, &r).is_empty());
        }
        // A band reply before the band count is known.
        d.handle_input(REPORT_ID, &real(REAL_BANDS[0]));
        assert!(d.bands().is_empty());
        assert_eq!(d.value(SettingId::EqEnabled), None);
    }

    #[test]
    fn other_settings_are_unsupported() {
        let mut d = connected_with_eq_on();
        assert_eq!(d.set(SettingId::DigitalFilter, 1), Err(Error::Unsupported(SettingId::DigitalFilter)));
        assert_eq!(d.value(SettingId::Balance), None);
    }

    #[test]
    fn eq_is_the_selected_presets_values_once_all_are_read() {
        let mut d = driver();
        run_init(&mut d, real_reply);
        let eq = d.eq().unwrap();
        assert_eq!(eq.preset, Some(0xA9));
        assert_eq!(eq.preamp_db, 0.0);
        assert_eq!(eq.bands, BTR25_FLAT);
        // The bands alone do not complete it; the global gain read after the preset does.
        let mut d = driver();
        d.handle_input(REPORT_ID, &real(REAL_BAND_COUNT));
        for band in REAL_BANDS {
            assert!(!d.handle_input(REPORT_ID, &real(band)).contains(&Update::Eq));
        }
        d.handle_input(REPORT_ID, &real(REAL_PRESET_USER10));
        assert_eq!(d.handle_input(REPORT_ID, &real(REAL_GLOBAL_GAIN_0)), vec![Update::Eq]);
    }

    #[test]
    fn rock_eq_reads_as_its_values() {
        let mut d = connected_with_eq_on();
        for r in [REAL_PRESET_ROCK].iter().chain(&REAL_ROCK_BANDS).chain([&REAL_ROCK_GLOBAL_GAIN]) {
            d.handle_input(REPORT_ID, &real(r));
        }
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db), (Some(2), -6.0));
        assert_eq!(eq.bands[4], EqBand::peaking(500.0, 0.71, -2.4));
    }

    #[test]
    fn set_eq_writes_each_band_and_the_global_gain_into_the_user_preset() {
        let mut d = connected_with_eq_on();
        let mut eq = d.eq().unwrap();
        eq.bands[0] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(100.0, 0.7, 3.5) };
        eq.bands[5] = EqBand::peaking(1000.0, 1.41, -3.5);
        eq.preamp_db = -6.0;
        d.seq.set(0);
        let requests = d.set_eq(&eq).unwrap();
        // Writes of 10 bands and the global gain, each confirmed by its echo; then reads of them.
        assert_eq!(requests.len(), 22);
        assert!(requests[..11].iter().all(|r| r.packet.data()[..2] == [0xAA, 0x0A] && r.retries == 2));
        assert!(requests[11..].iter().all(|r| r.packet.data()[..2] == [0xBB, 0x0B]));
        // A real BTR25's echo of band 5 at −6 dB confirms only the band 5 write.
        let echo = real("AA 0A 00 00 15 08 05 FF C4 03 E8 00 47 00 00 EE");
        let confirmed: Vec<_> =
            requests.iter().filter(|r| r.is_reply(REPORT_ID, &echo)).map(|r| r.packet.data()[6]).collect();
        assert_eq!(confirmed, [5]);
        // Band 5 as the official app writes −3.5 dB at 1000 Hz, Q 1.41, peaking (CRC at sequence 5).
        let band5 = [0xAA, 0x0A, 0x00, 0x05, 0x15, 0x08, 0x05, 0xFF, 0xDD, 0x03, 0xE8, 0x00, 0x8D, 0x00];
        let mut expected = band5.to_vec();
        expected.extend([crc8(&band5), 0xEE]);
        assert_eq!(requests[5].packet.data(), padded(&expected));
        // Band 0: +3.5 dB at 100 Hz, Q 0.70, low shelf.
        assert_eq!(requests[0].packet.data()[4..14], [0x15, 0x08, 0x00, 0x00, 0x23, 0x00, 0x64, 0x00, 0x46, 0x01]);
        // Global gain −6.0 dB, the official app's example frame apart from the sequence number.
        assert_eq!(requests[10].packet.data()[4..8], [0x17, 0x02, 0xFF, 0xC4]);
    }

    #[test]
    fn set_eq_refuses_built_in_presets_eq_off_and_invalid_values() {
        let mut d = connected_with_eq_on();
        for r in [REAL_PRESET_ROCK].iter().chain(&REAL_ROCK_BANDS).chain([&REAL_ROCK_GLOBAL_GAIN]) {
            d.handle_input(REPORT_ID, &real(r));
        }
        let rock = d.eq().unwrap();
        assert!(matches!(d.set_eq(&rock), Err(Error::InvalidEq(m)) if m.contains("built-in")));

        let mut d = driver();
        run_init(&mut d, real_reply);
        let user10 = d.eq().unwrap();
        assert!(matches!(d.set_eq(&user10), Err(Error::InvalidEq(m)) if m.contains("EQ on")));

        let mut d = connected_with_eq_on();
        let mut loud = user10.clone();
        loud.bands[0].gain_db = 12.1;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        assert_eq!(driver().set_eq(&user10), Err(Error::EqNotReady));
    }
}

/// The profile's choices, on models defined here for the purpose: the official app's legacy path (KA15),
/// reads that need the EQ on (FX17), a switch that is only checked (QX13, BTR17), and so on.
#[cfg(test)]
mod profile_tests {
    use super::*;
    use crate::devices::fiio::btr25::{BTR25, BTR25_PROFILE};
    use crate::devices::fiio::testing::{
        GET, SET, SimDevice, device_frame, frame as official_frame, hex, run, run_init,
    };
    use crate::eq::{DevicePresets, Limits};
    use crate::model::{Choice, SettingKind, SettingSpec, Unit};

    fn unopenable() -> Box<dyn Driver> {
        unreachable!("the tests open these models with FiioDriver::new")
    }

    const fn flat(freq_hz: f64) -> EqBand {
        EqBand::peaking(freq_hz, 1.0, 0.0)
    }

    /// The official app's flat bands.
    const FLAT: [EqBand; 10] = [
        flat(32.0),
        flat(64.0),
        flat(125.0),
        flat(250.0),
        flat(500.0),
        flat(1000.0),
        flat(2000.0),
        flat(4000.0),
        flat(8000.0),
        flat(16_000.0),
    ];

    const fn spec(bands: usize, editable: &'static [u8]) -> EqSpec {
        EqSpec {
            bands,
            freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
            gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
            q: Limits { min: 0.25, max: 8.0, step: 0.01 },
            preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
            sample_rate_hz: 96_000.0,
            default_bands: FLAT.split_at(bands).0,
            presets: &[],
            filter_types: &FilterType::ALL,
            device_presets: Some(DevicePresets { editable }),
        }
    }

    static SPEC_10: EqSpec = spec(10, &[7, 8, 9]);
    static SPEC_8: EqSpec = spec(8, &[160]);

    const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
        Choice { value, key, label }
    }

    const PRESET_KIND: SettingKind = SettingKind::Choice(&[
        choice(0, "jazz", "Jazz"),
        choice(1, "pop", "Pop"),
        choice(7, "user1", "USER1"),
        choice(8, "user2", "USER2"),
        choice(9, "user3", "USER3"),
        choice(160, "user1", "USER1"),
    ]);
    const PRESET: SettingSpec =
        SettingSpec { id: SettingId::EqPreset, label: "EQ Preset", kind: PRESET_KIND, unit: Unit::NONE };
    const SWITCH: SettingSpec =
        SettingSpec { id: SettingId::EqEnabled, label: "EQ", kind: SettingKind::Toggle, unit: Unit::NONE };

    const fn model(id: &'static str, settings: &'static [SettingSpec], eq: &'static EqSpec) -> DeviceModel {
        DeviceModel {
            id,
            vendor: "FiiO",
            name: "Test",
            verified: false,
            hid_ids: &[],
            product_names: &[],
            name_filters: &[],
            settings,
            eq: Some(eq),
            open: unopenable,
        }
    }

    /// 10 bands, no `eq_enabled` setting.
    static NO_SWITCH: DeviceModel = model("test.no-switch", &[PRESET], &SPEC_10);
    /// 8 bands and the `eq_enabled` setting.
    static WITH_SWITCH: DeviceModel = model("test.with-switch", &[SWITCH, PRESET], &SPEC_8);

    /// The official app's legacy path, as for a KA15.
    const LEGACY: Profile = Profile {
        report_id: REPORT_ID,
        padding: Padding::None,
        write_confirm: WriteConfirm::None,
        frame_gap_ms: 100,
        eq_switch: EqSwitch::Fixed,
        reread_on_enable: false,
        filter_read_as_peaking: false,
        save_after_apply: true,
        preset_settle_ms: 1000,
    };
    static KA15_LIKE: Profile = LEGACY;
    static KA17_LIKE: Profile = Profile { report_id: 0x01, frame_gap_ms: 200, ..LEGACY };
    static BTR13_LIKE: Profile = Profile { filter_read_as_peaking: true, ..LEGACY };
    static BTR17_LIKE: Profile = Profile { eq_switch: EqSwitch::CheckOnly { require_on: false }, ..LEGACY };
    static FX17_LIKE: Profile = Profile { eq_switch: EqSwitch::ToggleReadsNeedOn, reread_on_enable: true, ..LEGACY };
    static K13_LIKE: Profile = Profile { eq_switch: EqSwitch::Toggle, reread_on_enable: true, ..LEGACY };
    static QX13_LIKE: Profile =
        Profile { padding: Padding::ReportSize, eq_switch: EqSwitch::CheckOnly { require_on: true }, ..LEGACY };

    fn bands_read(n: usize) -> Vec<(bool, u8)> {
        vec![(false, CMD_EQ_BAND); n]
    }

    /// The reads of the whole EQ after the switch: band count, bands, preset, global gain.
    fn eq_reads(bands: usize) -> Vec<(bool, u8)> {
        [vec![(false, CMD_EQ_BAND_COUNT)], bands_read(bands), vec![(false, CMD_EQ_PRESET), (false, CMD_EQ_GLOBAL_GAIN)]]
            .concat()
    }

    // The official app's frames at sequence 0 (docs/protocols/fiio/hid.md).
    #[test]
    fn frames_match_the_official_app() {
        for (head, cmd, payload, expected) in [
            (GET, 0x1A, &[][..], "BB 0B 00 00 1A 00 84 EE"),
            (GET, 0x18, &[], "BB 0B 00 00 18 00 15 EE"),
            (GET, 0x16, &[], "BB 0B 00 00 16 00 C9 EE"),
            (GET, 0x15, &[0], "BB 0B 00 00 15 01 00 76 EE"),
            (GET, 0x17, &[], "BB 0B 00 00 17 00 0D EE"),
            (SET, 0x1A, &[1], "AA 0A 00 00 1A 01 01 86 EE"),
            (SET, 0x1A, &[0], "AA 0A 00 00 1A 01 00 D8 EE"),
            (SET, 0x16, &[0x04], "AA 0A 00 00 16 01 04 02 EE"),
            (SET, 0x19, &[0x04], "AA 0A 00 00 19 01 04 5D EE"),
            (SET, 0x16, &[0x07], "AA 0A 00 00 16 01 07 E0 EE"),
            (SET, 0x19, &[0x09], "AA 0A 00 00 19 01 09 A0 EE"),
            (SET, 0x16, &[0x03], "AA 0A 00 00 16 01 03 81 EE"),
            (SET, 0x16, &[0xA0], "AA 0A 00 00 16 01 A0 CC EE"),
            (SET, 0x19, &[0xA0], "AA 0A 00 00 19 01 A0 93 EE"),
            (SET, 0x16, &[0xF0], "AA 0A 00 00 16 01 F0 17 EE"),
            (SET, 0x16, &[0x08], "AA 0A 00 00 16 01 08 A1 EE"),
            (SET, 0x15, &[0, 0, 0, 0, 0x20, 0, 0x64, 0], "AA 0A 00 00 15 08 00 00 00 00 20 00 64 00 CC EE"),
            (SET, 0x15, &[2, 0xFF, 0xDD, 0x03, 0xE8, 0, 0x8D, 1], "AA 0A 00 00 15 08 02 FF DD 03 E8 00 8D 01 30 EE"),
            (SET, 0x17, &[0xFF, 0xC4], "AA 0A 00 00 17 02 FF C4 C6 EE"),
            (SET, 0x17, &[0x00, 0x1E], "AA 0A 00 00 17 02 00 1E 6E EE"),
        ] {
            assert_eq!(frame(head, 0, cmd, payload), hex(expected));
            assert_eq!(official_frame(head, 0, cmd, payload), hex(expected));
        }
    }

    #[test]
    fn legacy_models_read_without_the_switch_in_frames_of_their_own_length() {
        let mut d = FiioDriver::new(&NO_SWITCH, &KA15_LIKE);
        let mut device = SimDevice::new(10);
        device.preset = 7;
        let ex = run_init(&mut d, |f| device.answer(f));
        let mut expected = vec![official_frame(GET, 0, CMD_EQ_BAND_COUNT, &[])];
        expected.extend((0..10).map(|band| official_frame(GET, 1 + u16::from(band), CMD_EQ_BAND, &[band])));
        expected.push(official_frame(GET, 11, CMD_EQ_PRESET, &[]));
        expected.push(official_frame(GET, 12, CMD_EQ_GLOBAL_GAIN, &[]));
        assert_eq!(ex.frames(), expected);
        for r in &ex.sent {
            assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
        }
        assert_eq!(d.value(SettingId::EqPreset), Some(7));
        assert_eq!(d.value(SettingId::EqEnabled), None);
        assert_eq!(d.eq().unwrap().bands, FLAT);
    }

    #[test]
    fn legacy_apply_writes_without_waiting_reads_back_and_saves_last() {
        let mut d = FiioDriver::new(&NO_SWITCH, &KA15_LIKE);
        let mut device = SimDevice::new(10);
        device.preset = 9;
        run_init(&mut d, |f| device.answer(f));
        let mut eq = d.eq().unwrap();
        eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
        eq.preamp_db = 3.0;
        d.seq.set(0);
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let writes = |cmd, n| vec![(true, cmd); n];
        let expected =
            [writes(CMD_EQ_BAND, 10), writes(CMD_EQ_GLOBAL_GAIN, 1), bands_read(10), vec![(false, CMD_EQ_GLOBAL_GAIN)]];
        assert_eq!(ex.commands(), [expected.concat(), writes(CMD_EQ_SAVE, 1)].concat());
        let frames = ex.frames();
        // The official app's frames for band 2 (−3.5 dB, 1000 Hz, Q 1.41, low shelf), +3.0 dB global gain
        // and "save USER3", unpadded.
        assert_eq!(frames[2], official_frame(SET, 2, CMD_EQ_BAND, &hex("02 FF DD 03 E8 00 8D 01")));
        assert_eq!(frames[10], official_frame(SET, 10, CMD_EQ_GLOBAL_GAIN, &hex("00 1E")));
        assert_eq!(frames[22], official_frame(SET, 22, CMD_EQ_SAVE, &[9]));
        for r in ex.sent.iter().filter(|r| r.packet.data()[0] == SET[0]) {
            assert_eq!((r.reply.is_none(), r.retries, r.settle_ms), (true, 0, 100));
        }
        assert_eq!(device.bands[2], RawBand { gain: -35, freq_hz: 1000, q: 141, filter_type: 1 });
        assert_eq!(d.eq().unwrap(), eq);
    }

    #[test]
    fn legacy_preset_change_waits_without_an_echo_then_reads_back() {
        let mut d = FiioDriver::new(&NO_SWITCH, &KA15_LIKE);
        let mut device = SimDevice::new(10);
        run_init(&mut d, |f| device.answer(f));
        let requests = d.set(SettingId::EqPreset, 8).unwrap();
        assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 1000));
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, CMD_EQ_PRESET), (false, CMD_EQ_PRESET)], bands_read(10)];
        assert_eq!(ex.commands(), [expected.concat(), vec![(false, CMD_EQ_GLOBAL_GAIN)]].concat());
        assert_eq!((device.preset, d.value(SettingId::EqPreset)), (8, Some(8)));
    }

    #[test]
    fn report_id_and_frame_gap_come_from_the_profile() {
        let mut d = FiioDriver::new(&NO_SWITCH, &KA17_LIKE);
        let mut device = SimDevice::new(10);
        let mut sent = run_init(&mut d, |f| device.answer(f)).sent;
        assert!(sent.iter().all(|r| r.settle_ms == 200));
        sent.extend(d.set(SettingId::EqPreset, 8).unwrap());
        assert!(sent.iter().all(|r| matches!(r.packet, Packet::HidOutput { report_id: 0x01, .. })));
    }

    #[test]
    fn models_without_a_switch_never_read_or_write_it() {
        let mut d = FiioDriver::new(&NO_SWITCH, &KA15_LIKE);
        let mut device = SimDevice::new(10);
        let ex = run_init(&mut d, |f| device.answer(f));
        assert!(ex.commands().iter().all(|&(_, cmd)| cmd != CMD_EQ_SWITCH));
        assert_eq!(d.set(SettingId::EqEnabled, 1), Err(Error::Unsupported(SettingId::EqEnabled)));
        // A switch frame from the device changes nothing: the EQ counts as on.
        assert!(d.handle_input(REPORT_ID, &device_frame(GET, CMD_EQ_SWITCH, &[0])).is_empty());
        assert_eq!(d.value(SettingId::EqEnabled), None);
        assert!(d.set(SettingId::EqPreset, 8).is_ok());
    }

    #[test]
    fn reads_that_need_the_eq_on_wait_for_it() {
        let mut d = FiioDriver::new(&WITH_SWITCH, &FX17_LIKE);
        let mut device = SimDevice::new(8);
        device.eq_on = false;
        device.reads_need_on = true;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.frames(), [official_frame(GET, 0, CMD_EQ_SWITCH, &[])]);
        assert_eq!(ex.updates, [Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        assert_eq!(d.eq(), None);
        let refused = d.set(SettingId::EqPreset, 160);
        assert!(matches!(refused, Err(Error::NotAllowed { reason: "turn the EQ on before choosing a preset", .. })));

        // Turning the EQ on reads the switch back, then the rest of the EQ.
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        assert_eq!(requests.len(), 2);
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert_eq!(ex.frames()[0], official_frame(SET, 1, CMD_EQ_SWITCH, &[1]));
        assert_eq!(ex.commands(), [vec![(true, CMD_EQ_SWITCH), (false, CMD_EQ_SWITCH)], eq_reads(8)].concat());
        assert!(ex.updates.contains(&Update::Eq));
        assert_eq!(d.eq().unwrap().bands.len(), 8);

        // Turning it off reads only the switch back.
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert_eq!(ex.commands(), [(true, CMD_EQ_SWITCH), (false, CMD_EQ_SWITCH)]);

        // No reply to the switch: nothing else is read.
        let mut d = FiioDriver::new(&WITH_SWITCH, &FX17_LIKE);
        assert_eq!(run_init(&mut d, |_| None).sent.len(), 1);

        // With the EQ on, everything is read at connect.
        let mut d = FiioDriver::new(&WITH_SWITCH, &FX17_LIKE);
        device.eq_on = true;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [vec![(false, CMD_EQ_SWITCH)], eq_reads(8)].concat());
    }

    #[test]
    fn turning_the_eq_on_reads_the_eq_again_only_when_the_profile_says_so() {
        // A switch whose reads do not need it on: everything is read at connect.
        let mut d = FiioDriver::new(&WITH_SWITCH, &K13_LIKE);
        let mut device = SimDevice::new(8);
        device.eq_on = false;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [vec![(false, CMD_EQ_SWITCH)], eq_reads(8)].concat());
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert_eq!(ex.commands(), [vec![(true, CMD_EQ_SWITCH), (false, CMD_EQ_SWITCH)], eq_reads(8)].concat());

        // A BTR25 reads only the switch back (verified that way), also through a runner.
        let mut d = FiioDriver::new(&BTR25, &BTR25_PROFILE);
        let mut device = SimDevice::new(10);
        device.eq_on = false;
        device.echo_writes = true;
        run_init(&mut d, |f| device.answer(f));
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert_eq!(ex.commands(), [(true, CMD_EQ_SWITCH), (false, CMD_EQ_SWITCH)]);
        assert!(device.eq_on);
    }

    #[test]
    fn a_required_switch_that_reads_off_stops_reads_and_changes() {
        let mut d = FiioDriver::new(&NO_SWITCH, &QX13_LIKE);
        let mut device = SimDevice::new(10);
        device.eq_on = false;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.frames(), [official_frame(GET, 0, CMD_EQ_SWITCH, &[])]);
        assert_eq!(ex.updates, [Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        assert_eq!(d.set(SettingId::EqEnabled, 1), Err(Error::Unsupported(SettingId::EqEnabled)));
        let off = "the EQ is off on the device";
        assert_eq!(d.set(SettingId::EqPreset, 7), Err(Error::NotAllowed { id: SettingId::EqPreset, reason: off }));
        assert_eq!(d.set_eq(&SPEC_10.default_eq()), Err(Error::InvalidEq(off.into())));
        assert!(device.writes.is_empty());

        // With the EQ on, everything is read, in frames the platform pads to the report size.
        let mut d = FiioDriver::new(&NO_SWITCH, &QX13_LIKE);
        device.eq_on = true;
        device.preset = 7;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [vec![(false, CMD_EQ_SWITCH)], eq_reads(10)].concat());
        assert_eq!(ex.updates[0], Update::Setting { id: SettingId::EqEnabled, value: 1 });
        assert_eq!(ex.frames()[0], official_frame(GET, 0, CMD_EQ_SWITCH, &[]));
        let eq = d.eq().unwrap();
        let requests = d.set_eq(&eq).unwrap();
        let all = ex.sent.iter().chain(&requests);
        assert!(all.clone().all(|r| matches!(r.packet, Packet::HidOutputPadded { report_id: REPORT_ID, .. })));
        assert!(all.clone().all(|r| r.packet.data().len() == FRAME_OVERHEAD + usize::from(r.packet.data()[5])));
        assert_eq!(requests.last().unwrap().packet.data()[4..7], [CMD_EQ_SAVE, 1, 7]);
    }

    #[test]
    fn a_switch_read_only_for_the_official_check_is_ignored() {
        let mut d = FiioDriver::new(&NO_SWITCH, &BTR17_LIKE);
        let mut device = SimDevice::new(10);
        device.eq_on = false;
        device.preset = 7;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [vec![(false, CMD_EQ_SWITCH)], eq_reads(10)].concat());
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Setting { id: SettingId::EqEnabled, .. })));
        assert_eq!(d.value(SettingId::EqEnabled), None);
        assert_eq!(d.set(SettingId::EqEnabled, 0), Err(Error::Unsupported(SettingId::EqEnabled)));
        let eq = d.eq().unwrap();
        let requests = d.set_eq(&eq).unwrap();
        assert!(requests.iter().all(|r| r.packet.data()[4] != CMD_EQ_SWITCH));
    }

    #[test]
    fn band_filters_can_be_read_as_peaking() {
        let mut d = FiioDriver::new(&NO_SWITCH, &BTR13_LIKE);
        let mut device = SimDevice::new(10);
        device.bands[3].filter_type = 1;
        run_init(&mut d, |f| device.answer(f));
        assert_eq!(d.bands()[3].unwrap().filter_type, 0);
        assert_eq!(d.eq().unwrap().bands[3].filter, FilterType::Peaking);
    }

    #[test]
    fn a_band_count_the_model_does_not_expect_leaves_the_eq_alone() {
        let mut d = FiioDriver::new(&NO_SWITCH, &KA15_LIKE);
        let mut device = SimDevice::new(8);
        device.preset = 7;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [(false, CMD_EQ_BAND_COUNT), (false, CMD_EQ_PRESET), (false, CMD_EQ_GLOBAL_GAIN)]);
        let warning = |u: &Update| matches!(u, Update::Warning(m) if m.contains("reports 8 EQ bands") && m.contains("expects 10"));
        assert!(warning(&ex.updates[0]));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&SPEC_10.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 8), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }

    /// Replies a real KA15 sent to devicePEQ (capture `fiio_fiio_ka15.json`, 2026-05-03; cross-check only).
    /// They carry the request's sequence number and a valid CRC, and stale bytes follow `EE`.
    #[test]
    fn replies_with_a_sequence_number_crc_and_stale_bytes_are_read() {
        let count = hex("BB 0B 00 41 18 01 0A 77 EE 00 14 00 3C 00 F6 EE");
        let band0 = hex("BB 0B 00 43 15 08 00 00 2A 00 14 00 3C 00 52 EE");
        let preset = hex("BB 0B 00 3F 16 01 09 DC EE 00 14 00 3C 00 F6 EE");
        let gain = hex("BB 0B 00 42 17 02 00 00 AC EE 14 00 3C 00 F6 EE");
        let mut d = FiioDriver::new(&NO_SWITCH, &KA15_LIKE);
        assert!(d.init_requests()[0].is_reply(REPORT_ID, &count));
        d.handle_input(REPORT_ID, &count);
        assert!(d.take_requests()[0].is_reply(REPORT_ID, &band0));
        d.handle_input(REPORT_ID, &band0);
        assert_eq!(d.bands()[0], Some(RawBand { gain: 42, freq_hz: 20, q: 60, filter_type: 0 }));
        assert_eq!(d.handle_input(REPORT_ID, &preset), [Update::Setting { id: SettingId::EqPreset, value: 9 }]);
        d.handle_input(REPORT_ID, &gain);
        assert_eq!(d.global_gain(), Some(0));
    }
}
