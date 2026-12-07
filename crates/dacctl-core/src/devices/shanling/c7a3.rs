//! SHANLING "C7 A3" HID protocol: H7, H5, H2 (one screen of the official app), H0 and EH3.
//!
//! Spec: `docs/protocols/shanling/c7a3.md`, model docs `h7.md`, `h5.md`, `h2.md`, `h0.md`, `eh3.md`.
//!
//! Every frame is an unnumbered 8-byte output report `C7 A3 item value 00 00 00 00`; the channel balance
//! carries two values, `C7 A3 04 left right 00 00 00`. Three frames with value 0 read instead of writing:
//! item `05` (firmware version) and the two parameter replies `F0` and `F1`. The device answers with
//! 8-byte input reports whose byte 0 is `C7`: byte 1 `F0` or `F1` for the parameter replies, which carry
//! six values at bytes 2–7 laid out per model in a [`Profile`], and otherwise byte 2 = item and byte 3
//! (and 4) = value, which is also how writes are echoed and, presumably, changes made on the device
//! itself are reported. Item numbers differ between the official app's screens.
//!
//! dacctl sends these three reads and writes of the items each model lists, nothing else: the official
//! app's SyncLink, play mode, SRC, output and input settings and its DAC-volume read (`0F`) are left out
//! (`c7a3.md`). These screens have no firmware update frames.

use crate::driver::{Driver, Error, Update};
use crate::model::{DeviceModel, SettingId};
use crate::transport::{Packet, ReplyMatch, Request};

/// Bytes 0–1 of every output frame.
pub const MAGIC: [u8; 2] = [0xC7, 0xA3];
/// Byte 0 of every input report the official app reads.
const INPUT_MAGIC: u8 = 0xC7;
/// Frame and input report length.
pub const FRAME_LEN: usize = 8;

/// Item that reads the firmware version, and that the version reply carries in byte 2.
pub const VERSION: u8 = 0x05;
/// Items that read the two parameter replies, and that those replies carry in byte 1.
pub const READ_F0: u8 = 0xF0;
pub const READ_F1: u8 = 0xF1;

/// Offsets in an input report: the reply kind, the item of a single-item report and its values.
const KIND: usize = 1;
const ITEM: usize = 2;
const VALUE: usize = 3;
/// Offset of the first of the six values of an `F0` or `F1` reply.
const PARAMETERS: usize = 2;

/// The largest left or right balance value the official app's parser takes (every screen, even the
/// EH3's, whose slider stops at 10).
const BALANCE_MAX: i32 = 12;

/// The official app sends its reads 100 ms apart without waiting for replies; dacctl waits for each
/// reply up to this long, resending once.
const READ_TIMEOUT_MS: u32 = 1000;
const READ_RETRIES: u8 = 1;
const READ_SETTLE_MS: u32 = 100;

/// How many unconfirmed writes of one setting the driver remembers (see [`C7a3Driver::report`]).
const PENDING_MAX: usize = 8;

/// How a setting is carried in a frame and in its single-item report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// One byte, read signed as the official app reads it.
    Byte,
    /// The channel balance: the left value in the first byte, the right value in the second, each `0` or
    /// `1..=12`; at most one is non-zero.
    Balance,
}

/// A setting and its item number (byte 2 of a frame and of a single-item report).
#[derive(Debug, Clone, Copy)]
pub struct Item {
    pub id: SettingId,
    pub number: u8,
    pub codec: Codec,
}

/// The channel balance, item `04` on every screen, whose frame carries the left and right values.
pub const BALANCE: Item = Item { id: SettingId::Balance, number: 0x04, codec: Codec::Balance };

/// What a byte of an `F0` or `F1` reply carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Something dacctl does not use (SyncLink, play mode, battery level…).
    Unused,
    /// A setting, as a single-item report carries it.
    Value(SettingId),
    /// A setting in the low four bits; the high four bits are something else (the H5's battery level).
    LowNibble(SettingId),
    /// The left balance; the right balance is in the next byte, whose slot is [`Slot::Unused`].
    Balance,
}

