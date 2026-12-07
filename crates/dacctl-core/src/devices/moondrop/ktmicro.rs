//! MOONDROP KTMicro register protocol: the MOONDROP models that the official web app MOONDROP HUB drives with
//! its KTMicro register class (CHU II DSP, OLD FASHIONED).
//!
//! Spec: `docs/protocols/moondrop/ktmicro.md`, model docs under `docs/protocols/moondrop/`.
//!
//! Every frame is 10 bytes on output and input report `0x4B`, zero-padded by the platform to the device's
//! output report length: byte 0 a register address, byte 4 a command (`0x52` 'R' read, `0x57` 'W' write,
//! `0x53` 'S' save), bytes 6–9 data. EQ band `n` (0–4) lives in two registers: `0x26 + 2n` holds the gain
//! (tenths of a dB) and the frequency (Hz), `0x27 + 2n` the Q (thousandths). The chip computes its own filter
//! coefficients; bands are peaking only, and there is no pre-gain or global gain.
//!
//! Only what the official app does is done, in its order and with its delays: the ten band register reads,
//! and on an explicit Apply the ten band register writes and one save, then the ten reads again. There is no
//! way to write any other register: addresses come from band numbers below [`BANDS`], so every frame
//! addresses `0x26..=0x2F`, apart from the save (address 0).
//!
//! Only the bytes the official app reads are read (byte 6 as a signed byte and bytes 8–9 of a gain register,
//! bytes 6–7 of a Q register). A reply is the input report whose byte 4 is `0x52` and whose byte 0 is the
//! register read: the official app checks byte 4 only, the echoed address is assumed from a community
//! implementation (devicePEQ), so that a late reply to one register is never taken for another's.

use crate::driver::{Driver, Error, Update};
use crate::eq::{Eq, EqBand, EqSpec, FilterType, Limits};
use crate::model::{DeviceModel, SettingId};
use crate::transport::{Packet, ReplyMatch, Request};

/// Output and input report of the protocol (the official app's `reportId` 75).
pub const REPORT_ID: u8 = 0x4B;

/// Frames are 10 bytes (`PACKET_LEN`), before the platform pads them.
const PACKET_LEN: usize = 10;
// Byte offsets, as the official app names them.
/// The register address.
const ADDR: usize = 0;
/// The command.
const CMD: usize = 4;
/// Gain (int16 LE written, its low byte read as int8) or Q (int16 LE).
const DATA_SLOT: usize = 6;
/// Frequency, uint16 LE, in gain registers.
const DATA_SLOT_FREQUENCY: usize = 8;

// Commands (`READ_REG`, `WRITE_REG`, `SAVE_REG`): ASCII 'R', 'W', 'S'.
const CMD_READ: u8 = 0x52;
const CMD_WRITE: u8 = 0x57;
/// Stores the EQ registers in the device's flash.
const CMD_SAVE: u8 = 0x53;

/// Register of band 0's gain and frequency (`EQ_REG_BASE`); band `n` uses `0x26 + 2n` and `0x27 + 2n`.
const EQ_REG_BASE: u8 = 0x26;
/// The official app's band count for both models (`peqCount`). With it, band registers end at `0x2F`.
pub const BANDS: usize = 5;

/// Gain is stored in tenths of a dB (`SCALE_GAIN`), Q in thousandths (`SCALE_Q`).
const SCALE_GAIN: f64 = 10.0;
const SCALE_Q: f64 = 1000.0;

/// The official app waits 2 s for a reply (its transport's timeout).
const REPLY_TIMEOUT_MS: u32 = 2000;
const QUERY_RETRIES: u8 = 1;
/// After each register read and write (`DELAY_MS`, the class's `opMs`).
const DELAY_MS: u32 = 200;
/// After the save (`DELAY_SAVE_MS`, the class's `flashMs`).
const DELAY_SAVE_MS: u32 = 200;

