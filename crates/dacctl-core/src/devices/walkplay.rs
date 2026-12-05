//! WalkPlay HID protocol: DSP dongles that use HID report `0x4B` (NiceHCK Octave and others).
//!
//! Spec: `docs/protocols/walkplay/hid.md`, model docs under `docs/protocols/<vendor>/`.
//!
//! Frames are output reports `0x4B`: `[dir, cmd, len, data…]`, where `dir` is `0x80` to read and
//! `0x01` to write. Replies are input reports `0x4B` that start with `0x80 cmd`. The device only
//! overwrites the reply bytes it needs and leaves the rest of its buffer as it was, so only the bytes
//! defined for each reply are read.

use crate::driver::{Driver, Error, Update};
use crate::eq::{Biquad, Eq, EqBand, EqSpec};
use crate::model::{DeviceModel, SettingId, SettingKind};
use crate::transport::{Packet, ReplyMatch, Request};

pub const REPORT_ID: u8 = 0x4B;

const READ: u8 = 0x80;
const WRITE: u8 = 0x01;

// Commands, named as in the official NiceHCK web tool.
const CMD_SET_EQ_TO_FLASH: u8 = 0x01;
const CMD_MIC_GAIN: u8 = 0x02;
/// EQ global gain (preamp).
const CMD_DAC: u8 = 0x03;
const CMD_DAC_DONE: u8 = 0x04;
const CMD_EQ: u8 = 0x09;
const CMD_EQ_DONE: u8 = 0x0A;
const CMD_VERSION: u8 = 0x0C;
const CMD_FILTER_TYPE: u8 = 0x11;
const CMD_CHANNEL_BALANCE: u8 = 0x16;

const REPLY_TIMEOUT_MS: u32 = 300;
const QUERY_RETRIES: u8 = 1;
/// The official tool leaves 20 ms between frames.
const FRAME_GAP_MS: u32 = 20;
/// Other WalkPlay devices drop writes for up to ~600 ms after a digital filter change (devicePEQ).
const DAC_SETTLE_MS: u32 = 700;

/// EQ band frames and replies are 36 bytes.
const EQ_BAND_LEN: usize = 36;
/// Filter type byte for a peaking band, the only type the official tool writes.
const PEAKING: u8 = 2;
/// Preset number for an EQ that is not one of the official presets. The official tool numbers the
/// presets a user saves from 32 up.
const CUSTOM_PRESET: u8 = 32;
/// Biquad coefficients are sent as signed Q2.30 fixed point.
const Q30: f64 = (1u64 << 30) as f64;

/// Digital filter values the protocol defines.
const FILTER_TYPES: std::ops::RangeInclusive<u8> = 1..=5;

/// A status query the official tool sends after the version and EQ band queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// EQ global gain (`DAC`).
    GlobalGain,
    DigitalFilter,
    MicGain,
    /// Both channels.
    ChannelBalance,
}

/// What differs between WalkPlay models. The EQ layout comes from [`DeviceModel::eq`].
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    /// Sent in this order after the version and EQ band queries, as the official tool does.
    pub queries: &'static [Query],
}

fn frame_request(data: Vec<u8>, reply: Option<Vec<(usize, u8)>>, settle_ms: u32) -> Request {
    let expects_reply = reply.is_some();
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data },
        reply: reply.map(|bytes| ReplyMatch::Bytes { report_id: REPORT_ID, bytes }),
        timeout_ms: if expects_reply { REPLY_TIMEOUT_MS } else { 0 },
        retries: if expects_reply { QUERY_RETRIES } else { 0 },
        settle_ms,
    }
}

/// A read whose reply starts with `0x80 cmd`, plus any extra `(offset, value)` bytes that tell
/// replies to the same command apart.
fn read(data: Vec<u8>, extra: &[(usize, u8)]) -> Request {
    let mut bytes = vec![(0, READ), (1, data[1])];
    bytes.extend_from_slice(extra);
    frame_request(data, Some(bytes), FRAME_GAP_MS)
}

fn write(data: Vec<u8>, settle_ms: u32) -> Request {
    frame_request(data, None, settle_ms)
}

/// Longest version string read from a reply.
const VERSION_MAX_LEN: usize = 16;

/// `dB × 256` as a signed 16-bit little-endian pair, the protocol's usual gain encoding.
fn db_bytes(db: i32) -> [u8; 2] {
    ((db * 256) as i16).to_le_bytes()
}

/// Channel numbers in `CHANNEL_BALANCE` frames.
const LEFT: u8 = 0;
const RIGHT: u8 = 1;

/// Per-channel gains for a balance value, as the official tool sets them: moving right attenuates the
/// left channel by `balance` dB and vice versa. Channels are only ever attenuated.
fn balance_gains(balance: i32) -> [i32; 2] {
    if balance > 0 { [-balance, 0] } else { [0, balance] }
}

/// `Math.round` as the official tool uses it: halves round up, also for negative numbers.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// One EQ band as the device stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawBand {
    freq_hz: u16,
    /// Q × 256.
    q: u16,
    /// dB × 256.
    gain: i16,
}

impl RawBand {
    fn from_reply(r: &[u8]) -> RawBand {
        RawBand {
            freq_hz: u16::from_le_bytes([r[27], r[28]]),
            q: u16::from_le_bytes([r[29], r[30]]),
            gain: i16::from_le_bytes([r[31], r[32]]),
        }
    }

