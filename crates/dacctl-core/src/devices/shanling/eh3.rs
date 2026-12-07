//! SHANLING EH3, which the official app drives with its own screen (`EH3_USBActivity` and
//! `EH3Manager`, whose item numbers differ from the H7 screen's).
//!
//! Spec: `docs/protocols/shanling/eh3.md`. The protocol is in [`super::c7a3`].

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

/// The app's three gain buttons.
const GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];

/// Names as in the official app, in its order.
const FILTER_CHOICES: &[Choice] = &[
    choice(0, "minimum_phase", "Minimum Phase"),
    choice(1, "linear_apodizing", "Linear Phase Apodizing"),
    choice(2, "linear_fast", "Linear Phase Fast Roll-off"),
    choice(3, "linear_slow", "Linear Phase Slow Roll-off"),
    choice(4, "minimum_fast", "Minimum Phase Fast Roll-off"),
    choice(5, "minimum_slow", "Minimum Phase Slow Roll-off"),
    choice(6, "minimum_slow_low_dispersion", "Minimum Phase Slow Roll-off Low Dispersion"),
];

// In the official app's order. SRC, play mode, output selection, SyncLink and the I2S input mode (between
// the balance and the brightness) are left out (eh3.md).
const SETTINGS: &[SettingSpec] = &[
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 100, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(FILTER_CHOICES)),
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -10, max: 10, step: 1 }),
    // The app's slider stops at 9 (its + button can send 10).
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 9, step: 1 }),
];

/// Item numbers of this screen (`EH3Manager.InfoType`). 6 (SyncLink), 7 (play mode), 8 (SRC),
/// 10 (output selection) and 11 (I2S input mode) are not used.
const ITEMS: &[Item] = &[
    item(SettingId::Volume, 0x01),
    item(SettingId::DigitalFilter, 0x02),
    item(SettingId::Gain, 0x03),
    BALANCE,
    item(SettingId::ScreenBrightness, 0x09),
];

static PROFILE: Profile = Profile {
    model: &EH3,
    items: ITEMS,
    // Item 12 (`DAC_VOLUME`) also reports the volume. The app reads it with item 0F, whose reply its own
    // parser ignores (it takes items 1–12 only).
    dac_volume: 0x0C,
    // Volume, filter, gain, balance left and right, SyncLink.
    f0: [
        Slot::Value(SettingId::Volume),
        Slot::Value(SettingId::DigitalFilter),
        Slot::Value(SettingId::Gain),
        Slot::Balance,
        Slot::Unused,
        Slot::Unused,
    ],
    // Play mode, SRC, brightness, output, I2S input mode; byte 7 unused.
    f1: [
        Slot::Unused,
        Slot::Unused,
        Slot::Value(SettingId::ScreenBrightness),
        Slot::Unused,
        Slot::Unused,
        Slot::Unused,
    ],
};

fn open() -> Box<dyn Driver> {
    Box::new(C7a3Driver::new(&PROFILE))
}

pub static EH3: DeviceModel = DeviceModel {
    id: "shanling.eh3",
    vendor: "SHANLING",
    name: "EH3",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling EH3"],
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

    // Input reports below are built from the official app's parser (`EH3Manager.usbCallBack`, read from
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

    /// Volume 30, filter 6, low gain, balance L10, SyncLink on.
    const F0: &str = "C7 F0 1E 06 00 0A 00 01";
    /// Play mode 1, SRC 3, brightness 5, output 2 (headphone), I2S mode 0.
    const F1: &str = "C7 F1 01 03 05 02 00 00";

    #[test]
    fn reads_the_version_then_f0_and_f1() {
        let mut d = EH3.open();
        // `EH3_USBActivity.sendCommand`: getInfoType(5), 100 ms, getInfoType(13), 100 ms, getInfoType(14),
        // which `EH3Manager` sends as items 05, F0 and F1.
        let frames: Vec<_> = d
            .init_requests()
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
        assert_eq!(
            d.handle_input(0, &bytes(F0)),
            vec![setting(Volume, 30), setting(DigitalFilter, 6), setting(Gain, 0), setting(Balance, -10)]
        );
        assert_eq!(d.handle_input(0, &bytes(F1)), vec![setting(ScreenBrightness, 5)]);
        assert!(EH3.settings.iter().all(|s| d.value(s.id).is_some()));
    }

    #[test]
    fn writes_match_the_official_app() {
        let mut d = EH3.open();
        d.handle_input(0, &bytes(F0));
        d.handle_input(0, &bytes(F1));
        // `EH3Manager.setInfoType(item, value)` from each control of `EH3_USBActivity`.
        assert_eq!(only(d.set(Volume, 64)), "C7 A3 01 40 00 00 00 00");
        assert_eq!(only(d.set(DigitalFilter, 3)), "C7 A3 02 03 00 00 00 00");
        // Gain buttons: left 0, centre 1, right 2.
        assert_eq!(only(d.set(Gain, 2)), "C7 A3 03 02 00 00 00 00");
        // Balance: seek bar position − 10.
        assert_eq!(only(d.set(Balance, 10)), "C7 A3 04 00 0A 00 00 00");
        assert_eq!(d.set(Balance, -11), Err(Error::OutOfRange { id: Balance, value: -11 }));
        assert_eq!(only(d.set(ScreenBrightness, 9)), "C7 A3 09 09 00 00 00 00");
        assert_eq!(d.set(ScreenBrightness, 10), Err(Error::OutOfRange { id: ScreenBrightness, value: 10 }));
    }

    #[test]
    fn single_item_reports_use_the_eh3_numbers() {
        let mut d = EH3.open();
        d.handle_input(0, &bytes(F0));
        d.handle_input(0, &bytes(F1));
        assert_eq!(d.handle_input(0, &bytes("C7 A3 09 02 00 00 00 00")), vec![setting(ScreenBrightness, 2)]);
        // Item 12 is the DAC volume here (the battery on the H7 screen).
        assert_eq!(d.handle_input(0, &bytes("C7 A3 0C 3C 00 00 00 00")), vec![setting(Volume, 60)]);
        // SyncLink, play mode, SRC, output, I2S mode and item 15 are ignored.
        for report in ["06 01", "07 02", "08 01", "0A 00", "0B 03", "0F 20"] {
            let report = format!("C7 A3 {report} 00 00 00 00");
            assert!(d.handle_input(0, &bytes(&report)).is_empty(), "{report}");
        }
        assert_eq!(d.value(Volume), Some(60));
    }
}