/// What differs between the screens of the official app.
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    /// Every setting of [`Profile::model`], with its item number.
    pub items: &'static [Item],
    /// The item number whose reports also carry the volume at byte 3 (the app's `DAC_VOLUME`), besides
    /// item `01`.
    pub dac_volume: u8,
    /// Bytes 2–7 of the `F0` reply.
    pub f0: [Slot; 6],
    /// Bytes 2–7 of the `F1` reply.
    pub f1: [Slot; 6],
}

impl Profile {
    fn item(&self, id: SettingId) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    fn item_number(&self, number: u8) -> Option<usize> {
        self.items.iter().position(|i| i.number == number)
    }
}

/// A frame (an unnumbered output report).
pub fn frame(item: u8, values: [u8; 2]) -> Vec<u8> {
    vec![MAGIC[0], MAGIC[1], item, values[0], values[1], 0, 0, 0]
}

/// The balance as the official app's parser reads it: the left value if it is `1..=12`, else the right
/// value if it is, else centre. Left is negative.
fn decode_balance(left: u8, right: u8) -> i32 {
    let (left, right) = (i32::from(left as i8), i32::from(right as i8));
    if (1..=BALANCE_MAX).contains(&left) {
        -left
    } else if (1..=BALANCE_MAX).contains(&right) {
        right
    } else {
        0
    }
}

fn encode(codec: Codec, value: i32) -> [u8; 2] {
    match codec {
        Codec::Byte => [value as u8, 0],
        Codec::Balance => [(-value).max(0) as u8, value.max(0) as u8],
    }
}

/// Driver for the SHANLING C7 A3 family.
#[derive(Debug)]
pub struct C7a3Driver {
    profile: &'static Profile,
    /// Last known value of each item, in [`Profile::items`] order.
    values: Vec<Option<i32>>,
    /// Values written to each item whose report has not come back yet, oldest first.
    pending: Vec<Vec<i32>>,
    firmware: Option<String>,
}

impl C7a3Driver {
    pub fn new(profile: &'static Profile) -> Self {
        let items = profile.items.len();
        C7a3Driver { profile, values: vec![None; items], pending: vec![Vec::new(); items], firmware: None }
    }

    fn read(item: u8, reply: Vec<(usize, u8)>) -> Request {
        Request {
            packet: Packet::HidOutput { report_id: 0, data: frame(item, [0, 0]) },
            reply: Some(ReplyMatch::Bytes { report_id: 0, bytes: reply }),
            timeout_ms: READ_TIMEOUT_MS,
            retries: READ_RETRIES,
            settle_ms: READ_SETTLE_MS,
        }
    }

    /// A value from a parameter reply. A read is newer than any write whose report is still on its way.
    fn read_value(&mut self, index: usize, value: i32) -> Update {
        self.values[index] = Some(value);
        self.pending[index].clear();
        Update::Setting { id: self.profile.items[index].id, value }
    }

    fn parameters(&mut self, slots: [Slot; 6], r: &[u8]) -> Vec<Update> {
        let mut out = Vec::new();
        for (offset, slot) in (PARAMETERS..).zip(slots) {
            let (id, value) = match slot {
                Slot::Unused => continue,
                Slot::Value(id) => (id, i32::from(r[offset] as i8)),
                Slot::LowNibble(id) => (id, i32::from(r[offset] & 0x0F)),
                Slot::Balance => (SettingId::Balance, decode_balance(r[offset], r[offset + 1])),
            };
            if let Some(index) = self.profile.item(id) {
                out.push(self.read_value(index, value));
            }
        }
        out
    }

    /// A single-item report: the echo of a write, or (presumably) a change made on the device. Reports
    /// of values written and not yet confirmed are echoes: they are dropped, so that a late echo of an
    /// earlier write does not roll the setting back. Any other value is a change made on the device.
    fn report(&mut self, index: usize, value: i32) -> Vec<Update> {
        if let Some(at) = self.pending[index].iter().position(|&v| v == value) {
            self.pending[index].drain(..=at);
            return Vec::new();
        }
        self.pending[index].clear();
        self.values[index] = Some(value);
        vec![Update::Setting { id: self.profile.items[index].id, value }]
    }