    fn band(self) -> EqBand {
        EqBand { freq_hz: f64::from(self.freq_hz), q: f64::from(self.q) / 256.0, gain_db: f64::from(self.gain) / 256.0 }
    }
}

/// The 36-byte frame that writes one band, as the official tool builds it: coefficients from the
/// band as given, frequency, Q and gain rounded to what the device stores. (A preset Q of 0.6 is
/// stored as 154/256, but its coefficients use 0.6; checked against a real device.) Fails when a
/// coefficient does not fit in Q2.30: such a filter would wrap around on the device.
fn band_frame(
    index: u8,
    band: &EqBand,
    preset: u8,
    preamp_db: i8,
    sample_rate_hz: f64,
) -> Result<(Vec<u8>, RawBand), String> {
    let filter = Biquad::peaking(band, sample_rate_hz);
    let coefficients = [filter.b[0], filter.b[1], filter.b[2], -filter.a[1], -filter.a[2]];
    let mut out = vec![0u8; EQ_BAND_LEN];
    out[..7].copy_from_slice(&[WRITE, CMD_EQ, 33, 0, index, 0, 0]);
    for (k, c) in coefficients.into_iter().enumerate() {
        let v = js_round(c * Q30);
        if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&v) {
            return Err(format!(
                "band {}: filter is too strong for the device (lower the gain or raise the Q)",
                index + 1
            ));
        }
        out[7 + 4 * k..11 + 4 * k].copy_from_slice(&(v as i32).to_le_bytes());
    }
    let raw = RawBand {
        freq_hz: band.freq_hz as u16,
        q: js_round(band.q * 256.0) as u16,
        gain: js_round(band.gain_db * 256.0) as i16,
    };
    out[27..29].copy_from_slice(&raw.freq_hz.to_le_bytes());
    out[29..31].copy_from_slice(&raw.q.to_le_bytes());
    out[31..33].copy_from_slice(&raw.gain.to_le_bytes());
    out[33] = PEAKING;
    out[34] = preamp_db as u8;
    out[35] = preset;
    Ok((out, raw))
}

/// Firmware version: ASCII from byte 3 up to the first `00` or `FF`, keeping only digits and dots.
///
/// The official tool takes `byte2` as the string length, but the device does not write that byte in
/// this reply: it still holds the previous request's `byte2` (seen on hardware as `04` and `01`).
fn parse_version(r: &[u8]) -> String {
    let text = r[3..].iter().take(VERSION_MAX_LEN).take_while(|&&b| b != 0x00 && b != 0xFF).map(|&b| b as char);
    text.filter(|c| c.is_ascii_digit() || *c == '.').collect()
}

/// Driver for WalkPlay HID devices.
#[derive(Debug)]
pub struct WalkplayDriver {
    profile: &'static Profile,
    firmware: Option<String>,
    digital_filter: Option<u8>,
    /// Microphone gain from the `MIC_GAIN` reply, in dB × 256.
    mic_gain: Option<i16>,
    /// Channel gains from `CHANNEL_BALANCE` replies, in whole dB (left, right).
    channel_gain: [Option<i8>; 2],
    eq_bands: Vec<Option<RawBand>>,
    /// EQ global gain from the `DAC` reply, in whole dB.
    preamp: Option<i8>,
    /// Preset number the device reports in every band reply. Its presence means the bands have been
    /// read; writes use the official preset's number or [`CUSTOM_PRESET`].
    preset: Option<u8>,
}

impl WalkplayDriver {
    pub fn new(profile: &'static Profile) -> Self {
        let bands = profile.model.eq.map_or(0, |eq| eq.bands);
        WalkplayDriver {
            profile,
            firmware: None,
            digital_filter: None,
            mic_gain: None,
            channel_gain: [None; 2],
            eq_bands: vec![None; bands],
            preamp: None,
            preset: None,
        }
    }

    fn eq_spec(&self) -> Option<&'static EqSpec> {
        self.profile.model.eq
    }

    /// `[Update::Eq]` once the whole EQ is known.
    fn eq_updates(&self) -> Vec<Update> {
        if self.eq().is_some() { vec![Update::Eq] } else { Vec::new() }
    }

    /// Balance from both channel gains: `right - left` in whole dB, so a quieter left channel leans
    /// right. `None` until both channels have been read.
    fn balance(&self) -> Option<i32> {
        let [Some(left), Some(right)] = self.channel_gain else { return None };
        let (min, max) = self.range(SettingId::Balance)?;
        Some((i32::from(right) - i32::from(left)).clamp(min, max))
    }

    /// Microphone gain in tenths of a dB ([`Unit::DB_TENTHS`]), clamped to the model's range.
    fn mic_gain_tenths(&self) -> Option<i32> {
        let (min, max) = self.range(SettingId::MicGain)?;
        let tenths = (f64::from(self.mic_gain?) * 10.0 / 256.0).round() as i32;
        Some(tenths.clamp(min, max))
    }

    fn range(&self, id: SettingId) -> Option<(i32, i32)> {
        match self.profile.model.setting(id)?.kind {
            SettingKind::Range { min, max, .. } => Some((min, max)),
            _ => None,
        }
    }

    fn supports(&self, id: SettingId) -> bool {
        self.profile.model.setting(id).is_some()
    }
}

