//! FiiO BTR19 (Unverified).
//!
//! Spec: `docs/protocols/fiio/btr19.md`. The protocol is in [`super::hid`]. The official app (4.5.2) drives
//! the BTR19 with the same handler as the BTR25, so it keeps the BTR25's write confirmation; its frames
//! are padded to the output report length its report descriptor declares.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};

use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, WriteConfirm};

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the BTR19 (app 4.5.2), in its order. It has no Bypass: the app
/// removed it in 4.4.0 because the BTR19 does not support it. Only the USER presets can be edited.
const BTR19_PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    choice(0x06, "hip_hop", "Hip-Hop"),
    choice(0x08, "retro", "Retro"),
    choice(0x09, "de_essing_1", "De-essing 1"),
    choice(0x0A, "de_essing_2", "De-essing 2"),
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
];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (its reset values for other models): peaking, Q 1.00, 0 dB.
const BTR19_FLAT: &[EqBand] = &[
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

/// Ranges as the official app allows them (its defaults; it has no BTR19 values of its own). The band
/// count is a guess from the BTR25 of the same handler: the driver leaves the EQ alone when the device
/// reports another count. The sample rate is only for drawing the response.
static BTR19_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: BTR19_FLAT,
    presets: &[],
    filter_types: &FilterType::ALL,
    device_presets: Some(DevicePresets { editable: &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9] }),
};

const BTR19_SETTINGS: &[SettingSpec] = &[
    SettingSpec { id: SettingId::EqEnabled, label: "EQ", kind: SettingKind::Toggle, unit: Unit::NONE },
    SettingSpec {
        id: SettingId::EqPreset,
        label: "EQ Preset",
        kind: SettingKind::Choice(BTR19_PRESETS),
        unit: Unit::NONE,
    },
];

/// The official app's adapter path: frames padded to the output report length, with the BTR25's write
/// confirmation (wait for the echo, resend twice without it), as the official app uses one handler for
/// both. Turning the EQ on reads the EQ again, as the official app does. No save (`0x19`) after an apply,
/// as on the BTR25 (verified there; not known for the BTR19), so that a missing echo never resends a
/// flash write.
pub(super) static BTR19_PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::ReportSize,
    write_confirm: WriteConfirm::Echo,
    frame_gap_ms: 100,
    eq_switch: EqSwitch::Toggle,
    reread_on_enable: true,
    filter_read_as_peaking: false,
    save_after_apply: false,
    preset_settle_ms: 1000,
};

fn open_btr19() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BTR19, &BTR19_PROFILE))
}

/// FiiO BTR19 (`docs/protocols/fiio/btr19.md`). Its PID is unknown; the official app finds it by product
/// string.
pub static BTR19: DeviceModel = DeviceModel {
    id: "fiio.btr19",
    vendor: "FiiO",
    name: "BTR19",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO BTR19"],
    name_filters: super::APP_FILTERS,
    settings: BTR19_SETTINGS,
    eq: Some(&BTR19_EQ),
    open: open_btr19,
};

