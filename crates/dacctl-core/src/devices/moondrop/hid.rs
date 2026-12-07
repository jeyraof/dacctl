//! MOONDROP HID protocol: the USB DACs and dongles that the official web app MOONDROP HUB drives with its
//! "MOONDROP HID" protocol class (MOONRIVER3, DAWN PRO 2, FREEDSP PRO, FreeDSP Mini, DHA15 and others).
//!
//! Spec: `docs/protocols/moondrop/hid.md`, model docs under `docs/protocols/moondrop/`.
//!
//! A derivative of WalkPlay HID ([`crate::devices::walkplay`]): output and input report `0x4B`, frames
//! `[op, cmd, len, payload…]` with `op` `0x80` to read and `0x01` to write, replies that start with
//! `0x80 cmd`. It differs in the details: every frame is zero-padded to the device's output report length,
//! band reads carry a length byte (`80 09 02 00 <band>`), band writes end with the PEQ slot's EQ index
//! instead of a preset number, the EQ index (`0x0F`) chooses between on-device presets and the PEQ, a
//! pre-gain (`0x23`) is computed by the app, the filters include shelves and pass filters, and an Apply ends
//! with one flash save.
//!
//! Only the bytes the official app reads are read: the device is expected to reuse its buffer as WalkPlay
//! devices do. Unsolicited reports with command `0x24` (the device volume) are ignored.
//!
//! Each model is a [`Profile`]: its EQ index of the PEQ slot, whether it has an EQ index at all, its pre-gain
//! handling and whether it has a global gain. On-device presets come from the model's `eq_preset` setting.

use std::cell::Cell;
use std::f64::consts::{PI, TAU};

use crate::driver::{Driver, Error, Update};
use crate::eq::{Eq, EqBand, EqSpec, FilterType, Limits};
use crate::model::{DeviceModel, SettingId, SettingKind};
use crate::transport::{Packet, ReplyMatch, Request};

/// Output and input report of the protocol (the official app's `reportId` 75).
pub const REPORT_ID: u8 = 0x4B;

pub(super) const READ: u8 = 0x80;
pub(super) const WRITE: u8 = 0x01;

// Commands, named as in the official web app.
pub(super) const CMD_EQ_SAVE_FLASH: u8 = 0x01;
/// The EQ global gain (`DAC_OFFSET`).
const CMD_DAC_OFFSET: u8 = 0x03;
/// One PEQ band (`EQ_UPDATE`).
pub(super) const CMD_EQ_UPDATE: u8 = 0x09;
/// Turns every written band on (`EQ_COEFF`).
const CMD_EQ_COEFF: u8 = 0x0A;
pub(super) const CMD_FIRMWARE_VERSION: u8 = 0x0C;
/// The EQ index (`EQ_ACTIVE`): an on-device preset, or the PEQ slot.
pub(super) const CMD_EQ_ACTIVE: u8 = 0x0F;
pub(super) const CMD_PRE_GAIN: u8 = 0x23;
/// Unsolicited report of the device volume (byte 3). Never read or written.
const CMD_DEVICE_VOLUME: u8 = 0x24;

/// The official app waits 2 s for a reply.
const REPLY_TIMEOUT_MS: u32 = 2000;
const QUERY_RETRIES: u8 = 1;
// The official app's delays (`DELAY_*`).
/// After each band write.
pub(super) const DELAY_PEQ_WRITE_MS: u32 = 25;
/// After each band read, the band commit and each gain write.
pub(super) const DELAY_OP_MS: u32 = 50;
/// After a flash save.
pub(super) const DELAY_FLASH_MS: u32 = 200;
/// After choosing an EQ index.
pub(super) const DELAY_WRITE_EQ_MS: u32 = 150;

/// Band frames are 36 bytes.
const EQ_BAND_LEN: usize = 36;
/// Byte 3 of band reads, band writes and the band commit: always 0 in the official app (`INDEX`).
pub(super) const BAND_INDEX: u8 = 0;
/// Band replies carry the band's values up to byte 33.
const BAND_REPLY_LEN: usize = 34;
/// The official app computes band coefficients for 96 kHz, whatever the model.
pub const COEFFICIENT_SAMPLE_RATE_HZ: f64 = 96_000.0;
/// Biquad coefficients are sent as signed Q2.30 fixed point.
const Q30: f64 = 1_073_741_824.0;

/// Pre-gain range and resolution (the official app's defaults).
pub const PRE_GAIN_LIMITS: Limits = Limits { min: -128.0, max: 0.0, step: 0.1 };
/// The EQ global gain the official app allows (its defaults), for [`EqSpec::preamp_db`].
pub const GLOBAL_GAIN_LIMITS: Limits = Limits { min: -18.0, max: 0.0, step: 0.1 };