    fn version(&mut self, r: &[u8]) -> Vec<Update> {
        // As the official app shows it ("V1.4", "beta" when byte 5 is not 0), without the V.
        let mut text = format!("{:x}.{:x}", r[VALUE], r[VALUE + 1]);
        if r[VALUE + 2] != 0 {
            text.push_str(" beta");
        }
        self.firmware = Some(text.clone());
        vec![Update::Firmware(text)]
    }
}

impl Driver for C7a3Driver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    /// The version, then the two parameter replies, in the official app's order.
    fn init_requests(&self) -> Vec<Request> {
        vec![
            Self::read(VERSION, vec![(0, INPUT_MAGIC), (ITEM, VERSION)]),
            Self::read(READ_F0, vec![(0, INPUT_MAGIC), (KIND, READ_F0)]),
            Self::read(READ_F1, vec![(0, INPUT_MAGIC), (KIND, READ_F1)]),
        ]
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        // The official app reads 8 bytes from the interface's IN endpoint and drops those whose byte 0 is
        // not C7.
        if report_id != 0 || r.len() < FRAME_LEN || r[0] != INPUT_MAGIC {
            return Vec::new();
        }
        match r[KIND] {
            READ_F0 => return self.parameters(self.profile.f0, r),
            READ_F1 => return self.parameters(self.profile.f1, r),
            _ => {}
        }
        let number = r[ITEM];
        if number == VERSION {
            return self.version(r);
        }
        let volume = if number == self.profile.dac_volume { self.profile.item(SettingId::Volume) } else { None };
        let Some(index) = volume.or_else(|| self.profile.item_number(number)) else { return Vec::new() };
        let value = match self.profile.items[index].codec {
            Codec::Byte => i32::from(r[VALUE] as i8),
            Codec::Balance => decode_balance(r[VALUE], r[VALUE + 1]),
        };
        self.report(index, value)
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = self.model().setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        let index = self.profile.item(id).ok_or(Error::Unsupported(id))?;
        // Read before write: nothing is written before the device has reported the setting.
        if self.values[index].is_none() {
            return Err(Error::NotReady(id));
        }
        let item = self.profile.items[index];
        self.values[index] = Some(value);
        let pending = &mut self.pending[index];
        if pending.len() == PENDING_MAX {
            pending.remove(0);
        }
        pending.push(value);
        Ok(vec![Request {
            packet: Packet::HidOutput { report_id: 0, data: frame(item.number, encode(item.codec, value)) },
            reply: None,
            timeout_ms: 0,
            retries: 0,
            settle_ms: 0,
        }])
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.values[self.profile.item(id)?]
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_magic_item_value() {
        // `H7Manager.getInfoType(5)`, `getInfoType(17)`, `setInfoType(1, 50)`.
        assert_eq!(frame(VERSION, [0, 0]), [0xC7, 0xA3, 0x05, 0, 0, 0, 0, 0]);
        assert_eq!(frame(READ_F0, [0, 0]), [0xC7, 0xA3, 0xF0, 0, 0, 0, 0, 0]);
        assert_eq!(frame(0x01, [50, 0]), [0xC7, 0xA3, 0x01, 0x32, 0, 0, 0, 0]);
    }

    #[test]
    fn balance_is_left_or_right() {
        // `setInfoType(4, v)`: byte 3 = −v when v < 0, byte 4 = v when v > 0.
        assert_eq!(encode(Codec::Balance, -12), [12, 0]);
        assert_eq!(encode(Codec::Balance, 7), [0, 7]);
        assert_eq!(encode(Codec::Balance, 0), [0, 0]);
        // `usbCallBack` case 4: left wins when it is 1–12, then right, else centre.
        assert_eq!(decode_balance(3, 0), -3);
        assert_eq!(decode_balance(0, 12), 12);
        assert_eq!(decode_balance(2, 5), -2);
        assert_eq!(decode_balance(13, 4), 4);
        assert_eq!(decode_balance(0, 13), 0);
        assert_eq!(decode_balance(0xFF, 0), 0);
        assert_eq!(decode_balance(0, 0), 0);
    }
}