/// The official app's default bands for 5 bands (its "reset"): peaking, Q 0.707, 0 dB, frequencies evenly
/// spaced on a log scale from 20 Hz to 20 kHz and rounded to whole hertz.
pub const DEFAULT_BANDS_5: &[EqBand] = &[
    EqBand::peaking(20.0, 0.707, 0.0),
    EqBand::peaking(112.0, 0.707, 0.0),
    EqBand::peaking(632.0, 0.707, 0.0),
    EqBand::peaking(3557.0, 0.707, 0.0),
    EqBand::peaking(20_000.0, 0.707, 0.0),
];

/// No global gain or pre-gain on these devices (`supportGlobalGain`, `supportPreGain` false).
pub const NO_GLOBAL_GAIN: Limits = Limits { min: 0.0, max: 0.0, step: 0.1 };

/// The EQ of the protocol's models with the official app's ranges for both: 5 peaking bands, frequency
/// 20–20000 Hz in 1 Hz steps, gain −12…+3 dB in 0.1 dB (what the device stores), Q 0.1–10 in 0.001 (what the
/// device stores and the official app writes), no global gain. Models change what differs (the CHU II DSP's
/// Q minimum) with `EqSpec { …, ..KTMICRO_EQ }`.
///
/// The chip computes its coefficients itself at a rate the official app does not know; the curve is drawn at
/// 48 kHz, as the official app draws every EQ curve.
pub const KTMICRO_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 3.0, step: 0.1 },
    q: Limits { min: 0.1, max: 10.0, step: 0.001 },
    preamp_db: NO_GLOBAL_GAIN,
    sample_rate_hz: 48_000.0,
    default_bands: DEFAULT_BANDS_5,
    presets: &[],
    filter_types: &[FilterType::Peaking],
    device_presets: None,
};

/// What differs between models of the protocol: only the EQ ranges, which come from [`DeviceModel::eq`].
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
}

/// `Math.round` as the official app uses it: halves round up, also for negative numbers.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// Register of band `band`'s gain and frequency.
fn gain_freq_register(band: usize) -> u8 {
    debug_assert!(band < BANDS);
    EQ_REG_BASE + 2 * band as u8
}

/// Register of band `band`'s Q.
fn q_register(band: usize) -> u8 {
    gain_freq_register(band) + 1
}

/// A 10-byte frame as the official app builds it: `addr 00 00 00 cmd 00 d0 d1 d2 d3`.
fn frame(addr: u8, cmd: u8, data: [u8; 4]) -> Vec<u8> {
    let mut out = vec![0u8; PACKET_LEN];
    out[ADDR] = addr;
    out[CMD] = cmd;
    out[DATA_SLOT..PACKET_LEN].copy_from_slice(&data);
    out
}

fn packet(data: Vec<u8>) -> Packet {
    Packet::HidOutputPadded { report_id: REPORT_ID, data }
}

/// Reads one register: `addr 00 00 00 52 00 00 00 00 00`. Its reply has `52` in byte 4 and the address in byte 0.
fn read(addr: u8) -> Request {
    Request {
        packet: packet(frame(addr, CMD_READ, [0; 4])),
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes: vec![(ADDR, addr), (CMD, CMD_READ)] }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries: QUERY_RETRIES,
        settle_ms: DELAY_MS,
    }
}

/// Writes one band register. The device sends nothing back.
fn write(addr: u8, data: [u8; 4]) -> Request {
    Request {
        packet: packet(frame(addr, CMD_WRITE, data)),
        reply: None,
        timeout_ms: 0,
        retries: 0,
        settle_ms: DELAY_MS,
    }
}

/// The save: `00 00 00 00 53 00 00 00 00 00`. Writes the device's flash.
fn save() -> Request {
    Request {
        packet: packet(frame(0, CMD_SAVE, [0; 4])),
        reply: None,
        timeout_ms: 0,
        retries: 0,
        settle_ms: DELAY_SAVE_MS,
    }
}

