//! SHANLING H7, H5 and H2, which the official app drives with one screen (`H7_USBControl` and
//! `H7Manager`), telling them apart by the product string (`isH7()`: H7 0, H5 2, H2 4).
//!
//! Spec: `docs/protocols/shanling/h7.md`, `h5.md`, `h2.md`. The protocol is in [`super::c7a3`].

use crate::driver::Driver;
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidFilter;

use super::c7a3::{BALANCE, C7a3Driver, Codec, Item, Profile, Slot};
use super::{PRODUCT_ID_H_SERIES, VENDOR_ID};

/// The PID the official app opens for every model of this screen (and for the H0, EH3, EH50 and UA1s).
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

/// The app's gain list ("Low gain", "Medium gain", "High gain").
const GAIN_3: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];
/// The H2's list leaves out "Medium gain".
const GAIN_2: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// The H7's and H5's filter list (`filter_ua_1` to `filter_ua_6`), which the app does not number.
const AKM_FILTERS: &[Choice] = &[
    choice(0, "sharp", "Sharp Roll-off"),
    choice(1, "slow", "Slow Roll-off"),
    choice(2, "short_delay_sharp", "Short Delay Sharp Roll-off"),
    choice(3, "short_delay_slow", "Short Delay Slow Roll-off"),
    choice(4, "super_slow", "Super Slow Roll-off"),
    choice(5, "low_dispersion", "Low Dispersion Short Delay"),
];

/// The H2's filter list, numbered F0 to F3 by the app.
const H2_FILTERS: &[Choice] = &[
    choice(0, "sharp", "Sharp Roll-off (F0)"),
    choice(1, "slow", "Slow Roll-off (F1)"),
    choice(2, "low_delay_sharp", "Low Delay Sharp Roll-off (F2)"),
    choice(3, "low_delay_slow", "Low Delay Slow Roll-off (F3)"),
];

/// The H5's "Single or Dual DAC" switch (item 13, which the app's code calls the tone).
const H5_DAC_MODE: &[Choice] = &[choice(0, "single", "Single DAC"), choice(1, "dual", "Dual DAC")];

/// The app's "Power saving shutdown" list, sent as the position in it.
const AUTO_POWER_OFF: &[Choice] = &[
    choice(0, "off", "Off"),
    choice(1, "15min", "15 minutes"),
    choice(2, "30min", "30 minutes"),
    choice(3, "1h", "1 hour"),
    choice(4, "2h", "2 hours"),
];

const ROTATION: &[Choice] = &[choice(0, "deg_0", "0°"), choice(1, "deg_180", "180°")];

/// The app's "Screen-off time" list, sent as the position in it.
const SCREEN_TIMEOUT: &[Choice] = &[
    choice(0, "always_on", "Always on"),
    choice(1, "10s", "10 seconds"),
    choice(2, "20s", "20 seconds"),
    choice(3, "30s", "30 seconds"),
    choice(4, "60s", "60 seconds"),
];

const fn volume(max: i32) -> SettingSpec {
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max, step: 1 })
}

const BALANCE_SPEC: SettingSpec =
    spec(SettingId::Balance, "Channel Balance", SettingKind::Range { min: -12, max: 12, step: 1 });
const AUTO_POWER_OFF_SPEC: SettingSpec =
    spec(SettingId::AutoPowerOff, "Auto Power Off", SettingKind::Choice(AUTO_POWER_OFF));
const ROTATION_SPEC: SettingSpec = spec(SettingId::ScreenRotation, "Screen Rotation", SettingKind::Choice(ROTATION));
const SCREEN_TIMEOUT_SPEC: SettingSpec =
    spec(SettingId::ScreenTimeout, "Screen Timeout", SettingKind::Choice(SCREEN_TIMEOUT));
const BRIGHTNESS: SettingSpec =
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Range { min: 0, max: 10, step: 1 });

