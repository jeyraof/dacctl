//! SHANLING H0, which the official app drives with its own screen (`H0Activity` and `H0Manager`).
//!
//! Spec: `docs/protocols/shanling/h0.md`. The protocol is in [`super::c7a3`].

use crate::driver::Driver;
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidFilter;

use super::c7a3::{BALANCE, C7a3Driver, Codec, Item, Profile, Slot};
use super::{PRODUCT_ID_H_SERIES, VENDOR_ID};

const FILTERS: &[HidFilter] = &[HidFilter::product(VENDOR_ID, PRODUCT_ID_H_SERIES)];

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const fn item(id: SettingId, number: u8) -> Item {
    Item { id, number, codec: Codec::Byte }
}

/// The app's gain switch reads Low when off and High when on.
const GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// Names as in the official app, which numbers them F0 to F4.
const FILTER_CHOICES: &[Choice] = &[
    choice(0, "sharp", "Sharp Roll-off (F0)"),
    choice(1, "slow", "Slow Roll-off (F1)"),
    choice(2, "low_delay_sharp", "Low Delay Sharp Roll-off (F2)"),
    choice(3, "low_delay_slow", "Low Delay Slow Roll-off (F3)"),
    choice(4, "nos", "Non Oversampling (F4)"),
];

const ROTATION: &[Choice] = &[choice(0, "deg_0", "0°"), choice(1, "deg_180", "180°")];

/// Seconds, in the app's order; 0 is the last item ("Shut down").
const SCREENSAVER: &[Choice] = &[
    choice(15, "15s", "15 seconds"),
    choice(30, "30s", "30 seconds"),
    choice(45, "45s", "45 seconds"),
    choice(60, "60s", "60 seconds"),
    choice(0, "off", "Off"),
];

// In the official app's order.
const SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTER_CHOICES)),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -12, max: 12, step: 1 }),
    spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(ROTATION)),
    spec(SettingId::ScreenTimeout, "Screensaver", SettingKind::Choice(SCREENSAVER)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 10, step: 1 }),
];

/// Item numbers of this screen (`H0Manager.InfoType`).
const ITEMS: &[Item] = &[
    item(SettingId::Volume, 0x01),
    item(SettingId::DigitalFilter, 0x02),
    item(SettingId::Gain, 0x03),
    BALANCE,
    item(SettingId::ScreenBrightness, 0x06),
    item(SettingId::ScreenRotation, 0x07),
    item(SettingId::ScreenTimeout, 0x08),
];

static PROFILE: Profile = Profile {
    model: &H0,
    items: ITEMS,
    // Item 15 (`DAC_VOLUME`) also reports the volume.
    dac_volume: 0x0F,
    // Volume, filter, gain, balance left and right, screensaver seconds.
    f0: [
        Slot::Value(SettingId::Volume),
        Slot::Value(SettingId::DigitalFilter),
        Slot::Value(SettingId::Gain),
        Slot::Balance,
        Slot::Unused,
        Slot::Value(SettingId::ScreenTimeout),
    ],
    // Brightness and rotation; the app reads nothing more.
    f1: [
        Slot::Value(SettingId::ScreenBrightness),
        Slot::Value(SettingId::ScreenRotation),
        Slot::Unused,
        Slot::Unused,
        Slot::Unused,
        Slot::Unused,
    ],
};

fn open() -> Box<dyn Driver> {
    Box::new(C7a3Driver::new(&PROFILE))
}