/// Expected write frames are the official FiiO Control web app's (version 4.5.2,
/// docs/protocols/fiio/hid.md). The device's replies are simulated in the style of a real BTR25
/// ([`SimDevice`]); nothing here is checked on a BTR19.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::hid::RawBand;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::transport::{HidDeviceInfo, Packet};

    /// Frames sent at connect (EQ switch, band count, 10 bands, preset, global gain): the sequence number
    /// of the next frame.
    const AFTER_INIT: u16 = 14;

    fn driver() -> FiioDriver {
        FiioDriver::new(&BTR19, &BTR19_PROFILE)
    }

    /// A BTR19 in the BTR25's reply style (sequence `00 00`, CRC `00`, writes echoed), EQ on, USER1.
    fn device() -> SimDevice {
        let mut device = SimDevice::new(10);
        device.echo_writes = true;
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
        assert_eq!(found(0x1234, "FIIO BTR19"), Some("fiio.btr19"));
        assert_eq!(found(0x1234, "FIIO BTR19 Pro"), None);
    }

    #[test]
    fn init_reads_like_the_btr25_in_frames_the_platform_pads() {
        let mut device = device();
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        // The official app's reads, unpadded: the frames dacctl sends a real BTR25.
        let mut expected = vec![hex("BB 0B 00 00 1A 00 84 EE"), hex("BB 0B 00 01 18 00 BE EE")];
        expected.extend((0..10).map(|band| frame(GET, 2 + u16::from(band), 0x15, &[band])));
        expected.extend([hex("BB 0B 00 0C 16 00 72 EE"), hex("BB 0B 00 0D 17 00 1D EE")]);
        assert_eq!(ex.frames(), expected);
        for r in &ex.sent {
            assert!(matches!(r.packet, Packet::HidOutputPadded { report_id: 0x07, .. }));
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
        }
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));
        assert_eq!(d.value(SettingId::EqPreset), Some(0xA0));
        assert_eq!(d.eq().unwrap().bands, BTR19_FLAT);
    }

    #[test]
    fn writes_wait_for_the_echo_and_are_resent_without_it() {
        let mut device = device();
        let mut d = connected(&mut device);
        let mut eq = d.eq().unwrap();
        eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
        eq.preamp_db = -6.0;
        let requests = d.set_eq(&eq).unwrap();
        // The official app's frames for band 2 (−3.5 dB, 1000 Hz, Q 1.41, low shelf) and a −6.0 dB global
        // gain, at their sequence numbers.
        assert_eq!(requests[2].packet.data(), frame(SET, AFTER_INIT + 2, 0x15, &hex("02 FF DD 03 E8 00 8D 01")));
        assert_eq!(requests[10].packet.data(), frame(SET, AFTER_INIT + 10, 0x17, &hex("FF C4")));
        for r in &requests[..11] {
            assert!(r.packet.pads_to_report_size());
            assert_eq!((r.reply.is_some(), r.timeout_ms, r.retries, r.settle_ms), (true, 1000, 2, 100));
        }
        // The echo of the band 2 write, in a BTR25's style, confirms that write only.
        let echo = hex("AA 0A 00 00 15 08 02 FF DD 03 E8 00 8D 01 00 EE");
        let confirmed: Vec<_> =
            requests.iter().filter(|r| r.is_reply(0x07, &echo)).map(|r| r.packet.data()[6]).collect();
        assert_eq!(confirmed, [2]);
        run(&mut d, requests, |f| device.answer(f));
        assert_eq!(device.bands[2], RawBand { gain: -35, freq_hz: 1000, q: 141, filter_type: 1 });
        assert_eq!(device.global_gain, -60);
        assert_eq!(d.eq().unwrap(), eq);
    }

    #[test]
    fn apply_writes_reads_back_and_does_not_save() {
        let mut device = device();
        let mut d = connected(&mut device);
        let eq = d.eq().unwrap();
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x15); 10], vec![(true, 0x17)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), expected.concat());
        assert!(device.writes.iter().all(|w| w[4] != 0x19));
    }

    #[test]
    fn turning_the_eq_on_reads_it_again_like_the_official_app() {
        // At sequence 0, the official app's frame for turning the EQ on.
        let requests = driver().set(SettingId::EqEnabled, 1).unwrap();
        assert_eq!(requests[0].packet.data(), hex("AA 0A 00 00 1A 01 01 86 EE"));
        assert!(requests[0].is_reply(0x07, &hex("AA 0A 00 00 1A 01 01 00 EE")));
        assert!(!requests[0].is_reply(0x07, &hex("BB 0B 00 00 1A 01 01 00 EE")));

        let mut device = device();
        device.eq_on = false;
        let mut d = connected(&mut device);
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert_eq!(ex.frames()[0], frame(SET, AFTER_INIT, 0x1A, &[1]));
        let expected = [vec![(true, 0x1A), (false, 0x1A), (false, 0x18)], vec![(false, 0x15); 10]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(false, 0x16), (false, 0x17)]].concat());
        assert!(device.eq_on);
        assert_eq!(d.value(SettingId::EqEnabled), Some(1));

        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert_eq!(ex.frames()[0][4..7], [0x1A, 0x01, 0x00]);
        assert_eq!(ex.commands(), [(true, 0x1A), (false, 0x1A)]);
        assert!(!device.eq_on);
    }

    #[test]
    fn presets_follow_the_official_table() {
        let mut device = device();
        let mut d = connected(&mut device);
        let requests = d.set(SettingId::EqPreset, 0x08).unwrap();
        // The official app's frame for choosing Retro, then a 1 s wait.
        assert_eq!(requests[0].packet.data(), frame(SET, AFTER_INIT, 0x16, &[0x08]));
        assert_eq!(frame(SET, 0, 0x16, &[0x08]), hex("AA 0A 00 00 16 01 08 A1 EE"));
        assert_eq!((requests[0].reply.is_some(), requests[0].retries, requests[0].settle_ms), (true, 2, 1000));
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x16), (false, 0x16)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), expected.concat());
        assert_eq!(d.value(SettingId::EqPreset), Some(0x08));
        // No Bypass (the official app removed it as unsupported), no Close EQ, no preset 7.
        for bad in [0x07, 0x0B, 0xF0, 0x9F, 0xAA] {
            assert_eq!(d.set(SettingId::EqPreset, bad), Err(Error::OutOfRange { id: SettingId::EqPreset, value: bad }));
        }
        // Built-in presets are read-only.
        let eq = d.eq().unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(m)) if m.contains("built-in")));
    }

    /// Every frame the driver sends at connect, for each preset, for the switch and for an apply:
    /// EQ reads and writes and the EQ switch on report 0x07, never a save (`0x19`).
    #[test]
    fn sends_only_the_official_eq_frames() {
        let mut device = device();
        let mut d = driver();
        let mut sent = run_init(&mut d, |f| device.answer(f)).sent;
        for on in [0, 1] {
            let requests = d.set(SettingId::EqEnabled, on).unwrap();
            sent.extend(run(&mut d, requests, |f| device.answer(f)).sent);
        }
        for choice in BTR19_PRESETS {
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
                if data[..2] == GET { &[0x1A, 0x18, 0x15, 0x16, 0x17] } else { &[0x1A, 0x15, 0x16, 0x17] };
            assert!(allowed.contains(&data[4]), "{data:02X?}");
        }
    }

    #[test]
    fn a_band_count_other_than_ten_leaves_the_eq_alone() {
        let mut device = SimDevice::new(8);
        device.echo_writes = true;
        device.preset = 0xA0;
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(m) if m.contains("reports 8 EQ bands"))));
        assert!(ex.commands().iter().all(|&(_, cmd)| cmd != 0x15));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&BTR19_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 0xA1), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }
}
