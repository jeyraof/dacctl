//! Test helpers for TOPPING models: frames spelled as hex, device frames, a runner that sends requests the
//! way platform runners do, feeding the device's answers back ([`run`]), and a clocked one for devices whose
//! timing matters ([`Wire`]).
//!
//! Expected write frames in model tests are the official app's bytes. Device replies are built here in the
//! layout the official app parses first (`22 33` at the start). [`device_frame`] guesses the protocol type of
//! replies ([`REPLY_TYPE`]); [`real_frame`] builds them as a real DX1 II sent them (2026-12-07: a CRC on every
//! frame, and a protocol type that varies by command), and [`log_reports`] reads them from a Protocol log.

use std::collections::VecDeque;

use super::hid::{self, Frame, Layout};
use crate::driver::{Driver, Update};
use crate::transport::{ReplyMatch, Request};

/// Protocol type of simulated replies (assumed: read acknowledgement). A real DX1 II answers with 0x10, 0x20 or
/// 0x21 depending on the command (docs/protocols/topping/dx1-ii.md); models seen on a real device use
/// [`real_frame`].
pub const REPLY_TYPE: u8 = hid::READ_ACK;

/// Bytes written as hex pairs separated by spaces, as in the docs and logs.
pub fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

/// Bytes as hex pairs separated by spaces, as in the docs and logs.
pub fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

/// A device frame in the shifted layout.
pub fn device_frame(cmd: u16, total: u8, cur: u8, data: u32) -> Vec<u8> {
    Frame { protocol_type: REPLY_TYPE, total, cur, cmd, data }.report(Layout::Shifted, false).to_vec()
}

/// A device frame as a real DX1 II sends one: the shifted layout with the CRC filled in, and the protocol type
/// the device chose (2026-12-07).
pub fn real_frame(protocol_type: u8, total: u8, cur: u8, cmd: u16, data: u32) -> Vec<u8> {
    Frame { protocol_type, total, cur, cmd, data }.report(Layout::Shifted, true).to_vec()
}

/// The kind (`TX`, `RX`) and bytes of a Protocol log line written as `<time>  <kind>  <hex pairs>`
/// (`22:19:39.741  RX    22 33 20 …`). `None` for other lines, and for `TX`/`RX` lines that are not bytes (a
/// count of collapsed reports).
pub fn log_line(line: &str) -> Option<(&str, Vec<u8>)> {
    let mut words = line.split_whitespace();
    let (_time, kind) = (words.next()?, words.next()?);
    if kind != "RX" && kind != "TX" {
        return None;
    }
    let bytes: Option<Vec<u8>> =
        words.map(|w| if w.len() == 2 { u8::from_str_radix(w, 16).ok() } else { None }).collect();
    Some((kind, bytes.filter(|b| !b.is_empty())?))
}

/// The input reports of a Protocol log excerpt, in order: the bytes of every `RX` line.
pub fn log_reports(log: &str) -> Vec<Vec<u8>> {
    log.lines().filter_map(log_line).filter(|(kind, _)| *kind == "RX").map(|(_, bytes)| bytes).collect()
}

/// What [`replay`] learned.
#[derive(Debug)]
pub struct Replay {
    pub updates: Vec<Update>,
    /// Requests the driver still had to send where the log ends.
    pub pending: Vec<Request>,
}

/// Replays the Protocol log of a session against a fresh driver, in the logged order: every `RX` line goes to
/// [`Driver::handle_input`], and every `TX` line must be what the driver would send there, as the runner sends
/// it: the init requests and, after each request, what [`Driver::take_requests`] returns first; or one of the
/// keepalive requests, which the runner sends at its own interval. Panics at the first `TX` line that differs.
pub fn replay(d: &mut dyn Driver, log: &str) -> Replay {
    let mut queue: VecDeque<Request> = d.init_requests().into();
    let mut updates = Vec::new();
    for (kind, bytes) in log.lines().filter_map(log_line) {
        if kind == "RX" {
            updates.extend(d.handle_input(0, &bytes));
            continue;
        }
        if queue.front().is_some_and(|r| r.packet.data() == bytes) {
            queue.pop_front();
        } else {
            let keepalive = d.keepalive().map(|k| k.requests).unwrap_or_default();
            assert!(
                keepalive.iter().any(|r| r.packet.data() == bytes),
                "the log sends {bytes:02X?}, the driver {:02X?}",
                queue.front().map(|r| r.packet.data())
            );
        }
        for next in d.take_requests().into_iter().rev() {
            queue.push_front(next);
        }
    }
    Replay { updates, pending: queue.into() }
}