impl Driver for WalkplayDriver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    fn init_requests(&self) -> Vec<Request> {
        let mut out = vec![read(vec![READ, CMD_VERSION], &[])];
        for band in 0..self.eq_bands.len() as u8 {
            out.push(read(vec![READ, CMD_EQ, 0, 0, band], &[(4, band)]));
        }
        for query in self.profile.queries {
            match query {
                Query::GlobalGain => out.push(read(vec![READ, CMD_DAC], &[])),
                Query::DigitalFilter => out.push(read(vec![READ, CMD_FILTER_TYPE], &[])),
                Query::MicGain => out.push(read(vec![READ, CMD_MIC_GAIN], &[])),
                Query::ChannelBalance => {
                    for channel in [LEFT, RIGHT] {
                        out.push(read(vec![READ, CMD_CHANNEL_BALANCE, 4, channel], &[(3, channel)]));
                    }
                }
            }
        }
        out
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < 4 || r[0] != READ {
            return Vec::new();
        }
        match r[1] {
            CMD_VERSION => {
                let version = parse_version(r);
                if version.is_empty() {
                    return Vec::new();
                }
                self.firmware = Some(version.clone());
                vec![Update::Firmware(version)]
            }
            // The value is in byte 3, as the official tool reads it (checked on hardware by writing and
            // reading back).
            CMD_FILTER_TYPE if self.supports(SettingId::DigitalFilter) && FILTER_TYPES.contains(&r[3]) => {
                self.digital_filter = Some(r[3]);
                vec![Update::Setting { id: SettingId::DigitalFilter, value: r[3] as i32 }]
            }
            // The device writes the gain as whole dB in byte 5 and leaves byte 4 as it was (seen on
            // hardware holding a byte of the previous reply), so byte 4 is not read.
            CMD_CHANNEL_BALANCE if self.supports(SettingId::Balance) && r.len() >= 6 && r[3] <= RIGHT => {
                self.channel_gain[r[3] as usize] = Some(r[5] as i8);
                self.balance().map(|value| Update::Setting { id: SettingId::Balance, value }).into_iter().collect()
            }
            CMD_EQ if r.len() >= EQ_BAND_LEN && (r[4] as usize) < self.eq_bands.len() => {
                self.eq_bands[r[4] as usize] = Some(RawBand::from_reply(r));
                self.preset = Some(r[35]);
                self.eq_updates()
            }
            // Whole dB in byte 4. Byte 3 (the fraction) is not read; the global gain is always whole dB.
            CMD_DAC if self.eq_spec().is_some() && r.len() >= 5 => {
                self.preamp = Some(r[4] as i8);
                self.eq_updates()
            }
            CMD_MIC_GAIN if self.supports(SettingId::MicGain) && r.len() >= 5 => {
                self.mic_gain = Some(i16::from_le_bytes([r[3], r[4]]));
                self.mic_gain_tenths()
                    .map(|value| Update::Setting { id: SettingId::MicGain, value })
                    .into_iter()
                    .collect()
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
            SettingId::DigitalFilter => {
                let v = value as u8;
                self.digital_filter = Some(v);
                Ok(vec![write(vec![WRITE, CMD_FILTER_TYPE, 1, v], DAC_SETTLE_MS)])
            }
            // As the official tool writes it: dB × 256, then `DAC_DONE` (checked on hardware). `value`
            // is in tenths of a dB.
            SettingId::MicGain => {
                let raw = (f64::from(value) * 256.0 / 10.0).round() as i16;
                self.mic_gain = Some(raw);
                let [lo, hi] = raw.to_le_bytes();
                Ok(vec![
                    write(vec![WRITE, CMD_MIC_GAIN, 2, lo, hi], FRAME_GAP_MS),
                    write(vec![WRITE, CMD_DAC_DONE], FRAME_GAP_MS),
                ])
            }
            SettingId::Balance => {
                let gains = balance_gains(value);
                Ok([LEFT, RIGHT]
                    .into_iter()
                    .map(|channel| {
                        let db = gains[channel as usize];
                        self.channel_gain[channel as usize] = Some(db as i8);
                        let [lo, hi] = db_bytes(db);
                        write(vec![WRITE, CMD_CHANNEL_BALANCE, 4, channel, lo, hi], FRAME_GAP_MS)
                    })
                    .collect())
            }
            _ => Err(Error::Unsupported(id)),
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        match id {
            SettingId::DigitalFilter => self.digital_filter.map(i32::from),
            SettingId::Balance => self.balance(),
            SettingId::MicGain => self.mic_gain_tenths(),
            _ => None,
        }
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        self.eq_spec()?;
        let bands = self.eq_bands.iter().map(|b| b.map(RawBand::band)).collect::<Option<Vec<_>>>()?;
        Some(Eq { preamp_db: f64::from(self.preamp?), bands, preset: self.preset })
    }

    /// Writes every band, then commits them the way the official tool does: `EQ_DONE`,
    /// `SET_EQ_TO_FLASH`, the global gain, `DAC_DONE`. This writes the device's flash every time.
    ///
    /// The preset number written is `eq.preset` when given, as the official tool keeps the selected
    /// preset's number even after edits. Without one, an EQ equal to an official preset gets that
    /// preset's number and anything else [`CUSTOM_PRESET`].
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.eq_spec().ok_or(Error::NoEq)?;
        spec.validate(eq).map_err(Error::InvalidEq)?;
        self.preset.ok_or(Error::EqNotReady)?;
        let preset = eq.preset.unwrap_or_else(|| spec.matching_preset(eq).map_or(CUSTOM_PRESET, |p| p.device_index));
        let preamp = js_round(eq.preamp_db) as i32;

        let mut requests = Vec::new();
        let mut raw = Vec::new();
        for (i, band) in eq.bands.iter().enumerate() {
            // The device stores whole hertz; Q and gain keep their full value for the coefficients.
            let band = EqBand { freq_hz: js_round(band.freq_hz), ..*band };
            let (frame, stored) =
                band_frame(i as u8, &band, preset, preamp as i8, spec.sample_rate_hz).map_err(Error::InvalidEq)?;
            requests.push(write(frame, FRAME_GAP_MS));
            raw.push(Some(stored));
        }
        let [lo, hi] = db_bytes(preamp);
        requests.extend([
            write(vec![WRITE, CMD_EQ_DONE, 4, 0, 0, 0xFF, 0xFF], FRAME_GAP_MS),
            write(vec![WRITE, CMD_SET_EQ_TO_FLASH], FRAME_GAP_MS),
            write(vec![WRITE, CMD_DAC, 2, lo, hi], FRAME_GAP_MS),
            write(vec![WRITE, CMD_DAC_DONE], FRAME_GAP_MS),
        ]);
        self.eq_bands = raw;
        self.preamp = Some(preamp as i8);
        self.preset = Some(preset);
        Ok(requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::nicehck::OCTAVE;

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    /// Pads a reply to the 63-byte input report, filling the rest with stale-looking bytes.
    fn report(head: &[u8]) -> Vec<u8> {
        let mut r = head.to_vec();
        r.resize(63, 0xA5);
        r
    }

    // Expected frames below are those the official NiceHCK web tool sends.

    #[test]
    fn octave_init_matches_vendor_frames() {
        let d = OCTAVE.open();
        let mut expected = vec![vec![0x80, 0x0C]];
        expected.extend((0..10).map(|i| vec![0x80, 0x09, 0, 0, i]));
        expected.extend([
            vec![0x80, 0x03],
            vec![0x80, 0x11],
            vec![0x80, 0x02],
            vec![0x80, 0x16, 4, 0],
            vec![0x80, 0x16, 4, 1],
        ]);
        let requests = d.init_requests();
        assert_eq!(data(&requests), expected);
        for r in &requests {
            assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (300, 1, 20));
        }
    }

    // Replies below are from a real Octave (devicePEQ capture, firmware 1.6).

    #[test]
    fn replies_match_their_own_query() {
        let requests = OCTAVE.open().init_requests();
        let band3 = report(&[0x80, 0x09, 0, 0, 3, 0, 0xFF]);
        let matching: Vec<_> = requests.iter().filter(|r| r.is_reply(REPORT_ID, &band3)).collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].packet.data(), &[0x80, 0x09, 0, 0, 3]);

