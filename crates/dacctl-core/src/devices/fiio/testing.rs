//! Test helpers for FiiO models: frames spelled as hex, a runner that sends requests the way platform
//! runners do, and a simulated device for flow tests.
//!
//! Expected write frames in model tests are the official app's bytes; replies are a real device's bytes
//! where a log or capture has them (with a source comment). [`SimDevice`] only checks the flow: its state
//! is invented.

use std::collections::VecDeque;

use super::hid::{RawBand, crc8};
use crate::driver::{Driver, Update};
use crate::transport::Request;

pub const SET: [u8; 2] = [0xAA, 0x0A];
pub const GET: [u8; 2] = [0xBB, 0x0B];

/// Bytes written as hex pairs separated by spaces, as in the docs and logs.
pub fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

/// A frame as the official app builds it (sequence and CRC-8 filled in), unpadded.
pub fn frame(head: [u8; 2], seq: u16, cmd: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = head.to_vec();
    out.extend(seq.to_be_bytes());
    out.extend([cmd, payload.len() as u8]);
    out.extend_from_slice(payload);
    out.push(crc8(&out));
    out.push(0xEE);
    out
}

/// A frame as a BTR25 or KA17 sends it: sequence `00 00` and CRC `00`, unpadded.
pub fn device_frame(head: [u8; 2], cmd: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = head.to_vec();
    out.extend([0, 0, cmd, payload.len() as u8]);
    out.extend_from_slice(payload);
    out.extend([0x00, 0xEE]);
    out
}

/// What [`run`] sent and learned.
#[derive(Debug)]
pub struct Exchange {
    pub sent: Vec<Request>,
    pub updates: Vec<Update>,
}

impl Exchange {
    /// The data of every request sent, in order.
    pub fn frames(&self) -> Vec<Vec<u8>> {
        self.sent.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    /// The command byte of every frame sent, with `true` for writes.
    pub fn commands(&self) -> Vec<(bool, u8)> {
        self.sent.iter().map(|r| (r.packet.data()[0] == SET[0], r.packet.data()[4])).collect()
    }
}

/// Sends `requests` the way a platform runner does: one at a time, each answered by `answer` (`None` is
/// no reply; nothing is resent), followed by whatever [`Driver::take_requests`] returns.
pub fn run(d: &mut dyn Driver, requests: Vec<Request>, mut answer: impl FnMut(&[u8]) -> Option<Vec<u8>>) -> Exchange {
    let mut sent = Vec::new();
    let mut updates = Vec::new();
    let mut queue: VecDeque<Request> = requests.into();
    while let Some(request) = queue.pop_front() {
        if let Some(r) = answer(request.packet.data()) {
            let report_id = request.packet.report_id();
            assert!(request.reply.is_none() || request.is_reply(report_id, &r), "reply not taken: {r:02X?}");
            updates.extend(d.handle_input(report_id, &r));
        }
        sent.push(request);
        for next in d.take_requests().into_iter().rev() {
            queue.push_front(next);
        }
    }
    Exchange { sent, updates }
}

/// Runs the init reads (see [`run`]).
pub fn run_init(d: &mut dyn Driver, answer: impl FnMut(&[u8]) -> Option<Vec<u8>>) -> Exchange {
    let first = d.init_requests();
    run(d, first, answer)
}

/// The official app's flat bands, at its reset frequencies.
pub const FLAT_FREQS: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// A simulated FiiO device for flow tests. It answers reads from its state in the BTR25/KA17 style and
/// applies writes. Its state is invented.
#[derive(Debug)]
pub struct SimDevice {
    pub eq_on: bool,
    /// Leaves every read but the EQ switch unanswered while the EQ is off.
    pub reads_need_on: bool,
    pub preset: u8,
    /// Tenths of a dB.
    pub global_gain: i16,
    pub bands: Vec<RawBand>,
    /// The band count it reports, normally `bands.len()`.
    pub band_count: u8,
    /// Echoes writes as `AA 0A` frames, as a BTR25 does.
    pub echo_writes: bool,
    /// Every write received, unpadded.
    pub writes: Vec<Vec<u8>>,
}

impl SimDevice {
    /// EQ on, preset 0, and `bands` flat peaking bands at [`FLAT_FREQS`] with Q 1.00.
    pub fn new(bands: usize) -> SimDevice {
        let bands: Vec<_> =
            FLAT_FREQS[..bands].iter().map(|&freq_hz| RawBand { gain: 0, freq_hz, q: 100, filter_type: 0 }).collect();
        SimDevice {
            eq_on: true,
            reads_need_on: false,
            preset: 0,
            global_gain: 0,
            band_count: bands.len() as u8,
            bands,
            echo_writes: false,
            writes: Vec::new(),
        }
    }

    /// The device's answer to a frame (padded or not), if any.
    pub fn answer(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let (cmd, len) = (frame[4], usize::from(frame[5]));
        let payload = &frame[6..6 + len];
        if frame[..2] == SET {
            self.writes.push(frame[..8 + len].to_vec());
            match (cmd, payload) {
                (0x1A, [on]) => self.eq_on = *on != 0,
                (0x16, [preset]) => self.preset = *preset,
                (0x17, [hi, lo]) => self.global_gain = i16::from_be_bytes([*hi, *lo]),
                (0x15, [band, g_hi, g_lo, f_hi, f_lo, q_hi, q_lo, filter_type]) => {
                    if let Some(slot) = self.bands.get_mut(usize::from(*band)) {
                        *slot = RawBand {
                            gain: i16::from_be_bytes([*g_hi, *g_lo]),
                            freq_hz: u16::from_be_bytes([*f_hi, *f_lo]),
                            q: u16::from_be_bytes([*q_hi, *q_lo]),
                            filter_type: *filter_type,
                        };
                    }
                }
                _ => {}
            }
            return self.echo_writes.then(|| device_frame(SET, cmd, payload));
        }
        if frame[..2] != GET || (self.reads_need_on && !self.eq_on && cmd != 0x1A) {
            return None;
        }
        let reply = match cmd {
            0x1A => vec![u8::from(self.eq_on)],
            0x18 => vec![self.band_count],
            0x16 => vec![self.preset],
            0x17 => self.global_gain.to_be_bytes().to_vec(),
            0x15 => {
                let band = self.bands.get(usize::from(payload[0]))?;
                let mut out = vec![payload[0]];
                out.extend(band.gain.to_be_bytes());
                out.extend(band.freq_hz.to_be_bytes());
                out.extend(band.q.to_be_bytes());
                out.push(band.filter_type);
                out
            }
            _ => return None,
        };
        Some(device_frame(GET, cmd, &reply))
    }
}