// Filter type codes of band frames, as in the official app.
const FILTER_DISABLED: u8 = 0;
const FILTER_LOW_SHELF: u8 = 1;
const FILTER_PEAKING: u8 = 2;
const FILTER_HIGH_SHELF: u8 = 3;
const FILTER_LOW_PASS: u8 = 4;
const FILTER_HIGH_PASS: u8 = 5;

/// The filter shapes the official editor offers (models may leave some out with their EQ spec).
pub const FILTER_TYPES: &[FilterType] =
    &[FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf, FilterType::LowPass, FilterType::HighPass];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.707, 0.0)
}

/// The official app's default bands for 8 bands: peaking, Q 0.707, 0 dB, frequencies evenly spaced on a log
/// scale from 20 Hz to 20 kHz and rounded to whole hertz.
pub const DEFAULT_BANDS_8: &[EqBand] = &[
    flat_band(20.0),
    flat_band(54.0),
    flat_band(144.0),
    flat_band(386.0),
    flat_band(1036.0),
    flat_band(2779.0),
    flat_band(7455.0),
    flat_band(20_000.0),
];

/// The EQ of most models: 8 bands with the official app's default ranges (frequency 20–20000 Hz in 1 Hz
/// steps, gain −18…+12 dB in 0.1 dB, Q 0.1–10 in 0.01, global gain −18…0 dB in 0.1 dB), coefficients for
/// 96 kHz, the five filter shapes, no presets of the app's own. Models change what differs with
/// `EqSpec { …, ..STANDARD_EQ }`.
pub const STANDARD_EQ: EqSpec = EqSpec {
    bands: 8,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -18.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 10.0, step: 0.01 },
    preamp_db: GLOBAL_GAIN_LIMITS,
    sample_rate_hz: COEFFICIENT_SAMPLE_RATE_HZ,
    default_bands: DEFAULT_BANDS_8,
    presets: &[],
    filter_types: FILTER_TYPES,
    device_presets: None,
};

/// How a model treats the pre-gain (`0x23`), a gain before the EQ. dacctl does not show it: like the official
/// app it writes it with every Apply, computed from the bands ([`auto_pre_gain`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreGain {
    /// No pre-gain: never read or written.
    None,
    /// Read at connect and after each write, written with every Apply and preset choice.
    ReadWrite,
    /// Written like [`PreGain::ReadWrite`], never read (DHA15: the official app takes it as 0).
    WriteOnly,
    /// [`PreGain::ReadWrite`] once the firmware version is at least `min`, compared number by number
    /// (`"0.6"`, FREEDSP PRO); [`PreGain::None`] before that, and when the version is unknown or not a
    /// dot-separated number.
    FromFirmware { min: &'static str },
}

/// What differs between models of the protocol. The EQ layout comes from [`DeviceModel::eq`], the on-device
/// presets from the model's `eq_preset` setting.
///
/// A model with on-device presets has an `eq_preset` setting whose choices are the presets' EQ indexes plus
/// `peq_index` (the PEQ, editable), and an EQ spec with `device_presets: Some(DevicePresets { editable:
/// &[peq_index] })`.
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    /// EQ index of the PEQ slot (the official app's `peqIndex`): written in byte 35 of every band frame, and
    /// chosen first by an Apply on models with an EQ index.
    pub peq_index: u8,
    /// Whether the device has an EQ index (`supportEQIndex`). Without one it always plays its PEQ
    /// (`alwaysInPEQMode`) and the index is never read or written.
    pub eq_index: bool,
    pub pre_gain: PreGain,
    /// Whether the device has the EQ global gain (`supportGlobalGain`, `0x03`). Without one the EQ spec's
    /// global gain range is 0…0.
    pub global_gain: bool,
}

/// `Math.round` as the official app uses it: halves round up, also for negative numbers.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// A value clamped to a range and rounded to its step, as the official app quantizes gains and Q (`mt`).
pub(super) fn quantize(value: f64, limits: Limits) -> f64 {
    js_round(value.clamp(limits.min, limits.max) / limits.step) * limits.step
}

/// `dB × 256` (or `Q × 256`) as a signed 16-bit number, rounded and clamped as the official app does (`vt`).
pub(super) fn fixed_8_8(value: f64) -> i16 {
    js_round(value * 256.0).clamp(-32768.0, 32767.0) as i16
}

pub(super) fn le16(r: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([r[at], r[at + 1]])
}

/// One band at the device's resolution, as the official app sends it: whole hertz, gain and Q rounded to the
/// EQ spec's steps (the coefficients are computed from these values). `band` must have passed
/// [`EqSpec::validate`].
pub(super) fn quantize_band(band: &EqBand, spec: &EqSpec) -> EqBand {
    EqBand {
        freq_hz: js_round(band.freq_hz),
        q: quantize(band.q, spec.q),
        gain_db: quantize(band.gain_db, spec.gain_db),
        filter: band.filter,
    }
}

