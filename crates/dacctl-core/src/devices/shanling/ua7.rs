//! SHANLING UA7, which the official app drives with its `Xi2Activity` screen (shared with another brand's
//! model, which dacctl leaves out).
//!
//! Spec: `docs/protocols/shanling/ua7.md`. The protocol is in [`super::aa55`].

use crate::driver::Driver;
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec};
use crate::transport::HidFilter;

use super::aa55::{Aa55Driver, Codec, FLAG_UA, Field, Page, Profile, REPORT_ID_UA};
use super::ua6::{BUTTON_FUNCTION, GAIN, PAGE_1, UA6_II_ROTATION, choice, field, spec};
use super::{PRODUCT_ID_UA7, VENDOR_ID};

/// The one PID the official app opens for the UA7 (`Xi2Activity.getDevice`).
const UA7_FILTERS: &[HidFilter] = &[HidFilter::product(VENDOR_ID, PRODUCT_ID_UA7)];

/// The app's "Tube Mode" switch: off is the transistor output stage, on the JAN6418 tubes.
const AMP_MODE: &[Choice] = &[choice(0, "transistor", "Transistor"), choice(1, "tube", "Tube")];

/// The ES9069's filters, named as in the official app (`getDigitalFilterList`), which numbers them F0 to F7.
const FILTERS: &[Choice] = &[
    choice(0, "minimum_phase", "Minimum Phase (F0)"),
    choice(1, "linear_apodizing", "Linear Phase Apodizing (F1)"),
    choice(2, "linear_fast", "Linear Phase Fast Roll-off (F2)"),
    choice(3, "linear_fast_low_ripple", "Linear Phase Fast Roll-off Low-ripple (F3)"),
    choice(4, "linear_slow", "Linear Phase Slow Roll-off (F4)"),
    choice(5, "minimum_fast", "Minimum Phase Fast Roll-off (F5)"),
    choice(6, "minimum_slow", "Minimum Phase Slow Roll-off (F6)"),
    choice(7, "minimum_slow_low_dispersion", "Minimum Phase Slow Roll-off Low Dispersion (F7)"),
];

/// Seconds, in the app's order: (item + 1) × 10 s, and 0 (the last item, "Shut down") turns the
/// screensaver off. The UA7 and UA1 II screens both count in 10-second steps.
pub(super) const SCREENSAVER_10S: &[Choice] = &[
    choice(10, "10s", "10 seconds"),
    choice(20, "20s", "20 seconds"),
    choice(30, "30s", "30 seconds"),
    choice(40, "40s", "40 seconds"),
    choice(50, "50s", "50 seconds"),
    choice(60, "60s", "60 seconds"),
    choice(0, "off", "Off"),
];

// In the official app's order. Font, firmware update and the DRE switch (hidden in the app) are left out
// (ua7.md).
const SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::AmpMode, "Amp Mode", SettingKind::Choice(AMP_MODE)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTERS)),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -12, max: 12, step: 1 }),
    spec(SettingId::ButtonFunction, "Button Function", SettingKind::Choice(BUTTON_FUNCTION)),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(UA6_II_ROTATION)),
    spec(SettingId::ScreenTimeout, "Screensaver", SettingKind::Choice(SCREENSAVER_10S)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 10, step: 1 }),
];

/// Setting numbers of the UA7 screen. 8 (font) and 21 (DRE) are not used.
const FIELDS: &[Field] = &[
    field(SettingId::Volume, 1, Codec::Unsigned),
    field(SettingId::Gain, 2, Codec::Flag),
    field(SettingId::DigitalFilter, 3, Codec::Unsigned),
    field(SettingId::Balance, 4, Codec::Signed),
    field(SettingId::ButtonFunction, 5, Codec::Unsigned),
    field(SettingId::ScreenBrightness, 6, Codec::Unsigned),
    field(SettingId::ScreenRotation, 7, Codec::Unsigned),
    field(SettingId::ScreenTimeout, 9, Codec::Unsigned),
    // The app shows the switch on only for exactly 1.
    field(SettingId::AmpMode, 11, Codec::Unsigned),
];

/// The official app also reads page 4 but does not use its reply; dacctl stops after page 3.
const PAGES: &[Page] = &[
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
    // Byte 3 is the font, byte 4 unknown (the app only logs it), byte 6 the hidden DRE switch.
    Page { number: 3, values: [None, None, Some(SettingId::AmpMode), None] },
];

static PROFILE: Profile =
    Profile { model: &UA7, report_id: REPORT_ID_UA, flag: FLAG_UA, pages: PAGES, fields: FIELDS, locks: &[] };

fn open() -> Box<dyn Driver> {
    Box::new(Aa55Driver::new(&PROFILE))
}

