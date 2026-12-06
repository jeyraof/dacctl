//! FiiO BTR15 (Unverified).
//!
//! Spec: `docs/protocols/fiio/btr15.md`. The protocol is in [`super::hid`]. The official app (4.5.2) lists
//! the BTR15 as a beta device and drives it through its adapter path: frames padded to the output report
//! length the report descriptor declares, writes not awaited.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};

use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, WriteConfirm};

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the BTR15 (app 4.5.2), in its order. Only the USER presets can be
/// edited.
const BTR15_PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    choice(0x06, "hip_hop", "Hip-Hop"),
    choice(0x07, "user1", "USER1"),
    choice(0x08, "user2", "USER2"),
    choice(0x09, "user3", "USER3"),
    choice(0xF0, "bypass", "Bypass"),
    choice(0x0B, "close_eq", "Close EQ"),
];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (its BTR15 reset writes these): peaking, Q 1.00, 0 dB.
const BTR15_FLAT: &[EqBand] = &[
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

/// Ranges and filter types as the official app allows them for the BTR15. The band count comes from
/// reviews; the driver leaves the EQ alone when the device reports another count. The sample rate is
/// only for drawing the response.
static BTR15_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: BTR15_FLAT,
    presets: &[],
    filter_types: &[FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf],
    device_presets: Some(DevicePresets { editable: &[0x07, 0x08, 0x09] }),
};

/// No `eq_enabled`: the official app shows no EQ switch for the BTR15.
const BTR15_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(BTR15_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's adapter path: frames padded to the output report length, writes not awaited. The
/// EQ switch is read once at connect and never written: the official app turns a switch that reads off
/// on by itself, dacctl does not (the BTR15's page says turning the PEQ on or off restarts its USB). With
/// the switch off, nothing else is read or written. An apply ends with the official "save to device"
/// (`0x19`); the official app waits 1 s after a preset change.
pub(super) static BTR15_PROFILE: Profile = Profile {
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

fn open_btr15() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BTR15, &BTR15_PROFILE))
}

/// FiiO BTR15 (`docs/protocols/fiio/btr15.md`). Its PID is unknown; the official app finds it by product
/// string.
pub static BTR15: DeviceModel = DeviceModel {
    id: "fiio.btr15",
    vendor: "FiiO",
    name: "BTR15",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO BTR15"],
    name_filters: super::APP_FILTERS,
    settings: BTR15_SETTINGS,
    eq: Some(&BTR15_EQ),
    open: open_btr15,
};

