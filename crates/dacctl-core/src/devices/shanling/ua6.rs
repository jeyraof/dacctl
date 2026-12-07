//! SHANLING UA6 and UA6 II, which the official app drives with one screen (`UA6Activity`).
//!
//! Spec: `docs/protocols/shanling/ua6.md`, `ua6-ii.md`. The protocol is in [`super::aa55`].

use crate::driver::Driver;
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidFilter;

use super::aa55::{Aa55Driver, Codec, FLAG_UA, Field, Lock, Page, Profile, REPORT_ID_UA};
use super::{PRODUCT_ID_UA6_A, PRODUCT_ID_UA6_B, VENDOR_ID};

/// The official app opens either PID for both models and tells them apart by the product string.
const UA6_FILTERS: &[HidFilter] =
    &[HidFilter::product(VENDOR_ID, PRODUCT_ID_UA6_A), HidFilter::product(VENDOR_ID, PRODUCT_ID_UA6_B)];

pub(super) const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

pub(super) const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

pub(super) const fn field(id: SettingId, command: u8, codec: Codec) -> Field {
    Field { id, command, codec }
}

pub(super) const GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// The UA6 has four DACs; the app's switch reads Dual when off and Quad when on.
const UA6_DAC_MODE: &[Choice] = &[choice(0, "dual", "Dual DAC"), choice(1, "quad", "Quad DAC")];
/// The UA6 II's switch reads Quad when off and Octo when on.
const UA6_II_DAC_MODE: &[Choice] = &[choice(0, "quad", "Quad DAC"), choice(1, "octo", "Octo DAC")];

/// Names as in the official app (`getDigitalFilterList`), which numbers them F0 to F4.
pub(super) const FILTERS: &[Choice] = &[
    choice(0, "sharp", "Sharp Roll-off (F0)"),
    choice(1, "slow", "Slow Roll-off (F1)"),
    choice(2, "low_delay_sharp", "Low Delay Sharp Roll-off (F2)"),
    choice(3, "low_delay_slow", "Low Delay Slow Roll-off (F3)"),
    choice(4, "nos", "Non Oversampling (F4)"),
];

/// The app's "Button function settings": the buttons change the UA6's own volume, send volume keys to the
/// phone, or skip tracks.
pub(super) const BUTTON_FUNCTION: &[Choice] = &[
    choice(0, "dac_volume", "DAC Volume +/-"),
    choice(1, "system_volume", "System Volume +/-"),
    choice(2, "prev_next_track", "Previous/Next Track"),
];

pub(super) const UA6_ROTATION: &[Choice] =
    &[choice(0, "deg_0", "0°"), choice(1, "deg_90", "90°"), choice(2, "deg_180", "180°"), choice(3, "deg_270", "270°")];
/// The app hides 90° and 270° on the UA6 II and sends 1 for 180°.
pub(super) const UA6_II_ROTATION: &[Choice] = &[choice(0, "deg_0", "0°"), choice(1, "deg_180", "180°")];

/// Seconds, in the app's order; 0 turns the screensaver off.
const SCREENSAVER: &[Choice] = &[
    choice(15, "15s", "15 seconds"),
    choice(30, "30s", "30 seconds"),
    choice(45, "45s", "45 seconds"),
    choice(60, "60s", "60 seconds"),
    choice(0, "off", "Off"),
];

const UA6_THEMES: &[Choice] = &[
    choice(0, "default", "Default"),
    choice(1, "far_peak", "Far Peak"),
    choice(2, "inked", "Inked"),
    choice(3, "shadow", "Shadow"),
];

const UA6_II_THEMES: &[Choice] = &[
    choice(0, "theme_1", "Theme 1"),
    choice(1, "theme_2", "Theme 2"),
    choice(2, "theme_3", "Theme 3"),
    choice(3, "theme_4", "Theme 4"),
    choice(4, "theme_5", "Theme 5"),
    choice(5, "theme_6", "Theme 6"),
    choice(6, "theme_7", "Theme 7"),
    choice(7, "theme_8", "Theme 8"),
];

