//! FiiO HID protocol: FiiO's USB devices (BTR25 and others) over HID report `0x07`.
//!
//! Spec: `docs/protocols/fiio/hid.md`, model docs under `docs/protocols/fiio/`.
//!
//! Frames are `[AA 0A | BB 0B, seq_hi, seq_lo, cmd, len, payload…, crc8, EE]`, zero-padded to the
//! 63-byte output report. `AA 0A` writes and `BB 0B` reads; replies start with `BB 0B` and are told
//! apart by the command byte. A BTR25 answers on report `0x07` with sequence `00 00` and CRC `00`,
//! and echoes each write as an `AA 0A` frame, which is ignored here.
//!
//! Supported so far (L2 step 2): reading the EQ state, turning the EQ on and off, and choosing a
//! preset. Band and global gain writes and saving come next.

use std::cell::Cell;
use std::collections::VecDeque;

use crate::driver::{Driver, Error, Update};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidId, Packet, ReplyMatch, Request};

pub const VENDOR_ID: u16 = 0x2972;
pub const PRODUCT_ID_BTR25: u16 = 0x0095;

pub const REPORT_ID: u8 = 0x07;
/// Output report payload size. The official app zero-pads every frame to it.
const REPORT_LEN: usize = 63;

const SET: [u8; 2] = [0xAA, 0x0A];
const GET: [u8; 2] = [0xBB, 0x0B];
const END: u8 = 0xEE;
/// Header, sequence, command, length, CRC and end byte around the payload.
const FRAME_OVERHEAD: usize = 8;

const CMD_EQ_BAND: u8 = 0x15;
const CMD_EQ_PRESET: u8 = 0x16;
const CMD_EQ_GLOBAL_GAIN: u8 = 0x17;
const CMD_EQ_BAND_COUNT: u8 = 0x18;
const CMD_EQ_SWITCH: u8 = 0x1A;

const REPLY_TIMEOUT_MS: u32 = 1000;
/// A BTR25 sometimes holds a reply back until a later frame (docs/protocols/fiio/hid.md), so reads are
/// resent twice.
const QUERY_RETRIES: u8 = 2;
/// The official app starts at most one command every 100 ms.
const FRAME_GAP_MS: u32 = 100;
/// The official app waits this long after choosing a preset before reading the bands, to give the
/// device time to switch.
const PRESET_SETTLE_MS: u32 = 1000;
/// More bands than any FiiO device is known to have. A larger count is taken as a bad reply.
const MAX_BANDS: u8 = 20;

/// The reads made after connecting, in the official app's order: EQ switch, band count (each band is
/// read right after it, see [`FiioDriver::take_requests`]), preset, global gain.
const INIT_READS: &[u8] = &[CMD_EQ_SWITCH, CMD_EQ_BAND_COUNT, CMD_EQ_PRESET, CMD_EQ_GLOBAL_GAIN];

/// CRC-8/MAXIM (Dallas 1-Wire): reflected polynomial `0x31`, initial value 0, no final XOR.
pub fn crc8(data: &[u8]) -> u8 {
    data.iter()
        .fold(0u8, |crc, &byte| (0..8).fold(crc ^ byte, |c, _| if c & 1 != 0 { (c >> 1) ^ 0x8C } else { c >> 1 }))
}