/// Expected write frames are the official FiiO Control web app's (version 4.5.2,
/// docs/protocols/fiio/hid.md). The device's replies are simulated ([`SimDevice`]); nothing here is
/// checked on a BTR15.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::hid::RawBand;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::transport::{HidDeviceInfo, Packet};

    /// Frames sent at connect with the EQ on: the sequence number of the next frame.
    const AFTER_INIT: u16 = 14;

    fn driver() -> FiioDriver {
        FiioDriver::new(&BTR15, &BTR15_PROFILE)
    }

    /// A BTR15 with its EQ on and USER1 selected.
    fn device() -> SimDevice {
        let mut device = SimDevice::new(10);
        device.preset = 0x07;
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
        assert_eq!(found(0x1234, "FIIO BTR15"), Some("fiio.btr15"));
        assert_eq!(found(0x1234, " fiio btr15 "), Some("fiio.btr15"));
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
        assert_eq!(d.value(SettingId::EqPreset), Some(0x07));
        assert_eq!(d.eq().unwrap().bands, BTR15_FLAT);
    }

    /// The official app writes `0x1A [1]` itself when the switch reads off; dacctl does not, and stops.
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
        assert_eq!(d.set(SettingId::EqPreset, 0x07), Err(Error::NotAllowed { id: SettingId::EqPreset, reason: off }));
        assert_eq!(d.set_eq(&BTR15_EQ.default_eq()), Err(Error::InvalidEq(off.into())));
        for value in [0, 1] {
            assert_eq!(d.set(SettingId::EqEnabled, value), Err(Error::Unsupported(SettingId::EqEnabled)));
        }
        assert!(device.writes.is_empty());

        // With the EQ on, the switch is not written either.
        let mut device = self::device();
        let mut d = connected(&mut device);
        assert_eq!(d.set(SettingId::EqEnabled, 1), Err(Error::Unsupported(SettingId::EqEnabled)));
        let eq = d.eq().unwrap();
        let mut sent = d.set_eq(&eq).unwrap();
        sent.extend(d.set(SettingId::EqPreset, 0x0B).unwrap());
        assert!(sent.iter().all(|r| r.packet.data()[4] != 0x1A || r.packet.data()[0] == 0xBB));
    }

    #[test]
    fn apply_writes_without_waiting_reads_back_and_saves_last() {
        let mut device = device();
        let mut d = connected(&mut device);
        let mut eq = d.eq().unwrap();
        eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
        eq.preamp_db = 3.0;
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x15); 10], vec![(true, 0x17)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(true, 0x19)]].concat());
        let frames = ex.frames();
        // The official app's frames for band 2 (−3.5 dB, 1000 Hz, Q 1.41, low shelf), +3.0 dB global gain
        // and "save USER1", unpadded.
        assert_eq!(frames[2], frame(SET, AFTER_INIT + 2, 0x15, &hex("02 FF DD 03 E8 00 8D 01")));
        assert_eq!(frames[10], frame(SET, AFTER_INIT + 10, 0x17, &hex("00 1E")));
        assert_eq!(frames[22], frame(SET, AFTER_INIT + 22, 0x19, &[0x07]));
        for r in ex.sent.iter().filter(|r| r.packet.data()[0] == SET[0]) {
            assert!(r.packet.pads_to_report_size());
            assert_eq!((r.reply.is_none(), r.retries, r.settle_ms), (true, 0, 100));
        }
        assert_eq!(device.bands[2], RawBand { gain: -35, freq_hz: 1000, q: 141, filter_type: 1 });
        assert_eq!(d.eq().unwrap(), eq);
    }

    #[test]
    fn only_peaking_and_shelf_filters_within_twelve_db() {
        let mut device = device();
        let mut d = connected(&mut device);
        let mut eq = d.eq().unwrap();
        eq.bands[0].filter = FilterType::BandPass;
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(m)) if m.contains("band pass")));
        let mut eq = d.eq().unwrap();
        eq.bands[0].gain_db = -12.1;
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))));
        let mut eq = d.eq().unwrap();
        eq.preamp_db = 12.1;
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))));
        assert!(device.writes.is_empty());
    }

    #[test]
    fn presets_follow_the_official_table() {
        let mut device = device();
        let mut d = connected(&mut device);
        let requests = d.set(SettingId::EqPreset, 0x09).unwrap();
        // The official app's frame for choosing USER3, not awaited, then a 1 s wait.
        assert_eq!(requests[0].packet.data(), frame(SET, AFTER_INIT, 0x16, &[0x09]));
        assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 1000));
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x16), (false, 0x16)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), expected.concat());
        assert_eq!((device.preset, d.value(SettingId::EqPreset)), (0x09, Some(0x09)));
        for ok in [0x00, 0x06, 0x0B, 0xF0] {
            assert!(d.set(SettingId::EqPreset, ok).is_ok(), "{ok}");
        }
        for bad in [0x0A, 0x0C, 0xA0, 0xEF, 0xF1] {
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
        for choice in BTR15_PRESETS {
            let requests = d.set(SettingId::EqPreset, choice.value).unwrap();
            sent.extend(run(&mut d, requests, |f| device.answer(f)).sent);
        }
        let requests = d.set(SettingId::EqPreset, 0x07).unwrap();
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
        device.preset = 0x07;
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(m) if m.contains("reports 8 EQ bands"))));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&BTR15_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 0x08), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }
}