// In the official app's order. The UA6's font and font colour are left out (ua6.md).
const UA6_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::DacMode, "DAC Mode", SettingKind::Choice(UA6_DAC_MODE)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTERS)),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -12, max: 12, step: 1 }),
    spec(SettingId::CoaxialOutput, "Coaxial Output", SettingKind::Toggle),
    spec(SettingId::ButtonFunction, "Button Function", SettingKind::Choice(BUTTON_FUNCTION)),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(UA6_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screensaver", SettingKind::Choice(SCREENSAVER)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 10, step: 1 }),
    spec(SettingId::ThemeMode, "Background Theme", SettingKind::Choice(UA6_THEMES)),
];

// The app hides the S/PDIF switch, font, font colour and firmware update on the UA6 II.
const UA6_II_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::DacMode, "DAC Mode", SettingKind::Choice(UA6_II_DAC_MODE)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTERS)),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -12, max: 12, step: 1 }),
    spec(SettingId::ButtonFunction, "Button Function", SettingKind::Choice(BUTTON_FUNCTION)),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(UA6_II_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screensaver", SettingKind::Choice(SCREENSAVER)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 10, step: 1 }),
    spec(SettingId::ThemeMode, "Background Theme", SettingKind::Choice(UA6_II_THEMES)),
];

/// Setting numbers of the UA6 screen (`UA6Activity.InfoType`). 8 (font) and 13–15 (font colour) are not
/// used.
const UA6_FIELDS: &[Field] = &[
    field(SettingId::Volume, 1, Codec::Unsigned),
    field(SettingId::Gain, 2, Codec::Flag),
    field(SettingId::DigitalFilter, 3, Codec::Unsigned),
    field(SettingId::Balance, 4, Codec::Signed),
    field(SettingId::ButtonFunction, 5, Codec::Unsigned),
    field(SettingId::ScreenBrightness, 6, Codec::Unsigned),
    field(SettingId::ScreenRotation, 7, Codec::Unsigned),
    field(SettingId::ScreenTimeout, 9, Codec::Unsigned),
    field(SettingId::DacMode, 10, Codec::Flag),
    field(SettingId::CoaxialOutput, 11, Codec::Flag),
    field(SettingId::ThemeMode, 12, Codec::Unsigned),
];

/// As the UA6, without the S/PDIF switch.
const UA6_II_FIELDS: &[Field] = &[
    field(SettingId::Volume, 1, Codec::Unsigned),
    field(SettingId::Gain, 2, Codec::Flag),
    field(SettingId::DigitalFilter, 3, Codec::Unsigned),
    field(SettingId::Balance, 4, Codec::Signed),
    field(SettingId::ButtonFunction, 5, Codec::Unsigned),
    field(SettingId::ScreenBrightness, 6, Codec::Unsigned),
    field(SettingId::ScreenRotation, 7, Codec::Unsigned),
    field(SettingId::ScreenTimeout, 9, Codec::Unsigned),
    field(SettingId::DacMode, 10, Codec::Flag),
    field(SettingId::ThemeMode, 12, Codec::Unsigned),
];

pub(super) const PAGE_1: Page = Page {
    number: 1,
    values: [Some(SettingId::Volume), Some(SettingId::Gain), Some(SettingId::DigitalFilter), Some(SettingId::Balance)],
};

/// The official app also reads page 4 on the UA6, which carries only the font colour; dacctl does not.
const UA6_PAGES: &[Page] = &[
    PAGE_1,
    // Byte 6 is the font.
    Page {
        number: 2,
        values: [
            Some(SettingId::ButtonFunction),
            Some(SettingId::ScreenBrightness),
            Some(SettingId::ScreenRotation),
            None,
        ],
    },
    Page {
        number: 3,
        values: [
            Some(SettingId::ScreenTimeout),
            Some(SettingId::DacMode),
            Some(SettingId::CoaxialOutput),
            Some(SettingId::ThemeMode),
        ],
    },
];

/// The official app stops after page 3 on the UA6 II.
const UA6_II_PAGES: &[Page] = &[
    PAGE_1,
    Page {
        number: 2,
        values: [
            Some(SettingId::ScreenBrightness),
            Some(SettingId::ScreenTimeout),
            Some(SettingId::ScreenRotation),
            Some(SettingId::ButtonFunction),
        ],
    },
    Page { number: 3, values: [Some(SettingId::DacMode), Some(SettingId::ThemeMode), None, None] },
];

