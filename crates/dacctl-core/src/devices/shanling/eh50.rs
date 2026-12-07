//! SHANLING EH50 desktop DAC and headphone amplifier: the simple settings of the official app's EH50 screen
//! (`P1Activity`, shared with another brand's YBA P1, and `P1UsbController`).
//!
//! Spec: `docs/protocols/shanling/eh50.md`. The settings speak the AA 55 protocol ([`super::aa55`]) on
//! report `0x03` with byte 5 `00`. The EH50's parametric EQ, stereo enhancement and crossfeed use text
//! commands on report `0x01` with CBOR replies, which dacctl does not implement (eh50.md, "PEQ").
//!
//! On top of the AA 55 driver, this one reads two things the official app reads and dacctl does not show:
//! the filter set the device reports with its firmware version, and the output (headphone, pre-out or
//! line-out) of page 3. Like the app, it refuses volume writes in line-out mode and gain writes outside
//! the headphone output, and it only offers the EH50's four filters when the device reports them.

use crate::driver::{Driver, Error, Update};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidFilter, Request};

use super::VENDOR_ID;
use super::aa55::{Aa55Driver, Codec, Field, Page, Profile, Reads};

/// The PID the official app opens for the EH50 (`P1UsbController.scanTargetDevice`). Other SHANLING
/// models share it, so the product string tells them apart.
const PRODUCT_ID: u16 = 0x301F;

/// Output report id of the EH50's AA 55 frames (byte 0 of `P1UsbController.sendCommand`'s buffer).
pub const REPORT_ID_EH50: u8 = 0x03;
/// Byte 5 of the EH50's AA 55 frames.
pub const FLAG_EH50: u8 = 0x00;

/// The EH50 screen waits 800 ms for a page reply, sends the read three times in all, then moves on to the
/// next page (`P1Activity.sendParamNow`, `readTimeoutRunnable`, `gotoNextParam`). After a reply it waits
/// 500 ms before the next page (`markParamReceived`).
const READS_EH50: Reads = Reads { timeout_ms: 800, retries: 2, settle_ms: 500, skip_unanswered: true };

/// Offsets of a page reply (without the report id): its type and its first value byte.
const REPLY_TYPE: usize = 2;
const VALUE: usize = 3;
const VERSION_REPLY: u8 = 0x20;
const PAGE_3_REPLY: u8 = 0x23;
/// Byte of the version reply that says which filters the device has (the app's `isEh50_Device`).
const FILTER_SET: usize = 6;
/// The filter set of the EH50's four filters. With any other value the app lists NOS and OS instead.
const EH50_FILTERS: u8 = 1;
/// Setting number of the output in the device's reports. The official app never writes it.
const OUTPUT_COMMAND: u8 = 22;
/// Offsets of the setting number and value in other reports (echoes), as in the AA 55 driver.
const ECHO_SETTING: usize = 3;
const ECHO_VALUE: usize = 4;
/// Bytes the driver reads from a report.
const INPUT_MIN_LEN: usize = 7;

/// Outputs (page 3 byte 3), as the app's "Output selection" list names them.
const OUTPUT_HEADPHONE: u8 = 0;
const OUTPUT_LINE: u8 = 2;

const LINE_OUT: &str = "the volume is fixed while the EH50's output is set to Line Out";
const NOT_HEADPHONE: &str = "the gain applies to the EH50's headphone output only";
const OTHER_FILTERS: &str = "the device did not report the EH50's four digital filters";
/// The warning shown when the device reports another filter set. `apps/web/src/core-text.ts` translates it
/// by this wording.
pub const OTHER_FILTERS_WARNING: &str = "The device does not report the EH50's digital filters (minimum or \
     linear phase, fast or slow), so dacctl leaves the digital filter alone. Please report this.";

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const fn field(id: SettingId, command: u8, codec: Codec) -> Field {
    Field { id, command, codec }
}

