//! MOONDROP parameter HID: the MOONDROP devices whose band frames carry only frequency, Q, gain and filter
//! type, the device computing its own filter coefficients. The official web app MOONDROP HUB drives two
//! classes this way: the MM3A desktop speakers, and the wireless gaming headsets of the Gaming Maestro
//! series (GM01 Pro, Gaming Maestro) through their 2.4 GHz receiver.
//!
//! Spec: `docs/protocols/moondrop/param-hid.md`, model docs under `docs/protocols/moondrop/`.
//!
//! The transport, the frame layout (`[op, cmd, len, payload…]` on report `0x4B`, zero-padded to the output
//! report length), the EQ index (`0x0F`), the pre-gain (`0x23`) with the official app's automatic value and
//! the firmware version are those of [MOONDROP HID](super::hid), whose helpers this module uses. What
//! differs:
//!
//! - Band frames are 14 bytes, `01 09 0B 00 <band> 00 00 <freq> <Q> <gain> <type>`, with no coefficients and
//!   no EQ index; band replies carry the values at bytes 7 to 13. Nothing computes or checks coefficients.
//! - No global gain (`0x03`) and no band commit (`0x0A`).
//! - The speaker class first lowers the pre-gain to its minimum on every Apply, and the official app only
//!   touches its EQ from firmware 1.2.3 on ([`Profile::min_firmware`]).
//! - The headset class reads the receiver's link status (`0x31`) before every call that reaches the device,
//!   and stops when the headset is not linked ([`Profile::reachability_check`]). Its flash save is `01 01`
//!   then `01 04`.
//!
//! Gated sequences go out step by step: a gate read (the link status, or the speaker's firmware version)
//! ends a batch, and [`Driver::take_requests`] hands out the next call only once that read's reply allowed
//! it. Without a reply, or with a negative one, nothing more is sent.

use std::cell::Cell;
use std::collections::VecDeque;

use crate::driver::{Driver, Error, Update};
use crate::eq::{Eq, EqBand, EqSpec, Limits};
use crate::model::{DeviceModel, SettingId, SettingKind};
use crate::transport::Request;

use super::hid::{
    BAND_INDEX, CMD_EQ_ACTIVE, CMD_EQ_SAVE_FLASH, CMD_EQ_UPDATE, CMD_FIRMWARE_VERSION, CMD_PRE_GAIN, DEFAULT_BANDS_8,
    DELAY_FLASH_MS, DELAY_OP_MS, DELAY_PEQ_WRITE_MS, DELAY_WRITE_EQ_MS, FILTER_TYPES, PRE_GAIN_LIMITS, READ, REPORT_ID,
    RawBand, WRITE, auto_pre_gain, filter_code, fixed_8_8, frame, is_numeric_version, le16, official_version, quantize,
    quantize_band, read, shown_version, version_at_least, write, write_data,
};

/// Saves the pre-gain (and global gain) to flash (`OFFSET_SAVE_FLASH`). Sent only by the headset class's
/// flash save, after `01 01`.
const CMD_OFFSET_SAVE_FLASH: u8 = 0x04;
/// The receiver's link status (`DONGLE_STATUS`): byte 3 is not 0 while the headset is linked.
const CMD_DONGLE_STATUS: u8 = 0x31;

/// Payload length of a band write: band index fields and the band's values, no coefficients.
const BAND_PAYLOAD_LEN: usize = 11;
/// Band replies carry the band's values up to byte 13.
const BAND_REPLY_LEN: usize = 14;
/// First byte of a band's values in a band reply (the official app's `READ_PAYLOAD`).
const BAND_REPLY_VALUES: usize = 7;

/// The sample rate of the official app's response curve (its pre-gain calculation). The device computes its
/// own coefficients at a rate dacctl does not know.
pub const CURVE_SAMPLE_RATE_HZ: f64 = 48_000.0;

/// No global gain in this protocol: the EQ spec's range is 0…0.
const NO_GLOBAL_GAIN: Limits = Limits { min: 0.0, max: 0.0, step: 0.1 };

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.707, 0.0)
}

