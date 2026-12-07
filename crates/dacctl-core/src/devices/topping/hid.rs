//! TOPPING HID protocol: the 16-byte frame that TOPPING's USB devices on `152A:8750` speak (DX5 II and the
//! other models of the official TOPPING Home WEB app).
//!
//! Spec: `docs/protocols/topping/hid.md`.
//!
//! A frame is `[00] 22 33 type total cur cmd_hi cmd_lo d3 d2 d1 d0 crc_hi crc_lo 66 77`: a protocol type
//! ([`READ_NACK`], [`WRITE_NACK`] …), the frame count and index of a multi-frame value, a 16-bit command and
//! a 32-bit value, both big-endian, and an optional CRC-16 over bytes 3–11 (`00 00` when left out). The
//! official app builds it with a leading `00` and, for every model on `152A:8750`, drops that byte and
//! appends one `00` at the end ([`Layout::Shifted`]) before `sendReport(0, …)`. Replies come the same way
//! and are recognised by their command alone: the official app never waits for one, and sends every frame
//! without expecting an acknowledgement.
//!
//! Values longer than 32 bits (the settings block, PEQ configs, strings) arrive as several frames of one
//! command, numbered by `cur` out of `total` ([`Words`], [`ConfigUpload`](super::peq::ConfigUpload)).
//!
//! The commands from `0x7100` up are model-specific: the same number means different things on different
//! models. Only the ones shared by every model are here ([`cmd`]); model files define their own.

use crate::transport::{Packet, ReplyMatch, Request};

/// Length of a frame, in the official app's layout and in the shifted one alike.
pub const FRAME_LEN: usize = 16;

const HEAD: [u8; 2] = [0x22, 0x33];
const TAIL: [u8; 2] = [0x66, 0x77];

/// Protocol type: read, no acknowledgement asked. The official app's reads (version, settings, PEQ upload).
pub const READ_NACK: u8 = 0x10;
/// Protocol type: read, acknowledgement asked. Not sent by the official app on these models.
pub const READ_ACK: u8 = 0x11;
/// Protocol type: read acknowledgement. Not sent by the official app.
pub const R_ACK: u8 = 0x1F;
/// Protocol type: write, no acknowledgement asked. The official app's writes on every `152A:8750` model.
pub const WRITE_NACK: u8 = 0x20;
/// Protocol type: write, acknowledgement asked. The official app's "standard" profile only (other PIDs).
pub const WRITE_ACK: u8 = 0x21;
/// Protocol type: write acknowledgement. Not sent by the official app.
pub const W_ACK: u8 = 0x2F;

/// Commands every model shares (official app, constant tables). Model files define the `0x71xx` ones.
pub mod cmd {
    /// The app announces the PC session (DX5 II: value 2).
    pub const CONNECT_STATE: u16 = 0x1101;
    /// The device's PEQ configs, sent by the device as frames of this command.
    pub const UPLOAD: u16 = 0x1106;
    /// Selects the PEQ config the device uses, by index.
    pub const SWITCH_MCU_CONFIG: u16 = 0x110E;
    /// Sent by the official app on an explicit disconnect only. Not sent by dacctl: what it does on the
    /// device is unconfirmed (docs/protocols/topping/hid.md).
    pub const SHUTDOWN_STATE: u16 = 0x1111;
    /// Bit mask of the PEQ configs edited with separate left and right channels.
    pub const EQ_UI: u16 = 0x1112;
    /// Legacy models' heartbeat (official `legacy-8750` profile).
    pub const HEARTBEAT: u16 = 0x111A;
    /// Value 1 asks the DX5 II to send its PEQ configs (official app); part of other models' connect.
    pub const AGREEMENT_CONFIG: u16 = 0x1120;
    pub const HARDWARE_VERSION: u16 = 0x1201;
    pub const SOFTWARE_VERSION: u16 = 0x1202;
    pub const MCU_EQ_ENABLE_STATE: u16 = 0x1204;
    /// Index of the PEQ config in use, as the device reports it.
    pub const MCU_EQ_CURRENT_CONFIG: u16 = 0x1206;
    /// Creates a PEQ config from a multi-frame value (official app's "new config"). Not sent by dacctl.
    pub const DOWNLOAD_SINGLE_CONFIG: u16 = 0x110B;
    /// Deletes a PEQ config. Not sent by dacctl.
    pub const DELETE_CONFIG: u16 = 0x110A;
    /// Renames a PEQ config (index, then the name as a multi-frame value). Not sent by dacctl.
    pub const RENAME_CONFIG_INDEX: u16 = 0x110C;
    pub const RENAME_CONFIG_NAME: u16 = 0x110D;
}