/// The app's gain dialog on the EH50: Low, Medium and High gain.
const GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];

/// The app's names when the device reports the EH50's filter set; the manual numbers them Filter 1 to 4.
const FILTERS: &[Choice] = &[
    choice(0, "minimum_phase_fast", "Minimum Phase Fast"),
    choice(1, "minimum_phase_slow", "Minimum Phase Slow"),
    choice(2, "linear_phase_fast", "Linear Phase Fast"),
    choice(3, "linear_phase_slow", "Linear Phase Slow"),
];

/// The app sends the list position: always on, then 10, 30 and 60 seconds.
const SCREEN_TIMEOUT: &[Choice] = &[
    choice(0, "always_on", "Always on"),
    choice(1, "10s", "10 seconds"),
    choice(2, "30s", "30 seconds"),
    choice(3, "60s", "60 seconds"),
];

// In the official app's order. Its EQ, stereo enhancement and crossfeed rows open the text-command
// screens, which dacctl does not implement; its firmware update row is left out on purpose.
const SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::PowerOnVolume, "Power-On Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTERS)),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -12, max: 12, step: 1 }),
    spec(SettingId::ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 10, step: 1 }),
    spec(SettingId::Led, "LED", SettingKind::Toggle),
];

/// Setting numbers the EH50 screen sends (`P1Activity`: `onStopTrackingTouch`, `onClick`, the list
/// dialogs). The LED reads as on only at `01`, as in the app.
const FIELDS: &[Field] = &[
    field(SettingId::Volume, 1, Codec::Unsigned),
    field(SettingId::Gain, 2, Codec::Unsigned),
    field(SettingId::DigitalFilter, 3, Codec::Unsigned),
    field(SettingId::Balance, 4, Codec::Signed),
    field(SettingId::ScreenBrightness, 6, Codec::Unsigned),
    field(SettingId::ScreenTimeout, 9, Codec::Unsigned),
    field(SettingId::PowerOnVolume, 20, Codec::Unsigned),
    field(SettingId::Led, 21, Codec::Unsigned),
];

/// The app reads pages 0 to 3 on the EH50 (`P1Activity.setVal`). Page 3 byte 3 is the output, which
/// [`Eh50Driver`] reads itself.
const PAGES: &[Page] = &[
    Page {
        number: 1,
        values: [
            Some(SettingId::Volume),
            Some(SettingId::Gain),
            Some(SettingId::DigitalFilter),
            Some(SettingId::Balance),
        ],
    },
    Page {
        number: 2,
        values: [
            Some(SettingId::ScreenBrightness),
            Some(SettingId::ScreenTimeout),
            Some(SettingId::Led),
            Some(SettingId::PowerOnVolume),
        ],
    },
    Page { number: 3, values: [None; 4] },
];

static PROFILE: Profile =
    Profile { model: &EH50, report_id: REPORT_ID_EH50, flag: FLAG_EH50, pages: PAGES, fields: FIELDS, locks: &[] };

/// The AA 55 driver, plus the filter set and the output.
#[derive(Debug)]
pub struct Eh50Driver {
    inner: Aa55Driver,
    /// Version reply byte 6, once read.
    filter_set: Option<u8>,
    /// Page 3 byte 3 or the device's latest report of setting 22, once read.
    output: Option<u8>,
}

impl Eh50Driver {
    pub fn new() -> Self {
        Eh50Driver { inner: Aa55Driver::with_reads(&PROFILE, READS_EH50), filter_set: None, output: None }
    }

    fn filters_known(&self) -> bool {
        self.filter_set == Some(EH50_FILTERS)
    }