        let version = report(&[0x80, 0x0C, 0, 0x31, 0x2E, 0x36, 0xFF]);
        assert!(requests[0].is_reply(REPORT_ID, &version));
        assert!(!requests[0].is_reply(0x01, &version));

        let right = report(&[0x80, 0x16, 4, 1, 0, 0]);
        assert!(!requests[requests.len() - 2].is_reply(REPORT_ID, &right));
        assert!(requests[requests.len() - 1].is_reply(REPORT_ID, &right));
    }

    #[test]
    fn firmware_version_from_real_reply() {
        // dacctl capture. Byte 2 is left over from the previous request: 04 after `80 16 04 01`,
        // 01 after `01 11 01 02`. It is not the string length.
        for leftover in [0x04, 0x01] {
            let mut d = OCTAVE.open();
            let r = report(&[0x80, 0x0C, leftover, 0x31, 0x2E, 0x36, 0x00, 0x00, 0x00, 0x00, 0x40, 0xF1, 0xDA]);
            assert_eq!(d.handle_input(REPORT_ID, &r), vec![Update::Firmware("1.6".into())]);
            assert_eq!(d.firmware(), Some("1.6"));
        }
        // devicePEQ capture: no length, string ends at a leftover 0xFF.
        let mut d = OCTAVE.open();
        let r = report(&[0x80, 0x0C, 0x00, 0x31, 0x2E, 0x36, 0xFF, 0, 0, 0, 0x40, 0x50, 0xD9, 0x23]);
        assert_eq!(d.handle_input(REPORT_ID, &r), vec![Update::Firmware("1.6".into())]);
    }

    #[test]
    fn other_reports_are_ignored() {
        let mut d = OCTAVE.open();
        // Media key report and the unused vendor report 1.
        assert!(d.handle_input(0x03, &[0x01]).is_empty());
        assert!(d.handle_input(0x01, &report(&[0x80, 0x0C, 0, 0x31])).is_empty());
        // A write echo or short report.
        assert!(d.handle_input(REPORT_ID, &report(&[0x01, 0x11, 1, 2])).is_empty());
        assert!(d.handle_input(REPORT_ID, &[0x80, 0x11]).is_empty());
    }

    #[test]
    fn digital_filter_read_and_write() {
        let mut d = OCTAVE.open();
        assert_eq!(d.value(SettingId::DigitalFilter), None);
        // dacctl capture: length 2, filter FAST-LL.
        assert_eq!(
            d.handle_input(REPORT_ID, &report(&[0x80, 0x11, 0x02, 0x01, 0x00, 0x00, 0x00])),
            vec![Update::Setting { id: SettingId::DigitalFilter, value: 1 }]
        );
        // Values outside 1..=5 leave the filter unknown.
        let mut fresh = OCTAVE.open();
        assert!(fresh.handle_input(REPORT_ID, &report(&[0x80, 0x11, 0x02, 0x00, 0x00])).is_empty());

        let requests = d.set(SettingId::DigitalFilter, 5).unwrap();
        assert_eq!(data(&requests), vec![vec![0x01, 0x11, 0x01, 0x05]]);
        assert!(requests[0].reply.is_none());
        assert_eq!(requests[0].settle_ms, 700);
        assert_eq!(d.value(SettingId::DigitalFilter), Some(5));
        assert_eq!(
            d.set(SettingId::DigitalFilter, 6),
            Err(Error::OutOfRange { id: SettingId::DigitalFilter, value: 6 })
        );
        assert_eq!(d.set(SettingId::Volume, 10), Err(Error::Unsupported(SettingId::Volume)));
    }

    #[test]
    fn balance_from_real_replies() {
        // Read after moving the official tool's slider to 25 (left quieter), then back to centre.
        let mut d = OCTAVE.open();
        assert!(d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x00, 0x00, 0xE7])).is_empty());
        assert_eq!(
            d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x01, 0x00, 0x00])),
            vec![Update::Setting { id: SettingId::Balance, value: 25 }]
        );
        assert_eq!(
            d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x00, 0x00, 0x00])),
            vec![Update::Setting { id: SettingId::Balance, value: 0 }]
        );
        // Right channel attenuated: leans left.
        d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x01, 0x00, 0xFC]));
        assert_eq!(d.value(SettingId::Balance), Some(-4));
        // The official tool can store -50 dB; it reads back clamped to the range dacctl offers.
        d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x01, 0x00, 0xCE]));
        assert_eq!(d.value(SettingId::Balance), Some(-47));
    }

    #[test]
    fn balance_writes_attenuate_one_channel() {
        let mut d = OCTAVE.open();
        let set = |d: &mut Box<dyn Driver>, v| data(&d.set(SettingId::Balance, v).unwrap());
        // Same bytes the device stored when the official tool was set to 25.
        assert_eq!(set(&mut d, 25), vec![vec![0x01, 0x16, 4, 0, 0x00, 0xE7], vec![0x01, 0x16, 4, 1, 0x00, 0x00]]);
        assert_eq!(set(&mut d, -4), vec![vec![0x01, 0x16, 4, 0, 0x00, 0x00], vec![0x01, 0x16, 4, 1, 0x00, 0xFC]]);
        assert_eq!(set(&mut d, 0), vec![vec![0x01, 0x16, 4, 0, 0x00, 0x00], vec![0x01, 0x16, 4, 1, 0x00, 0x00]]);
        assert_eq!(d.value(SettingId::Balance), Some(0));
        assert_eq!(set(&mut d, -47)[1], vec![0x01, 0x16, 4, 1, 0x00, 0xD1]);
        // The device mishandles 48 dB and more.
        assert_eq!(d.set(SettingId::Balance, 48), Err(Error::OutOfRange { id: SettingId::Balance, value: 48 }));
    }

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// EQ band replies from a real Octave (dacctl log, 2026-12-06): the flat default setting.
    const REAL_BANDS: [&str; 10] = [
        "80 09 00 00 00 36 00 00 00 00 40 3D 99 1C 80 F1 6D E3 3F C3 66 E3 7F 0F 92 1C C0 14 00 C0 00 00 00 02 00 01",
        "80 09 00 00 01 36 00 00 00 00 40 0D 82 47 80 C5 AA B8 3F F3 7D B8 7F 3B 55 47 C0 32 00 C0 00 00 00 02 00 01",
        "80 09 00 00 02 36 00 00 00 00 40 D3 0D 8F 80 11 A5 71 3F 2D F2 70 7F EF 5A 8E C0 64 00 C0 00 00 00 02 00 01",
        "80 09 00 00 03 36 00 00 00 00 40 83 41 1E 81 F1 86 E4 3E 7D BE E1 7E 0F 79 1B C1 C8 00 C0 00 00 00 02 00 01",
        "80 09 00 00 04 36 00 00 00 00 40 5D 58 5F 99 FD D9 3E 2B A3 A7 A0 66 03 26 C1 D4 94 11 C0 00 00 00 02 00 01",
        "80 09 00 00 05 36 00 00 00 00 40 BC 88 57 A7 4F 3A DA 22 44 77 A8 58 B1 C5 25 DD 58 1B C0 00 00 00 02 00 01",
        "80 09 00 00 06 36 00 00 00 00 40 47 8F DC AC 00 00 00 20 B9 70 23 53 00 00 00 E0 40 1F C0 00 00 00 02 00 01",
        "80 09 00 00 07 36 00 00 00 00 40 50 D9 23 C5 64 99 1A 16 B0 26 DC 3A 9C 66 E5 E9 D4 30 C0 00 00 00 02 00 01",
        "80 09 00 00 08 36 00 00 00 00 40 7B 7A 3F D2 59 FB 59 12 85 85 C0 2D A7 04 A6 ED 98 3A C0 00 00 00 02 00 01",
        "80 09 00 00 09 36 00 00 00 00 40 F1 DA AF E1 4A 3C 36 0F 0F 25 50 1E B6 C3 C9 F0 50 46 C0 00 00 00 02 00 01",
    ];

    fn octave_with_real_eq() -> Box<dyn Driver> {
        let mut d = OCTAVE.open();
        for band in REAL_BANDS {
            d.handle_input(REPORT_ID, &report(&hex(band)));
        }
        d.handle_input(REPORT_ID, &report(&hex("80 03 02 00 00")));
        d
    }

    #[test]
    fn eq_is_known_after_every_band_and_the_preamp() {
        let mut d = OCTAVE.open();
        for band in &REAL_BANDS[..9] {
            assert!(d.handle_input(REPORT_ID, &report(&hex(band))).is_empty());
        }
        assert!(d.handle_input(REPORT_ID, &report(&hex(REAL_BANDS[9]))).is_empty());
        assert_eq!(d.handle_input(REPORT_ID, &report(&hex("80 03 02 00 00"))), vec![Update::Eq]);
        // The flat setting, stored as preset 1 ("Balanced").
        assert_eq!(d.eq(), Some(Eq { preset: Some(1), ..OCTAVE.eq.unwrap().default_eq() }));
    }

    #[test]
    fn band_frames_reproduce_the_real_coefficients() {
        let mut d = octave_with_real_eq();
        let requests = d.set_eq(&d.eq().unwrap()).unwrap();
        for (i, band) in REAL_BANDS.iter().enumerate() {
            let frame = requests[i].packet.data();
            let real = hex(band);
            assert_eq!(&frame[..7], &[0x01, 0x09, 0x21, 0x00, i as u8, 0x00, 0x00]);
            // Coefficients, frequency, Q, gain and filter type as the device stores them.
            assert_eq!(&frame[7..34], &real[7..34], "band {i}");
            // The flat EQ is the official "Balanced" preset, number 1.
            assert_eq!((frame[34], frame[35]), (0x00, 0x01), "preamp and preset");
        }
    }

    /// Band replies after choosing each official preset in the official tool (dacctl log,
    /// 2026-12-06). The official tool computed these coefficients.
    const REAL_PRESETS: [(&str, [&str; 10]); 3] = [
        (
            "rock",
            [
                "80 09 00 00 00 36 FF 2A 69 07 40 47 4E 39 80 B4 58 BF 3F B9 B1 C6 7F 22 3E 39 C0 1E 00 80 00 00 02 02 00 02",
                "80 09 00 00 01 36 FF 44 6E 12 40 2F 3F C4 80 26 05 2A 3F D1 C0 3B 7F 96 8C C3 C0 64 00 80 00 80 01 02 00 02",
                "80 09 00 00 02 36 FF 5A A4 24 40 44 8B 87 81 87 96 56 3E BC 74 78 7E 1F C5 84 C1 C8 00 80 00 80 01 02 00 02",
                "80 09 00 00 03 36 FF F4 25 14 40 44 3F B9 82 EF C8 43 3D BC C0 46 7D 1D 11 A8 C2 F4 01 C0 00 80 00 02 00 02",
                "80 09 00 00 04 36 FF 6B E2 B8 3F 91 72 52 85 6D 3B 2B 3B 6F 8D AD 7A 28 E2 1B C5 84 03 C0 00 00 FF 02 00 02",
                "80 09 00 00 05 36 FF AB 86 92 40 90 8A B3 87 D9 D6 5A 39 70 75 4C 78 7C A2 12 C6 C4 09 80 01 80 01 02 00 02",
                "80 09 00 00 06 36 FF 60 49 1D 42 6B 9E C4 93 98 B0 8D 2D 95 61 3B 6C 08 06 55 D0 D8 0E C0 00 00 02 02 00 02",
                "80 09 00 00 07 36 FF 8F F1 06 3E 46 92 08 A0 48 C5 C9 2E BA 6D F7 5F 29 49 2F D3 4C 1D 80 01 00 FE 02 00 02",
                "80 09 00 00 08 36 FF B3 8D 12 41 AE 70 2B B7 5B 66 BA 1A 52 8F D4 48 F1 0B 33 E4 10 27 C0 00 80 00 02 00 02",
                "80 09 00 00 09 36 FF 56 26 67 44 7F AD 67 CA CF D7 E1 0C 81 52 98 35 DB 01 B7 EE C8 32 9A 00 80 01 02 00 02",
            ],
        ),
        (
            "instrumental",
            [
                "80 09 00 00 00 36 FF 83 F1 04 40 4C 36 26 80 5E DF D4 3F B4 C9 D9 7F 1E 2F 26 C0 14 00 80 00 00 02 02 00 03",
                "80 09 00 00 01 36 FF 42 56 0C 40 E8 77 5F 80 9F 5E 94 3F 18 88 A0 7F 1E 4B 5F C0 32 00 80 00 00 02 02 00 03",
                "80 09 00 00 02 36 FF BE 55 10 40 94 87 0E 81 7B EB E3 3E 6C 78 F1 7E C7 BE 0B C1 C8 00 C0 00 00 01 02 00 03",
                "80 09 00 00 03 36 FF 62 E0 EB 3F 43 A3 E0 82 1A A5 44 3D BD 5C 1F 7D 83 7A CF C2 F4 01 C0 00 80 FF 02 00 03",
                "80 09 00 00 04 36 FF 8D EC B7 3F 5A 89 B8 83 86 33 BB 3C A6 76 47 7C ED DF 8C C3 20 03 00 01 80 FE 02 00 03",
                "80 09 00 00 05 36 FF 5C 01 A2 3F B3 72 D6 8D 6C 63 3D 33 4D 8D 29 72 38 9B 20 CD A4 06 80 00 80 FF 02 00 03",
                "80 09 00 00 06 36 FF 4D 3F 63 40 88 0C E0 8E 2C D8 86 32 78 F3 1F 71 86 E8 15 CD 8C 0A C0 00 80 00 02 00 03",
                "80 09 00 00 07 36 FF A4 4F 10 43 44 AC 17 97 EF 79 90 2A BC 53 E8 68 6C 36 5F D2 94 11 C0 00 80 02 02 00 03",
                "80 09 00 00 08 36 FF 70 6F 1B 44 12 DC D7 A1 C7 82 43 23 EE 23 28 5E C9 0D A1 D8 64 19 C0 00 80 02 02 00 03",
                "80 09 00 00 09 36 FF F7 A6 DF 3C B6 02 05 E5 50 2E A1 09 4A FD FA 1A B9 2A 7F F9 50 46 9A 00 00 FF 02 00 03",
            ],
        ),
        (
            "vocal",
            [
                "80 09 00 00 00 36 FF 30 B4 03 40 65 53 27 80 99 FF D4 3F 9B AC D8 7F 37 4C 27 C0 14 00 80 00 80 01 02 00 04",
                "80 09 00 00 01 36 FF 3F 28 06 40 F3 18 65 80 96 EB 94 3F 0D E7 9A 7F 2B EC 64 C0 32 00 80 00 00 01 02 00 04",
                "80 09 00 00 02 36 FF 82 29 08 40 11 48 16 81 0F 57 E4 3E EF B7 E9 7E 6F 7F 13 C1 C8 00 C0 00 80 00 02 00 04",
                "80 09 00 00 03 36 FF 62 E0 EB 3F 43 A3 E0 82 1A A5 44 3D BD 5C 1F 7D 83 7A CF C2 F4 01 C0 00 80 FF 02 00 04",
                "80 09 00 00 04 36 FF 8D EC B7 3F 5A 89 B8 83 86 33 BB 3C A6 76 47 7C ED DF 8C C3 20 03 00 01 80 FE 02 00 04",
                "80 09 00 00 05 36 FF 62 96 FD 3E 97 F2 8B 8A 7A 8C 31 37 69 0D 74 75 24 DD D0 C9 A4 06 C0 00 00 FE 02 00 04",
                "80 09 00 00 06 36 FF 01 C9 2B 41 8D 7B 39 8E 06 82 67 32 73 84 C6 71 F9 B4 6C CC 8C 0A C0 00 80 01 02 00 04",
                "80 09 00 00 07 36 FF 17 0E 70 42 39 C3 87 97 57 99 BB 2A C7 3C 78 68 92 58 D4 D2 94 11 C0 00 00 02 02 00 04",
                "80 09 00 00 08 36 FF D2 95 5F 3D 99 17 CB 9B 6B B0 A3 30 67 E8 34 64 C3 B9 FC D1 64 19 80 01 00 FD 02 00 04",
                "80 09 00 00 09 36 FF 09 34 5E 3B 37 6F 5E E5 40 F4 38 0A C9 90 A1 1A B7 D7 68 FA 50 46 9A 00 80 FE 02 00 04",
            ],
        ),
    ];

    #[test]
    fn official_presets_reproduce_the_official_tools_frames() {
        let spec = OCTAVE.eq.unwrap();
        for (key, bands) in REAL_PRESETS {
            let preset = spec.presets.iter().find(|p| p.key == key).unwrap();
            let mut d = octave_with_real_eq();
            let requests = d.set_eq(&preset.eq()).unwrap();
            for (i, band) in bands.iter().enumerate() {
                // Coefficients, frequency, Q, gain, type, global gain and preset number.
                assert_eq!(&requests[i].packet.data()[7..36], &hex(band)[7..36], "{key} band {i}");
            }
            // Reading those replies back recognises the preset.
            let mut d = OCTAVE.open();
            for band in bands {
                d.handle_input(REPORT_ID, &report(&hex(band)));
            }
            d.handle_input(REPORT_ID, &report(&hex("80 03 02 00 00")));
            assert_eq!(spec.matching_preset(&d.eq().unwrap()).map(|p| p.key), Some(key));
        }
    }

    #[test]
    fn eq_commit_sequence_matches_the_vendor_tool() {
        let mut d = octave_with_real_eq();
        let mut eq = d.eq().unwrap();
        eq.preamp_db = -3.0;
        eq.bands[4].gain_db = 2.5;
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests.len(), 14);
        assert!(requests.iter().all(|r| r.reply.is_none() && r.settle_ms == 20));
        // An edited "Balanced" keeps its preset number (1), as in the official tool.
        assert_eq!(requests[4].packet.data()[31..36], [0x80, 0x02, 0x02, 0xFD, 0x01]);
        assert_eq!(
            data(&requests[10..]),
            vec![
                vec![0x01, 0x0A, 0x04, 0x00, 0x00, 0xFF, 0xFF],
                vec![0x01, 0x01],
                vec![0x01, 0x03, 0x02, 0x00, 0xFD],
                vec![0x01, 0x04],
            ]
        );
        assert_eq!(d.eq().unwrap().preamp_db, -3.0);
        assert_eq!(d.eq().unwrap().bands[4].gain_db, 2.5);
    }

    #[test]
    fn eq_preset_number_is_written_as_given_or_chosen() {
        let spec = OCTAVE.eq.unwrap();
        let preset_byte = |d: &mut Box<dyn Driver>, eq: &Eq| d.set_eq(eq).unwrap()[0].packet.data()[35];
        let mut d = octave_with_real_eq();
        // A user preset's number.
        assert_eq!(preset_byte(&mut d, &Eq { preset: Some(33), ..spec.default_eq() }), 33);
        assert_eq!(d.eq().unwrap().preset, Some(33));
        // No number: the official preset with the same values, or a custom one.
        assert_eq!(preset_byte(&mut d, &spec.presets[2].eq().clone_without_preset()), 3);
        let mut custom = spec.default_eq();
        custom.bands[0].gain_db = 1.0;
        assert_eq!(preset_byte(&mut d, &custom), 32);
    }

    #[test]
    fn eq_writes_are_checked() {
        let mut d = OCTAVE.open();
        let flat = OCTAVE.eq.unwrap().default_eq();
        assert_eq!(d.set_eq(&flat), Err(Error::EqNotReady));

        let mut d = octave_with_real_eq();
        let mut eq = flat.clone();
        eq.bands.pop();
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))));
        let mut eq = flat.clone();
        eq.bands[0].gain_db = 12.5;
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))));
        // In range, but the coefficients would not fit in Q2.30 and wrap around on the device.
        let mut eq = flat.clone();
        eq.bands[9] = EqBand { freq_hz: 20_000.0, q: 0.2, gain_db: 12.0 };
        let err = d.set_eq(&eq).unwrap_err();
        assert_eq!(
            err,
            Error::InvalidEq("band 10: filter is too strong for the device (lower the gain or raise the Q)".into())
        );
        // A rejected write leaves the known state alone.
        assert_eq!(d.eq(), Some(Eq { preset: Some(1), ..flat }));
    }

    #[test]
    fn mic_gain_read_and_write() {
        let mut d = OCTAVE.open();
        // Real replies (dacctl log): the device keeps the nearest 1.5 dB step of what was written.
        for (reply, tenths) in [
            ([0x00, 0x00, 0x00, 0x00], 0),    // 0 dB
            ([0x80, 0xF5, 0xFF, 0xFF], -105), // -10 written, -10.5 kept
            ([0x00, 0xF7, 0xFF, 0xFF], -90),  // -9
            ([0x80, 0xFE, 0xFF, 0xFF], -15),  // -1 written, -1.5 kept
            ([0x80, 0x01, 0x00, 0x00], 15),   // +1 written, +1.5 kept
        ] {
            let r = report(&[[0x80, 0x02, 0x02].as_slice(), &reply].concat());
            assert_eq!(d.handle_input(REPORT_ID, &r), vec![Update::Setting { id: SettingId::MicGain, value: tenths }]);
        }

        // Values are tenths of a dB on the 1.5 dB grid.
        let requests = d.set(SettingId::MicGain, 60).unwrap();
        assert_eq!(data(&requests), vec![vec![0x01, 0x02, 0x02, 0x00, 0x06], vec![0x01, 0x04]]);
        assert!(requests.iter().all(|r| r.reply.is_none() && r.settle_ms == 20));
        assert_eq!(data(&d.set(SettingId::MicGain, -105).unwrap())[0], vec![0x01, 0x02, 0x02, 0x80, 0xF5]);
        assert_eq!(d.value(SettingId::MicGain), Some(-105));
        assert_eq!(data(&d.set(SettingId::MicGain, -120).unwrap())[0], vec![0x01, 0x02, 0x02, 0x00, 0xF4]);
        for off_grid in [100, -110, 135] {
            assert_eq!(
                d.set(SettingId::MicGain, off_grid),
                Err(Error::OutOfRange { id: SettingId::MicGain, value: off_grid })
            );
        }
    }

    #[test]
    fn stale_bytes_do_not_leak_into_balance_or_preamp() {
        // Real replies right after a mic gain reply: byte 4 still holds the mic gain's F5.
        let mut d = OCTAVE.open();
        d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x00, 0xF5, 0x00, 0x00]));
        d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x01, 0xF5, 0x00, 0x00]));
        assert_eq!(d.value(SettingId::Balance), Some(0));
        // Left attenuated by 10 dB with a stale byte 4.
        d.handle_input(REPORT_ID, &report(&[0x80, 0x16, 0x04, 0x00, 0xF5, 0xF6, 0x00]));
        assert_eq!(d.value(SettingId::Balance), Some(10));

        let mut d = octave_with_real_eq();
        d.handle_input(REPORT_ID, &report(&[0x80, 0x03, 0x02, 0x80, 0xFD]));
        assert_eq!(d.eq().unwrap().preamp_db, -3.0);
    }
}