// In the official app's order. Play mode and SyncLink (between the power-off timer and the screen
// settings) are left out (h7.md).

/// The app leaves the H7's volume slider at the layout's 0–99.
const H7_SETTINGS: &[SettingSpec] = &[
    volume(99),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN_3)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(AKM_FILTERS)),
    BALANCE_SPEC,
    AUTO_POWER_OFF_SPEC,
    ROTATION_SPEC,
    SCREEN_TIMEOUT_SPEC,
    BRIGHTNESS,
];

/// As the H7, with the volume to 100 and the DAC switch.
const H5_SETTINGS: &[SettingSpec] = &[
    volume(100),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN_3)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(AKM_FILTERS)),
    spec(SettingId::DacMode, "DAC Mode", SettingKind::Choice(H5_DAC_MODE)),
    BALANCE_SPEC,
    AUTO_POWER_OFF_SPEC,
    ROTATION_SPEC,
    SCREEN_TIMEOUT_SPEC,
    BRIGHTNESS,
];

const H2_SETTINGS: &[SettingSpec] = &[
    volume(100),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN_2)),
    spec(SettingId::DigitalFilter, "Digital Filter", SettingKind::Choice(H2_FILTERS)),
    BALANCE_SPEC,
    AUTO_POWER_OFF_SPEC,
    ROTATION_SPEC,
    SCREEN_TIMEOUT_SPEC,
    BRIGHTNESS,
];

/// Item numbers of this screen (`H7Manager.InfoType`). 6 (SyncLink), 7 (play mode), 12 (battery; the
/// XP10's headphone mode) and 14 are not used.
const H7_ITEMS: &[Item] = &[
    item(SettingId::Volume, 0x01),
    item(SettingId::DigitalFilter, 0x02),
    item(SettingId::Gain, 0x03),
    BALANCE,
    item(SettingId::AutoPowerOff, 0x08),
    item(SettingId::ScreenBrightness, 0x09),
    item(SettingId::ScreenRotation, 0x0A),
    item(SettingId::ScreenTimeout, 0x0B),
];

/// As the H7, and item 13 for the DAC switch.
const H5_ITEMS: &[Item] = &[
    item(SettingId::Volume, 0x01),
    item(SettingId::DigitalFilter, 0x02),
    item(SettingId::Gain, 0x03),
    BALANCE,
    item(SettingId::AutoPowerOff, 0x08),
    item(SettingId::ScreenBrightness, 0x09),
    item(SettingId::ScreenRotation, 0x0A),
    item(SettingId::ScreenTimeout, 0x0B),
    item(SettingId::DacMode, 0x0D),
];

/// Item 15 (`DAC_VOLUME`) also reports the volume.
const DAC_VOLUME: u8 = 0x0F;

/// Volume, filter, gain, balance left and right, screen-off time.
const F0: [Slot; 6] = [
    Slot::Value(SettingId::Volume),
    Slot::Value(SettingId::DigitalFilter),
    Slot::Value(SettingId::Gain),
    Slot::Balance,
    Slot::Unused,
    Slot::Value(SettingId::ScreenTimeout),
];

/// SyncLink, play mode, power-off timer, brightness, rotation, and the battery level at byte 7 (H7, H2).
const F1: [Slot; 6] = [
    Slot::Unused,
    Slot::Unused,
    Slot::Value(SettingId::AutoPowerOff),
    Slot::Value(SettingId::ScreenBrightness),
    Slot::Value(SettingId::ScreenRotation),
    Slot::Unused,
];

/// The H5 packs the battery level (high four bits) and the DAC switch (low four bits) into byte 7.
const H5_F1: [Slot; 6] = [
    Slot::Unused,
    Slot::Unused,
    Slot::Value(SettingId::AutoPowerOff),
    Slot::Value(SettingId::ScreenBrightness),
    Slot::Value(SettingId::ScreenRotation),
    Slot::LowNibble(SettingId::DacMode),
];