pub(super) const fn filter_code(filter: FilterType) -> u8 {
    match filter {
        FilterType::LowShelf => FILTER_LOW_SHELF,
        FilterType::HighShelf => FILTER_HIGH_SHELF,
        FilterType::LowPass => FILTER_LOW_PASS,
        FilterType::HighPass => FILTER_HIGH_PASS,
        _ => FILTER_PEAKING,
    }
}

/// A band's biquad as the official app computes it for the device, normalised to `a0 = 1`:
/// `([b0, b1, b2], [a1, a2])`. Peaking, low pass and high pass follow the Audio EQ Cookbook with Q; the
/// shelves use the cookbook's shelf slope form with the band's Q as the slope `S`, so they are undefined
/// (NaN) when `(A + 1/A)(1/S − 1) + 2 < 0`. Operations are in the official app's order.
fn device_biquad(band: &EqBand, fs: f64) -> ([f64; 3], [f64; 2]) {
    let (f, g, q) = (band.freq_hz, band.gain_db, band.q);
    let w = f * PI * 2.0 / fs;
    let (sin, cos) = (w.sin(), w.cos());
    match band.filter {
        FilterType::LowShelf | FilterType::HighShelf => {
            let a = 10f64.powf(g / 40.0);
            let alpha = sin / 2.0 * ((a + 1.0 / a) * (1.0 / q - 1.0) + 2.0).sqrt();
            let shelf = 2.0 * a.sqrt() * alpha;
            if band.filter == FilterType::LowShelf {
                let a0 = a + 1.0 + (a - 1.0) * cos + shelf;
                (
                    [
                        a * (a + 1.0 - (a - 1.0) * cos + shelf) / a0,
                        2.0 * a * (a - 1.0 - (a + 1.0) * cos) / a0,
                        a * (a + 1.0 - (a - 1.0) * cos - shelf) / a0,
                    ],
                    [-2.0 * (a - 1.0 + (a + 1.0) * cos) / a0, (a + 1.0 + (a - 1.0) * cos - shelf) / a0],
                )
            } else {
                let a0 = a + 1.0 - (a - 1.0) * cos + shelf;
                (
                    [
                        a * (a + 1.0 + (a - 1.0) * cos + shelf) / a0,
                        -2.0 * a * (a - 1.0 + (a + 1.0) * cos) / a0,
                        a * (a + 1.0 + (a - 1.0) * cos - shelf) / a0,
                    ],
                    [2.0 * (a - 1.0 - (a + 1.0) * cos) / a0, (a + 1.0 - (a - 1.0) * cos - shelf) / a0],
                )
            }
        }
        FilterType::LowPass | FilterType::HighPass => {
            let alpha = sin / (2.0 * q);
            let a0 = alpha + 1.0;
            let a = [cos * -2.0 / a0, (1.0 - alpha) / a0];
            if band.filter == FilterType::LowPass {
                ([(1.0 - cos) / 2.0 / a0, (1.0 - cos) / a0, (1.0 - cos) / 2.0 / a0], a)
            } else {
                ([(1.0 + cos) / 2.0 / a0, (-1.0 - cos) / a0, (1.0 + cos) / 2.0 / a0], a)
            }
        }
        _ => {
            let a = 10f64.powf(g / 20.0).sqrt();
            let alpha = sin / (2.0 * q);
            let a0 = alpha / a + 1.0;
            (
                [(alpha * a + 1.0) / a0, cos * -2.0 / a0, (1.0 - alpha * a) / a0],
                [cos * -2.0 / a0, (1.0 - alpha / a) / a0],
            )
        }
    }
}

/// One band as the device stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RawBand {
    pub(super) freq_hz: u16,
    /// Q × 256.
    pub(super) q: i16,
    /// dB × 256.
    pub(super) gain: i16,
    pub(super) filter: u8,
}

impl RawBand {
    /// The values the official app reads from a band reply: frequency at byte 27, Q at 29, gain at 31, filter
    /// type at 33. Bytes 5 to 26 and 34 on are not read.
    fn from_reply(r: &[u8]) -> RawBand {
        RawBand { freq_hz: u16::from_le_bytes([r[27], r[28]]), q: le16(r, 29), gain: le16(r, 31), filter: r[33] }
    }