/// How a frame goes into the output report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Without the leading `00`, with a `00` appended: `22 33 … 66 77 00`. Every model on `152A:8750`
    /// (official profiles `dx5ii`, `e50ii`, `d900`, `dx9d`, `legacy-8750`).
    Shifted,
    /// As built: `00 22 33 … 66 77`. The official `standard` profile (other PIDs).
    Full,
}

/// CRC-16/MODBUS: initial value `FFFF`, reflected polynomial `A001`, no final XOR. The official app puts it
/// big-endian in bytes 12–13 when it asks for one, computed over bytes 3–11 of its layout.
pub fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xFFFF, |crc, &b| {
        (0..8).fold(crc ^ u16::from(b), |c, _| if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 })
    })
}

/// One frame's fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub protocol_type: u8,
    /// Frames in the value (1 for a single frame).
    pub total: u8,
    /// This frame's index. The official app sends 1 for a single frame, 0-based indexes for multi-frame
    /// values; devices number replies from 0 or from 1 ([`Words`]).
    pub cur: u8,
    pub cmd: u16,
    pub data: u32,
}

impl Frame {
    /// A single-frame write as the official app sends it: [`WRITE_NACK`], total 1, index 1.
    pub const fn write(cmd: u16, data: u32) -> Frame {
        Frame { protocol_type: WRITE_NACK, total: 1, cur: 1, cmd, data }
    }

    /// A single-frame read as the official app sends it: [`READ_NACK`], total 1, index 1, value 0.
    pub const fn read(cmd: u16) -> Frame {
        Frame { protocol_type: READ_NACK, total: 1, cur: 1, cmd, data: 0 }
    }

    /// The same frame with another frame count and index. The official app chooses them per call, not
    /// per model: some paths send `01 00` where most send `01 01`, and multi-frame values count from 0.
    pub const fn at(self, total: u8, cur: u8) -> Frame {
        Frame { total, cur, ..self }
    }

    /// The frame in the official app's layout, with the CRC or `00 00`.
    pub fn bytes(&self, with_crc: bool) -> [u8; FRAME_LEN] {
        let mut out = [0u8; FRAME_LEN];
        out[1..3].copy_from_slice(&HEAD);
        out[3] = self.protocol_type;
        out[4] = self.total;
        out[5] = self.cur;
        out[6..8].copy_from_slice(&self.cmd.to_be_bytes());
        out[8..12].copy_from_slice(&self.data.to_be_bytes());
        if with_crc {
            let crc = crc16(&out[3..12]);
            out[12..14].copy_from_slice(&crc.to_be_bytes());
        }
        out[14..16].copy_from_slice(&TAIL);
        out
    }

    /// The output report data in `layout`.
    pub fn report(&self, layout: Layout, with_crc: bool) -> [u8; FRAME_LEN] {
        let full = self.bytes(with_crc);
        match layout {
            Layout::Full => full,
            Layout::Shifted => {
                let mut out = [0u8; FRAME_LEN];
                out[..FRAME_LEN - 1].copy_from_slice(&full[1..]);
                out
            }
        }
    }

    /// The packet for an unnumbered output report, without a CRC (as the official app sends all but the
    /// DX5 II's power command).
    pub fn packet(&self, layout: Layout) -> Packet {
        Packet::HidOutput { report_id: 0, data: self.report(layout, false).to_vec() }
    }
}

/// The frame in an input report, in either layout: `22 33` first with `66 77` at 13–14, or one leading byte
/// (a report id or `00`) before it, as the official app accepts. The CRC is not checked.
pub fn parse(report: &[u8]) -> Option<Frame> {
    let fields = |f: &[u8]| Frame {
        protocol_type: f[0],
        total: f[1],
        cur: f[2],
        cmd: u16::from_be_bytes([f[3], f[4]]),
        data: u32::from_be_bytes([f[5], f[6], f[7], f[8]]),
    };
    if report.len() >= 15 && report[..2] == HEAD {
        return (report[13..15] == TAIL).then(|| fields(&report[2..]));
    }
    if report.len() >= 16 && report[1..3] == HEAD {
        return (report[14..16] == TAIL).then(|| fields(&report[3..]));
    }
    None
}