/// One band as the device stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawBand {
    /// Tenths of a dB.
    gain: i8,
    freq_hz: u16,
    /// Thousandths.
    q: i16,
}

impl RawBand {
    /// A band as the official app writes it: gain `Math.round(dB × 10)`, frequency in whole hertz, Q
    /// `Math.round(Q × 1000)`. Fails when a value does not fit its field (the official app would clamp the gain
    /// to a signed byte); `band` must have passed [`EqSpec::validate`], whose ranges keep every value in its field.
    fn from_band(index: usize, band: &EqBand) -> Result<RawBand, String> {
        let n = index + 1;
        let gain = js_round(band.gain_db * SCALE_GAIN);
        let freq = js_round(band.freq_hz);
        let q = js_round(band.q * SCALE_Q);
        if !(f64::from(i8::MIN)..=f64::from(i8::MAX)).contains(&gain) {
            return Err(format!("band {n}: gain does not fit the device's register"));
        }
        if !(1.0..=f64::from(u16::MAX)).contains(&freq) {
            return Err(format!("band {n}: frequency does not fit the device's register"));
        }
        if !(1.0..=f64::from(i16::MAX)).contains(&q) {
            return Err(format!("band {n}: Q does not fit the device's register"));
        }
        Ok(RawBand { gain: gain as i8, freq_hz: freq as u16, q: q as i16 })
    }

    fn band(self) -> EqBand {
        EqBand::peaking(f64::from(self.freq_hz), f64::from(self.q) / SCALE_Q, f64::from(self.gain) / SCALE_GAIN)
    }

    /// Bytes 6–9 of the gain register write: gain as int16 LE (so byte 7 is `FF` for a cut), frequency uint16 LE.
    fn gain_freq_data(self) -> [u8; 4] {
        let [g0, g1] = i16::from(self.gain).to_le_bytes();
        let [f0, f1] = self.freq_hz.to_le_bytes();
        [g0, g1, f0, f1]
    }

    /// Bytes 6–9 of the Q register write: Q as int16 LE, then `00 00`.
    fn q_data(self) -> [u8; 4] {
        let [q0, q1] = self.q.to_le_bytes();
        [q0, q1, 0, 0]
    }
}

/// Driver for MOONDROP devices with the KTMicro register protocol.
#[derive(Debug)]
pub struct KtmicroDriver {
    profile: &'static Profile,
    /// Gain (tenths of a dB) and frequency of each band, once read (or written).
    gain_freq: Vec<Option<(i8, u16)>>,
    /// Q (thousandths) of each band, once read (or written).
    q: Vec<Option<i16>>,
}

impl KtmicroDriver {
    pub fn new(profile: &'static Profile) -> Self {
        let model = profile.model;
        let spec = model.eq.expect("KTMicro models have a PEQ");
        // Band registers stop at 0x2F: never address another register, whatever a model says.
        assert_eq!(spec.bands, BANDS, "{}: the official app's KTMicro models have {BANDS} bands", model.id);
        debug_assert_eq!(spec.default_bands.len(), BANDS, "{}", model.id);
        debug_assert_eq!(spec.filter_types, &[FilterType::Peaking], "{}: peaking bands only", model.id);
        debug_assert!(spec.preamp_db.min == 0.0 && spec.preamp_db.max == 0.0, "{}: no global gain", model.id);
        debug_assert!(
            spec.gain_db.min * SCALE_GAIN >= f64::from(i8::MIN) && spec.gain_db.max * SCALE_GAIN <= f64::from(i8::MAX),
            "{}: gains fit a signed byte in tenths of a dB",
            model.id
        );
        debug_assert!(
            spec.q.min > 0.0 && spec.q.max * SCALE_Q <= f64::from(i16::MAX),
            "{}: Qs fit an int16 in thousandths",
            model.id
        );
        debug_assert!(model.settings.is_empty(), "{}: the protocol has no settings besides the EQ", model.id);
        KtmicroDriver { profile, gain_freq: vec![None; BANDS], q: vec![None; BANDS] }
    }