    /// Why the official app would not change `id` now, if it would not.
    fn check(&self, id: SettingId) -> Result<(), Error> {
        let refuse = |reason| Err(Error::NotAllowed { id, reason });
        match (id, self.filter_set, self.output) {
            (SettingId::DigitalFilter, None, _) | (SettingId::Volume | SettingId::Gain, _, None) => {
                Err(Error::NotReady(id))
            }
            (SettingId::DigitalFilter, Some(set), _) if set != EH50_FILTERS => refuse(OTHER_FILTERS),
            (SettingId::Volume, _, Some(OUTPUT_LINE)) => refuse(LINE_OUT),
            (SettingId::Gain, _, Some(output)) if output != OUTPUT_HEADPHONE => refuse(NOT_HEADPHONE),
            _ => Ok(()),
        }
    }
}

impl Default for Eh50Driver {
    fn default() -> Self {
        Self::new()
    }
}

impl Driver for Eh50Driver {
    fn model(&self) -> &'static DeviceModel {
        &EH50
    }

    /// The version page; pages 1 to 3 follow from [`Driver::take_requests`], each after the one before it
    /// has replied or been given up, as the app chains them.
    fn init_requests(&self) -> Vec<Request> {
        self.inner.init_requests()
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        let mut updates = self.inner.handle_input(report_id, r);
        // The AA 55 driver has ignored the report (too short, the updater's `00 00`, or update mode).
        if self.inner.update_mode() || r.len() < INPUT_MIN_LEN || r[..2] == [0, 0] {
            return updates;
        }
        match r[REPLY_TYPE] {
            VERSION_REPLY => {
                self.filter_set = Some(r[FILTER_SET]);
                if !self.filters_known() {
                    updates.push(Update::Warning(OTHER_FILTERS_WARNING.to_owned()));
                }
            }
            PAGE_3_REPLY => self.output = Some(r[VALUE]),
            0x21..=0x24 => {}
            _ if r[ECHO_SETTING] == OUTPUT_COMMAND => self.output = Some(r[ECHO_VALUE]),
            _ => {}
        }
        if !self.filters_known() {
            updates.retain(|u| !matches!(u, Update::Setting { id: SettingId::DigitalFilter, .. }));
        }
        updates
    }

    fn take_requests(&mut self) -> Vec<Request> {
        self.inner.take_requests()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        if !self.inner.update_mode() {
            let spec = EH50.setting(id).ok_or(Error::Unsupported(id))?;
            if !spec.accepts(value) {
                return Err(Error::OutOfRange { id, value });
            }
            self.check(id)?;
        }
        self.inner.set(id, value)
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        if id == SettingId::DigitalFilter && !self.filters_known() {
            return None;
        }
        self.inner.value(id)
    }

    fn firmware(&self) -> Option<&str> {
        self.inner.firmware()
    }
}

fn open_eh50() -> Box<dyn Driver> {
    Box::new(Eh50Driver::new())
}

