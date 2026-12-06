//! FiiO QX11 in hi-fi mode (Unverified).
//!
//! Spec: `docs/protocols/fiio/qx11.md`. The protocol is in [`super::hid`]. The QX11 has two USB modes with
//! the same product string. The official app (4.5.2) tells them apart by PID: `0x0130` is hi-fi mode,
//! which gets the standard EQ page through its adapter path (frames padded to the output report length,
//! writes not awaited); `0x4014` is game mode, with game presets and other settings that dacctl does not
//! support. So the model claims the hi-fi PID only, and never the product string.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::VENDOR_ID;
use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, WriteConfirm};

/// PID of a QX11 in hi-fi mode (official app). In game mode it is `0x4014`, which no model claims.
pub const PRODUCT_ID_QX11_HIFI: u16 = 0x0130;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the QX11 in hi-fi mode (app 4.5.2), in its order. Only the USER
/// presets can be edited.
const QX11_PRESETS: &[Choice] = &[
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
const QX11_FLAT: &[EqBand] = &[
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

/// Ranges as the official app allows them for the QX11 (its defaults; its changelog moved the QX11 to
/// −24 … +12 dB). 10 bands per the product page; the driver leaves the EQ alone when the device reports
/// another count. The sample rate is only for drawing the response.
static QX11_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: QX11_FLAT,
    presets: &[],
    filter_types: &FilterType::ALL,
    device_presets: Some(DevicePresets { editable: &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9] }),
};

const QX11_SETTINGS: &[SettingSpec] = &[
    SettingSpec { id: SettingId::EqEnabled, label: "EQ", kind: SettingKind::Toggle, unit: Unit::NONE },
    SettingSpec {
        id: SettingId::EqPreset,
        label: "EQ Preset",
        kind: SettingKind::Choice(QX11_PRESETS),
        unit: Unit::NONE,
    },
];

/// The official app's adapter path: frames padded to the output report length, writes not awaited. The
/// EQ switch is the user's; turning it on reads the EQ again, as the official app does. An apply ends
/// with the official "save to device" (`0x19`). The official app does not wait after a QX11 preset
/// change; dacctl waits 1 s as for every FiiO model.
pub(super) static QX11_PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::ReportSize,
    write_confirm: WriteConfirm::None,
    frame_gap_ms: 100,
    eq_switch: EqSwitch::Toggle,
    reread_on_enable: true,
    filter_read_as_peaking: false,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

fn open_qx11() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&QX11, &QX11_PROFILE))
}

/// FiiO QX11 in hi-fi mode (`docs/protocols/fiio/qx11.md`), found by its hi-fi mode PID only.
pub static QX11: DeviceModel = DeviceModel {
    id: "fiio.qx11",
    vendor: "FiiO",
    name: "QX11",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_QX11_HIFI }],
    // Not "FIIO QX11": game mode has the same product string.
    product_names: &[],
    name_filters: &[],
    settings: QX11_SETTINGS,
    eq: Some(&QX11_EQ),
    open: open_qx11,
};