/// The official app's default bands for 10 bands: peaking, Q 0.707, 0 dB, frequencies evenly spaced on a log
/// scale from 20 Hz to 20 kHz and rounded to whole hertz.
pub const DEFAULT_BANDS_10: &[EqBand] = &[
    flat_band(20.0),
    flat_band(43.0),
    flat_band(93.0),
    flat_band(200.0),
    flat_band(431.0),
    flat_band(928.0),
    flat_band(2000.0),
    flat_band(4309.0),
    flat_band(9283.0),
    flat_band(20_000.0),
];

/// The EQ of the protocol with the official app's default ranges (frequency 20–20000 Hz in 1 Hz steps, gain
/// −18…+12 dB in 0.1 dB, Q 0.1–10 in 0.01), the five filter shapes, no global gain, 8 bands. Models change
/// what differs with `EqSpec { …, ..BASE_EQ }`.
pub const BASE_EQ: EqSpec = EqSpec {
    bands: 8,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -18.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 10.0, step: 0.01 },
    preamp_db: NO_GLOBAL_GAIN,
    sample_rate_hz: CURVE_SAMPLE_RATE_HZ,
    default_bands: DEFAULT_BANDS_8,
    presets: &[],
    filter_types: FILTER_TYPES,
    device_presets: None,
};

/// What differs between the models and classes of the protocol. The EQ layout comes from
/// [`DeviceModel::eq`], the on-device presets from the model's `eq_preset` setting.
///
/// A model with on-device presets has an `eq_preset` setting whose choices are the presets' EQ indexes plus
/// `peq_index` (the PEQ, editable), and an EQ spec with `device_presets: Some(DevicePresets { editable:
/// &[peq_index] })`. Its presets follow the official app's PEQ overlay handling (`supportPEQOverlay`, the
/// MM3A): choosing one writes the EQ index and saves, and leaves the pre-gain alone.
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    /// EQ index of the PEQ slot (the official app's `peqIndex`), chosen first by every Apply.
    pub peq_index: u8,
    /// The oldest firmware the official app changes the EQ of (`forceUpgradeMinVersion`). With an older
    /// one, or a version that is not dot-separated numbers, dacctl reads and writes nothing after the
    /// version.
    pub min_firmware: Option<&'static str>,
    /// Whether every call that reaches the device is preceded by a link status read (`80 31 00`), and stops
    /// when the headset is not linked to its receiver (`requireReachabilityCheck`, the class's `beforeHook`).
    pub reachability_check: bool,
    /// Whether an Apply lowers the pre-gain to its minimum before the band writes (`duckPreGainOnEqWrite`).
    pub duck_pre_gain: bool,
    /// Extra wait after the last band write, in ms: the headset class waits 50 ms after its (empty) band
    /// commit.
    pub after_bands_ms: u32,
    /// Whether a flash save also saves the offsets (`01 04` after `01 01`, the headset class's
    /// `writeToFlash`).
    pub save_offsets: bool,
}

/// One band frame as the official app builds it: `01 09 0B 00 <band> 00 00 <freq> <Q> <gain> <type>`,
/// frequency uint16 LE, Q and gain × 256 int16 LE. `band` must be quantized ([`quantize_band`]).
fn band_frame(index: u8, band: &EqBand) -> (Vec<u8>, RawBand) {
    let raw = RawBand {
        freq_hz: band.freq_hz as u16,
        q: fixed_8_8(band.q),
        gain: fixed_8_8(band.gain_db),
        filter: filter_code(band.filter),
    };
    let mut payload = vec![BAND_INDEX, index, 0, 0];
    payload.extend_from_slice(&raw.freq_hz.to_le_bytes());
    payload.extend_from_slice(&raw.q.to_le_bytes());
    payload.extend_from_slice(&raw.gain.to_le_bytes());
    payload.push(raw.filter);
    debug_assert_eq!(payload.len(), BAND_PAYLOAD_LEN);
    (frame(WRITE, CMD_EQ_UPDATE, &payload), raw)
}