/// While S/PDIF output is on, the official app does not change the volume, gain, DAC mode, filter or
/// balance ("When SPDIF output is enabled, volume, gain, DAC, Filters, Channel balance ... are disabled").
const UA6_LOCKS: &[Lock] = &[Lock {
    when: SettingId::CoaxialOutput,
    value: 1,
    locked: &[SettingId::Volume, SettingId::Gain, SettingId::DacMode, SettingId::DigitalFilter, SettingId::Balance],
    reason: "turn the coaxial (S/PDIF) output off first",
}];

static UA6_PROFILE: Profile = Profile {
    model: &UA6,
    report_id: REPORT_ID_UA,
    flag: FLAG_UA,
    pages: UA6_PAGES,
    fields: UA6_FIELDS,
    locks: UA6_LOCKS,
};

static UA6_II_PROFILE: Profile = Profile {
    model: &UA6_II,
    report_id: REPORT_ID_UA,
    flag: FLAG_UA,
    pages: UA6_II_PAGES,
    fields: UA6_II_FIELDS,
    locks: &[],
};

fn open_ua6() -> Box<dyn Driver> {
    Box::new(Aa55Driver::new(&UA6_PROFILE))
}

fn open_ua6_ii() -> Box<dyn Driver> {
    Box::new(Aa55Driver::new(&UA6_II_PROFILE))
}

pub static UA6: DeviceModel = DeviceModel {
    id: "shanling.ua6",
    vendor: "SHANLING",
    name: "UA6",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling UA6"],
    name_filters: UA6_FILTERS,
    settings: UA6_SETTINGS,
    eq: None,
    open: open_ua6,
};