/// Expected write frames are the official FiiO Control web app's (version 4.5.2,
/// docs/protocols/fiio/hid.md). The device's replies are simulated ([`SimDevice`]); nothing here is
/// checked on a QX11.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::transport::{HidDeviceInfo, Packet};

    /// Frames sent at connect: the sequence number of the next frame.
    const AFTER_INIT: u16 = 14;

    fn driver() -> FiioDriver {
        FiioDriver::new(&QX11, &QX11_PROFILE)
    }

    /// A QX11 in hi-fi mode with its EQ on and USER1 selected.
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
    fn is_found_by_its_hifi_mode_pid_only() {
        let found = |pid, name| {
            crate::identify(&HidDeviceInfo { vendor_id: 0x2972, product_id: pid, product_name: name }).map(|m| m.id)
        };
        assert_eq!(found(0x0130, "FIIO QX11"), Some("fiio.qx11"));
        assert_eq!(found(0x0130, ""), Some("fiio.qx11"));
        // Game mode, and any other PID, is not a QX11 here, whatever the product string.
        assert_eq!(found(0x4014, "FIIO QX11"), None);
        assert_eq!(found(0x1234, "FIIO QX11"), None);
        assert_eq!(found(0x1234, "fiio qx11"), None);
    }

    #[test]
    fn init_reads_only_the_eq_in_frames_the_platform_pads() {
        let mut device = device();
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        // The official app's EQ reads, unpadded; none of the microphone, monitor and output reads it adds
        // for the QX11 (0x1E, 0x1D, 0x02, 0x08, 0x12, 0x22, 0x34).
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
        assert_eq!(d.eq().unwrap().bands, QX11_FLAT);
    }

    #[test]
    fn the_eq_switch_writes_then_reads_the_eq_again() {
        let mut device = device();
        device.eq_on = false;
        let mut d = connected(&mut device);
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        let refused = d.set(SettingId::EqPreset, 0xA1);
        assert!(matches!(refused, Err(Error::NotAllowed { reason: "turn the EQ on before choosing a preset", .. })));
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 100));
        let ex = run(&mut d, requests, |f| device.answer(f));
        // The official app's frame for turning the EQ on.
        assert_eq!(ex.frames()[0], frame(SET, AFTER_INIT, 0x1A, &[1]));
        assert_eq!(frame(SET, 0, 0x1A, &[1]), hex("AA 0A 00 00 1A 01 01 86 EE"));
        let expected = [vec![(true, 0x1A), (false, 0x1A), (false, 0x18)], vec![(false, 0x15); 10]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(false, 0x16), (false, 0x17)]].concat());
        assert!(ex.updates.contains(&Update::Eq));
        assert!(device.eq_on);

        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert_eq!(frame(SET, 0, 0x1A, &[0]), hex("AA 0A 00 00 1A 01 00 D8 EE"));
        assert_eq!(ex.frames()[0][4..7], [0x1A, 0x01, 0x00]);
        assert_eq!(ex.commands(), [(true, 0x1A), (false, 0x1A)]);
        assert_eq!(d.value(SettingId::EqEnabled), Some(0));
        assert!(matches!(d.set_eq(&QX11_EQ.default_eq()), Err(Error::InvalidEq(m)) if m.contains("EQ on")));
    }

    #[test]
    fn apply_writes_without_waiting_reads_back_and_saves_last() {
        let mut device = device();
        device.preset = 0xA9;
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
        // and "save USER10", unpadded.
        assert_eq!(frames[2], frame(SET, AFTER_INIT + 2, 0x15, &hex("02 FF DD 03 E8 00 8D 01")));
        assert_eq!(frames[10], frame(SET, AFTER_INIT + 10, 0x17, &hex("00 1E")));
        assert_eq!(frames[22], frame(SET, AFTER_INIT + 22, 0x19, &[0xA9]));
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
        let requests = d.set(SettingId::EqPreset, 0x0A).unwrap();
        // The official app's frame for choosing De-essing 2, not awaited, then a 1 s wait.
        assert_eq!(requests[0].packet.data(), frame(SET, AFTER_INIT, 0x16, &[0x0A]));
        assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 1000));
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x16), (false, 0x16)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), expected.concat());
        assert_eq!(d.value(SettingId::EqPreset), Some(0x0A));
        // No game presets (multi-byte, game mode only), Bypass or Close EQ.
        for bad in [0x07, 0x0B, 0x0C, 0xF0, 257, 513] {
            assert_eq!(d.set(SettingId::EqPreset, bad), Err(Error::OutOfRange { id: SettingId::EqPreset, value: bad }));
        }
    }

    /// Every frame the driver sends at connect, for each preset, for the switch and for an apply:
    /// EQ reads and writes and the EQ switch on report 0x07, none of the official app's game-mode reads.
    #[test]
    fn sends_only_the_official_eq_frames() {
        let mut device = device();
        let mut d = driver();
        let mut sent = run_init(&mut d, |f| device.answer(f)).sent;
        for on in [0, 1] {
            let requests = d.set(SettingId::EqEnabled, on).unwrap();
            sent.extend(run(&mut d, requests, |f| device.answer(f)).sent);
        }
        for choice in QX11_PRESETS {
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
                if data[..2] == GET { &[0x1A, 0x18, 0x15, 0x16, 0x17] } else { &[0x1A, 0x15, 0x16, 0x17, 0x19] };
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
        assert_eq!(d.set_eq(&QX11_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 0xA1), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }
}