static H7_PROFILE: Profile = Profile { model: &H7, items: H7_ITEMS, dac_volume: DAC_VOLUME, f0: F0, f1: F1 };
static H5_PROFILE: Profile = Profile { model: &H5, items: H5_ITEMS, dac_volume: DAC_VOLUME, f0: F0, f1: H5_F1 };
static H2_PROFILE: Profile = Profile { model: &H2, items: H7_ITEMS, dac_volume: DAC_VOLUME, f0: F0, f1: F1 };

fn open_h7() -> Box<dyn Driver> {
    Box::new(C7a3Driver::new(&H7_PROFILE))
}

fn open_h5() -> Box<dyn Driver> {
    Box::new(C7a3Driver::new(&H5_PROFILE))
}

fn open_h2() -> Box<dyn Driver> {
    Box::new(C7a3Driver::new(&H2_PROFILE))
}

pub static H7: DeviceModel = DeviceModel {
    id: "shanling.h7",
    vendor: "SHANLING",
    name: "H7",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling H7"],
    name_filters: FILTERS,
    settings: H7_SETTINGS,
    eq: None,
    open: open_h7,
};

pub static H5: DeviceModel = DeviceModel {
    id: "shanling.h5",
    vendor: "SHANLING",
    name: "H5",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling H5"],
    name_filters: FILTERS,
    settings: H5_SETTINGS,
    eq: None,
    open: open_h5,
};

