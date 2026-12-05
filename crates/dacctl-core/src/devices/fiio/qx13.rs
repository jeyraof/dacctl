//! FiiO QX13 (Unverified).
//!
//! Spec: `docs/protocols/fiio/qx13.md`. The protocol is in [`super::hid`]. The official app (4.5.2) drives
//! the QX13 through its adapter path: frames padded to the output report length the report descriptor
//! declares, writes not awaited.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};

use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, WriteConfirm};

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the QX13 (app 4.5.2), in its order. Only the USER presets can be
/// edited.
const QX13_PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    choice(0x06, "hip_hop", "Hip-Hop"),
    choice(0x08, "retro", "Retro"),
    choice(0xA0, "user1", "USER1"),
    choice(0xA1, "user2", "USER2"),
    choice(0xA2, "user3", "USER3"),
    choice(0xA3, "user4", "USER4"),
    choice(0xA4, "user5", "USER5"),
    choice(0xA5, "user6", "USER6"),
    choice(0xA6, "user7", "USER7"),
    choice(0xA7, "user8", "USER8"),
    choice(0xA8, "user9", "USER9"),
    choice(0xA9, "user10", "USER10"),
    choice(0xF0, "bypass", "Bypass"),
];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (its QX13 reset writes these): peaking, Q 1.00, 0 dB.
const QX13_FLAT: &[EqBand] = &[
    flat_band(32.0),
    flat_band(64.0),
    flat_band(125.0),
    flat_band(250.0),
    flat_band(500.0),
    flat_band(1000.0),
    flat_band(2000.0),
    flat_band(4000.0),
    flat_band(8000.0),
    flat_band(16_000.0),
];

/// Ranges as the official app allows them for the QX13 (its defaults). 10 bands per the product page;
/// the driver leaves the EQ alone when the device reports another count. The sample rate is only for
/// drawing the response.
static QX13_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: QX13_FLAT,
    presets: &[],
    filter_types: &FilterType::ALL,
    device_presets: Some(DevicePresets { editable: &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9] }),
};

/// No `eq_enabled`: the official app hides the QX13's EQ switch (its changelog: after turning the switch
/// off the device's state no longer matches).
const QX13_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(QX13_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's adapter path: frames padded to the output report length, writes not awaited. The
/// EQ switch is read once at connect and never written; the official app refuses to connect while it
/// reads off, dacctl reads nothing else and changes nothing. An apply ends with the official "save to
/// device" (`0x19`). The official app does not wait after a QX13 preset change; dacctl waits 1 s as for
/// every FiiO model.
pub(super) static QX13_PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::ReportSize,
    write_confirm: WriteConfirm::None,
    frame_gap_ms: 100,
    eq_switch: EqSwitch::CheckOnly { require_on: true },
    reread_on_enable: false,
    filter_read_as_peaking: false,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

fn open_qx13() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&QX13, &QX13_PROFILE))
}

/// FiiO QX13 (`docs/protocols/fiio/qx13.md`). Its PID is unknown; the official app finds it by product
/// string.
pub static QX13: DeviceModel = DeviceModel {
    id: "fiio.qx13",
    vendor: "FiiO",
    name: "QX13",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO QX13"],
    name_filters: super::APP_FILTERS,
    settings: QX13_SETTINGS,
    eq: Some(&QX13_EQ),
    open: open_qx13,
};

