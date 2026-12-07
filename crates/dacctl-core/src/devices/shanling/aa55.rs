//! SHANLING "AA 55" HID protocol: UA6 and UA6 II (and, with their own profiles, UA7, UA1 II and the EH50's
//! simple settings).
//!
//! Spec: `docs/protocols/shanling/aa55.md`, model docs `ua6.md` and `ua6-ii.md`.
//!
//! Every frame is a 40-byte output report (report id `0x01` on the UA models):
//! `[AA 55 10 setting value flag, 33 × 00, checksum]`, where the checksum is the bitwise NOT of the low
//! byte of the sum of the 39 bytes before it. Setting `FF` reads a parameter page instead of writing:
//! the device answers with an input report whose byte 2 is `0x20 + page` and whose bytes 3–6 carry four
//! values, as laid out per model in a [`Profile`]. Page 0 is the firmware version. Other input reports
//! repeat a setting number and value at bytes 3–4 (echoes of writes, and presumably changes made on the
//! device itself).
//!
//! The official app sends nothing but these frames for settings. Its firmware update frames (other
//! values of byte 2) are never built here, and a version of `FF FF FF`, which the official app takes as a
//! device waiting for an update, stops the driver for good.

use std::cell::Cell;

use crate::driver::{Driver, Error, Update};
use crate::model::{DeviceModel, SettingId};
use crate::transport::{Packet, ReplyMatch, Request};

/// Output report id of the UA models' frames (byte 0 of the official app's buffer).
pub const REPORT_ID_UA: u8 = 0x01;
/// Byte 5 of the UA models' frames: `0x01` in every frame the UA6, UA7 and UA1 II screens send.
pub const FLAG_UA: u8 = 0x01;

/// Frame length without the report id.
pub const FRAME_LEN: usize = 40;
const HEADER: [u8; 2] = [0xAA, 0x55];
/// Byte 2 of a settings frame.
const TYPE_SETTING: u8 = 0x10;
/// Setting number that reads a parameter page; the value is the page number.
const READ_PAGE: u8 = 0xFF;
/// Byte 2 of a page reply is this plus the page number.
const PAGE_REPLY: u8 = 0x20;
/// Highest page reply type the official app knows (page 4).
const LAST_PAGE_REPLY: u8 = 0x24;
/// Page 0 carries the firmware version.
const VERSION_PAGE: u8 = 0;
/// Firmware version bytes that mean the device waits for a firmware update.
const UPDATE_MODE_VERSION: [u8; 3] = [0xFF; 3];

/// Input bytes the driver reads: up to the fourth value of a page reply.
const INPUT_MIN_LEN: usize = 7;
/// Offset of the first of a page reply's four values.
const PAGE_VALUES: usize = 3;
/// Offsets of the setting number and value in an echo.
const ECHO_SETTING: usize = 3;
const ECHO_VALUE: usize = 4;

/// How the driver reads the parameter pages. The official app's screens time them differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reads {
    /// How long to wait for a page reply before resending.
    pub timeout_ms: u32,
    /// How many times to resend an unanswered page read.
    pub retries: u8,
    /// Pause after a page read before the next one.
    pub settle_ms: u32,
    /// Read the next page even when a page did not reply. Otherwise the reads stop at that page.
    pub skip_unanswered: bool,
}

/// The UA screens send a page read once and wait as long as it takes; dacctl gives up after 1000 ms,
/// resending once, and reads nothing more. The app waits 500 ms after each page reply before reading the
/// next page.
pub const READS_UA: Reads = Reads { timeout_ms: 1000, retries: 1, settle_ms: 500, skip_unanswered: false };

/// Why every write is refused once the device reported the update-mode version.
pub const UPDATE_MODE: &str = "the device is waiting for a firmware update; dacctl leaves it alone";
/// The warning shown when that happens. `apps/web/src/core-text.ts` translates it by this wording.
pub const UPDATE_MODE_WARNING: &str = "The device reports firmware version FF.FF.FF, which means it is waiting for a \
     firmware update, so dacctl sends it nothing more. Update or restore it with the official app first.";

/// How a setting's value is carried in its byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// `0..=255`.
    Unsigned,
    /// Two's complement, such as the channel balance.
    Signed,
    /// Off and on: read as on when the byte is positive as a signed byte, the way the official app reads
    /// it; written as `00` or `01`.
    Flag,
}