    /// The band as dacctl shows it. Unknown filter codes read as peaking, as in the official app. A disabled
    /// band (code 0, which dacctl has no shape for) reads as a flat peaking band: it changes nothing either.
    pub(super) fn band(self) -> EqBand {
        let gain_db = f64::from(self.gain) / 256.0;
        let (filter, gain_db) = match self.filter {
            FILTER_DISABLED => (FilterType::Peaking, 0.0),
            FILTER_LOW_SHELF => (FilterType::LowShelf, gain_db),
            FILTER_HIGH_SHELF => (FilterType::HighShelf, gain_db),
            FILTER_LOW_PASS => (FilterType::LowPass, gain_db),
            FILTER_HIGH_PASS => (FilterType::HighPass, gain_db),
            _ => (FilterType::Peaking, gain_db),
        };
        EqBand { freq_hz: f64::from(self.freq_hz), q: f64::from(self.q) / 256.0, gain_db, filter }
    }
}

/// The 36-byte frame that writes one band, as the official app builds it:
/// `01 09 21 00 <band> 00 00 <b0 b1 b2 −a1 −a2> <freq> <Q> <gain> <type> 00 <peq index>`, coefficients as
/// `round(x × 2^30)` int32 LE (a1 and a2 rounded, then negated), frequency uint16 LE, Q and gain × 256 int16
/// LE. `band` must be quantized ([`quantize_band`]). Fails when a coefficient is not a number (a shelf whose
/// Q is too high for its gain) or does not fit in Q2.30: the official app would send zeros or a wrapped
/// value.
fn band_frame(index: u8, band: &EqBand, peq_index: u8) -> Result<(Vec<u8>, RawBand), String> {
    let n = u32::from(index) + 1;
    let (b, a) = device_biquad(band, COEFFICIENT_SAMPLE_RATE_HZ);
    let round = |c: f64| js_round(c * Q30);
    let words = [round(b[0]), round(b[1]), round(b[2]), -round(a[0]), -round(a[1])];
    let mut out = vec![0u8; EQ_BAND_LEN];
    out[..7].copy_from_slice(&[WRITE, CMD_EQ_UPDATE, (EQ_BAND_LEN - 3) as u8, BAND_INDEX, index, 0, 0]);
    for (k, word) in words.into_iter().enumerate() {
        if word.is_nan() {
            return Err(format!(
                "band {n}: the Q is too high for a shelf with this much gain (lower the Q or the gain)"
            ));
        }
        if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&word) {
            return Err(format!("band {n}: filter is too strong for the device (lower the gain or raise the Q)"));
        }
        out[7 + 4 * k..11 + 4 * k].copy_from_slice(&(word as i32).to_le_bytes());
    }
    let raw = RawBand {
        freq_hz: band.freq_hz as u16,
        q: fixed_8_8(band.q),
        gain: fixed_8_8(band.gain_db),
        filter: filter_code(band.filter),
    };
    out[27..29].copy_from_slice(&raw.freq_hz.to_le_bytes());
    out[29..31].copy_from_slice(&raw.q.to_le_bytes());
    out[31..33].copy_from_slice(&raw.gain.to_le_bytes());
    out[33] = raw.filter;
    out[35] = peq_index;
    Ok((out, raw))
}

// The official app's automatic pre-gain (`preGain: "auto"`), computed in its WebAssembly module.
/// Sample rate of the pre-gain calculation (not the coefficients' 96 kHz).
const PRE_GAIN_SAMPLE_RATE_HZ: f64 = 48_000.0;
/// The response is evaluated at this many frequencies, evenly spaced on a log scale over 20 Hz–20 kHz.
const PRE_GAIN_POINTS: u32 = 2000;
/// The pre-gain is a whole number of these steps.
const PRE_GAIN_STEP_DB: f64 = 0.5;
/// Margin added to the highest boost before rounding.
const PRE_GAIN_MARGIN_DB: f64 = 0.001;

/// `count` frequencies from `min` to `max`, evenly spaced on a log scale (`generateTargetFrequencies`).
fn target_frequencies(min: f64, max: f64, count: u32) -> Vec<f64> {
    if min <= 0.0 || max <= 0.0 || min >= max || count < 1 {
        return Vec::new();
    }
    if count == 1 {
        return vec![min];
    }
    let low = min.log10();
    let step = (max.log10() - low) / f64::from(count - 1);
    (0..count).map(|k| 10f64.powf(step * f64::from(k) + low)).collect()
}