/// Offset of the command in an input report in the shifted layout.
const REPLY_CMD_OFFSET: usize = 5;

/// Recognises a reply by its command, in the shifted layout every `152A:8750` model is expected to answer
/// in (the official app checks for `22 33` at the start first). The protocol type and index are not
/// compared: the official app matches by command only.
pub fn reply_to(cmd: u16) -> ReplyMatch {
    let [hi, lo] = cmd.to_be_bytes();
    ReplyMatch::Bytes {
        report_id: 0,
        bytes: vec![(0, HEAD[0]), (1, HEAD[1]), (REPLY_CMD_OFFSET, hi), (REPLY_CMD_OFFSET + 1, lo)],
    }
}

/// A frame sent without waiting for anything, then `settle_ms` of quiet: how the official app sends
/// every frame (it inserts these waits itself between some of them).
pub fn send(frame: Frame, layout: Layout, settle_ms: u32) -> Request {
    Request { packet: frame.packet(layout), reply: None, timeout_ms: 0, retries: 0, settle_ms }
}

/// [`send`] with the CRC filled in, as the official app sends the frames it asks a CRC for (the DX1 II's
/// microphone commands).
pub fn send_crc(frame: Frame, layout: Layout, settle_ms: u32) -> Request {
    let packet = Packet::HidOutput { report_id: 0, data: frame.report(layout, true).to_vec() };
    Request { packet, reply: None, timeout_ms: 0, retries: 0, settle_ms }
}

/// The match bytes of a shifted-layout input report: head, frame count, frame number and command.
fn shifted_bytes(total: u8, cur: u8, cmd: u16) -> Vec<(usize, u8)> {
    let [hi, lo] = cmd.to_be_bytes();
    vec![(0, HEAD[0]), (1, HEAD[1]), (3, total), (4, cur), (REPLY_CMD_OFFSET, hi), (REPLY_CMD_OFFSET + 1, lo)]
}

/// Recognises the device's echo of `frame` in the shifted layout: the same command, frame count and number, and
/// value, of any protocol type (what the official app waits for after a setting write).
pub fn echo_of(frame: Frame) -> ReplyMatch {
    let mut bytes = shifted_bytes(frame.total, frame.cur, frame.cmd);
    bytes.extend(frame.data.to_be_bytes().into_iter().enumerate().map(|(i, b)| (REPLY_CMD_OFFSET + 2 + i, b)));
    ReplyMatch::Bytes { report_id: 0, bytes }
}

/// Recognises a frame of `cmd` numbered `cur` of `total` in the shifted layout, whatever its value: a single
/// value (`1, 1`), or the last frame of a multi-frame one (`total, total`).
pub fn frame_of(cmd: u16, total: u8, cur: u8) -> ReplyMatch {
    ReplyMatch::Bytes { report_id: 0, bytes: shifted_bytes(total, cur, cmd) }
}

/// A frame whose answer (`reply`) the official app waits for, up to `timeout_ms`, without resending it; then
/// `settle_ms`.
pub fn confirmed(packet: Packet, reply: ReplyMatch, timeout_ms: u32, settle_ms: u32) -> Request {
    Request { packet, reply: Some(reply), timeout_ms, retries: 0, settle_ms }
}

/// Whether an input report in the shifted layout carries a valid CRC (over type … value), as the official app
/// checks the DX1 II's microphone frames.
pub fn crc_ok(report: &[u8]) -> bool {
    report.len() >= FRAME_LEN
        && report[..2] == HEAD
        && report[13..15] == TAIL
        && report[15] == 0
        && crc16(&report[2..11]) == u16::from_be_bytes([report[11], report[12]])
}

/// A frame whose reply (by command, see [`reply_to`]) dacctl waits for, so that the next request goes out
/// once the device has answered. The official app does not wait; it only listens.
pub fn query(frame: Frame, layout: Layout, reply_cmd: u16, timeout_ms: u32, retries: u8, settle_ms: u32) -> Request {
    Request { packet: frame.packet(layout), reply: Some(reply_to(reply_cmd)), timeout_ms, retries, settle_ms }
}