    fn eq_spec(&self) -> &'static EqSpec {
        self.profile.model.eq.expect("checked in `new`")
    }

    /// The official app's band reads (`readPEQData`): each band's gain and frequency register, then its Q
    /// register, 200 ms after each.
    fn band_reads(&self) -> Vec<Request> {
        (0..BANDS).flat_map(|band| [read(gain_freq_register(band)), read(q_register(band))]).collect()
    }

    /// The band and whether the register holds its Q, for an address of a band register.
    fn register(addr: u8) -> Option<(usize, bool)> {
        let offset = usize::from(addr.checked_sub(EQ_REG_BASE)?);
        (offset < 2 * BANDS).then_some((offset / 2, offset % 2 == 1))
    }

    fn raw_bands(&self) -> Option<Vec<RawBand>> {
        (0..BANDS)
            .map(|i| {
                let (gain, freq_hz) = self.gain_freq[i]?;
                Some(RawBand { gain, freq_hz, q: self.q[i]? })
            })
            .collect()
    }
}

impl Driver for KtmicroDriver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    /// The ten band register reads, in the official app's order. The official app reads nothing else: these
    /// models have no firmware version read and always play their PEQ.
    fn init_requests(&self) -> Vec<Request> {
        self.band_reads()
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < PACKET_LEN || r[CMD] != CMD_READ {
            return Vec::new();
        }
        let Some((band, is_q)) = Self::register(r[ADDR]) else {
            return Vec::new();
        };
        if is_q {
            self.q[band] = Some(i16::from_le_bytes([r[DATA_SLOT], r[DATA_SLOT + 1]]));
        } else {
            let freq = u16::from_le_bytes([r[DATA_SLOT_FREQUENCY], r[DATA_SLOT_FREQUENCY + 1]]);
            self.gain_freq[band] = Some((r[DATA_SLOT] as i8, freq));
        }
        if self.eq().is_some() { vec![Update::Eq] } else { Vec::new() }
    }

    fn set(&mut self, id: SettingId, _value: i32) -> Result<Vec<Request>, Error> {
        Err(Error::Unsupported(id))
    }

    fn value(&self, _id: SettingId) -> Option<i32> {
        None
    }

    /// The official app has no firmware read for these models.
    fn firmware(&self) -> Option<&str> {
        None
    }

    fn eq(&self) -> Option<Eq> {
        let bands = self.raw_bands()?.into_iter().map(RawBand::band).collect();
        Some(Eq { preamp_db: 0.0, bands, preset: None })
    }

    /// Applies an EQ as the official app does (`writeParameters`): for each band its gain and frequency register,
    /// then its Q register; then one save; then the official read-back of every band register. Values are
    /// rounded as the official app rounds them. Needs every band read first, and writes the device's flash.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        self.eq_spec().validate(eq).map_err(Error::InvalidEq)?;
        if self.raw_bands().is_none() {
            return Err(Error::EqNotReady);
        }
        let raw = eq
            .bands
            .iter()
            .enumerate()
            .map(|(i, band)| RawBand::from_band(i, band))
            .collect::<Result<Vec<_>, _>>()
            .map_err(Error::InvalidEq)?;
        let mut out = Vec::with_capacity(4 * BANDS + 1);
        for (i, band) in raw.iter().enumerate() {
            out.push(write(gain_freq_register(i), band.gain_freq_data()));
            out.push(write(q_register(i), band.q_data()));
            self.gain_freq[i] = Some((band.gain, band.freq_hz));
            self.q[i] = Some(band.q);
        }
        out.push(save());
        out.extend(self.band_reads());
        Ok(out)
    }
}

#[cfg(test)]
#[path = "ktmicro_tests.rs"]
mod tests;