/// A band's biquad as the pre-gain calculation computes it: the Audio EQ Cookbook with the band's Q for every
/// shape (also the shelves, unlike [`device_biquad`]), `[b0, b1, b2, a0, a1, a2]` with `a0 = 1`. A Q of 0 or
/// less counts as 1. Operations are in the official module's order.
fn cookbook_biquad(band: &EqBand, fs: f64) -> [f64; 6] {
    let (f, g, q) = (band.freq_hz, band.gain_db, band.q);
    let two_q = if q > 0.0 { q + q } else { 2.0 };
    let w = f * TAU / fs;
    match band.filter {
        FilterType::LowPass | FilterType::HighPass => {
            let (sin, cos) = (w.sin(), w.cos());
            let alpha = sin / two_q;
            let a0 = alpha + 1.0;
            let a1 = cos * -2.0 / a0;
            let a2 = (1.0 - alpha) / a0;
            if band.filter == FilterType::LowPass {
                let b = (1.0 - cos) * 0.5 / a0;
                [b, (1.0 - cos) / a0, b, 1.0, a1, a2]
            } else {
                let b = (cos + 1.0) * 0.5 / a0;
                [b, -(cos + 1.0) / a0, b, 1.0, a1, a2]
            }
        }
        FilterType::LowShelf => {
            let a = 10f64.powf(g / 20.0).sqrt();
            let ap = a + 1.0;
            let cos = w.cos();
            let apc = ap * cos;
            let am = a + -1.0;
            let a1 = (apc + am) * -2.0;
            let root2 = a.sqrt() + a.sqrt();
            let alpha = w.sin() / two_q;
            let shelf = root2 * alpha;
            let amc = am * cos;
            let a2_part = amc + ap;
            let a0 = shelf + a2_part;
            let b_part = ap - amc;
            let neg = -root2 * alpha;
            [
                a * (shelf + b_part) / a0,
                (a + a) * (am - apc) / a0,
                a * (neg + b_part) / a0,
                1.0,
                a1 / a0,
                (neg + a2_part) / a0,
            ]
        }
        FilterType::HighShelf => {
            let a = 10f64.powf(g / 20.0).sqrt();
            let am = a + -1.0;
            let ap = a + 1.0;
            let cos = w.cos();
            let apc = ap * cos;
            let a1_half = am - apc;
            let root2 = a.sqrt() + a.sqrt();
            let alpha = w.sin() / two_q;
            let shelf = root2 * alpha;
            let amc = am * cos;
            let a2_part = ap - amc;
            let a0 = shelf + a2_part;
            let b_part = amc + ap;
            let neg = -root2 * alpha;
            [
                a * (shelf + b_part) / a0,
                a * -2.0 * (apc + am) / a0,
                a * (neg + b_part) / a0,
                1.0,
                (a1_half + a1_half) / a0,
                (neg + a2_part) / a0,
            ]
        }
        _ => {
            let sin = w.sin();
            let power = 10f64.powf(g / 20.0);
            let cos = w.cos();
            let alpha = sin / two_q;
            let a = power.sqrt();
            let alpha_over_a = alpha / a;
            let a0 = alpha_over_a + 1.0;
            let a1 = cos * -2.0 / a0;
            let alpha_a = alpha * a;
            [(alpha_a + 1.0) / a0, a1, (1.0 - alpha_a) / a0, 1.0, a1, (1.0 - alpha_over_a) / a0]
        }
    }
}

/// A biquad's gain in dB at `freq_hz`, `10·log10(|N|² / |D|²)` with the ratio floored at 1e-24, as the
/// official module evaluates it.
fn cookbook_db(c: &[f64; 6], freq_hz: f64, fs: f64) -> f64 {
    let w = freq_hz * TAU / fs;
    let (cos, sin) = (w.cos(), w.sin());
    let cos2 = cos * cos - sin * sin;
    let sin2 = cos * (sin + sin);
    let [b0, b1, b2, a0, a1, a2] = *c;
    let (nr, ni) = (b2 + (b0 * cos2 + cos * b1), b0 * sin2 + sin * b1);
    let (dr, di) = (a2 + (a0 * cos2 + cos * a1), a0 * sin2 + sin * a1);
    let ratio = (nr * nr + ni * ni) / (dr * dr + di * di);
    10.0 * (if ratio < 1e-24 { 1e-24 } else { ratio }).log10()
}

/// The pre-gain the official app writes with an Apply (`preGain: "auto"`): 0 when no band has a positive
/// gain (whatever its shape); otherwise the highest point of the bands' summed response, plus 0.001 dB,
/// rounded up to a 0.5 dB step and negated. The response is the Audio EQ Cookbook's at 48 kHz over 2000
/// frequencies from 20 Hz to 20 kHz ([`cookbook_biquad`]); 0 if it is not a finite number.
pub fn auto_pre_gain(bands: &[EqBand]) -> f64 {
    if bands.iter().all(|b| b.gain_db <= 0.0) {
        return 0.0;
    }
    let filters: Vec<[f64; 6]> = bands.iter().map(|b| cookbook_biquad(b, PRE_GAIN_SAMPLE_RATE_HZ)).collect();
    let mut highest = 0.0f64;
    for f in target_frequencies(20.0, 20_000.0, PRE_GAIN_POINTS) {
        let db: f64 = filters.iter().map(|c| cookbook_db(c, f, PRE_GAIN_SAMPLE_RATE_HZ)).sum();
        if !db.is_finite() {
            return 0.0;
        }
        highest = if highest < db { db } else { highest };
    }
    if highest <= 0.0 {
        return 0.0;
    }
    PRE_GAIN_STEP_DB * -((highest + PRE_GAIN_MARGIN_DB) / PRE_GAIN_STEP_DB).ceil()
}