/// The app's constant for it is `SHANLING_H1U`; its product string is "Shanling H2".
pub static H2: DeviceModel = DeviceModel {
    id: "shanling.h2",
    vendor: "SHANLING",
    name: "H2",
    verified: false,
    hid_ids: &[],
    product_names: &["Shanling H2"],
    name_filters: FILTERS,
    settings: H2_SETTINGS,
    eq: None,
    open: open_h2,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::{Error, Update};
    use crate::transport::{Packet, Request};
    use SettingId::*;

    // Input reports below are built from the official app's parser (`H7Manager.usbCallBack`, read from
    // its bytecode: the jadx Java output garbles the balance test). No real device has been seen, so byte
    // 1 of single-item reports (A3 here) is an assumption; the app ignores it.

    /// Hex bytes, as the docs write them.
    fn bytes(hex: &str) -> Vec<u8> {
        hex.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn sent(request: &Request) -> Vec<u8> {
        match &request.packet {
            Packet::HidOutput { report_id: 0, data } => data.clone(),
            other => panic!("unexpected packet {other:?}"),
        }
    }

    fn only(requests: Result<Vec<Request>, Error>) -> String {
        let requests = requests.expect("set should succeed");
        assert_eq!(requests.len(), 1);
        assert!(requests[0].reply.is_none(), "writes are fire-and-forget, as in the official app");
        hex(&sent(&requests[0]))
    }

    fn hex(data: &[u8]) -> String {
        data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    /// Version 1.4.
    const VERSION: &str = "C7 A3 05 01 04 00 00 00";
    /// Volume 40, filter 2 (Short Delay Sharp), medium gain, balance L3, screen-off 30 s.
    const H7_F0: &str = "C7 F0 28 02 01 03 00 03";
    /// SyncLink off, play mode 0, power-off 30 min, brightness 6, rotation 180°, battery 4.
    const H7_F1: &str = "C7 F1 00 00 02 06 01 04";

    /// Reads a device the way a runner does, with the given replies.
    fn read_all(d: &mut dyn Driver, replies: &[&str]) -> Vec<String> {
        let mut frames = Vec::new();
        let mut queue = d.init_requests();
        queue.reverse();
        let mut replies = replies.iter();
        while let Some(request) = queue.pop() {
            frames.push(hex(&sent(&request)));
            if let Some(reply) = replies.next() {
                let reply = bytes(reply);
                assert!(request.is_reply(0, &reply), "{reply:02X?}");
                d.handle_input(0, &reply);
            }
            assert!(d.take_requests().is_empty());
        }
        frames
    }

    #[test]
    fn reads_the_version_then_f0_and_f1() {
        let mut d = H7.open();
        let init = d.init_requests();
        // `H7_USBControl.sendCommand`: getInfoType(5), 100 ms, getInfoType(17), 100 ms, getInfoType(18).
        assert_eq!(
            init.iter().map(|r| hex(&sent(r))).collect::<Vec<_>>(),
            ["C7 A3 05 00 00 00 00 00", "C7 A3 F0 00 00 00 00 00", "C7 A3 F1 00 00 00 00 00"]
        );
        for r in &init {
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 1, 100));
        }
        read_all(d.as_mut(), &[VERSION, H7_F0, H7_F1]);
        assert_eq!(d.firmware(), Some("1.4"));
        let values: Vec<_> = H7.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            vec![
                (Volume, Some(40)),
                (Gain, Some(1)),
                (DigitalFilter, Some(2)),
                (Balance, Some(-3)),
                (AutoPowerOff, Some(2)),
                (ScreenRotation, Some(1)),
                (ScreenTimeout, Some(3)),
                (ScreenBrightness, Some(6)),
            ]
        );
    }

    #[test]
    fn replies_are_matched_by_kind() {
        let d = H7.open();
        let init = d.init_requests();
        assert!(init[0].is_reply(0, &bytes(VERSION)));
        assert!(!init[0].is_reply(0, &bytes(H7_F0)));
        assert!(init[1].is_reply(0, &bytes(H7_F0)));
        assert!(!init[1].is_reply(0, &bytes(H7_F1)));
        assert!(init[2].is_reply(0, &bytes(H7_F1)));
        // Unnumbered reports only, starting with C7.
        assert!(!init[1].is_reply(1, &bytes(H7_F0)));
        assert!(!init[1].is_reply(0, &bytes("C6 F0 28 02 01 03 00 03")));
    }

    #[test]
    fn parameter_replies_report_their_settings() {
        let mut d = H7.open();
        assert_eq!(d.handle_input(0, &bytes(VERSION)), vec![Update::Firmware("1.4".into())]);
        assert_eq!(
            d.handle_input(0, &bytes(H7_F0)),
            vec![
                setting(Volume, 40),
                setting(DigitalFilter, 2),
                setting(Gain, 1),
                setting(Balance, -3),
                setting(ScreenTimeout, 3)
            ]
        );
        assert_eq!(
            d.handle_input(0, &bytes(H7_F1)),
            vec![setting(AutoPowerOff, 2), setting(ScreenBrightness, 6), setting(ScreenRotation, 1)]
        );
        // Balance R5 (left byte 0).
        assert!(d.handle_input(0, &bytes("C7 F0 28 02 01 00 05 03")).contains(&setting(Balance, 5)));
        // A beta firmware (byte 5 not 0); hex digits as the app's "%01x".
        assert_eq!(d.handle_input(0, &bytes("C7 A3 05 01 0B 01 00 00")), vec![Update::Firmware("1.b beta".into())]);
    }

    #[test]
    fn the_h5_packs_its_dac_switch_with_the_battery() {
        let mut d = H5.open();
        // Battery level 3 in the high four bits, dual DAC in the low four.
        assert_eq!(
            d.handle_input(0, &bytes("C7 F1 01 02 00 0A 00 31")),
            vec![
                setting(AutoPowerOff, 0),
                setting(ScreenBrightness, 10),
                setting(ScreenRotation, 0),
                setting(DacMode, 1)
            ]
        );
        // The H7 reads byte 7 as the battery level only.
        let mut h7 = H7.open();
        assert!(
            !h7.handle_input(0, &bytes("C7 F1 01 02 00 0A 00 31"))
                .iter()
                .any(|u| matches!(u, Update::Setting { id: DacMode, .. }))
        );
        assert_eq!(h7.value(DacMode), None);
        assert_eq!(h7.set(DacMode, 1), Err(Error::Unsupported(DacMode)));
        // Single-item report of item 13.
        assert_eq!(d.handle_input(0, &bytes("C7 A3 0D 00 00 00 00 00")), vec![setting(DacMode, 0)]);
    }

    #[test]
    fn nothing_is_written_before_it_was_read() {
        for model in [&H7, &H5, &H2] {
            let mut d = model.open();
            for spec in model.settings {
                let value = match spec.kind {
                    SettingKind::Range { min, .. } => min,
                    SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                    SettingKind::Toggle => 0,
                    SettingKind::Choice(choices) => choices[0].value,
                };
                assert_eq!(d.set(spec.id, value), Err(Error::NotReady(spec.id)), "{}: {:?}", model.id, spec.id);
            }
        }
        let mut d = H7.open();
        d.handle_input(0, &bytes(H7_F0));
        assert!(d.set(Volume, 10).is_ok());
        assert_eq!(d.set(ScreenBrightness, 3), Err(Error::NotReady(ScreenBrightness)));
    }

    #[test]
    fn writes_match_the_official_app() {
        let mut d = H5.open();
        read_all(d.as_mut(), &[VERSION, H7_F0, "C7 F1 00 00 02 06 01 40"]);
        // `H7Manager.setInfoType(item, value)` from each control of `H7_USBControl`.
        assert_eq!(only(d.set(Volume, 100)), "C7 A3 01 64 00 00 00 00");
        assert_eq!(only(d.set(DigitalFilter, 5)), "C7 A3 02 05 00 00 00 00");
        assert_eq!(only(d.set(Gain, 2)), "C7 A3 03 02 00 00 00 00");
        // Balance: seek bar position − 12; left in byte 3, right in byte 4.
        assert_eq!(only(d.set(Balance, -12)), "C7 A3 04 0C 00 00 00 00");
        assert_eq!(only(d.set(Balance, 5)), "C7 A3 04 00 05 00 00 00");
        assert_eq!(only(d.set(Balance, 0)), "C7 A3 04 00 00 00 00 00");
        // Lists are sent as the position in the app's list.
        assert_eq!(only(d.set(AutoPowerOff, 4)), "C7 A3 08 04 00 00 00 00");
        assert_eq!(only(d.set(ScreenBrightness, 10)), "C7 A3 09 0A 00 00 00 00");
        assert_eq!(only(d.set(ScreenRotation, 0)), "C7 A3 0A 00 00 00 00 00");
        assert_eq!(only(d.set(ScreenTimeout, 0)), "C7 A3 0B 00 00 00 00 00");
        // The "Single or Dual DAC" switch: `setInfoType(13, selected ? 0 : 1)`.
        assert_eq!(only(d.set(DacMode, 1)), "C7 A3 0D 01 00 00 00 00");
        assert_eq!(d.value(Volume), Some(100));
    }

    #[test]
    fn ranges_follow_the_apps_sliders_and_lists() {
        let mut h7 = H7.open();
        h7.handle_input(0, &bytes(H7_F0));
        assert_eq!(h7.set(Volume, 100), Err(Error::OutOfRange { id: Volume, value: 100 }));
        assert_eq!(only(h7.set(Volume, 99)), "C7 A3 01 63 00 00 00 00");
        assert_eq!(h7.set(Balance, 13), Err(Error::OutOfRange { id: Balance, value: 13 }));
        let mut h2 = H2.open();
        h2.handle_input(0, &bytes(H7_F0));
        h2.handle_input(0, &bytes(H7_F1));
        // The H2 has two gains (Low 0, High 1) and four filters.
        assert_eq!(only(h2.set(Gain, 1)), "C7 A3 03 01 00 00 00 00");
        assert_eq!(h2.set(Gain, 2), Err(Error::OutOfRange { id: Gain, value: 2 }));
        assert_eq!(only(h2.set(DigitalFilter, 3)), "C7 A3 02 03 00 00 00 00");
        assert_eq!(h2.set(DigitalFilter, 4), Err(Error::OutOfRange { id: DigitalFilter, value: 4 }));
        assert_eq!(only(h2.set(Volume, 100)), "C7 A3 01 64 00 00 00 00");
        assert_eq!(h2.set(ScreenTimeout, 5), Err(Error::OutOfRange { id: ScreenTimeout, value: 5 }));
    }

    #[test]
    fn echoes_confirm_writes_and_device_changes_apply() {
        let mut d = H7.open();
        read_all(d.as_mut(), &[VERSION, H7_F0, H7_F1]);
        only(d.set(Volume, 50));
        only(d.set(Volume, 52));
        // The echo of the first write arrives late: it would roll the volume back.
        assert!(d.handle_input(0, &bytes("C7 A3 01 32 00 00 00 00")).is_empty());
        assert_eq!(d.value(Volume), Some(52));
        // The echo of the last one confirms it.
        assert!(d.handle_input(0, &bytes("C7 A3 01 34 00 00 00 00")).is_empty());
        // Later reports (presumably the device's own knob) apply, as does item 15 (DAC volume).
        assert_eq!(d.handle_input(0, &bytes("C7 A3 01 30 00 00 00 00")), vec![setting(Volume, 48)]);
        assert_eq!(d.handle_input(0, &bytes("C7 A3 0F 2D 00 00 00 00")), vec![setting(Volume, 45)]);
        // A device that does not echo: a later change on the device still applies.
        only(d.set(ScreenBrightness, 2));
        assert_eq!(d.handle_input(0, &bytes("C7 A3 09 07 00 00 00 00")), vec![setting(ScreenBrightness, 7)]);
        // Balance reports carry left and right.
        assert_eq!(d.handle_input(0, &bytes("C7 A3 04 00 0C 00 00 00")), vec![setting(Balance, 12)]);
        assert_eq!(d.handle_input(0, &bytes("C7 A3 04 01 00 00 00 00")), vec![setting(Balance, -1)]);
        // Items dacctl does not show (SyncLink 6, play mode 7, battery 12) are ignored.
        for report in ["C7 A3 06 01 00 00 00 00", "C7 A3 07 02 00 00 00 00", "C7 A3 0C 03 00 00 00 00"] {
            assert!(d.handle_input(0, &bytes(report)).is_empty(), "{report}");
        }
    }

    #[test]
    fn other_reports_are_ignored() {
        let mut d = H7.open();
        // Byte 0 not C7 (the app drops it), numbered reports, short reports.
        assert!(d.handle_input(0, &bytes("C6 F0 28 02 01 03 00 03")).is_empty());
        assert!(d.handle_input(0xC7, &bytes("F0 28 02 01 03 00 03 00")).is_empty());
        assert!(d.handle_input(0, &bytes("C7 F0 28 02")).is_empty());
        assert_eq!(d.value(Volume), None);
    }

    #[test]
    fn every_setting_has_an_item_and_a_parameter_byte() {
        for profile in [&H7_PROFILE, &H5_PROFILE, &H2_PROFILE] {
            for spec in profile.model.settings {
                assert!(profile.items.iter().any(|i| i.id == spec.id), "{}: {:?}", profile.model.id, spec.id);
                let read = profile.f0.iter().chain(&profile.f1).any(|s| match *s {
                    Slot::Value(id) | Slot::LowNibble(id) => id == spec.id,
                    Slot::Balance => spec.id == Balance,
                    Slot::Unused => false,
                });
                assert!(read, "{}: {:?} is never read", profile.model.id, spec.id);
            }
            assert_eq!(profile.items.len(), profile.model.settings.len(), "{}", profile.model.id);
        }
    }
}