/// The values the official app reads from a band reply: frequency at byte 7, Q at 9, gain at 11, filter type
/// at 13.
fn band_from_reply(r: &[u8]) -> RawBand {
    let at = BAND_REPLY_VALUES;
    RawBand {
        freq_hz: u16::from_le_bytes([r[at], r[at + 1]]),
        q: le16(r, at + 2),
        gain: le16(r, at + 4),
        filter: r[at + 6],
    }
}

/// The firmware version as dacctl shows it for the headset class, whose official app reads at most the
/// reply's length byte (byte 2) of characters: printable ASCII from byte 3, up to that length or the first
/// `00`.
fn shown_version_with_length(r: &[u8]) -> String {
    let len = usize::from(r[2]);
    let end = if len > 0 && 3 + len <= r.len() { 3 + len } else { r.len() };
    shown_version(&r[..end])
}

/// The link status read, and the official app's 50 ms wait after it.
fn link_status_read() -> Request {
    read(CMD_DONGLE_STATUS, &[], DELAY_OP_MS)
}

/// A gated sequence: calls still to send, and the batch handed out last.
#[derive(Debug, Default)]
struct Plan {
    /// Calls still to send, each once the gate read before it allowed it.
    calls: VecDeque<Vec<Request>>,
    /// Requests of the batch handed out last that the runner has not reported sent yet.
    in_flight: usize,
    /// Whether the batch handed out last ends with a gate read.
    gated: bool,
}

/// Driver for MOONDROP parameter HID devices.
#[derive(Debug)]
pub struct ParamHidDriver {
    profile: &'static Profile,
    /// Set by [`Driver::init_requests`], which sends the first gate read alone; the reads after it follow
    /// from [`Driver::take_requests`].
    init_pending: Cell<bool>,
    /// The reply to the gate read handed out last: whether the next call may go. `None` until it arrives.
    gate: Cell<Option<bool>>,
    plan: Plan,
    firmware: Option<String>,
    /// Whether the firmware passed [`Profile::min_firmware`]; `None` until read (always passed without one).
    firmware_ok: Option<bool>,
    eq_index: Option<u8>,
    bands: Vec<Option<RawBand>>,
    /// Pre-gain, dB × 256. Kept, never shown.
    pre_gain: Option<i16>,
}

impl ParamHidDriver {
    pub fn new(profile: &'static Profile) -> Self {
        let model = profile.model;
        let spec = model.eq.expect("MOONDROP models have a PEQ");
        let presets = model.setting(SettingId::EqPreset);
        if let Some(preset) = presets {
            debug_assert!(
                matches!(preset.kind, SettingKind::Choice(c) if c.iter().any(|c| c.value == i32::from(profile.peq_index))),
                "{}: the PEQ slot must be an `eq_preset` choice",
                model.id
            );
        }
        debug_assert_eq!(
            spec.device_presets.as_ref().map(|p| p.editable),
            presets.map(|_| std::slice::from_ref(&profile.peq_index)),
            "{}: with presets, the PEQ slot (only) is editable",
            model.id
        );
        debug_assert_eq!(spec.preamp_db, NO_GLOBAL_GAIN, "{}: no global gain in this protocol", model.id);
        debug_assert!(
            !(profile.reachability_check && profile.min_firmware.is_some()),
            "{}: one kind of gate per model",
            model.id
        );
        ParamHidDriver {
            profile,
            init_pending: Cell::new(false),
            gate: Cell::new(None),
            plan: Plan::default(),
            firmware: None,
            firmware_ok: if profile.min_firmware.is_some() { None } else { Some(true) },
            eq_index: None,
            bands: vec![None; spec.bands],
            pre_gain: None,
        }
    }