/// A multi-frame value as a device sends it, numbered from `base` (0 or 1).
pub fn device_words(cmd: u16, words: &[u32], base: u8) -> Vec<Vec<u8>> {
    let total = words.len() as u8;
    words.iter().enumerate().map(|(i, &w)| device_frame(cmd, total, i as u8 + base, w)).collect()
}

/// The fields of a frame the driver sent.
pub fn sent(request: &Request) -> Frame {
    hid::parse(request.packet.data()).expect("a TOPPING frame")
}

/// What [`run`] sent and learned.
#[derive(Debug)]
pub struct Exchange {
    pub sent: Vec<Request>,
    pub updates: Vec<Update>,
}

impl Exchange {
    /// Command and value of every frame sent, in order.
    pub fn frames(&self) -> Vec<(u16, u32)> {
        self.sent.iter().map(sent).map(|f| (f.cmd, f.data)).collect()
    }

    /// Commands of every frame sent, in order.
    pub fn commands(&self) -> Vec<u16> {
        self.frames().into_iter().map(|(cmd, _)| cmd).collect()
    }
}

/// Sends `requests` the way a platform runner does: one at a time, each answered by `answer` with the
/// reports the device sends back (one of them must be the reply when one is expected, such as the last
/// frame of a multi-frame value; nothing is resent), followed by whatever [`Driver::take_requests`] returns.
pub fn run(d: &mut dyn Driver, requests: Vec<Request>, mut answer: impl FnMut(&[u8]) -> Vec<Vec<u8>>) -> Exchange {
    let mut sent = Vec::new();
    let mut updates = Vec::new();
    let mut queue: VecDeque<Request> = requests.into();
    while let Some(request) = queue.pop_front() {
        let replies = answer(request.packet.data());
        if request.reply.is_some() && !request.reply_optional() {
            assert!(replies.iter().any(|r| request.is_reply(0, r)), "no reply to {:02X?}", request.packet.data());
        }
        for reply in replies {
            updates.extend(d.handle_input(0, &reply));
        }
        sent.push(request);
        for next in d.take_requests().into_iter().rev() {
            queue.push_front(next);
        }
    }
    Exchange { sent, updates }
}

/// Runs the init requests (see [`run`]).
pub fn run_init(d: &mut dyn Driver, answer: impl FnMut(&[u8]) -> Vec<Vec<u8>>) -> Exchange {
    let first = d.init_requests();
    run(d, first, answer)
}

/// How often a device sends an input report: a real DX1 II sent one every 16 ms, one per interrupt poll
/// (2026-12-07).
pub const POLL_MS: u32 = 16;
/// How long sending one output report takes: about 16 ms on a real DX1 II (2026-12-07).
pub const SEND_MS: u32 = 16;

/// A simulated device for [`Wire`].
pub trait Device {
    /// The reports the device queues in answer to one output report. They go out one per [`POLL_MS`] after
    /// whatever is queued already: a real DX1 II answered in order, after what it was sending.
    fn receive(&mut self, report: &[u8]) -> Vec<Vec<u8>>;

    /// What the device sends at a poll with nothing queued: nothing, or filler such as a real DX1 II's
    /// all-zero report.
    fn idle(&mut self) -> Option<Vec<u8>> {
        None
    }
}