pub static UA7: DeviceModel = DeviceModel {
    id: "shanling.ua7",
    vendor: "SHANLING",
    name: "UA7",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling UA7"],
    name_filters: UA7_FILTERS,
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

    // Replies built from the official app's parser (`Xi2Activity.setVal`); see `aa55_testing`.
    const REPLIES: [&str; 4] = [
        // Version 01.00.05.
        "AA 55 20 01 00 05 00 00",
        // Volume 45, high gain, filter F6, balance R2.
        "AA 55 21 2D 01 06 02 00",
        // Brightness 7, screensaver 20 s, rotation 180° (1), button function 2.
        "AA 55 22 07 14 01 02 00",
        // Font 3, an unknown byte, tube mode on, DRE on.
        "AA 55 23 03 05 01 01 00",
    ];

    #[test]
    fn reads_the_pages_one_after_another() {
        let mut d = UA7.open();
        let init = d.init_requests();
        assert_eq!(init.len(), 1, "page 1 waits for the version reply");
        assert_eq!(sent(&init[0]), (0x01, frame40("AA 55 10 FF 00 01", 0xF0)));
        assert_eq!((init[0].timeout_ms, init[0].retries, init[0].settle_ms), (1000, 1, 500));

        // `Xi2Activity` reads page 0 on connecting and each next page 500 ms after a reply.
        let frames = read_all(d.as_mut(), &REPLIES);
        assert_eq!(
            frames,
            vec![
                frame40("AA 55 10 FF 00 01", 0xF0),
                frame40("AA 55 10 FF 01 01", 0xEF),
                frame40("AA 55 10 FF 02 01", 0xEE),
                frame40("AA 55 10 FF 03 01", 0xED),
            ]
        );
        assert_eq!(d.firmware(), Some("01.00.05"));
        let values: Vec<_> = UA7.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            vec![
                (Volume, Some(45)),
                (Gain, Some(1)),
                (AmpMode, Some(1)),
                (DigitalFilter, Some(6)),
                (Balance, Some(2)),
                (ButtonFunction, Some(2)),
                (ScreenRotation, Some(1)),
                (ScreenTimeout, Some(20)),
                (ScreenBrightness, Some(7)),
            ]
        );
    }

    #[test]
    fn page_replies_report_their_settings() {
        let mut d = UA7.open();
        assert_eq!(d.handle_input(0x01, &bytes(REPLIES[0])), vec![Update::Firmware("01.00.05".into())]);
        assert_eq!(
            d.handle_input(0x01, &bytes(REPLIES[1])),
            vec![setting(Volume, 45), setting(Gain, 1), setting(DigitalFilter, 6), setting(Balance, 2)]
        );
        assert_eq!(
            d.handle_input(0x01, &bytes(REPLIES[2])),
            vec![
                setting(ScreenBrightness, 7),
                setting(ScreenTimeout, 20),
                setting(ScreenRotation, 1),
                setting(ButtonFunction, 2)
            ]
        );
        // Only the tube switch of page 3 is used.
        assert_eq!(d.handle_input(0x01, &bytes(REPLIES[3])), vec![setting(AmpMode, 1)]);
        assert_eq!(d.handle_input(0x01, &bytes("AA 55 23 00 00 00 01 00")), vec![setting(AmpMode, 0)]);
    }

    #[test]
    fn nothing_is_written_before_it_was_read() {
        let mut d = UA7.open();
        for spec in UA7.settings {
            let value = match spec.kind {
                SettingKind::Range { min, .. } => min,
                SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                SettingKind::Toggle => 0,
                SettingKind::Choice(choices) => choices[0].value,
            };
            assert_eq!(d.set(spec.id, value), Err(Error::NotReady(spec.id)), "{:?}", spec.id);
        }
        d.handle_input(0x01, &bytes(REPLIES[0]));
        d.handle_input(0x01, &bytes(REPLIES[1]));
        assert!(d.set(Gain, 0).is_ok());
        assert_eq!(d.set(AmpMode, 0), Err(Error::NotReady(AmpMode)), "page 3 not read yet");
        d.handle_input(0x01, &bytes(REPLIES[3]));
        assert!(d.set(AmpMode, 0).is_ok());
    }

    #[test]
    fn writes_match_the_official_app() {
        let mut d = UA7.open();
        read_all(d.as_mut(), &REPLIES);
        // `Xi2Activity.sys_control_command(setting, value)` from each control.
        // Volume seek bar (max 100).
        assert_eq!(only(d.set(Volume, 100)), frame40("AA 55 10 01 64 01", 0x8A));
        // Gain and tube switches: the opposite of the switch's state.
        assert_eq!(only(d.set(Gain, 0)), frame40("AA 55 10 02 00 01", 0xED));
        assert_eq!(only(d.set(AmpMode, 0)), frame40("AA 55 10 0B 00 01", 0xE4));
        assert_eq!(only(d.set(AmpMode, 1)), frame40("AA 55 10 0B 01 01", 0xE3));
        // Filter list item.
        assert_eq!(only(d.set(DigitalFilter, 7)), frame40("AA 55 10 03 07 01", 0xE5));
        // Balance: seek bar position − 12, as a signed byte.
        assert_eq!(only(d.set(Balance, -12)), frame40("AA 55 10 04 F4 01", 0xF7));
        assert_eq!(only(d.set(Balance, 12)), frame40("AA 55 10 04 0C 01", 0xDF));
        assert_eq!(only(d.set(ButtonFunction, 0)), frame40("AA 55 10 05 00 01", 0xEA));
        assert_eq!(only(d.set(ButtonFunction, 1)), frame40("AA 55 10 05 01 01", 0xE9));
        assert_eq!(only(d.set(ScreenRotation, 0)), frame40("AA 55 10 07 00 01", 0xE8));
        // Screensaver: (item + 1) × 10 s on the UA7, or 0 for the last item ("Shut down").
        assert_eq!(only(d.set(ScreenTimeout, 10)), frame40("AA 55 10 09 0A 01", 0xDC));
        assert_eq!(only(d.set(ScreenTimeout, 60)), frame40("AA 55 10 09 3C 01", 0xAA));
        assert_eq!(only(d.set(ScreenTimeout, 0)), frame40("AA 55 10 09 00 01", 0xE6));
        assert_eq!(only(d.set(ScreenBrightness, 10)), frame40("AA 55 10 06 0A 01", 0xDF));
        assert_eq!(d.value(AmpMode), Some(1));
    }

    #[test]
    fn values_the_app_does_not_offer_are_refused() {
        let mut d = UA7.open();
        read_all(d.as_mut(), &REPLIES);
        for (id, bad) in [(ScreenTimeout, 15), (ScreenRotation, 2), (DigitalFilter, 8), (AmpMode, 2), (Volume, 101)] {
            assert_eq!(d.set(id, bad), Err(Error::OutOfRange { id, value: bad }), "{id:?}");
        }
        // Not on the UA7 screen.
        assert_eq!(d.set(Dre, 1), Err(Error::Unsupported(Dre)));
        assert_eq!(d.set(CoaxialOutput, 1), Err(Error::Unsupported(CoaxialOutput)));
    }

    #[test]
    fn echoes_apply_except_for_settings_left_out() {
        let mut d = UA7.open();
        read_all(d.as_mut(), &REPLIES);
        only(d.set(AmpMode, 0));
        // The echo of the write confirms it.
        assert!(d.handle_input(0x01, &bytes("AA 55 10 0B 00 01 00 00")).is_empty());
        // Later reports (presumably the device's own menu) apply.
        assert_eq!(d.handle_input(0x01, &bytes("AA 55 10 0B 01 01 00 00")), vec![setting(AmpMode, 1)]);
        assert_eq!(d.handle_input(0x01, &bytes("AA 55 10 09 32 01 00 00")), vec![setting(ScreenTimeout, 50)]);
        // Font (8) and DRE (21, 0x15) are not shown.
        assert!(d.handle_input(0x01, &bytes("AA 55 10 08 02 01 00 00")).is_empty());
        assert!(d.handle_input(0x01, &bytes("AA 55 10 15 01 01 00 00")).is_empty());
    }

    #[test]
    fn update_mode_version_stops_everything() {
        let mut d = UA7.open();
        let _ = d.init_requests();
        let updates = d.handle_input(0x01, &bytes("AA 55 20 FF FF FF 00 00"));
        assert!(matches!(updates.as_slice(), [Update::Warning(_)]), "{updates:?}");
        assert!(d.take_requests().is_empty());
        assert!(d.init_requests().is_empty());
        assert!(matches!(d.set(Volume, 0), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn is_found_by_its_pid_and_product_string() {
        let find = |pid, name| {
            identify(&HidDeviceInfo { vendor_id: 0x20B1, product_id: pid, product_name: name }).map(|m| m.id)
        };
        assert_eq!(find(0x3021, "Shanling UA7"), Some("shanling.ua7"));
        assert_eq!(find(0x3021, " shanling ua7 "), Some("shanling.ua7"));
        assert_eq!(find(0x3039, "Shanling UA7"), None);
        assert_eq!(find(0x3021, "Shanling UA6"), None);
        // The app's other model on this screen has another vendor id.
        assert_eq!(
            identify(&HidDeviceInfo { vendor_id: 0x26B6, product_id: 0x60C1, product_name: "ONIX XI2" }).map(|m| m.id),
            None
        );
    }

    #[test]
    fn every_setting_has_a_field_and_a_page() {
        for spec in UA7.settings {
            assert!(FIELDS.iter().any(|f| f.id == spec.id), "{:?}", spec.id);
            assert!(PAGES.iter().any(|p| p.values.contains(&Some(spec.id))), "{:?} is never read", spec.id);
        }
        assert_eq!(FIELDS.len(), UA7.settings.len());
    }
}