/// The firmware version as the official app reads it: every non-zero byte from byte 3 to the end of the
/// report, as text, trimmed. Bytes left over in the device's buffer after the version end up in it.
pub(super) fn official_version(r: &[u8]) -> String {
    let bytes: Vec<u8> = r.get(3..).unwrap_or_default().iter().copied().filter(|&b| b != 0).collect();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// Whether a version is dot-separated decimal numbers, as the official app requires before comparing.
pub(super) fn is_numeric_version(v: &str) -> bool {
    !v.is_empty() && v.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// `version >= min`, compared number by number with missing numbers as 0 (`"0.10" >= "0.6"`), as the
/// official app compares firmware versions. Both must be [`is_numeric_version`].
pub(super) fn version_at_least(version: &str, min: &str) -> bool {
    let numbers = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(u64::MAX)).collect::<Vec<_>>();
    let (mut a, mut b) = (numbers(version), numbers(min));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a >= b
}

/// Longest version string shown.
const VERSION_MAX_LEN: usize = 32;

/// The firmware version as dacctl shows it: ASCII from byte 3 up to the first `00`, printable characters
/// only.
pub(super) fn shown_version(r: &[u8]) -> String {
    let text = r.get(3..).unwrap_or_default().iter().take(VERSION_MAX_LEN).take_while(|&&b| b != 0);
    text.filter(|b| b.is_ascii_graphic() || **b == b' ').map(|&b| b as char).collect::<String>().trim().to_owned()
}

/// A frame as the official app builds it: `[op, cmd, len, payload…]`, zero-padded by the platform to the
/// device's output report length.
pub(super) fn frame(op: u8, cmd: u8, payload: &[u8]) -> Vec<u8> {
    let mut data = vec![op, cmd, payload.len() as u8];
    data.extend_from_slice(payload);
    data
}

fn packet(data: Vec<u8>) -> Packet {
    Packet::HidOutputPadded { report_id: REPORT_ID, data }
}

/// A read. Its reply starts with `80 cmd`; for a band, byte 4 is the band too.
pub(super) fn read(cmd: u8, payload: &[u8], settle_ms: u32) -> Request {
    let mut bytes = vec![(0, READ), (1, cmd)];
    if cmd == CMD_EQ_UPDATE {
        bytes.push((4, payload[1]));
    }
    Request {
        packet: packet(frame(READ, cmd, payload)),
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries: QUERY_RETRIES,
        settle_ms,
    }
}

/// A write. The device sends nothing back.
pub(super) fn write_data(data: Vec<u8>, settle_ms: u32) -> Request {
    Request { packet: packet(data), reply: None, timeout_ms: 0, retries: 0, settle_ms }
}

pub(super) fn write(cmd: u8, payload: &[u8], settle_ms: u32) -> Request {
    write_data(frame(WRITE, cmd, payload), settle_ms)
}

/// Driver for MOONDROP HID devices.
#[derive(Debug)]
pub struct MoondropDriver {
    profile: &'static Profile,
    /// Set by [`Driver::init_requests`], which sends the firmware version read alone: the reads after it
    /// depend on the version, so [`Driver::take_requests`] hands them out once its reply is in.
    reads_after_firmware: Cell<bool>,
    firmware: Option<String>,
    /// Whether the firmware version the official app would read passes the profile's pre-gain gate.
    firmware_gate: bool,
    eq_index: Option<u8>,
    bands: Vec<Option<RawBand>>,
    /// Pre-gain, dB × 256. Kept, never shown.
    pre_gain: Option<i16>,
    /// EQ global gain, dB × 256.
    global_gain: Option<i16>,
}

impl MoondropDriver {
    pub fn new(profile: &'static Profile) -> Self {
        let model = profile.model;
        let spec = model.eq.expect("MOONDROP models have a PEQ");
        let presets = model.setting(SettingId::EqPreset);
        if let Some(preset) = presets {
            debug_assert!(profile.eq_index, "{}: presets need an EQ index", model.id);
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
        debug_assert!(
            profile.global_gain || (spec.preamp_db.min == 0.0 && spec.preamp_db.max == 0.0),
            "{}: without a global gain the EQ's global gain range is 0…0",
            model.id
        );
        MoondropDriver {
            profile,
            reads_after_firmware: Cell::new(false),
            firmware: None,
            firmware_gate: false,
            eq_index: None,
            bands: vec![None; spec.bands],
            pre_gain: None,
            global_gain: None,
        }
    }

    fn eq_spec(&self) -> &'static EqSpec {
        self.profile.model.eq.expect("checked in `new`")
    }

    /// Whether the model has on-device presets (its `eq_preset` setting).
    fn has_presets(&self) -> bool {
        self.profile.model.setting(SettingId::EqPreset).is_some()
    }

    /// Whether the pre-gain is written now (an Apply, a preset choice).
    fn pre_gain_written(&self) -> bool {
        match self.profile.pre_gain {
            PreGain::None => false,
            PreGain::ReadWrite | PreGain::WriteOnly => true,
            PreGain::FromFirmware { .. } => self.firmware_gate,
        }
    }

    /// Whether the pre-gain is read now.
    fn pre_gain_read(&self) -> bool {
        match self.profile.pre_gain {
            PreGain::ReadWrite => true,
            PreGain::FromFirmware { .. } => self.firmware_gate,
            PreGain::None | PreGain::WriteOnly => false,
        }
    }

    /// Pre-gain in dB × 256, once read (or written). For tests and diagnostics; dacctl does not show it.
    pub fn pre_gain(&self) -> Option<i16> {
        self.pre_gain
    }

    /// The EQ index the device last reported (or was given), on models with one.
    pub fn eq_index(&self) -> Option<u8> {
        self.eq_index
    }

    fn band_reads(&self) -> Vec<Request> {
        (0..self.bands.len() as u8).map(|band| read(CMD_EQ_UPDATE, &[BAND_INDEX, band], DELAY_OP_MS)).collect()
    }

    /// The pre-gain (if read now) and global gain reads.
    fn gain_reads(&self) -> Vec<Request> {
        let mut out = Vec::new();
        if self.pre_gain_read() {
            out.push(read(CMD_PRE_GAIN, &[], 0));
        }
        if self.profile.global_gain {
            out.push(read(CMD_DAC_OFFSET, &[], 0));
        }
        out
    }

    /// The reads that follow the firmware version at connect: the EQ index, every band, the gains.
    fn connect_reads(&self) -> Vec<Request> {
        let mut out = Vec::new();
        if self.profile.eq_index {
            out.push(read(CMD_EQ_ACTIVE, &[], 0));
        }
        out.extend(self.band_reads());
        out.extend(self.gain_reads());
        out
    }

    /// The official app's read-back after a write (`readSnapshot`): every band, the gains, the EQ index.
    fn snapshot_reads(&self) -> Vec<Request> {
        let mut out = self.band_reads();
        out.extend(self.gain_reads());
        if self.profile.eq_index {
            out.push(read(CMD_EQ_ACTIVE, &[], 0));
        }
        out
    }

    /// Bands and global gain as the device holds them, once known (the global gain counts as 0 on models
    /// without one).
    fn current_values(&self) -> Option<Eq> {
        let bands = self.bands.iter().map(|b| b.map(RawBand::band)).collect::<Option<Vec<_>>>()?;
        let preamp_db = if self.profile.global_gain { f64::from(self.global_gain?) / 256.0 } else { 0.0 };
        Some(Eq { preamp_db, bands, preset: None })
    }

    /// `[Update::Eq]` once the whole EQ is known.
    fn eq_updates(&self) -> Vec<Update> {
        if self.eq().is_some() { vec![Update::Eq] } else { Vec::new() }
    }

    /// Chooses an on-device preset as the official app does (`writePresetSelection`): the EQ index, then a
    /// zero pre-gain and global gain, then a flash save, then the read-back. Choosing the PEQ slot applies the
    /// bands and global gain read from the device instead: the official app selects the PEQ only together
    /// with an Apply.
    fn choose_preset(&mut self, index: u8) -> Result<Vec<Request>, Error> {
        let id = SettingId::EqPreset;
        if self.eq_index.is_none() {
            return Err(Error::NotReady(id));
        }
        if index == self.profile.peq_index {
            let current = self.current_values().ok_or(Error::NotReady(id))?;
            return self.set_eq(&current);
        }
        let mut out = vec![write(CMD_EQ_ACTIVE, &[index], DELAY_WRITE_EQ_MS)];
        if self.pre_gain_written() {
            out.push(write(CMD_PRE_GAIN, &[0, 0], DELAY_OP_MS));
            self.pre_gain = Some(0);
        }
        if self.profile.global_gain {
            out.push(write(CMD_DAC_OFFSET, &[0, 0], DELAY_OP_MS));
            self.global_gain = Some(0);
        }
        out.push(write(CMD_EQ_SAVE_FLASH, &[], DELAY_FLASH_MS));
        self.eq_index = Some(index);
        out.extend(self.snapshot_reads());
        Ok(out)
    }
}

impl Driver for MoondropDriver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    /// The firmware version alone; the other reads follow from [`Driver::take_requests`] once its reply is
    /// in, because whether the pre-gain is read can depend on the version.
    fn init_requests(&self) -> Vec<Request> {
        self.reads_after_firmware.set(true);
        vec![read(CMD_FIRMWARE_VERSION, &[], 0)]
    }

    fn take_requests(&mut self) -> Vec<Request> {
        if self.reads_after_firmware.replace(false) { self.connect_reads() } else { Vec::new() }
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < 3 || r[0] != READ {
            return Vec::new();
        }
        match r[1] {
            CMD_FIRMWARE_VERSION => {
                self.firmware_gate = match self.profile.pre_gain {
                    PreGain::FromFirmware { min } => {
                        let version = official_version(r);
                        is_numeric_version(&version) && version_at_least(&version, min)
                    }
                    _ => false,
                };
                let shown = shown_version(r);
                if shown.is_empty() {
                    return Vec::new();
                }
                self.firmware = Some(shown.clone());
                vec![Update::Firmware(shown)]
            }
            CMD_EQ_ACTIVE if self.profile.eq_index && r.len() >= 4 => {
                self.eq_index = Some(r[3]);
                if !self.has_presets() {
                    return Vec::new();
                }
                let mut out = vec![Update::Setting { id: SettingId::EqPreset, value: i32::from(r[3]) }];
                out.extend(self.eq_updates());
                out
            }
            CMD_EQ_UPDATE if r.len() >= BAND_REPLY_LEN && usize::from(r[4]) < self.bands.len() => {
                self.bands[usize::from(r[4])] = Some(RawBand::from_reply(r));
                self.eq_updates()
            }
            CMD_PRE_GAIN if self.pre_gain_read() && r.len() >= 5 => {
                self.pre_gain = Some(le16(r, 3));
                Vec::new()
            }
            CMD_DAC_OFFSET if self.profile.global_gain && r.len() >= 5 => {
                self.global_gain = Some(le16(r, 3));
                self.eq_updates()
            }
            // The device volume, reported unasked.
            CMD_DEVICE_VOLUME => Vec::new(),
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

    /// The bands and global gain the device reports. On models with presets, also the EQ index, as the preset
    /// number: the bands are shown whatever the index, as the official app shows them.
    fn eq(&self) -> Option<Eq> {
        let mut eq = self.current_values()?;
        if self.has_presets() {
            eq.preset = Some(self.eq_index?);
        }
        Some(eq)
    }

    /// Applies an EQ as the official app does (`writeParameters`): on models with an EQ index, the PEQ slot
    /// first; every band; the band commit; the automatic pre-gain (models that write one); the global gain;
    /// one flash save; then the official read-back. Values are rounded as the official app rounds them, and
    /// the coefficients computed from the rounded values. This writes the device's flash.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.eq_spec();
        spec.validate(eq).map_err(Error::InvalidEq)?;
        if self.current_values().is_none() || (self.profile.eq_index && self.eq_index.is_none()) {
            return Err(Error::EqNotReady);
        }
        let peq = self.profile.peq_index;
        let bands: Vec<EqBand> = eq.bands.iter().map(|b| quantize_band(b, spec)).collect();
        let mut frames = Vec::with_capacity(bands.len());
        let mut raw = Vec::with_capacity(bands.len());
        for (i, band) in bands.iter().enumerate() {
            let (frame, stored) = band_frame(i as u8, band, peq).map_err(Error::InvalidEq)?;
            frames.push(frame);
            raw.push(Some(stored));
        }
        let pre_gain = self.pre_gain_written().then(|| fixed_8_8(quantize(auto_pre_gain(&bands), PRE_GAIN_LIMITS)));
        let global_gain = fixed_8_8(quantize(eq.preamp_db, spec.preamp_db));

        let mut out = Vec::new();
        if self.profile.eq_index {
            out.push(write(CMD_EQ_ACTIVE, &[peq], DELAY_WRITE_EQ_MS));
            self.eq_index = Some(peq);
        }
        out.extend(frames.into_iter().map(|f| write_data(f, DELAY_PEQ_WRITE_MS)));
        out.push(write(CMD_EQ_COEFF, &[BAND_INDEX, 0, 0xFF, 0xFF], DELAY_OP_MS));
        if let Some(raw) = pre_gain {
            out.push(write(CMD_PRE_GAIN, &raw.to_le_bytes(), DELAY_OP_MS));
            self.pre_gain = Some(raw);
        }
        if self.profile.global_gain {
            out.push(write(CMD_DAC_OFFSET, &global_gain.to_le_bytes(), DELAY_OP_MS));
            self.global_gain = Some(global_gain);
        }
        out.push(write(CMD_EQ_SAVE_FLASH, &[], DELAY_FLASH_MS));
        self.bands = raw;
        out.extend(self.snapshot_reads());
        Ok(out)
    }
}

#[cfg(test)]
#[path = "hid_tests.rs"]
mod tests;
