//! SHANLING UA1 II, which the official app drives with its `UA1SecActivity` screen.
//!
//! Spec: `docs/protocols/shanling/ua1-ii.md`. The protocol is in [`super::aa55`].

use crate::driver::Driver;
use crate::model::{DeviceModel, SettingId, SettingKind, SettingSpec};
use crate::transport::HidFilter;

use super::aa55::{Aa55Driver, Codec, FLAG_UA, Field, Page, Profile, REPORT_ID_UA};
use super::ua6::{FILTERS, GAIN, PAGE_1, UA6_ROTATION, field, spec};
use super::ua7::SCREENSAVER_10S;
use super::{PRODUCT_ID_UA1_II, VENDOR_ID};

/// The one PID the official app opens for the UA1 II (`UA1SecActivity.getDevice`).
const UA1_II_FILTERS: &[HidFilter] = &[HidFilter::product(VENDOR_ID, PRODUCT_ID_UA1_II)];

// In the official app's order. The screen offset is left out (ua1-ii.md); the app hides the firmware
// update. The CS43131 filters and the four rotations are those of the UA6 screen.
const SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTERS)),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -12, max: 12, step: 1 }),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(UA6_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screensaver", SettingKind::Choice(SCREENSAVER_10S)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 10, step: 1 }),
];

/// Setting numbers of the UA1 II screen. 21 (screen offset) is not used.
const FIELDS: &[Field] = &[
    field(SettingId::Volume, 1, Codec::Unsigned),
    field(SettingId::Gain, 2, Codec::Flag),
    field(SettingId::DigitalFilter, 3, Codec::Unsigned),
    field(SettingId::Balance, 4, Codec::Signed),
    field(SettingId::ScreenBrightness, 6, Codec::Unsigned),
    field(SettingId::ScreenRotation, 7, Codec::Unsigned),
    field(SettingId::ScreenTimeout, 9, Codec::Unsigned),
];

/// The official app goes on to page 3 (only the screen offset) and page 4 (not used); dacctl stops after
/// page 2.
const PAGES: &[Page] = &[
    PAGE_1,
    // Byte 6 is not used.
    Page {
        number: 2,
        values: [
            Some(SettingId::ScreenBrightness),
            Some(SettingId::ScreenTimeout),
            Some(SettingId::ScreenRotation),
            None,
        ],
    },
];

static PROFILE: Profile =
    Profile { model: &UA1_II, report_id: REPORT_ID_UA, flag: FLAG_UA, pages: PAGES, fields: FIELDS, locks: &[] };

fn open() -> Box<dyn Driver> {
    Box::new(Aa55Driver::new(&PROFILE))
}

pub static UA1_II: DeviceModel = DeviceModel {
    id: "shanling.ua1-ii",
    vendor: "SHANLING",
    name: "UA1 II",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling UA1 II"],
    name_filters: UA1_II_FILTERS,
    settings: SETTINGS,
    eq: None,
    open,
};

#[cfg(test)]
mod tests {
    use super::super::aa55_testing::{bytes, frame40, only, read_all, sent};
    use super::*;
    use crate::driver::{Error, Update};
    use crate::{HidDeviceInfo, identify};
    use SettingId::*;

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    // Replies built from the official app's parser (`UA1SecActivity.setVal`); see `aa55_testing`.
    const REPLIES: [&str; 3] = [
        // Version 01.00.02.
        "AA 55 20 01 00 02 00 00",
        // Volume 30, low gain, filter F2, balance L4.
        "AA 55 21 1E 00 02 FC 00",
        // Brightness 4, screensaver 40 s, rotation 270°, an unused byte.
        "AA 55 22 04 28 03 09 00",
    ];