    fn eq_spec(&self) -> &'static EqSpec {
        self.profile.model.eq.expect("checked in `new`")
    }

    fn name(&self) -> &'static str {
        self.profile.model.name
    }

    /// Whether the model has on-device presets (its `eq_preset` setting).
    fn has_presets(&self) -> bool {
        self.profile.model.setting(SettingId::EqPreset).is_some()
    }

    /// Pre-gain in dB × 256, once read (or written). For tests and diagnostics; dacctl does not show it.
    pub fn pre_gain(&self) -> Option<i16> {
        self.pre_gain
    }

    /// The EQ index the device last reported (or was given).
    pub fn eq_index(&self) -> Option<u8> {
        self.eq_index
    }

    /// Whether the firmware is known to be one the official app changes the EQ of.
    fn firmware_allows_eq(&self) -> bool {
        self.firmware_ok == Some(true)
    }

    fn band_reads(&self) -> Vec<Request> {
        (0..self.bands.len() as u8).map(|band| read(CMD_EQ_UPDATE, &[BAND_INDEX, band], DELAY_OP_MS)).collect()
    }

    /// The official app's `readSnapshot`, one call per entry: every band, the pre-gain, the EQ index.
    fn snapshot_calls(&self) -> Vec<Vec<Request>> {
        vec![self.band_reads(), vec![read(CMD_PRE_GAIN, &[], 0)], vec![read(CMD_EQ_ACTIVE, &[], 0)]]
    }

    /// The reads after the firmware version at connect. The speaker class reads the EQ index first (the
    /// official app checks it at connect), then the bands and pre-gain; the headset class reads in the order
    /// of the official app's snapshot.
    fn connect_calls(&self) -> Vec<Vec<Request>> {
        if self.has_presets() {
            vec![vec![read(CMD_EQ_ACTIVE, &[], 0)], self.band_reads(), vec![read(CMD_PRE_GAIN, &[], 0)]]
        } else {
            self.snapshot_calls()
        }
    }

    /// The class's flash save (`writeToFlash`): `01 01`, and on the headset class `01 04` after it.
    fn flash_save(&self) -> Vec<Request> {
        let mut out = vec![write(CMD_EQ_SAVE_FLASH, &[], DELAY_FLASH_MS)];
        if self.profile.save_offsets {
            out.push(write(CMD_OFFSET_SAVE_FLASH, &[], DELAY_FLASH_MS));
        }
        out
    }

    /// Starts a sequence of calls. On the headset class each call goes after a link status read that allowed
    /// it: only the first read goes out now, the rest from [`Driver::take_requests`]. Other classes send
    /// everything at once.
    fn run(&mut self, calls: Vec<Vec<Request>>) -> Vec<Request> {
        if self.profile.reachability_check {
            self.start(calls, link_status_read())
        } else {
            self.plan = Plan::default();
            calls.concat()
        }
    }

    /// Hands out `gate` alone; `calls` follow once its reply allowed them.
    fn start(&mut self, calls: Vec<Vec<Request>>, gate: Request) -> Vec<Request> {
        self.plan = Plan { calls: calls.into(), in_flight: 1, gated: true };
        self.gate.set(None);
        vec![gate]
    }

    /// The calls of the connect sequence, and the gate read that goes first.
    fn init_plan(&self) -> (Vec<Vec<Request>>, Request) {
        let firmware = read(CMD_FIRMWARE_VERSION, &[], 0);
        if self.profile.reachability_check {
            let mut calls = vec![vec![firmware]];
            calls.extend(self.connect_calls());
            (calls, link_status_read())
        } else {
            // The firmware version is the gate (with `min_firmware`) or the first read.
            (vec![self.connect_calls().concat()], firmware)
        }
    }

    /// Bands and pre-gain become unknown, as after a headset left its receiver.
    fn forget_eq(&mut self) -> Vec<Update> {
        let known = self.eq().is_some();
        self.bands.iter_mut().for_each(|b| *b = None);
        self.pre_gain = None;
        if known { vec![Update::Eq] } else { Vec::new() }
    }

    /// Bands as the device holds them, once known.
    fn current_bands(&self) -> Option<Vec<EqBand>> {
        self.bands.iter().map(|b| b.map(RawBand::band)).collect()
    }

    /// `[Update::Eq]` once the whole EQ is known.
    fn eq_updates(&self) -> Vec<Update> {
        if self.eq().is_some() { vec![Update::Eq] } else { Vec::new() }
    }

    fn firmware_update(&mut self, r: &[u8]) -> Vec<Update> {
        let shown = if self.profile.reachability_check { shown_version_with_length(r) } else { shown_version(r) };
        let mut out = Vec::new();
        if !shown.is_empty() {
            self.firmware = Some(shown.clone());
            out.push(Update::Firmware(shown.clone()));
        }
        let Some(min) = self.profile.min_firmware else { return out };
        // The version as the official app reads it for its check: every non-zero byte to the end.
        let version = official_version(r);
        let numeric = is_numeric_version(&version);
        let ok = numeric && version_at_least(&version, min);
        self.firmware_ok = Some(ok);
        self.gate.set(Some(ok));
        let name = self.name();
        if !numeric {
            out.push(Update::Warning(format!(
                "The {name}'s firmware version could not be read as numbers, so dacctl cannot tell whether it is \
                 {min} or later and leaves the EQ alone. Please report this."
            )));
        } else if !ok {
            out.push(Update::Warning(format!(
                "The {name}'s firmware {shown} is older than {min}. The official app asks to update it with the \
                 MOONDROP app before it changes the EQ, so dacctl leaves the EQ alone."
            )));
        }
        out
    }

    /// Chooses an on-device preset, or the PEQ slot, as the official app does on models with the PEQ overlay:
    /// the EQ index, a flash save, then the read-back. For a preset that is `writePresetSelection` (no gain
    /// writes with the overlay); for the PEQ slot it is the editor's `writeCustomModeSelection`, which the
    /// official app sends when its PEQ editor opens and dacctl only when the slot is chosen.
    fn choose_preset(&mut self, index: u8) -> Result<Vec<Request>, Error> {
        let id = SettingId::EqPreset;
        if !self.firmware_allows_eq() {
            return Err(Error::NotAllowed {
                id,
                reason: "the device's firmware is older than the official app requires",
            });
        }
        if self.eq_index.is_none() {
            return Err(Error::NotReady(id));
        }
        let mut calls = vec![vec![write(CMD_EQ_ACTIVE, &[index], DELAY_WRITE_EQ_MS)], self.flash_save()];
        calls.extend(self.snapshot_calls());
        self.eq_index = Some(index);
        Ok(self.run(calls))
    }
}