/// Requests a driver hands out one at a time from [`Driver::take_requests`](crate::Driver::take_requests), and a
/// coarse clock for decisions the official app makes on a timer.
///
/// For devices that send everything by themselves on connect and answer reads only afterwards, in order (the
/// DX1 II, docs/protocols/topping/dx1-ii.md): every read goes out [`send`]-only in its turn, as the official app
/// sends it, and the driver takes each value from whatever frame brings it. Waiting for replies would block
/// the queue for seconds and count reads as unanswered.
///
/// The clock: platform runners call `take_requests` after every request they send. A call that does not follow
/// a request handed out here ([`Sequence::note_call`]) follows one the driver returned elsewhere: once the
/// sequence is done and the settings are not writable yet, that is the [keepalive](crate::Driver::keepalive),
/// so [`Sequence::ticks`] counts its intervals (a second for TOPPING's heartbeats).
#[derive(Debug, Default)]
pub struct Sequence {
    queue: std::collections::VecDeque<Request>,
    /// Whether the last call handed out a request.
    handed_out: bool,
    ticks: u32,
}

impl Sequence {
    /// Starts over with `requests` (a new connect, whose first request went out from
    /// [`Driver::init_requests`](crate::Driver::init_requests)): drops what was still queued and restarts the
    /// clock. The next call is not a tick: it follows that first request.
    pub fn restart(&mut self, requests: impl IntoIterator<Item = Request>) {
        self.queue = requests.into_iter().collect();
        self.handed_out = true;
        self.ticks = 0;
    }

    /// Queues requests after the ones still waiting.
    pub fn extend(&mut self, requests: impl IntoIterator<Item = Request>) {
        self.queue.extend(requests);
    }

    /// Notes one `take_requests` call before [`Sequence::hand_out`]. Returns whether it is a tick: the call does
    /// not follow a request handed out here.
    pub fn note_call(&mut self) -> bool {
        let tick = !std::mem::take(&mut self.handed_out);
        if tick {
            self.ticks = self.ticks.saturating_add(1);
        }
        tick
    }

    /// Ticks since the last [`Sequence::restart`].
    pub fn ticks(&self) -> u32 {
        self.ticks
    }

    /// The next request, alone, or nothing when none is queued.
    pub fn hand_out(&mut self) -> Vec<Request> {
        let next = self.queue.pop_front();
        self.handed_out = next.is_some();
        next.into_iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

/// Where a multi-frame value's numbering starts, per command and model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Start {
    /// From 0 or from 1, as the index of the first frame seen says (1 means 1-based): what the official
    /// app accepts from a DX5 II, an E50 II or a DX9 Discrete.
    #[default]
    Either,
    /// From 0 only (the official app's D900 reader).
    Zero,
    /// From 1 only.
    One,
}

/// Collects the 32-bit words of a multi-frame value of one command (the settings block of a DX5 II).
/// Frames must come in order: a frame out of order, or another first frame, starts over. With an expected
/// count, frames with another `total` are dropped.
#[derive(Debug, Default, Clone)]
pub struct Words {
    start: Start,
    expected: Option<u8>,
    total: u8,
    base: u8,
    words: Vec<u32>,
}

impl Words {
    /// A collector for values numbered from `start`, of `expected` frames when the official app checks
    /// the count (`None` takes any).
    pub const fn new(start: Start, expected: Option<u8>) -> Words {
        Words { start, expected, total: 0, base: 0, words: Vec::new() }
    }

    /// Takes one frame (of the command this collector is for). Returns the words once all `total`
    /// frames have arrived.
    pub fn push(&mut self, frame: &Frame) -> Option<Vec<u32>> {
        if frame.total == 0 || self.expected.is_some_and(|n| n != frame.total) {
            return None;
        }
        let first = match self.start {
            Start::Either => frame.cur <= 1 && (self.words.is_empty() || frame.cur == self.base),
            Start::Zero => frame.cur == 0,
            Start::One => frame.cur == 1,
        };
        if first {
            self.total = frame.total;
            self.base = frame.cur;
            self.words.clear();
        } else if self.words.is_empty() || frame.total != self.total {
            return None;
        }
        if usize::from(frame.cur) != usize::from(self.base) + self.words.len() {
            self.words.clear();
            return None;
        }
        self.words.push(frame.data);
        if self.words.len() == usize::from(self.total) {
            return Some(std::mem::take(&mut self.words));
        }
        None
    }

