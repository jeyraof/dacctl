//! WalkPlay HID protocol: DSP dongles that use HID report `0x4B` (NiceHCK Octave and others).
//!
//! Spec: `docs/protocols/walkplay/hid.md`, model docs under `docs/protocols/<vendor>/`.
//!
//! Frames are output reports `0x4B`: `[dir, cmd, len, data…]`, where `dir` is `0x80` to read and
//! `0x01` to write. Replies are input reports `0x4B` that start with `0x80 cmd`. The device only
//! overwrites the reply bytes it needs and leaves the rest of its buffer as it was, so only the bytes
//! defined for each reply are read.

use crate::driver::{Driver, Error, Update};
use crate::model::{DeviceModel, SettingId, SettingKind};
use crate::transport::{Packet, ReplyMatch, Request};

pub const REPORT_ID: u8 = 0x4B;

const READ: u8 = 0x80;
const WRITE: u8 = 0x01;

// Commands, named as in the official NiceHCK web tool.
const CMD_MIC_GAIN: u8 = 0x02;
const CMD_DAC: u8 = 0x03;
const CMD_EQ: u8 = 0x09;
const CMD_VERSION: u8 = 0x0C;
const CMD_FILTER_TYPE: u8 = 0x11;
const CMD_CHANNEL_BALANCE: u8 = 0x16;

const REPLY_TIMEOUT_MS: u32 = 300;
const QUERY_RETRIES: u8 = 1;
/// The official tool leaves 20 ms between frames.
const FRAME_GAP_MS: u32 = 20;
/// Other WalkPlay devices drop writes for up to ~600 ms after a digital filter change (devicePEQ).
const DAC_SETTLE_MS: u32 = 700;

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

/// What differs between WalkPlay models.
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    pub eq_bands: u8,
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
    /// Channel gains from `CHANNEL_BALANCE` replies, in dB × 256 (left, right).
    channel_gain: [Option<i16>; 2],
}

impl WalkplayDriver {
    pub fn new(profile: &'static Profile) -> Self {
        WalkplayDriver { profile, firmware: None, digital_filter: None, channel_gain: [None; 2] }
    }

    /// Balance from both channel gains: `right - left` in whole dB, so a quieter left channel leans
    /// right. `None` until both channels have been read.
    fn balance(&self) -> Option<i32> {
        let [Some(left), Some(right)] = self.channel_gain else { return None };
        let spec = self.profile.model.setting(SettingId::Balance)?;
        let SettingKind::Range { min, max, .. } = spec.kind else { return None };
        let db = (f64::from(right) - f64::from(left)) / 256.0;
        Some((db.round() as i32).clamp(min, max))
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
        for band in 0..self.profile.eq_bands {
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
            CMD_CHANNEL_BALANCE if self.supports(SettingId::Balance) && r.len() >= 6 && r[3] <= RIGHT => {
                self.channel_gain[r[3] as usize] = Some(i16::from_le_bytes([r[4], r[5]]));
                self.balance().map(|value| Update::Setting { id: SettingId::Balance, value }).into_iter().collect()
            }
            // EQ, global gain and mic gain replies are not exposed yet.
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
            SettingId::Balance => {
                let gains = balance_gains(value);
                Ok([LEFT, RIGHT]
                    .into_iter()
                    .map(|channel| {
                        let db = gains[channel as usize];
                        self.channel_gain[channel as usize] = Some((db * 256) as i16);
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
            _ => None,
        }
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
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

    #[test]
    fn eq_and_status_replies_are_not_exposed_yet() {
        let mut d = OCTAVE.open();
        let band0 = report(&[0x80, 0x09, 0, 0, 0, 0, 0xFF]);
        assert!(d.handle_input(REPORT_ID, &band0).is_empty());
        assert!(d.handle_input(REPORT_ID, &report(&[0x80, 0x03, 2, 0, 0])).is_empty());
    }
}