impl Driver for ParamHidDriver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    /// The first gate read alone (the link status on the headset class, the firmware version otherwise); the
    /// other reads follow from [`Driver::take_requests`] once it allowed them.
    fn init_requests(&self) -> Vec<Request> {
        self.init_pending.set(true);
        self.gate.set(None);
        vec![self.init_plan().1]
    }

    fn take_requests(&mut self) -> Vec<Request> {
        if self.init_pending.replace(false) {
            let (calls, _) = self.init_plan();
            let gated = self.profile.reachability_check || self.profile.min_firmware.is_some();
            if !gated {
                // Nothing to wait for: the firmware version was only the first read.
                self.plan = Plan::default();
                return calls.concat();
            }
            self.plan = Plan { calls: calls.into(), in_flight: 1, gated: true };
        }
        let plan = &mut self.plan;
        if plan.in_flight == 0 {
            return Vec::new();
        }
        plan.in_flight -= 1;
        if plan.in_flight > 0 || !plan.gated {
            return Vec::new();
        }
        plan.gated = false;
        if self.gate.get() != Some(true) {
            // No reply, or a reply that stops the sequence.
            plan.calls.clear();
            return Vec::new();
        }
        let Some(mut batch) = plan.calls.pop_front() else { return Vec::new() };
        if self.profile.reachability_check && !plan.calls.is_empty() {
            batch.push(link_status_read());
            plan.gated = true;
            self.gate.set(None);
        }
        plan.in_flight = batch.len();
        batch
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < 3 || r[0] != READ {
            return Vec::new();
        }
        match r[1] {
            CMD_DONGLE_STATUS if self.profile.reachability_check && r.len() >= 4 => {
                let linked = r[3] != 0;
                self.gate.set(Some(linked));
                if linked {
                    return Vec::new();
                }
                let mut out = vec![Update::Warning(format!(
                    "The {} headset is not connected to its receiver. Turn it on, wait until it connects, then re-read \
                     the settings.",
                    self.name()
                ))];
                out.extend(self.forget_eq());
                out
            }
            CMD_FIRMWARE_VERSION => self.firmware_update(r),
            CMD_EQ_ACTIVE if r.len() >= 4 => {
                self.eq_index = Some(r[3]);
                if !self.has_presets() {
                    return Vec::new();
                }
                let mut out = vec![Update::Setting { id: SettingId::EqPreset, value: i32::from(r[3]) }];
                out.extend(self.eq_updates());
                out
            }
            CMD_EQ_UPDATE if r.len() >= BAND_REPLY_LEN && usize::from(r[4]) < self.bands.len() => {
                self.bands[usize::from(r[4])] = Some(band_from_reply(r));
                self.eq_updates()
            }
            CMD_PRE_GAIN if r.len() >= 5 => {
                self.pre_gain = Some(le16(r, 3));
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = self.profile.model.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        match id {
            SettingId::EqPreset => self.choose_preset(value as u8),
            _ => Err(Error::Unsupported(id)),
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        match id {
            SettingId::EqPreset if self.has_presets() => self.eq_index.map(i32::from),
            _ => None,
        }
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    /// The bands the device reports. On models with presets, also the EQ index as the preset number: the
    /// bands are shown whatever the index, as the official app shows them.
    fn eq(&self) -> Option<Eq> {
        let bands = self.current_bands()?;
        let preset = if self.has_presets() { Some(self.eq_index?) } else { None };
        Some(Eq { preamp_db: 0.0, bands, preset })
    }

    /// Applies an EQ as the official app does (`writeParameters`), one call after the other: the PEQ slot;
    /// on the speaker class the pre-gain at its minimum; every band; the automatic pre-gain; the class's
    /// flash save; then the official read-back. On the headset class each call goes only after a link status
    /// read that found the headset linked. Values are rounded as the official app rounds them, and the
    /// pre-gain is checked against its range. This writes the device's flash.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.eq_spec();
        spec.validate(eq).map_err(Error::InvalidEq)?;
        if !self.firmware_allows_eq()
            || self.current_bands().is_none()
            || (self.has_presets() && self.eq_index.is_none())
        {
            return Err(Error::EqNotReady);
        }
        let bands: Vec<EqBand> = eq.bands.iter().map(|b| quantize_band(b, spec)).collect();
        let pre_gain_db = auto_pre_gain(&bands);
        if !PRE_GAIN_LIMITS.contains(pre_gain_db) {
            return Err(Error::InvalidEq(format!(
                "the bands boost more than the device's pre-gain can make room for ({pre_gain_db} dB needed, \
                 {} dB at most)",
                PRE_GAIN_LIMITS.min
            )));
        }
        let pre_gain = fixed_8_8(quantize(pre_gain_db, PRE_GAIN_LIMITS));
        let (frames, raw): (Vec<_>, Vec<_>) = bands.iter().enumerate().map(|(i, b)| band_frame(i as u8, b)).unzip();
        let band_writes: Vec<Request> = frames
            .into_iter()
            .enumerate()
            .map(|(i, f)| {
                let last = i + 1 == bands.len();
                write_data(f, DELAY_PEQ_WRITE_MS + if last { self.profile.after_bands_ms } else { 0 })
            })
            .collect();

        let peq = self.profile.peq_index;
        let mut calls = vec![vec![write(CMD_EQ_ACTIVE, &[peq], DELAY_WRITE_EQ_MS)]];
        if self.profile.duck_pre_gain {
            let lowest = fixed_8_8(quantize(PRE_GAIN_LIMITS.min, PRE_GAIN_LIMITS));
            calls.push(vec![write(CMD_PRE_GAIN, &lowest.to_le_bytes(), DELAY_OP_MS)]);
        }
        calls.push(band_writes);
        calls.push(vec![write(CMD_PRE_GAIN, &pre_gain.to_le_bytes(), DELAY_OP_MS)]);
        calls.push(self.flash_save());
        calls.extend(self.snapshot_calls());

        self.eq_index = Some(peq);
        self.bands = raw.into_iter().map(Some).collect();
        self.pre_gain = Some(pre_gain);
        Ok(self.run(calls))
    }
}

#[cfg(test)]
#[path = "param_hid_tests.rs"]
mod tests;
