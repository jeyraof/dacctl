//! Test helpers for TOPPING models: frames spelled as hex, device frames, and a runner that sends requests
//! the way platform runners do, feeding the device's answers back.
//!
//! Expected write frames in model tests are the official app's bytes. Device replies are built here in the
//! layout the official app parses first (`22 33` at the start); until a real device has been seen, the
//! protocol type of replies ([`REPLY_TYPE`]) is a guess.

use std::collections::VecDeque;

use super::hid::{self, Frame, Layout};
use crate::driver::{Driver, Update};
use crate::transport::Request;

/// Protocol type of simulated replies (assumed: read acknowledgement).
pub const REPLY_TYPE: u8 = hid::READ_ACK;

/// Bytes written as hex pairs separated by spaces, as in the docs and logs.
pub fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

/// A device frame in the shifted layout.
pub fn device_frame(cmd: u16, total: u8, cur: u8, data: u32) -> Vec<u8> {
    Frame { protocol_type: REPLY_TYPE, total, cur, cmd, data }.report(Layout::Shifted, false).to_vec()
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
/// reports the device sends back (the first must be the reply when one is expected; nothing is resent),
/// followed by whatever [`Driver::take_requests`] returns.
pub fn run(d: &mut dyn Driver, requests: Vec<Request>, mut answer: impl FnMut(&[u8]) -> Vec<Vec<u8>>) -> Exchange {
    let mut sent = Vec::new();
    let mut updates = Vec::new();
    let mut queue: VecDeque<Request> = requests.into();
    while let Some(request) = queue.pop_front() {
        let replies = answer(request.packet.data());
        if request.reply.is_some() {
            assert!(
                replies.first().is_some_and(|r| request.is_reply(0, r)),
                "no reply to {:02X?}",
                request.packet.data()
            );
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