    pub fn reset(&mut self) {
        self.words.clear();
    }
}

/// Bytes of a 32-bit word, least significant first: how TOPPING packs text and the PEQ config header
/// into words.
pub fn word_bytes_le(word: u32) -> [u8; 4] {
    word.to_le_bytes()
}

/// Text packed into words as TOPPING devices send it (device name, serial, config names): bytes least
/// significant first in each word, up to the first zero byte, as UTF-8. `"EQ1"` is the word `0x00315145`.
pub fn text_from_words(words: &[u32]) -> String {
    let bytes: Vec<u8> = words.iter().flat_map(|&w| word_bytes_le(w)).take_while(|&b| b != 0).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A firmware version reported as `0x0XYZ` (decimal digits in nibbles, as the official app reads the
/// DX5 II's `SOFTWARE_VERSION`): `X.YZ`. `None` for `0`, `FFFFFFFF`, non-decimal nibbles or `0.00`.
pub fn nibble_version(data: u32) -> Option<(u8, u8)> {
    if data == 0 || data == u32::MAX {
        return None;
    }
    let digits = [(data >> 8) & 0xF, (data >> 4) & 0xF, data & 0xF];
    if digits.iter().any(|&d| d > 9) || digits == [0, 0, 0] {
        return None;
    }
    Some((digits[0] as u8, (digits[1] * 10 + digits[2]) as u8))
}

/// A product string as the official app's model profiles compare it: compatibility forms folded
/// (fullwidth forms to ASCII, Roman numerals to letters, so `Ⅱ` becomes `II`), upper case, and white space,
/// `-` and `_` dropped. `"TOPPING DX5Ⅱ"` becomes `"TOPPINGDX5II"`.
pub fn product_key(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        let c = match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            _ => c,
        };
        let roman = match c {
            '\u{2160}' | '\u{2170}' => "I",
            '\u{2161}' | '\u{2171}' => "II",
            '\u{2162}' | '\u{2172}' => "III",
            '\u{2163}' | '\u{2173}' => "IV",
            '\u{2164}' | '\u{2174}' => "V",
            '\u{2165}' | '\u{2175}' => "VI",
            '\u{2166}' | '\u{2176}' => "VII",
            '\u{2167}' | '\u{2177}' => "VIII",
            '\u{2168}' | '\u{2178}' => "IX",
            '\u{2169}' | '\u{2179}' => "X",
            _ => "",
        };
        if !roman.is_empty() {
            out.push_str(roman);
        } else if !(c.is_whitespace() || c == '-' || c == '_') {
            out.extend(c.to_uppercase());
        }
    }
    out
}

/// [`product_key`] with everything but `A`–`Z` and `0`–`9` dropped, as the official app's model codes
/// compare names (its DX1 II rule, for one).
pub fn alnum_key(name: &str) -> String {
    product_key(name).chars().filter(char::is_ascii_alphanumeric).collect()
}

/// Whether a [`product_key`] matches a TOPPING model's `product_names` pattern: the key contains the
/// pattern, or, for a pattern ending in `$`, ends with it (the official app's "equals or ends with").
pub fn key_matches(key: &str, pattern: &str) -> bool {
    match pattern.strip_suffix('$') {
        Some(suffix) => !suffix.is_empty() && key.ends_with(suffix),
        None => !pattern.is_empty() && key.contains(pattern),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes as the docs and logs write them.
    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// Expected bytes from the official frame builder (function `Q`, module 59170), run on these inputs.
    #[test]
    fn frames_match_the_official_builder() {
        assert_eq!(
            Frame::write(0x1101, 2).bytes(false).to_vec(),
            hex("00 22 33 20 01 01 11 01 00 00 00 02 00 00 66 77")
        );
        assert_eq!(
            Frame { cur: 0, ..Frame::write(0x7101, 1) }.bytes(true).to_vec(),
            hex("00 22 33 20 01 00 71 01 00 00 00 01 1C A4 66 77")
        );
        assert_eq!(
            Frame { cur: 0, ..Frame::write(0x7101, 0) }.bytes(true).to_vec(),
            hex("00 22 33 20 01 00 71 01 00 00 00 00 DC 65 66 77")
        );
        assert_eq!(Frame::read(0x1202).bytes(true).to_vec(), hex("00 22 33 10 01 01 12 02 00 00 00 00 8E 6C 66 77"));
        // A negative band gain (−3.5 dB as tenths) goes out as its two's complement.
        assert_eq!(
            Frame::write(0x9103, (-35i32) as u32).bytes(false).to_vec(),
            hex("00 22 33 20 01 01 91 03 FF FF FF DD 00 00 66 77")
        );
    }

    #[test]
    fn the_shifted_layout_drops_the_leading_zero_and_pads_the_end() {
        let frame = Frame::write(0x7134, 1);
        assert_eq!(
            frame.report(Layout::Shifted, false).to_vec(),
            hex("22 33 20 01 01 71 34 00 00 00 01 00 00 66 77 00")
        );
        assert_eq!(frame.report(Layout::Full, false).to_vec(), hex("00 22 33 20 01 01 71 34 00 00 00 01 00 00 66 77"));
        let packet = frame.packet(Layout::Shifted);
        assert_eq!((packet.report_id(), packet.data().len()), (0, 16));
    }

    #[test]
    fn crc16_is_modbus() {
        // The standard check value of CRC-16/MODBUS.
        assert_eq!(crc16(b"123456789"), 0x4B37);
    }

    /// A real DX1 II puts the CRC on every frame it sends, whatever the protocol type (the user's DX1 II,
    /// firmware 16.19.23.19, Protocol log of 2026-12-07: the echo of the connect frame, a read answer of type
    /// 0x10, one of type 0x21).
    #[test]
    fn device_frames_carry_the_crc() {
        for (frame, log) in [
            (Frame::write(0x1101, 1), "22 33 20 01 01 11 01 00 00 00 01 7C BD 66 77 00"),
            (
                Frame { protocol_type: READ_NACK, ..Frame::write(0x8107, 0xC0) },
                "22 33 10 01 01 81 07 00 00 00 C0 BD BD 66 77 00",
            ),
            (
                Frame { protocol_type: WRITE_ACK, ..Frame::write(0x8105, 0x2319_1619) },
                "22 33 21 01 01 81 05 23 19 16 19 55 88 66 77 00",
            ),
        ] {
            assert_eq!(frame.report(Layout::Shifted, true).to_vec(), hex(log));
            assert_eq!(parse(&hex(log)), Some(frame));
        }
    }

    #[test]
    fn parses_both_input_layouts() {
        let frame = Frame { protocol_type: READ_ACK, total: 52, cur: 3, cmd: 0x710C, data: 0x0102_0304 };
        assert_eq!(parse(&frame.report(Layout::Shifted, false)), Some(frame));
        assert_eq!(parse(&frame.report(Layout::Shifted, false)[..15]), Some(frame));
        assert_eq!(parse(&frame.report(Layout::Full, true)), Some(frame));
        let mut numbered = frame.report(Layout::Full, false);
        numbered[0] = 0x01;
        assert_eq!(parse(&numbered), Some(frame));
        let mut bad = frame.report(Layout::Shifted, false);
        bad[13] = 0;
        assert_eq!(parse(&bad), None);
        assert_eq!(parse(&[0x22, 0x33, 0x10]), None);
    }

    #[test]
    fn replies_match_by_command() {
        let reply = Frame { protocol_type: READ_ACK, total: 1, cur: 0, cmd: 0x1202, data: 0x239 };
        let m = reply_to(0x1202);
        assert!(m.matches(0, &reply.report(Layout::Shifted, false)));
        assert!(!m.matches(0, &Frame { cmd: 0x1201, ..reply }.report(Layout::Shifted, false)));
        assert!(!m.matches(1, &reply.report(Layout::Shifted, false)));
    }

    #[test]
    fn a_sequence_hands_out_one_request_at_a_time_and_counts_other_calls_as_ticks() {
        let request = |cmd| send(Frame::read(cmd), Layout::Shifted, 0);
        let mut s = Sequence::default();
        s.restart([request(0x1201), request(0x1202)]);
        // The runner's calls after the first request (sent from init_requests) and after each handed-out one.
        assert!(!s.note_call());
        assert_eq!(s.hand_out(), [request(0x1201)]);
        assert!(!s.note_call());
        assert_eq!(s.hand_out(), [request(0x1202)]);
        assert!(!s.note_call());
        assert_eq!(s.hand_out(), []);
        assert!(s.is_empty());
        // Calls after requests sent from elsewhere (heartbeats) are ticks.
        assert!(s.note_call());
        s.extend([request(0x810A)]);
        assert_eq!(s.hand_out(), [request(0x810A)]);
        assert!(!s.note_call());
        assert_eq!(s.hand_out(), []);
        assert!(s.note_call());
        assert_eq!(s.ticks(), 2);
        s.restart([]);
        assert_eq!(s.ticks(), 0);
    }

    #[test]
    fn words_collect_zero_or_one_based_frames() {
        let frame = |total, cur, data| Frame { protocol_type: READ_ACK, total, cur, cmd: 0x710C, data };
        let mut w = Words::default();
        assert_eq!(w.push(&frame(3, 2, 9)), None);
        assert_eq!(w.push(&frame(3, 0, 10)), None);
        assert_eq!(w.push(&frame(3, 1, 11)), None);
        assert_eq!(w.push(&frame(3, 2, 12)), Some(vec![10, 11, 12]));
        // 1-based numbering, as the first frame's index says.
        assert_eq!(w.push(&frame(3, 1, 20)), None);
        assert_eq!(w.push(&frame(3, 2, 21)), None);
        assert_eq!(w.push(&frame(3, 3, 22)), Some(vec![20, 21, 22]));
        // A new first frame starts over.
        assert_eq!(w.push(&frame(3, 0, 1)), None);
        assert_eq!(w.push(&frame(3, 0, 2)), None);
        assert_eq!(w.push(&frame(3, 1, 3)), None);
        assert_eq!(w.push(&frame(3, 2, 4)), Some(vec![2, 3, 4]));
        assert_eq!(w.push(&frame(0, 0, 4)), None);
        // A gap starts over.
        assert_eq!(w.push(&frame(3, 0, 1)), None);
        assert_eq!(w.push(&frame(3, 2, 3)), None);
        assert_eq!(w.push(&frame(3, 1, 2)), None);
    }

    #[test]
    fn words_can_insist_on_a_start_and_a_count() {
        let frame = |total, cur, data| Frame { protocol_type: READ_ACK, total, cur, cmd: 0x710C, data };
        let mut w = Words::new(Start::Zero, Some(2));
        assert_eq!(w.push(&frame(2, 1, 1)), None);
        assert_eq!(w.push(&frame(3, 0, 1)), None);
        assert_eq!(w.push(&frame(2, 0, 1)), None);
        assert_eq!(w.push(&frame(2, 1, 2)), Some(vec![1, 2]));
        let mut w = Words::new(Start::One, None);
        assert_eq!(w.push(&frame(2, 0, 1)), None);
        assert_eq!(w.push(&frame(2, 1, 1)), None);
        assert_eq!(w.push(&frame(2, 2, 2)), Some(vec![1, 2]));
    }

    #[test]
    fn text_is_little_endian_in_each_word() {
        assert_eq!(text_from_words(&[0x0031_5145]), "EQ1");
        assert_eq!(text_from_words(&[0x6376_6564, 0x6966_6E6F, 0x0000_3167]), "devconfig1");
        assert_eq!(Frame::write(0x7101, 1).at(1, 0).cur, 0);
    }

    #[test]
    fn versions_are_decimal_nibbles() {
        assert_eq!(nibble_version(0x0239), Some((2, 39)));
        assert_eq!(nibble_version(0x0240), Some((2, 40)));
        assert_eq!(nibble_version(0x1_0237), Some((2, 37)));
        assert_eq!(nibble_version(0x023A), None);
        assert_eq!(nibble_version(0), None);
        assert_eq!(nibble_version(u32::MAX), None);
        assert_eq!(nibble_version(0x1000), None);
    }

    #[test]
    fn product_keys_fold_like_the_official_app() {
        assert_eq!(product_key("TOPPING DX5Ⅱ"), "TOPPINGDX5II");
        assert_eq!(product_key("dx5 ii"), "DX5II");
        assert_eq!(product_key("ＤＸ５ Ⅱ"), "DX5II");
        assert_eq!(product_key("E50 ⅱ"), "E50II");
        assert_eq!(product_key("DX9-Discrete"), "DX9DISCRETE");
        assert_eq!(product_key("DX5 II (UAC2)"), "DX5II(UAC2)");
        assert_eq!(product_key("E50\u{3000}II"), "E50II");
        assert_eq!(alnum_key("DX5 II (UAC2)"), "DX5IIUAC2");
        assert!(key_matches("TOPPINGDX52", "DX52"));
        assert!(key_matches("TOPPINGE50II", "E50II$"));
        assert!(!key_matches("E50IIPRO", "E50II$"));
        assert!(key_matches("E50IIPRO", "E50II"));
        assert!(!key_matches("D900", ""));
        assert!(!key_matches("D900", "$"));
    }
}