impl Codec {
    fn decode(self, byte: u8) -> i32 {
        match self {
            Codec::Unsigned => i32::from(byte),
            Codec::Signed => i32::from(byte as i8),
            Codec::Flag => i32::from((byte as i8) > 0),
        }
    }

    fn encode(self, value: i32) -> u8 {
        match self {
            Codec::Unsigned | Codec::Flag => value as u8,
            Codec::Signed => value as i8 as u8,
        }
    }
}

/// A setting and its number on the wire (byte 3 of a settings frame and of an echo).
#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub id: SettingId,
    pub command: u8,
    pub codec: Codec,
}

/// A parameter page after the version page: its number and what its four value bytes carry.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub number: u8,
    /// Settings at reply bytes 3, 4, 5 and 6. `None` for a byte dacctl does not use.
    pub values: [Option<SettingId>; 4],
}

/// Settings the official app refuses to change while another setting has some value.
#[derive(Debug, Clone, Copy)]
pub struct Lock {
    pub when: SettingId,
    pub value: i32,
    pub locked: &'static [SettingId],
    pub reason: &'static str,
}

/// What differs between models of the protocol.
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    /// Output report id of every frame.
    pub report_id: u8,
    /// Byte 5 of every frame.
    pub flag: u8,
    /// Pages read after the version page, in this order, as the official app reads them.
    pub pages: &'static [Page],
    /// Every setting of [`Profile::model`] that the driver reads and writes.
    pub fields: &'static [Field],
    pub locks: &'static [Lock],
}

impl Profile {
    fn field(&self, id: SettingId) -> Option<usize> {
        self.fields.iter().position(|f| f.id == id)
    }
}

/// The checksum of a frame: the bitwise NOT of the low byte of the sum of `bytes`.
pub fn checksum(bytes: &[u8]) -> u8 {
    !bytes.iter().fold(0u8, |sum, &b| sum.wrapping_add(b))
}

/// A settings frame (without the report id).
pub fn frame(flag: u8, setting: u8, value: u8) -> Vec<u8> {
    let mut data = vec![0; FRAME_LEN];
    data[..2].copy_from_slice(&HEADER);
    data[2..6].copy_from_slice(&[TYPE_SETTING, setting, value, flag]);
    data[FRAME_LEN - 1] = checksum(&data[..FRAME_LEN - 1]);
    data
}

/// Driver for the SHANLING AA 55 family.
#[derive(Debug)]
pub struct Aa55Driver {
    profile: &'static Profile,
    /// Last known value of each field, in [`Profile::fields`] order.
    values: Vec<Option<i32>>,
    /// The last value written to each field whose echo has not come back yet.
    pending: Vec<Option<i32>>,
    firmware: Option<String>,
    /// The device reported the update-mode version: send nothing more.
    update_mode: bool,
    /// Index in [`Profile::pages`] of the next page to read.
    next_page: Cell<usize>,
    /// The page whose reply the next read waits for, and whether it has come.
    awaited_page: Cell<u8>,
    awaited_reply: Cell<bool>,
    reads: Reads,
}

impl Aa55Driver {
    /// A driver that reads the pages as the UA screens do ([`READS_UA`]).
    pub fn new(profile: &'static Profile) -> Self {
        Self::with_reads(profile, READS_UA)
    }

    /// A driver that reads the pages with other timing.
    pub fn with_reads(profile: &'static Profile, reads: Reads) -> Self {
        let fields = profile.fields.len();
        Aa55Driver {
            reads,
            profile,
            values: vec![None; fields],
            pending: vec![None; fields],
            firmware: None,
            update_mode: false,
            next_page: Cell::new(0),
            awaited_page: Cell::new(VERSION_PAGE),
            awaited_reply: Cell::new(false),
        }
    }

    fn read(&self, page: u8) -> Request {
        self.awaited_page.set(page);
        self.awaited_reply.set(false);
        Request {
            packet: Packet::HidOutput {
                report_id: self.profile.report_id,
                data: frame(self.profile.flag, READ_PAGE, page),
            },
            reply: Some(ReplyMatch::Content { bytes: vec![(2, PAGE_REPLY + page)] }),
            timeout_ms: self.reads.timeout_ms,
            retries: self.reads.retries,
            settle_ms: self.reads.settle_ms,
        }
    }

    /// Whether the device reported the update-mode version, after which the driver sends nothing.
    pub fn update_mode(&self) -> bool {
        self.update_mode
    }

