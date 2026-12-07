//! Test helpers for the SHANLING AA 55 models after the UA6 (`ua7.rs`, `ua1_ii.rs`): frames spelled as
//! hex and a runner that reads the pages the way platform runners do.
//!
//! Expected write frames in model tests are the official app's bytes. No real device has been seen, so
//! replies are built from the official app's parser, shifted by one byte because WebHID delivers the
//! report id apart (the app's byte 3, the reply type, is byte 2 here); bytes 0–1 (`AA 55` here) and the
//! report id are assumptions that the app ignores.

use crate::driver::{Driver, Error};
use crate::transport::{Packet, Request};

/// Hex bytes, as the docs write them.
pub fn bytes(hex: &str) -> Vec<u8> {
    hex.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

/// A 40-byte frame from its first six bytes and its checksum, the bytes between being zero.
pub fn frame40(head: &str, checksum: u8) -> Vec<u8> {
    let mut out = bytes(head);
    out.resize(39, 0);
    out.push(checksum);
    out
}

/// The report id and data of an output report request.
pub fn sent(request: &Request) -> (u8, Vec<u8>) {
    match &request.packet {
        Packet::HidOutput { report_id, data } => (*report_id, data.clone()),
        other => panic!("unexpected packet {other:?}"),
    }
}

/// The one fire-and-forget frame of a write, on report `0x01`.
pub fn only(requests: Result<Vec<Request>, Error>) -> Vec<u8> {
    let requests = requests.expect("set should succeed");
    assert_eq!(requests.len(), 1);
    assert!(requests[0].reply.is_none(), "writes are fire-and-forget, as in the official app");
    let (report_id, data) = sent(&requests[0]);
    assert_eq!(report_id, 0x01);
    data
}

/// Reads every page the way a runner does, answering the reads in order with `replies`, and returns the
/// frames sent.
pub fn read_all(d: &mut dyn Driver, replies: &[&str]) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    let mut queue = d.init_requests();
    let mut replies = replies.iter();
    while let Some(request) = queue.pop() {
        frames.push(sent(&request).1);
        if let Some(reply) = replies.next() {
            let reply = bytes(reply);
            assert!(request.is_reply(0x01, &reply), "{reply:02X?}");
            d.handle_input(0x01, &reply);
        }
        queue.extend(d.take_requests());
    }
    frames
}