pub static EH50: DeviceModel = DeviceModel {
    id: "shanling.eh50",
    vendor: "SHANLING",
    name: "EH50",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling EH50"],
    name_filters: &[HidFilter::product(VENDOR_ID, PRODUCT_ID)],
    settings: SETTINGS,
    eq: None,
    open: open_eh50,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Packet;
    use crate::{HidDeviceInfo, identify, identify_unsupported};
    use SettingId::*;

    /// Hex bytes, as the docs write them.
    fn bytes(hex: &str) -> Vec<u8> {
        hex.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// A 40-byte frame from its first six bytes and its checksum, the bytes between being zero.
    fn frame40(head: &str, checksum: u8) -> Vec<u8> {
        let mut out = bytes(head);
        out.resize(39, 0);
        out.push(checksum);
        out
    }

    fn sent(request: &Request) -> (u8, Vec<u8>) {
        match &request.packet {
            Packet::HidOutput { report_id, data } => (*report_id, data.clone()),
            other => panic!("unexpected packet {other:?}"),
        }
    }

    fn only(requests: Result<Vec<Request>, Error>) -> Vec<u8> {
        let requests = requests.expect("set should succeed");
        assert_eq!(requests.len(), 1);
        assert!(requests[0].reply.is_none(), "writes are fire-and-forget, as in the official app");
        let (report_id, data) = sent(&requests[0]);
        assert_eq!(report_id, 0x03);
        data
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    // Input reports below are built from the official app's parser (`P1Activity.setVal`), shifted by one
    // byte because WebHID delivers the report id apart: the app's byte 3 (reply type) is byte 2 here. No
    // real device has been seen, so bytes 0–1 (AA 55 here), the report id and the length are assumptions;
    // the app only checks that bytes 0–1 are not both 00.

    const REPLIES: [&str; 4] = [
        // Version 01.02.00, the EH50's filter set.
        "AA 55 20 01 02 00 01 00",
        // Volume 30, medium gain, Linear Phase Fast, balance L3.
        "AA 55 21 1E 01 02 FD 00",
        // Brightness 6, screen timeout 30 s (2), LED on, power-on volume 25.
        "AA 55 22 06 02 01 19 00",
        // Headphone output.
        "AA 55 23 00 00 00 00 00",
    ];

    /// Reads every page the way a runner does. `None` leaves a read unanswered (all its resends).
    fn read_all(d: &mut dyn Driver, replies: &[Option<&str>]) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        let mut queue = d.init_requests();
        let mut replies = replies.iter();
        while let Some(request) = queue.pop() {
            let (report_id, data) = sent(&request);
            assert_eq!(report_id, 0x03);
            frames.push(data);
            if let Some(Some(reply)) = replies.next() {
                let reply = bytes(reply);
                assert!(request.is_reply(0x03, &reply), "{reply:02X?}");
                d.handle_input(0x03, &reply);
            }
            queue.extend(d.take_requests());
        }
        frames
    }

    fn connected() -> Box<dyn Driver> {
        let mut d = EH50.open();
        read_all(d.as_mut(), &REPLIES.map(Some));
        d
    }

    #[test]
    fn frames_use_report_3_and_flag_00() {
        // `P1UsbController.sendCommand(2, 1)`: [03 AA 55 10 02 01 00, 33 × 00, ED]. The checksum is taken
        // while byte 0 is still 00, so it covers the 39 bytes after the report id.
        assert_eq!(super::super::aa55::frame(FLAG_EH50, 0x02, 0x01), frame40("AA 55 10 02 01 00", 0xED));
        let d = EH50.open();
        let init = d.init_requests();
        assert_eq!(init.len(), 1, "page 1 waits for the version read");
        assert_eq!(sent(&init[0]), (0x03, frame40("AA 55 10 FF 00 00", 0xF1)));
        assert_eq!((init[0].timeout_ms, init[0].retries, init[0].settle_ms), (800, 2, 500));
    }

    #[test]
    fn reads_pages_0_to_3_as_the_app_does() {
        let mut d = EH50.open();
        let frames = read_all(d.as_mut(), &REPLIES.map(Some));
        assert_eq!(
            frames,
            vec![
                frame40("AA 55 10 FF 00 00", 0xF1),
                frame40("AA 55 10 FF 01 00", 0xF0),
                frame40("AA 55 10 FF 02 00", 0xEF),
                frame40("AA 55 10 FF 03 00", 0xEE),
            ]
        );
        assert_eq!(d.firmware(), Some("01.02.00"));
        let values: Vec<_> = EH50.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            vec![
                (Volume, Some(30)),
                (PowerOnVolume, Some(25)),
                (Gain, Some(1)),
                (DigitalFilter, Some(2)),
                (Balance, Some(-3)),
                (ScreenTimeout, Some(2)),
                (ScreenBrightness, Some(6)),
                (Led, Some(1)),
            ]
        );
    }

    #[test]
    fn page_replies_report_their_settings() {
        let mut d = EH50.open();
        assert_eq!(d.handle_input(0x03, &bytes(REPLIES[0])), vec![Update::Firmware("01.02.00".into())]);
        assert_eq!(
            d.handle_input(0x03, &bytes(REPLIES[1])),
            vec![setting(Volume, 30), setting(Gain, 1), setting(DigitalFilter, 2), setting(Balance, -3)]
        );
        assert_eq!(
            d.handle_input(0x03, &bytes(REPLIES[2])),
            vec![setting(ScreenBrightness, 6), setting(ScreenTimeout, 2), setting(Led, 1), setting(PowerOnVolume, 25)]
        );
        // Page 3 carries only the output, which is not a setting.
        assert!(d.handle_input(0x03, &bytes(REPLIES[3])).is_empty());
        // The app reads the LED as on only at 01.
        d.handle_input(0x03, &bytes("AA 55 22 06 02 02 19 00"));
        assert_eq!(d.value(Led), Some(2));
    }

    #[test]
    fn an_unanswered_page_is_skipped_as_the_app_does() {
        let mut d = EH50.open();
        // No reply to the version (three sends of 800 ms each in a runner): the app moves on to page 1.
        let frames = read_all(d.as_mut(), &[None, Some(REPLIES[1]), None, Some(REPLIES[3])]);
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[1], frame40("AA 55 10 FF 01 00", 0xF0));
        assert_eq!(frames[3], frame40("AA 55 10 FF 03 00", 0xEE));
        assert_eq!(d.firmware(), None);
        assert_eq!(d.value(Volume), Some(30));
        // Without the version reply the filter set is unknown: the filter is neither shown nor written.
        assert_eq!(d.value(DigitalFilter), None);
        assert_eq!(d.set(DigitalFilter, 0), Err(Error::NotReady(DigitalFilter)));
        // Page 2 did not reply: its settings stay unwritable.
        assert_eq!(d.set(Led, 0), Err(Error::NotReady(Led)));
        assert!(d.set(Balance, 0).is_ok());
    }

    #[test]
    fn nothing_is_written_before_it_was_read() {
        let mut d = EH50.open();
        for spec in EH50.settings {
            let value = match spec.kind {
                SettingKind::Range { min, .. } => min,
                SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                SettingKind::Toggle => 0,
                SettingKind::Choice(choices) => choices[0].value,
            };
            assert_eq!(d.set(spec.id, value), Err(Error::NotReady(spec.id)), "{:?}", spec.id);
        }
        // Page 1 known, page 3 (the output) not yet: volume and gain wait for it.
        d.handle_input(0x03, &bytes(REPLIES[0]));
        d.handle_input(0x03, &bytes(REPLIES[1]));
        assert_eq!(d.set(Volume, 10), Err(Error::NotReady(Volume)));
        assert_eq!(d.set(Gain, 0), Err(Error::NotReady(Gain)));
        assert!(d.set(Balance, 0).is_ok());
        d.handle_input(0x03, &bytes(REPLIES[3]));
        assert!(d.set(Volume, 10).is_ok());
        assert!(d.set(Gain, 0).is_ok());
    }

    #[test]
    fn writes_match_the_official_app() {
        let mut d = connected();
        // `sendCommand(setting, value)` from each control of the EH50 screen: the sliders on release, the
        // +/- buttons, the list dialogs (position in the list) and the LED switch.
        assert_eq!(only(d.set(Volume, 100)), frame40("AA 55 10 01 64 00", 0x8B));
        assert_eq!(only(d.set(Volume, 0)), frame40("AA 55 10 01 00 00", 0xEF));
        assert_eq!(only(d.set(PowerOnVolume, 100)), frame40("AA 55 10 14 64 00", 0x78));
        assert_eq!(only(d.set(Gain, 2)), frame40("AA 55 10 02 02 00", 0xEC));
        assert_eq!(only(d.set(Gain, 0)), frame40("AA 55 10 02 00 00", 0xEE));
        assert_eq!(only(d.set(DigitalFilter, 3)), frame40("AA 55 10 03 03 00", 0xEA));
        // Balance: seek bar position − 12, as a signed byte.
        assert_eq!(only(d.set(Balance, -12)), frame40("AA 55 10 04 F4 00", 0xF8));
        assert_eq!(only(d.set(Balance, 12)), frame40("AA 55 10 04 0C 00", 0xE0));
        assert_eq!(only(d.set(ScreenTimeout, 0)), frame40("AA 55 10 09 00 00", 0xE7));
        assert_eq!(only(d.set(ScreenTimeout, 3)), frame40("AA 55 10 09 03 00", 0xE4));
        assert_eq!(only(d.set(ScreenBrightness, 10)), frame40("AA 55 10 06 0A 00", 0xE0));
        assert_eq!(only(d.set(Led, 0)), frame40("AA 55 10 15 00 00", 0xDB));
        assert_eq!(only(d.set(Led, 1)), frame40("AA 55 10 15 01 00", 0xDA));
        assert_eq!(d.value(Volume), Some(0));
        assert_eq!(d.set(ScreenTimeout, 30), Err(Error::OutOfRange { id: ScreenTimeout, value: 30 }));
        assert_eq!(d.set(Gain, 3), Err(Error::OutOfRange { id: Gain, value: 3 }));
    }

    #[test]
    fn the_output_locks_volume_and_gain_as_the_app_does() {
        let mut d = EH50.open();
        read_all(d.as_mut(), &[Some(REPLIES[0]), Some(REPLIES[1]), Some(REPLIES[2]), Some("AA 55 23 02 00 00 00 00")]);
        // Line-out: no volume ("The volume in the current mode cannot be adjusted"), no gain.
        assert_eq!(d.set(Volume, 20), Err(Error::NotAllowed { id: Volume, reason: LINE_OUT }));
        assert_eq!(d.set(Gain, 0), Err(Error::NotAllowed { id: Gain, reason: NOT_HEADPHONE }));
        assert!(d.set(PowerOnVolume, 20).is_ok());
        // The device reports a change to pre-out (setting 22): volume again, still no gain.
        assert!(d.handle_input(0x03, &bytes("AA 55 10 16 01 00 00 00")).is_empty());
        assert!(d.set(Volume, 20).is_ok());
        assert_eq!(d.set(Gain, 0), Err(Error::NotAllowed { id: Gain, reason: NOT_HEADPHONE }));
        // Back to the headphone output.
        d.handle_input(0x03, &bytes("AA 55 10 16 00 00 00 00"));
        assert!(d.set(Gain, 2).is_ok());
    }

    #[test]
    fn another_filter_set_hides_the_filter() {
        let mut d = EH50.open();
        // Filter set 0: the app would list NOS and OS (the YBA P1's), which dacctl does not offer.
        let updates = d.handle_input(0x03, &bytes("AA 55 20 01 00 00 00 00"));
        assert_eq!(updates, vec![Update::Firmware("01.00.00".into()), Update::Warning(OTHER_FILTERS_WARNING.into())]);
        assert_eq!(
            d.handle_input(0x03, &bytes(REPLIES[1])),
            vec![setting(Volume, 30), setting(Gain, 1), setting(Balance, -3)]
        );
        assert_eq!(d.value(DigitalFilter), None);
        assert_eq!(d.set(DigitalFilter, 0), Err(Error::NotAllowed { id: DigitalFilter, reason: OTHER_FILTERS }));
        assert!(d.handle_input(0x03, &bytes("AA 55 10 03 01 00 00 00")).is_empty());
        assert!(d.set(Balance, 1).is_ok());
    }

    #[test]
    fn echoes_confirm_writes_and_device_changes_apply() {
        let mut d = connected();
        only(d.set(Volume, 50));
        only(d.set(Volume, 52));
        // The echo of the first write arrives late: it would roll the volume back.
        assert!(d.handle_input(0x03, &bytes("AA 55 10 01 32 00 00 00")).is_empty());
        assert_eq!(d.value(Volume), Some(52));
        assert!(d.handle_input(0x03, &bytes("AA 55 10 01 34 00 00 00")).is_empty());
        // Later reports (presumably the volume wheel) apply.
        assert_eq!(d.handle_input(0x03, &bytes("AA 55 10 01 30 00 00 00")), vec![setting(Volume, 48)]);
        assert_eq!(d.handle_input(0x03, &bytes("AA 55 10 14 28 00 00 00")), vec![setting(PowerOnVolume, 40)]);
        assert_eq!(d.handle_input(0x03, &bytes("AA 55 10 15 00 00 00 00")), vec![setting(Led, 0)]);
        // The input source (19) and the app's PEQ notice (147) are not settings here.
        assert!(d.handle_input(0x03, &bytes("AA 55 10 13 03 00 00 00")).is_empty());
        assert!(d.handle_input(0x01, &bytes("55 AA 02 93 01 00 00 00")).is_empty());
    }

    #[test]
    fn updater_acknowledgements_and_short_reports_are_ignored() {
        let mut d = EH50.open();
        assert!(d.handle_input(0x03, &bytes("00 00 23 02 00 00 00 00")).is_empty());
        assert!(d.handle_input(0x03, &bytes("AA 55 20 01")).is_empty());
        d.handle_input(0x03, &bytes(REPLIES[1]));
        assert_eq!(d.set(Volume, 10), Err(Error::NotReady(Volume)), "the output is still unknown");
    }

    #[test]
    fn update_mode_version_stops_everything() {
        let mut d = EH50.open();
        let _ = d.init_requests();
        let updates = d.handle_input(0x03, &bytes("AA 55 20 FF FF FF 01 00"));
        assert!(matches!(updates.as_slice(), [Update::Warning(w)] if w.contains("FF.FF.FF")), "{updates:?}");
        assert!(d.take_requests().is_empty(), "no page reads");
        assert!(d.init_requests().is_empty(), "not even on Re-read");
        assert!(d.handle_input(0x03, &bytes(REPLIES[1])).is_empty());
        for spec in EH50.settings {
            assert!(matches!(d.set(spec.id, 0), Err(Error::NotAllowed { .. })), "{:?}", spec.id);
        }
    }

    #[test]
    fn eh50_is_told_apart_from_other_models_at_its_pid() {
        let info = |vid, pid, name| HidDeviceInfo { vendor_id: vid, product_id: pid, product_name: name };
        let find = |vid, pid, name| identify(&info(vid, pid, name)).map(|m| m.id);
        assert_eq!(find(0x20B1, 0x301F, "Shanling EH50"), Some("shanling.eh50"));
        // The UA1s shares the PID and is not supported.
        assert_eq!(find(0x20B1, 0x301F, "Shanling UA1s"), None);
        assert_eq!(identify_unsupported(&info(0x20B1, 0x301F, "Shanling UA1s")).map(|m| m.id), Some("shanling.ua1s"));
        // Another brand's model of the same screen.
        assert_eq!(find(0x20B1, 0x301F, "YBA P1"), None);
        // Other XMOS PIDs are not the EH50's.
        assert_eq!(find(0x20B1, 0x3039, "Shanling EH50"), None);
        // The firmware updater is never opened, whatever it is called.
        assert_eq!(find(0x2E3C, 0x5746, "Shanling EH50 Update"), None);
        assert_eq!(find(0x2E3C, 0x5746, "Shanling EH50"), None);
        assert!(!crate::hid_filters().iter().any(|f| f.vendor_id == 0x2E3C));
    }

    #[test]
    fn every_setting_has_a_field_and_a_page() {
        for spec in EH50.settings {
            assert!(FIELDS.iter().any(|f| f.id == spec.id), "{:?}", spec.id);
            assert!(PAGES.iter().any(|p| p.values.contains(&Some(spec.id))), "{:?} is never read", spec.id);
        }
        assert_eq!(FIELDS.len(), EH50.settings.len());
    }
}