pub static H0: DeviceModel = DeviceModel {
    id: "shanling.h0",
    vendor: "SHANLING",
    name: "H0",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling H0"],
    name_filters: FILTERS,
    settings: SETTINGS,
    eq: None,
    open,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::{Error, Update};
    use crate::transport::{Packet, Request};
    use SettingId::*;

    // Input reports below are built from the official app's parser (`H0Manager.usbCallBack`, read from
    // its bytecode). No real device has been seen.

    fn bytes(hex: &str) -> Vec<u8> {
        hex.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn only(requests: Result<Vec<Request>, Error>) -> String {
        let requests = requests.expect("set should succeed");
        assert_eq!(requests.len(), 1);
        assert!(requests[0].reply.is_none());
        match &requests[0].packet {
            Packet::HidOutput { report_id: 0, data } => {
                data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
            }
            other => panic!("unexpected packet {other:?}"),
        }
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    /// Volume 35, filter F4, high gain, balance R2, screensaver 45 s.
    const F0: &str = "C7 F0 23 04 01 00 02 2D";
    /// Brightness 4, rotation 0°.
    const F1: &str = "C7 F1 04 00 00 00 00 00";

    #[test]
    fn reads_the_version_then_f0_and_f1() {
        let mut d = H0.open();
        let init = d.init_requests();
        // `H0Activity.sendCommand`: getInfoType(5), 100 ms, getInfoType(17), 100 ms, getInfoType(18).
        let frames: Vec<_> = init
            .iter()
            .map(|r| match &r.packet {
                Packet::HidOutput { data, .. } => data.clone(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            frames,
            [bytes("C7 A3 05 00 00 00 00 00"), bytes("C7 A3 F0 00 00 00 00 00"), bytes("C7 A3 F1 00 00 00 00 00")]
        );
        assert_eq!(d.handle_input(0, &bytes("C7 A3 05 01 02 00 00 00")), vec![Update::Firmware("1.2".into())]);
        assert_eq!(
            d.handle_input(0, &bytes(F0)),
            vec![
                setting(Volume, 35),
                setting(DigitalFilter, 4),
                setting(Gain, 1),
                setting(Balance, 2),
                setting(ScreenTimeout, 45)
            ]
        );
        assert_eq!(d.handle_input(0, &bytes(F1)), vec![setting(ScreenBrightness, 4), setting(ScreenRotation, 0)]);
        assert!(H0.settings.iter().all(|s| d.value(s.id).is_some()));
    }

    #[test]
    fn writes_match_the_official_app() {
        let mut d = H0.open();
        d.handle_input(0, &bytes(F0));
        d.handle_input(0, &bytes(F1));
        // `H0Manager.setInfoType(item, value)` from each control of `H0Activity`.
        assert_eq!(only(d.set(Volume, 100)), "C7 A3 01 64 00 00 00 00");
        assert_eq!(only(d.set(DigitalFilter, 0)), "C7 A3 02 00 00 00 00 00");
        // The gain switch: `setInfoType(3, selected ? 0 : 1)`.
        assert_eq!(only(d.set(Gain, 0)), "C7 A3 03 00 00 00 00 00");
        assert_eq!(only(d.set(Balance, -4)), "C7 A3 04 04 00 00 00 00");
        assert_eq!(only(d.set(ScreenBrightness, 10)), "C7 A3 06 0A 00 00 00 00");
        assert_eq!(only(d.set(ScreenRotation, 1)), "C7 A3 07 01 00 00 00 00");
        // Screensaver: (position + 1) × 15 s, or 0 for the last item.
        assert_eq!(only(d.set(ScreenTimeout, 60)), "C7 A3 08 3C 00 00 00 00");
        assert_eq!(only(d.set(ScreenTimeout, 0)), "C7 A3 08 00 00 00 00 00");
        assert_eq!(d.set(ScreenTimeout, 10), Err(Error::OutOfRange { id: ScreenTimeout, value: 10 }));
        assert_eq!(d.set(Gain, 2), Err(Error::OutOfRange { id: Gain, value: 2 }));
    }

    #[test]
    fn single_item_reports_use_the_h0_numbers() {
        let mut d = H0.open();
        d.handle_input(0, &bytes(F0));
        d.handle_input(0, &bytes(F1));
        // Item 6 is the brightness here (SyncLink on the H7 screen), 7 the rotation, 8 the screensaver.
        assert_eq!(d.handle_input(0, &bytes("C7 A3 06 09 00 00 00 00")), vec![setting(ScreenBrightness, 9)]);
        assert_eq!(d.handle_input(0, &bytes("C7 A3 07 01 00 00 00 00")), vec![setting(ScreenRotation, 1)]);
        assert_eq!(d.handle_input(0, &bytes("C7 A3 08 0F 00 00 00 00")), vec![setting(ScreenTimeout, 15)]);
        assert_eq!(d.handle_input(0, &bytes("C7 A3 0F 50 00 00 00 00")), vec![setting(Volume, 80)]);
        // Items 9–14 mean nothing on the H0.
        assert!(d.handle_input(0, &bytes("C7 A3 0B 01 00 00 00 00")).is_empty());
    }
}