    #[test]
    fn reads_the_version_and_pages_1_and_2() {
        let mut d = UA1_II.open();
        let init = d.init_requests();
        assert_eq!(sent(&init[0]), (0x01, frame40("AA 55 10 FF 00 01", 0xF0)));
        let frames = read_all(d.as_mut(), &REPLIES);
        assert_eq!(
            frames,
            vec![
                frame40("AA 55 10 FF 00 01", 0xF0),
                frame40("AA 55 10 FF 01 01", 0xEF),
                frame40("AA 55 10 FF 02 01", 0xEE),
            ],
            "page 3 carries only the screen offset, which dacctl leaves out"
        );
        assert_eq!(d.firmware(), Some("01.00.02"));
        let values: Vec<_> = UA1_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            vec![
                (Volume, Some(30)),
                (Gain, Some(0)),
                (DigitalFilter, Some(2)),
                (Balance, Some(-4)),
                (ScreenRotation, Some(3)),
                (ScreenTimeout, Some(40)),
                (ScreenBrightness, Some(4)),
            ]
        );
    }

    #[test]
    fn page_replies_report_their_settings() {
        let mut d = UA1_II.open();
        assert_eq!(d.handle_input(0x01, &bytes(REPLIES[0])), vec![Update::Firmware("01.00.02".into())]);
        assert_eq!(
            d.handle_input(0x01, &bytes(REPLIES[2])),
            vec![setting(ScreenBrightness, 4), setting(ScreenTimeout, 40), setting(ScreenRotation, 3)]
        );
        // Page 3 (screen offset 50–60) is not used.
        assert!(d.handle_input(0x01, &bytes("AA 55 23 37 00 00 00 00")).is_empty());
    }

    #[test]
    fn nothing_is_written_before_it_was_read() {
        let mut d = UA1_II.open();
        for spec in UA1_II.settings {
            let value = match spec.kind {
                SettingKind::Range { min, .. } => min,
                SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                SettingKind::Toggle => 0,
                SettingKind::Choice(choices) => choices[0].value,
            };
            assert_eq!(d.set(spec.id, value), Err(Error::NotReady(spec.id)), "{:?}", spec.id);
        }
        d.handle_input(0x01, &bytes(REPLIES[1]));
        assert!(d.set(Volume, 10).is_ok());
        assert_eq!(d.set(ScreenBrightness, 3), Err(Error::NotReady(ScreenBrightness)));
    }

    #[test]
    fn writes_match_the_official_app() {
        let mut d = UA1_II.open();
        read_all(d.as_mut(), &REPLIES);
        // `UA1SecActivity.sys_control_command(setting, value)` from each control.
        assert_eq!(only(d.set(Volume, 0)), frame40("AA 55 10 01 00 01", 0xEE));
        assert_eq!(only(d.set(Volume, 100)), frame40("AA 55 10 01 64 01", 0x8A));
        assert_eq!(only(d.set(Gain, 1)), frame40("AA 55 10 02 01 01", 0xEC));
        assert_eq!(only(d.set(DigitalFilter, 4)), frame40("AA 55 10 03 04 01", 0xE8));
        assert_eq!(only(d.set(Balance, -12)), frame40("AA 55 10 04 F4 01", 0xF7));
        // Rotation buttons 0°, 90°, 180°, 270° send 0 to 3.
        assert_eq!(only(d.set(ScreenRotation, 1)), frame40("AA 55 10 07 01 01", 0xE7));
        assert_eq!(only(d.set(ScreenRotation, 2)), frame40("AA 55 10 07 02 01", 0xE6));
        // Screensaver: (item + 1) × 10 s, or 0 for the last item ("Shut down").
        assert_eq!(only(d.set(ScreenTimeout, 30)), frame40("AA 55 10 09 1E 01", 0xC8));
        assert_eq!(only(d.set(ScreenTimeout, 0)), frame40("AA 55 10 09 00 01", 0xE6));
        assert_eq!(only(d.set(ScreenBrightness, 5)), frame40("AA 55 10 06 05 01", 0xE4));
        assert_eq!(d.value(ScreenRotation), Some(2));
    }

    #[test]
    fn settings_of_other_screens_are_not_offered() {
        let mut d = UA1_II.open();
        read_all(d.as_mut(), &REPLIES);
        // No button function on the UA1 II screen (the app ignores reports of setting 5).
        assert_eq!(d.set(ButtonFunction, 0), Err(Error::Unsupported(ButtonFunction)));
        assert_eq!(d.set(ScreenTimeout, 45), Err(Error::OutOfRange { id: ScreenTimeout, value: 45 }));
        assert!(d.handle_input(0x01, &bytes("AA 55 10 05 01 01 00 00")).is_empty());
        // Screen offset (21, 0x15) reports are not shown either.
        assert!(d.handle_input(0x01, &bytes("AA 55 10 15 37 01 00 00")).is_empty());
        assert_eq!(d.handle_input(0x01, &bytes("AA 55 10 07 00 01 00 00")), vec![setting(ScreenRotation, 0)]);
    }

    #[test]
    fn is_found_by_its_pid_and_product_string() {
        let find = |pid, name| {
            identify(&HidDeviceInfo { vendor_id: 0x20B1, product_id: pid, product_name: name }).map(|m| m.id)
        };
        assert_eq!(find(0x3033, "Shanling UA1 II"), Some("shanling.ua1-ii"));
        assert_eq!(find(0x3033, "Shanling UA1"), None);
        assert_eq!(find(0x302F, "Shanling UA1 II"), None);
    }

    #[test]
    fn every_setting_has_a_field_and_a_page() {
        for spec in UA1_II.settings {
            assert!(FIELDS.iter().any(|f| f.id == spec.id), "{:?}", spec.id);
            assert!(PAGES.iter().any(|p| p.values.contains(&Some(spec.id))), "{:?} is never read", spec.id);
        }
        assert_eq!(FIELDS.len(), UA1_II.settings.len());
    }
}