/// One frame, zero-padded to the output report size.
fn frame(head: [u8; 2], seq: u16, cmd: u8, payload: &[u8]) -> Vec<u8> {
    assert!(payload.len() <= REPORT_LEN - FRAME_OVERHEAD, "payload too long");
    let mut out = Vec::with_capacity(REPORT_LEN);
    out.extend_from_slice(&head);
    out.extend_from_slice(&seq.to_be_bytes());
    out.push(cmd);
    out.push(payload.len() as u8);
    out.extend_from_slice(payload);
    out.push(crc8(&out));
    out.push(END);
    out.resize(REPORT_LEN, 0);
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

/// Driver for FiiO HID devices.
///
/// The official app numbers frames in the order it sends them. To do the same, the init reads are
/// handed out one at a time: [`Driver::init_requests`] returns the first and each
/// [`Driver::take_requests`] call the next, so every frame is built just before it is sent.
#[derive(Debug)]
pub struct FiioDriver {
    model: &'static DeviceModel,
    /// Next frame's sequence number. A cell because [`Driver::init_requests`] takes `&self`.
    seq: Cell<u16>,
    /// Index of the next entry of [`INIT_READS`] to hand out.
    next_init_read: Cell<usize>,
    /// Bands still to read, after a band count reply.
    band_reads: VecDeque<u8>,
    eq_on: Option<bool>,
    preset: Option<u32>,
    /// EQ global gain, tenths of a dB.
    global_gain: Option<i16>,
    /// One entry per band once the device has reported its band count.
    bands: Vec<Option<RawBand>>,
}

impl FiioDriver {
    pub fn new(model: &'static DeviceModel) -> Self {
        FiioDriver {
            model,
            seq: Cell::new(0),
            next_init_read: Cell::new(INIT_READS.len()),
            band_reads: VecDeque::new(),
            eq_on: None,
            preset: None,
            global_gain: None,
            bands: Vec::new(),
        }
    }

    fn next_seq(&self) -> u16 {
        let seq = self.seq.get();
        self.seq.set(seq.wrapping_add(1));
        seq
    }

    /// A read. Its reply is the next `BB 0B` frame for the same command; for a band, for the same
    /// band too (the reply's first payload byte), so a late reply to another band is not taken for it.
    fn get(&self, cmd: u8, payload: &[u8]) -> Request {
        let mut bytes = vec![(0, GET[0]), (1, GET[1]), (4, cmd)];
        if cmd == CMD_EQ_BAND {
            bytes.push((6, payload[0]));
        }
        Request {
            packet: Packet::HidOutput { report_id: REPORT_ID, data: frame(GET, self.next_seq(), cmd, payload) },
            reply: Some(ReplyMatch::Content { bytes }),
            timeout_ms: REPLY_TIMEOUT_MS,
            retries: QUERY_RETRIES,
            settle_ms: FRAME_GAP_MS,
        }
    }

    /// A write. A BTR25 echoes it, but the echo is not waited for; a read afterwards confirms the
    /// change.
    fn set_frame(&self, cmd: u8, payload: &[u8], settle_ms: u32) -> Request {
        Request {
            packet: Packet::HidOutput { report_id: REPORT_ID, data: frame(SET, self.next_seq(), cmd, payload) },
            reply: None,
            timeout_ms: 0,
            retries: 0,
            settle_ms,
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
        self.next_init_read.set(1);
        vec![self.get(INIT_READS[0], &[])]
    }

    fn handle_input(&mut self, _report_id: u8, r: &[u8]) -> Vec<Update> {
        let Some((cmd, payload)) = reply(r) else { return Vec::new() };
        match (cmd, payload) {
            (CMD_EQ_SWITCH, [on, ..]) => {
                let on = *on != 0;
                self.eq_on = Some(on);
                vec![Update::Setting { id: SettingId::EqEnabled, value: i32::from(on) }]
            }
            (CMD_EQ_BAND_COUNT, [count, ..]) => {
                if (1..=MAX_BANDS).contains(count) {
                    if self.bands.len() != usize::from(*count) {
                        self.bands = vec![None; usize::from(*count)];
                    }
                    // Read every band next, unless a read of them is already under way.
                    if self.band_reads.is_empty() {
                        self.band_reads.extend(0..*count);
                    }
                }
                Vec::new()
            }
            (CMD_EQ_PRESET, bytes) => {
                let Some(preset) = be_uint(bytes) else { return Vec::new() };
                self.preset = Some(preset);
                match i32::try_from(preset) {
                    Ok(value) => vec![Update::Setting { id: SettingId::EqPreset, value }],
                    Err(_) => Vec::new(),
                }
            }
            (CMD_EQ_GLOBAL_GAIN, [hi, lo, ..]) => {
                self.global_gain = Some(i16::from_be_bytes([*hi, *lo]));
                Vec::new()
            }
            (CMD_EQ_BAND, [band, g_hi, g_lo, f_hi, f_lo, q_hi, q_lo, filter_type, ..]) => {
                if let Some(slot) = self.bands.get_mut(usize::from(*band)) {
                    *slot = Some(RawBand {
                        gain: i16::from_be_bytes([*g_hi, *g_lo]),
                        freq_hz: u16::from_be_bytes([*f_hi, *f_lo]),
                        q: u16::from_be_bytes([*q_hi, *q_lo]),
                        filter_type: *filter_type,
                    });
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The next read: a band, if a band count reply asked for them, else the next init read.
    fn take_requests(&mut self) -> Vec<Request> {
        if let Some(band) = self.band_reads.pop_front() {
            return vec![self.get(CMD_EQ_BAND, &[band])];
        }
        let next = self.next_init_read.get();
        let Some(&cmd) = INIT_READS.get(next) else { return Vec::new() };
        self.next_init_read.set(next + 1);
        vec![self.get(cmd, &[])]
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        self.check(id, value)?;
        match id {
            SettingId::EqEnabled => {
                let on = u8::from(value == 1);
                Ok(vec![self.set_frame(CMD_EQ_SWITCH, &[on], FRAME_GAP_MS), self.get(CMD_EQ_SWITCH, &[])])
            }
            SettingId::EqPreset => {
                // As the official app: no preset change while the EQ is off.
                match self.eq_on {
                    Some(true) => {}
                    Some(false) => {
                        return Err(Error::NotAllowed { id, reason: "turn the EQ on before choosing a preset" });
                    }
                    None => return Err(Error::NotReady(id)),
                }
                if self.bands.is_empty() {
                    return Err(Error::NotReady(id));
                }
                // Then read back what the official app reads after a preset change: the preset, every
                // band and the global gain.
                let mut out = vec![self.set_frame(CMD_EQ_PRESET, &[value as u8], PRESET_SETTLE_MS)];
                out.push(self.get(CMD_EQ_PRESET, &[]));
                out.extend((0..self.bands.len() as u8).map(|band| self.get(CMD_EQ_BAND, &[band])));
                out.push(self.get(CMD_EQ_GLOBAL_GAIN, &[]));
                Ok(out)
            }
            _ => Err(Error::Unsupported(id)),
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        match id {
            SettingId::EqEnabled => self.eq_on.map(i32::from),
            SettingId::EqPreset => self.preset.and_then(|p| i32::try_from(p).ok()),
            _ => None,
        }
    }

    fn firmware(&self) -> Option<&str> {
        // A BTR25 does not answer the firmware version read (docs/protocols/fiio/hid.md).
        None
    }
}

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the BTR25. Only the USER presets can be edited.
const BTR25_PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    choice(0x06, "hip_hop", "Hip-Hop"),
    choice(0xA0, "user1", "USER1"),
    choice(0xA1, "user2", "USER2"),
    choice(0xA2, "user3", "USER3"),
    choice(0xA3, "user4", "USER4"),
    choice(0xA4, "user5", "USER5"),
    choice(0xA5, "user6", "USER6"),
    choice(0xA6, "user7", "USER7"),
    choice(0xA7, "user8", "USER8"),
    choice(0xA8, "user9", "USER9"),
    choice(0xA9, "user10", "USER10"),
    choice(0xF0, "bypass", "Bypass"),
];

const BTR25_SETTINGS: &[SettingSpec] = &[
    SettingSpec { id: SettingId::EqEnabled, label: "EQ", kind: SettingKind::Toggle, unit: Unit::NONE },
    SettingSpec {
        id: SettingId::EqPreset,
        label: "EQ Preset",
        kind: SettingKind::Choice(BTR25_PRESETS),
        unit: Unit::NONE,
    },
];

fn open_btr25() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BTR25))
}

/// FiiO BTR25 (`docs/protocols/fiio/btr25.md`).
pub static BTR25: DeviceModel = DeviceModel {
    id: "fiio.btr25",
    vendor: "FiiO",
    name: "BTR25",
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_BTR25 }],
    product_names: &["FIIO BTR25"],
    settings: BTR25_SETTINGS,
    eq: None,
    open: open_btr25,
};

#[cfg(test)]
mod tests {
    use super::*;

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
        FiioDriver::new(&BTR25)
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
    }

    #[test]
    fn eq_switch_writes_then_reads_back() {
        let mut d = driver();
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        // The official app's frame for turning the EQ on, at sequence 0.
        assert_eq!(data(&requests[..1]), vec![padded(&[0xAA, 0x0A, 0x00, 0x00, 0x1A, 0x01, 0x01, 0x86, 0xEE])]);
        assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 100));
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
    fn write_echoes_are_not_replies_and_change_nothing() {
        let mut d = connected_with_eq_on();
        let requests = d.set(SettingId::EqPreset, 0x02).unwrap();
        for echo in [REAL_ECHO_EQ_ON, REAL_ECHO_ROCK] {
            assert!(requests.iter().all(|r| !r.is_reply(REPORT_ID, &real(echo))));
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
        assert!(d.eq().is_none());
    }
}