    fn page_reply(&mut self, number: u8, r: &[u8]) -> Vec<Update> {
        if number == self.awaited_page.get() {
            self.awaited_reply.set(true);
        }
        if number == VERSION_PAGE {
            let version = [r[PAGE_VALUES], r[PAGE_VALUES + 1], r[PAGE_VALUES + 2]];
            if version == UPDATE_MODE_VERSION {
                self.update_mode = true;
                return vec![Update::Warning(UPDATE_MODE_WARNING.to_owned())];
            }
            let text = format!("{:02x}.{:02x}.{:02x}", version[0], version[1], version[2]);
            self.firmware = Some(text.clone());
            return vec![Update::Firmware(text)];
        }
        let Some(page) = self.profile.pages.iter().find(|p| p.number == number) else { return Vec::new() };
        let mut out = Vec::new();
        for (offset, id) in (PAGE_VALUES..).zip(page.values) {
            let Some(index) = id.and_then(|id| self.profile.field(id)) else { continue };
            let field = self.profile.fields[index];
            let value = field.codec.decode(r[offset]);
            self.values[index] = Some(value);
            // A read is newer than any echo still on its way.
            self.pending[index] = None;
            out.push(Update::Setting { id: field.id, value });
        }
        out
    }

    /// An echo of a write, or (presumably) a change made on the device. An echo that does not match the
    /// last value written is from an earlier write and would roll the setting back, so it is ignored.
    fn echo(&mut self, command: u8, byte: u8) -> Vec<Update> {
        let Some(index) = self.profile.fields.iter().position(|f| f.command == command) else { return Vec::new() };
        let field = self.profile.fields[index];
        let value = field.codec.decode(byte);
        match self.pending[index] {
            Some(written) if written == value => {
                self.pending[index] = None;
                Vec::new()
            }
            Some(_) => Vec::new(),
            None => {
                self.values[index] = Some(value);
                vec![Update::Setting { id: field.id, value }]
            }
        }
    }
}

impl Driver for Aa55Driver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    /// The version page. The other pages follow one at a time from [`Driver::take_requests`], each once
    /// the page before it has replied, as the official app chains them.
    fn init_requests(&self) -> Vec<Request> {
        if self.update_mode {
            return Vec::new();
        }
        self.next_page.set(0);
        vec![self.read(VERSION_PAGE)]
    }

    fn handle_input(&mut self, _report_id: u8, r: &[u8]) -> Vec<Update> {
        // The official app reads replies whatever their report id, and takes `00 00` in bytes 0–1 as the
        // firmware updater's acknowledgement rather than a reply.
        if self.update_mode || r.len() < INPUT_MIN_LEN || r[..2] == [0, 0] {
            return Vec::new();
        }
        match r[2] {
            t @ PAGE_REPLY..=LAST_PAGE_REPLY => self.page_reply(t - PAGE_REPLY, r),
            _ => self.echo(r[ECHO_SETTING], r[ECHO_VALUE]),
        }
    }

    fn take_requests(&mut self) -> Vec<Request> {
        let next = self.next_page.get();
        let answered = self.awaited_reply.get() || self.reads.skip_unanswered;
        if self.update_mode || !answered || next >= self.profile.pages.len() {
            return Vec::new();
        }
        self.next_page.set(next + 1);
        vec![self.read(self.profile.pages[next].number)]
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        if self.update_mode {
            return Err(Error::NotAllowed { id, reason: UPDATE_MODE });
        }
        let spec = self.model().setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        let index = self.profile.field(id).ok_or(Error::Unsupported(id))?;
        // Read before write: nothing is written before the device has reported the setting.
        if self.values[index].is_none() {
            return Err(Error::NotReady(id));
        }
        for lock in self.profile.locks.iter().filter(|l| l.locked.contains(&id)) {
            match self.value(lock.when) {
                None => return Err(Error::NotReady(id)),
                Some(v) if v == lock.value => return Err(Error::NotAllowed { id, reason: lock.reason }),
                Some(_) => {}
            }
        }
        let field = self.profile.fields[index];
        self.values[index] = Some(value);
        self.pending[index] = Some(value);
        let data = frame(self.profile.flag, field.command, field.codec.encode(value));
        Ok(vec![Request {
            packet: Packet::HidOutput { report_id: self.profile.report_id, data },
            reply: None,
            timeout_ms: 0,
            retries: 0,
            settle_ms: 0,
        }])
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.values[self.profile.field(id)?]
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }
}