/// Runs a driver against a [`Device`] on a simulated clock, the way the web runner does
/// (apps/web/src/session.ts): requests go out one at a time, each taking [`SEND_MS`]; a request that expects a
/// reply waits for it up to its timeout and is resent `retries` times; then its `settle_ms`, then what
/// [`Driver::take_requests`] returns. [`Wire::heartbeat`] sends the keepalive at its interval. The device sends
/// at most one report per [`POLL_MS`] throughout, and every report goes to the driver.
pub struct Wire<D: Device> {
    pub driver: Box<dyn Driver>,
    pub device: D,
    /// Reports the device has queued and not sent yet.
    outbox: VecDeque<Vec<u8>>,
    /// Milliseconds since the start.
    pub now: u32,
    next_poll: u32,
    /// Every request sent, with the time it went out.
    pub sent: Vec<(u32, Request)>,
    pub updates: Vec<Update>,
    /// Requests that expected a reply and got none, even after their retries (the web runner's "unanswered").
    pub unanswered: u32,
}

impl<D: Device> Wire<D> {
    pub fn new(driver: Box<dyn Driver>, device: D) -> Wire<D> {
        Wire {
            driver,
            device,
            outbox: VecDeque::new(),
            now: 0,
            next_poll: 0,
            sent: Vec::new(),
            updates: Vec::new(),
            unanswered: 0,
        }
    }

    /// Reports the device has queued before anything is sent, such as what it was still sending for an earlier
    /// session (a real DX1 II goes on with those first).
    pub fn preload(&mut self, reports: impl IntoIterator<Item = Vec<u8>>) {
        self.outbox.extend(reports);
    }

    /// Lets `ms` pass, delivering what the device sends meanwhile.
    pub fn wait(&mut self, ms: u32) {
        self.wait_for(ms, None);
    }

    /// Lets up to `ms` pass, delivering what the device sends meanwhile; stops early, returning true, once a
    /// report `reply` accepts has been delivered.
    fn wait_for(&mut self, ms: u32, reply: Option<&ReplyMatch>) -> bool {
        let end = self.now + ms;
        while self.next_poll <= end {
            self.now = self.now.max(self.next_poll);
            self.next_poll += POLL_MS;
            let Some(report) = self.outbox.pop_front().or_else(|| self.device.idle()) else { continue };
            self.updates.extend(self.driver.handle_input(0, &report));
            if reply.is_some_and(|m| m.matches(0, &report)) {
                return true;
            }
        }
        self.now = end;
        false
    }

    /// Sends one request as the web runner does. Returns false when it expected a reply and none came.
    fn send(&mut self, request: Request) -> bool {
        for _ in 0..=request.retries {
            self.outbox.extend(self.device.receive(request.packet.data()));
            self.sent.push((self.now, request.clone()));
            let answered = match &request.reply {
                // The runner starts waiting before the send.
                Some(reply) => self.wait_for(request.timeout_ms.max(SEND_MS), Some(reply)),
                None => {
                    self.wait(SEND_MS);
                    true
                }
            };
            if answered {
                self.wait(request.settle_ms);
                return true;
            }
        }
        // A reply the device may leave out: the runner goes on.
        request.reply_optional()
    }

    /// Sends `requests` in order, each followed by what [`Driver::take_requests`] returns. Returns how many
    /// expected a reply and got none.
    pub fn run(&mut self, requests: Vec<Request>) -> u32 {
        let mut unanswered = 0;
        let mut queue: VecDeque<Request> = requests.into();
        while let Some(request) = queue.pop_front() {
            if !self.send(request) {
                unanswered += 1;
            }
            for next in self.driver.take_requests().into_iter().rev() {
                queue.push_front(next);
            }
        }
        self.unanswered += unanswered;
        unanswered
    }

    /// Runs the init requests. Returns how many got no reply, as the web runner's `init` does.
    pub fn init(&mut self) -> u32 {
        let requests = self.driver.init_requests();
        self.run(requests)
    }

    /// One keepalive interval, then the keepalive requests (nothing when the driver keeps none).
    pub fn heartbeat(&mut self) {
        let Some(keepalive) = self.driver.keepalive() else { return };
        self.wait(keepalive.interval_ms);
        self.run(keepalive.requests);
    }

    pub fn heartbeats(&mut self, n: u32) {
        for _ in 0..n {
            self.heartbeat();
        }
    }

    /// Whether the device has nothing queued.
    pub fn quiet(&self) -> bool {
        self.outbox.is_empty()
    }

    /// The fields of every frame sent, in order.
    pub fn frames(&self) -> Vec<Frame> {
        self.sent.iter().map(|(_, r)| sent(r)).collect()
    }
}