pub static UA6_II: DeviceModel = DeviceModel {
    id: "shanling.ua6-ii",
    vendor: "SHANLING",
    name: "UA6 II",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling UA6 II"],
    name_filters: UA6_FILTERS,
    settings: UA6_II_SETTINGS,
    eq: None,
    open: open_ua6_ii,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::{Error, Update};
    use crate::transport::{Packet, Request};
    use crate::{HidDeviceInfo, identify};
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
        assert_eq!(report_id, 0x01);
        data
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    // Input reports below are built from the official app's parser (`UA6Activity.setVal`), shifted by one
    // byte because WebHID delivers the report id apart: the app's byte 3 (reply type) is byte 2 here. No
    // real device has been seen, so bytes 0–1 (AA 55 here) and the report id are assumptions; the app
    // ignores both.

    /// Reads every page of a UA6 the way a runner does, with the given replies.
    fn read_all(d: &mut dyn Driver, replies: &[&str]) -> Vec<Vec<u8>> {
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

    const UA6_REPLIES: [&str; 4] = [
        // Version 01.01.00.
        "AA 55 20 01 01 00 00 00",
        // Volume 58, high gain, filter F3, balance L3.
        "AA 55 21 3A 01 03 FD 00",
        // Button function 1 (system volume), brightness 7, rotation 180°, font 2.
        "AA 55 22 01 07 02 02 00",
        // Screensaver 30 s, quad DAC, S/PDIF off, theme Inked.
        "AA 55 23 1E 01 00 02 00",
    ];

    #[test]
    fn frames_carry_the_header_flag_and_checksum() {
        // `UA6Activity.sys_control_command(255, 0)`: [01 AA 55 10 FF 00 01, 33 × 00, F0] with the report id
        // first. The checksum is taken while byte 0 is still 00, so it covers the 39 bytes after the id.
        assert_eq!(super::super::aa55::frame(0x01, 0xFF, 0x00), frame40("AA 55 10 FF 00 01", 0xF0));
        assert_eq!(super::super::aa55::checksum(&bytes("AA 55 10 FF 00 01")), 0xF0);
        // EH50 (`P1UsbController.sendCommand`): byte 5 is 00.
        assert_eq!(super::super::aa55::frame(0x00, 0x02, 0x01), frame40("AA 55 10 02 01 00", 0xED));
    }

    #[test]
    fn ua6_reads_the_pages_one_after_another() {
        let mut d = UA6.open();
        let init = d.init_requests();
        assert_eq!(init.len(), 1, "page 1 waits for the version reply");
        assert_eq!(sent(&init[0]), (0x01, frame40("AA 55 10 FF 00 01", 0xF0)));
        assert_eq!((init[0].timeout_ms, init[0].retries, init[0].settle_ms), (1000, 1, 500));
        assert!(d.take_requests().is_empty(), "nothing more before the version reply");

        let frames = read_all(d.as_mut(), &UA6_REPLIES);
        assert_eq!(
            frames,
            vec![
                frame40("AA 55 10 FF 00 01", 0xF0),
                frame40("AA 55 10 FF 01 01", 0xEF),
                frame40("AA 55 10 FF 02 01", 0xEE),
                frame40("AA 55 10 FF 03 01", 0xED),
            ]
        );
        assert_eq!(d.firmware(), Some("01.01.00"));
        let values: Vec<_> = UA6.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            vec![
                (Volume, Some(58)),
                (Gain, Some(1)),
                (DacMode, Some(1)),
                (DigitalFilter, Some(3)),
                (Balance, Some(-3)),
                (CoaxialOutput, Some(0)),
                (ButtonFunction, Some(1)),
                (ScreenRotation, Some(2)),
                (ScreenTimeout, Some(30)),
                (ScreenBrightness, Some(7)),
                (ThemeMode, Some(2)),
            ]
        );
    }

    #[test]
    fn page_replies_report_their_settings() {
        let mut d = UA6.open();
        assert_eq!(d.handle_input(0x01, &bytes(UA6_REPLIES[0])), vec![Update::Firmware("01.01.00".into())]);
        assert_eq!(
            d.handle_input(0x01, &bytes(UA6_REPLIES[1])),
            vec![setting(Volume, 58), setting(Gain, 1), setting(DigitalFilter, 3), setting(Balance, -3)]
        );
        assert_eq!(
            d.handle_input(0x01, &bytes(UA6_REPLIES[2])),
            vec![setting(ButtonFunction, 1), setting(ScreenBrightness, 7), setting(ScreenRotation, 2)]
        );
        assert_eq!(
            d.handle_input(0x01, &bytes(UA6_REPLIES[3])),
            vec![setting(ScreenTimeout, 30), setting(DacMode, 1), setting(CoaxialOutput, 0), setting(ThemeMode, 2)]
        );
        // Page 4 (font colour) is not used.
        assert!(d.handle_input(0x01, &bytes("AA 55 24 00 10 1F 05 00")).is_empty());
    }

    #[test]
    fn ua6_ii_pages_have_their_own_layout() {
        let mut d = UA6_II.open();
        let frames = read_all(
            d.as_mut(),
            &[
                "AA 55 20 01 00 03 00 00",
                // Volume 40, low gain, filter F0, balance R2.
                "AA 55 21 28 00 00 02 00",
                // Brightness 5, screensaver 15 s, rotation 180° (1), button function 2.
                "AA 55 22 05 0F 01 02 00",
                // Octo DAC, theme 8.
                "AA 55 23 01 07 00 00 00",
            ],
        );
        assert_eq!(frames.len(), 4, "the UA6 II stops after page 3");
        assert_eq!(d.firmware(), Some("01.00.03"));
        let values: Vec<_> = UA6_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            vec![
                (Volume, Some(40)),
                (Gain, Some(0)),
                (DacMode, Some(1)),
                (DigitalFilter, Some(0)),
                (Balance, Some(2)),
                (ButtonFunction, Some(2)),
                (ScreenRotation, Some(1)),
                (ScreenTimeout, Some(15)),
                (ScreenBrightness, Some(5)),
                (ThemeMode, Some(7)),
            ]
        );
        assert_eq!(d.value(CoaxialOutput), None);
        assert_eq!(d.set(CoaxialOutput, 1), Err(Error::Unsupported(CoaxialOutput)));
    }

    #[test]
    fn a_missing_reply_stops_the_reads() {
        let mut d = UA6.open();
        let _ = d.init_requests();
        assert!(d.take_requests().is_empty());
        d.handle_input(0x01, &bytes(UA6_REPLIES[0]));
        let page1 = d.take_requests();
        assert_eq!(sent(&page1[0]).1, frame40("AA 55 10 FF 01 01", 0xEF));
        // No reply to page 1: the official app would wait for ever; dacctl reads nothing more.
        assert!(d.take_requests().is_empty());
        // "Re-read" starts again from the version.
        assert_eq!(sent(&d.init_requests()[0]).1, frame40("AA 55 10 FF 00 01", 0xF0));
    }

    #[test]
    fn nothing_is_written_before_it_was_read() {
        let mut d = UA6.open();
        for spec in UA6.settings {
            let value = match spec.kind {
                SettingKind::Range { min, .. } => min,
                SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                SettingKind::Toggle => 0,
                SettingKind::Choice(choices) => choices[0].value,
            };
            assert_eq!(d.set(spec.id, value), Err(Error::NotReady(spec.id)), "{:?}", spec.id);
        }
        // Page 1 known, page 3 (S/PDIF) not yet: the S/PDIF lock is unknown too.
        d.handle_input(0x01, &bytes(UA6_REPLIES[0]));
        d.handle_input(0x01, &bytes(UA6_REPLIES[1]));
        assert_eq!(d.set(Gain, 0), Err(Error::NotReady(Gain)));
        d.handle_input(0x01, &bytes(UA6_REPLIES[3]));
        assert!(d.set(Gain, 0).is_ok());
    }

    #[test]
    fn writes_match_the_official_app() {
        let mut d = UA6.open();
        read_all(d.as_mut(), &UA6_REPLIES);
        // `sys_control_command(setting, value)` from each control of `UA6Activity`.
        assert_eq!(only(d.set(Volume, 100)), frame40("AA 55 10 01 64 01", 0x8A));
        assert_eq!(only(d.set(Gain, 0)), frame40("AA 55 10 02 00 01", 0xED));
        assert_eq!(only(d.set(DigitalFilter, 4)), frame40("AA 55 10 03 04 01", 0xE8));
        // Balance: seek bar position − 12, as a signed byte.
        assert_eq!(only(d.set(Balance, -12)), frame40("AA 55 10 04 F4 01", 0xF7));
        assert_eq!(only(d.set(Balance, 12)), frame40("AA 55 10 04 0C 01", 0xDF));
        assert_eq!(only(d.set(ButtonFunction, 2)), frame40("AA 55 10 05 02 01", 0xE8));
        assert_eq!(only(d.set(ScreenBrightness, 10)), frame40("AA 55 10 06 0A 01", 0xDF));
        assert_eq!(only(d.set(ScreenRotation, 3)), frame40("AA 55 10 07 03 01", 0xE5));
        // Screensaver: (item + 1) × 15 s, or 0 for the last item ("Shut down").
        assert_eq!(only(d.set(ScreenTimeout, 45)), frame40("AA 55 10 09 2D 01", 0xB9));
        assert_eq!(only(d.set(ScreenTimeout, 0)), frame40("AA 55 10 09 00 01", 0xE6));
        assert_eq!(only(d.set(DacMode, 0)), frame40("AA 55 10 0A 00 01", 0xE5));
        assert_eq!(only(d.set(ThemeMode, 3)), frame40("AA 55 10 0C 03 01", 0xE0));
        assert_eq!(only(d.set(CoaxialOutput, 1)), frame40("AA 55 10 0B 01 01", 0xE3));
        assert_eq!(d.value(Volume), Some(100));
    }

    #[test]
    fn ua6_ii_writes_180_degrees_as_1() {
        let mut d = UA6_II.open();
        d.handle_input(0x01, &bytes("AA 55 20 01 00 03 00 00"));
        d.handle_input(0x01, &bytes("AA 55 22 05 0F 00 02 00"));
        assert_eq!(only(d.set(ScreenRotation, 1)), frame40("AA 55 10 07 01 01", 0xE7));
        assert_eq!(d.set(ScreenRotation, 2), Err(Error::OutOfRange { id: ScreenRotation, value: 2 }));
    }

    #[test]
    fn coaxial_output_locks_the_audio_settings_as_the_app_does() {
        let mut d = UA6.open();
        read_all(d.as_mut(), &UA6_REPLIES);
        only(d.set(CoaxialOutput, 1));
        let reason = "turn the coaxial (S/PDIF) output off first";
        for id in [Volume, Gain, DacMode, DigitalFilter, Balance] {
            assert_eq!(d.set(id, 0), Err(Error::NotAllowed { id, reason }), "{id:?}");
        }
        assert!(d.set(ScreenBrightness, 3).is_ok());
        only(d.set(CoaxialOutput, 0));
        assert!(d.set(Volume, 20).is_ok());
    }

    #[test]
    fn echoes_confirm_writes_and_stale_ones_are_ignored() {
        let mut d = UA6.open();
        read_all(d.as_mut(), &UA6_REPLIES);
        only(d.set(Volume, 50));
        only(d.set(Volume, 52));
        // The echo of the first write arrives late: it would roll the volume back.
        assert!(d.handle_input(0x01, &bytes("AA 55 10 01 32 01 00 00")).is_empty());
        assert_eq!(d.value(Volume), Some(52));
        // The echo of the last one confirms it.
        assert!(d.handle_input(0x01, &bytes("AA 55 10 01 34 01 00 00")).is_empty());
        // Later reports (presumably the device's own buttons) apply.
        assert_eq!(d.handle_input(0x01, &bytes("AA 55 10 01 30 01 00 00")), vec![setting(Volume, 48)]);
        assert_eq!(d.handle_input(0x01, &bytes("AA 55 10 04 FE 01 00 00")), vec![setting(Balance, -2)]);
        // Settings dacctl does not show (font 8, font colour 13) are ignored.
        assert!(d.handle_input(0x01, &bytes("AA 55 10 08 03 01 00 00")).is_empty());
        assert!(d.handle_input(0x01, &bytes("AA 55 10 0D 1F 01 00 00")).is_empty());
    }

    #[test]
    fn updater_acknowledgements_and_short_reports_are_ignored() {
        let mut d = UA6.open();
        // The app takes 00 00 in bytes 0–1 as the firmware updater's "ready".
        assert!(d.handle_input(0x01, &bytes("00 00 21 3A 01 03 FD 00")).is_empty());
        assert!(d.handle_input(0x01, &bytes("AA 55 21 3A")).is_empty());
        assert_eq!(d.value(Volume), None);
    }

    #[test]
    fn update_mode_version_stops_everything() {
        let mut d = UA6.open();
        let _ = d.init_requests();
        let updates = d.handle_input(0x01, &bytes("AA 55 20 FF FF FF 00 00"));
        assert!(matches!(updates.as_slice(), [Update::Warning(_)]), "{updates:?}");
        assert_eq!(d.firmware(), None);
        assert!(d.take_requests().is_empty(), "no page reads");
        assert!(d.init_requests().is_empty(), "not even on Re-read");
        // Nothing the device reports afterwards changes that.
        assert!(d.handle_input(0x01, &bytes(UA6_REPLIES[1])).is_empty());
        assert!(d.handle_input(0x01, &bytes(UA6_REPLIES[0])).is_empty());
        for spec in UA6.settings {
            assert!(matches!(d.set(spec.id, 0), Err(Error::NotAllowed { .. })), "{:?}", spec.id);
        }
    }

    #[test]
    fn replies_are_matched_by_page_whatever_the_report_id() {
        let d = UA6.open();
        let read = &d.init_requests()[0];
        assert!(read.is_reply(0x01, &bytes(UA6_REPLIES[0])));
        assert!(read.is_reply(0x02, &bytes(UA6_REPLIES[0])));
        assert!(!read.is_reply(0x01, &bytes(UA6_REPLIES[1])));
    }

    #[test]
    fn models_are_told_apart_by_product_string() {
        let find = |pid, name| {
            identify(&HidDeviceInfo { vendor_id: 0x20B1, product_id: pid, product_name: name }).map(|m| m.id)
        };
        for pid in [0x3039, 0x303A] {
            assert_eq!(find(pid, "Shanling UA6"), Some("shanling.ua6"));
            assert_eq!(find(pid, "Shanling UA6 II"), Some("shanling.ua6-ii"));
            assert_eq!(find(pid, "Shanling UA7"), None);
        }
        // Other XMOS devices are not SHANLING's.
        assert_eq!(find(0x3021, "Shanling UA6"), None);
        assert_eq!(find(0x0008, ""), None);
    }

    #[test]
    fn every_setting_has_a_field_and_a_page() {
        for profile in [&UA6_PROFILE, &UA6_II_PROFILE] {
            for spec in profile.model.settings {
                assert!(profile.fields.iter().any(|f| f.id == spec.id), "{}: {:?}", profile.model.id, spec.id);
                assert!(
                    profile.pages.iter().any(|p| p.values.contains(&Some(spec.id))),
                    "{}: {:?} is never read",
                    profile.model.id,
                    spec.id
                );
            }
            assert_eq!(profile.fields.len(), profile.model.settings.len(), "{}", profile.model.id);
        }
    }
}