/// Expected write frames are the official FiiO Control web app's (version 4.5.2,
/// docs/protocols/fiio/hid.md). The device's replies are simulated ([`SimDevice`]); nothing here is
/// checked on a QX13.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::transport::{HidDeviceInfo, Packet};

    /// Frames sent at connect with the EQ on: the sequence number of the next frame.
    const AFTER_INIT: u16 = 14;

    fn driver() -> FiioDriver {
        FiioDriver::new(&QX13, &QX13_PROFILE)
    }

    /// A QX13 with its EQ on and USER1 selected.
    fn device() -> SimDevice {
        let mut device = SimDevice::new(10);
        device.preset = 0xA0;
        device
    }

    fn connected(device: &mut SimDevice) -> FiioDriver {
        let mut d = driver();
        run_init(&mut d, |f| device.answer(f));
        d
    }

    #[test]
    fn is_found_by_its_product_string() {
        let found = |pid, name| {
            crate::identify(&HidDeviceInfo { vendor_id: 0x2972, product_id: pid, product_name: name }).map(|m| m.id)
        };
        assert_eq!(found(0x1234, "FIIO QX13"), Some("fiio.qx13"));
        assert_eq!(found(0x1234, "FIIO QX11"), None);
    }

    #[test]
    fn init_checks_the_switch_then_reads_the_eq_in_frames_the_platform_pads() {
        let mut device = device();
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        // The official app's reads, unpadded.
        let mut expected = vec![hex("BB 0B 00 00 1A 00 84 EE"), hex("BB 0B 00 01 18 00 BE EE")];
        expected.extend((0..10).map(|band| frame(GET, 2 + u16::from(band), 0x15, &[band])));
        expected.extend([hex("BB 0B 00 0C 16 00 72 EE"), hex("BB 0B 00 0D 17 00 1D EE")]);
        assert_eq!(ex.frames(), expected);
        for r in &ex.sent {
            assert!(matches!(r.packet, Packet::HidOutputPadded { report_id: 0x07, .. }));
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
        }
        assert_eq!(ex.updates[0], Update::Setting { id: SettingId::EqEnabled, value: 1 });
        assert_eq!(d.value(SettingId::EqPreset), Some(0xA0));
        assert_eq!(d.eq().unwrap().bands, QX13_FLAT);
    }

    /// The official app refuses to connect while the switch reads off; dacctl reads and writes nothing
    /// more, and never writes the switch.
    #[test]
    fn a_switch_that_reads_off_stops_everything_and_is_never_written() {
        let mut device = device();
        device.eq_on = false;
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.frames(), [hex("BB 0B 00 00 1A 00 84 EE")]);
        assert_eq!(ex.updates, [Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        assert_eq!(d.eq(), None);
        let off = "the EQ is off on the device";
        assert_eq!(d.set(SettingId::EqPreset, 0xA0), Err(Error::NotAllowed { id: SettingId::EqPreset, reason: off }));
        assert_eq!(d.set_eq(&QX13_EQ.default_eq()), Err(Error::InvalidEq(off.into())));
        for value in [0, 1] {
            assert_eq!(d.set(SettingId::EqEnabled, value), Err(Error::Unsupported(SettingId::EqEnabled)));
        }
        assert!(device.writes.is_empty());

        let mut device = self::device();
        let mut d = connected(&mut device);
        assert_eq!(d.set(SettingId::EqEnabled, 0), Err(Error::Unsupported(SettingId::EqEnabled)));
        let eq = d.eq().unwrap();
        let mut sent = d.set_eq(&eq).unwrap();
        sent.extend(d.set(SettingId::EqPreset, 0xF0).unwrap());
        assert!(sent.iter().all(|r| r.packet.data()[4] != 0x1A || r.packet.data()[0] == 0xBB));
    }

    #[test]
    fn apply_writes_without_waiting_reads_back_and_saves_last() {
        let mut device = device();
        let mut d = connected(&mut device);
        let mut eq = d.eq().unwrap();
        eq.bands[0] = EqBand::peaking(32.0, 1.0, 0.0);
        eq.bands[9] = EqBand { filter: FilterType::HighPass, ..EqBand::peaking(16_000.0, 0.71, 0.0) };
        eq.preamp_db = -6.0;
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x15); 10], vec![(true, 0x17)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(true, 0x19)]].concat());
        let frames = ex.frames();
        // The official app's frames for band 0 at its flat values, −6.0 dB global gain and "save USER1".
        assert_eq!(frames[0], frame(SET, AFTER_INIT, 0x15, &hex("00 00 00 00 20 00 64 00")));
        assert_eq!(
            frame(SET, 0, 0x15, &hex("00 00 00 00 20 00 64 00")),
            hex("AA 0A 00 00 15 08 00 00 00 00 20 00 64 00 CC EE")
        );
        assert_eq!(frames[9], frame(SET, AFTER_INIT + 9, 0x15, &hex("09 00 00 3E 80 00 47 05")));
        assert_eq!(frames[10], frame(SET, AFTER_INIT + 10, 0x17, &hex("FF C4")));
        assert_eq!(frames[22], frame(SET, AFTER_INIT + 22, 0x19, &[0xA0]));
        assert_eq!(frame(SET, 0, 0x19, &[0xA0]), hex("AA 0A 00 00 19 01 A0 93 EE"));
        for r in ex.sent.iter().filter(|r| r.packet.data()[0] == SET[0]) {
            assert!(r.packet.pads_to_report_size());
            assert_eq!((r.reply.is_none(), r.retries, r.settle_ms), (true, 0, 100));
        }
        assert_eq!(d.eq().unwrap(), eq);
    }

    #[test]
    fn presets_follow_the_official_table() {
        let mut device = device();
        let mut d = connected(&mut device);
        let requests = d.set(SettingId::EqPreset, 0xF0).unwrap();
        // The official app's frame for choosing Bypass, not awaited, then a 1 s wait.
        assert_eq!(requests[0].packet.data(), frame(SET, AFTER_INIT, 0x16, &[0xF0]));
        assert_eq!(frame(SET, 0, 0x16, &[0xF0]), hex("AA 0A 00 00 16 01 F0 17 EE"));
        assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 1000));
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x16), (false, 0x16)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), expected.concat());
        assert_eq!(d.value(SettingId::EqPreset), Some(0xF0));
        let eq = d.eq().unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(m)) if m.contains("built-in")));
        // Retro but no De-essing, no Close EQ.
        assert!(d.set(SettingId::EqPreset, 0x08).is_ok());
        for bad in [0x07, 0x09, 0x0A, 0x0B, 0xAA] {
            assert_eq!(d.set(SettingId::EqPreset, bad), Err(Error::OutOfRange { id: SettingId::EqPreset, value: bad }));
        }
    }

    /// Every frame the driver sends at connect, for each preset, for the switch and for an apply:
    /// EQ reads and writes on report 0x07, never an EQ switch write.
    #[test]
    fn sends_only_the_official_eq_frames() {
        let mut device = device();
        let mut d = driver();
        let mut sent = run_init(&mut d, |f| device.answer(f)).sent;
        for choice in QX13_PRESETS {
            let requests = d.set(SettingId::EqPreset, choice.value).unwrap();
            sent.extend(run(&mut d, requests, |f| device.answer(f)).sent);
        }
        let requests = d.set(SettingId::EqPreset, 0xA0).unwrap();
        sent.extend(run(&mut d, requests, |f| device.answer(f)).sent);
        let eq = d.eq().unwrap();
        let requests = d.set_eq(&eq).unwrap();
        sent.extend(run(&mut d, requests, |f| device.answer(f)).sent);
        for r in &sent {
            let data = r.packet.data();
            assert!(matches!(r.packet, Packet::HidOutputPadded { report_id: 0x07, .. }), "{data:02X?}");
            let allowed: &[u8] =
                if data[..2] == GET { &[0x1A, 0x18, 0x15, 0x16, 0x17] } else { &[0x15, 0x16, 0x17, 0x19] };
            assert!(allowed.contains(&data[4]), "{data:02X?}");
        }
    }

    #[test]
    fn a_band_count_other_than_ten_leaves_the_eq_alone() {
        let mut device = SimDevice::new(8);
        device.preset = 0xA0;
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(m) if m.contains("reports 8 EQ bands"))));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&QX13_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 0xA1), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }
}
