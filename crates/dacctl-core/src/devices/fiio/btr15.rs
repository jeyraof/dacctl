//! FiiO BTR15 (Rocks on a real unit via Linux hidraw, 2026-12-17: EQ reads, Apply/save, no audio glitch).
//!
//! Spec: `docs/protocols/fiio/btr15.md`. The protocol is in [`super::hid`]. The official app (4.5.2) lists
//! the BTR15 as a beta device. The tested USB interface is an unnumbered 32-byte report (report ID 0) that
//! answers GET 0x15/0x16/0x17 and takes the raw official `zt()` frames unpadded; padded frames glitched its
//! USB audio.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};

use super::hid::{EqSwitch, FiioDriver, Padding, Profile, WriteConfirm};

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
    // Tested on a real BTR15 (2026-12-17): band writes with filter codes 1..6 (low/high shelf and
    // band/low/high/all pass) all read back as 0 (Peaking). The USB HID firmware ignores every non-Peaking
    // filter-type write, so the UI offers Peaking only and Apply verification can pass.
    filter_types: &[FilterType::Peaking],
    device_presets: Some(DevicePresets { editable: &[0x07, 0x08, 0x09] }),
};

/// No `eq_enabled`: the official app shows no EQ switch for the BTR15.
const BTR15_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(BTR15_PRESETS),
    unit: Unit::NONE,
}];

/// The tested unit's USB descriptor (2026-12-17): one unnumbered HID interface, report
/// ID 0, 32-byte input and output reports (`05 01 09 00 a1 01 ... 95 20 75 08 81 02 ... 91 02 c0`). It
/// answers GET 0x15/0x16/0x17 and accepts SET 0x15/0x16/0x17, but does not answer 0x1A, 0x18 or 0x0B.
/// So the EQ switch counts as on, the band count (10) is known, and frames go out unpadded, exactly as the
/// official app's raw `zt()` frames do (padded 32-byte frames glitched the USB audio on the tested unit).
pub(super) static BTR15_PROFILE: Profile = Profile {
    report_id: 0,
    // Unpadded raw `zt()` frames: 8 + payload bytes, sequence 00 00, CRC slot 00. Padded 32-byte frames made
    // the tested BTR15 crackle its USB audio.
    padding: Padding::Raw,
    write_confirm: WriteConfirm::None,
    // Slower than the official app's 100 ms; matches the quiet probe setting.
    frame_gap_ms: 300,
    eq_switch: EqSwitch::Fixed,
    reread_on_enable: false,
    filter_read_as_peaking: false,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

fn open_btr15() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BTR15, &BTR15_PROFILE).with_band_count(10))
}

/// FiiO BTR15 (`docs/protocols/fiio/btr15.md`). Its PID is unknown; the official app finds it by product
/// string.
pub static BTR15: DeviceModel = DeviceModel {
    id: "fiio.btr15",
    vendor: "FiiO",
    name: "BTR15",
    verified: true,
    hid_ids: &[],
    product_names: &["FIIO BTR15", "FIIO BTR15 EQ", "GuangZhou FiiO Electronics Co.,Ltd FIIO BTR15 EQ"],
    name_filters: super::APP_FILTERS,
    settings: BTR15_SETTINGS,
    eq: Some(&BTR15_EQ),
    open: open_btr15,
};

/// Expected frames are the BTR15's raw `zt()` style (and the official app's payload bytes). Replies are
/// simulated ([`SimDevice`]); the real-device behaviour is noted in the profile comments.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::hid::RawBand;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, device_frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::transport::{HidDeviceInfo, Packet};

    fn driver() -> FiioDriver {
        FiioDriver::new(&BTR15, &BTR15_PROFILE).with_band_count(10)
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
        assert_eq!(found(0x0047, "FIIO BTR15 EQ"), Some("fiio.btr15"));
        assert_eq!(
            found(0x0047, "GuangZhou FiiO Electronics Co.,Ltd FIIO BTR15 EQ"),
            Some("fiio.btr15")
        );
    }

    #[test]
    fn init_reads_preset_bands_and_gain_without_switch_or_count_queries() {
        let mut device = device();
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        let mut expected = vec![device_frame(GET, 0x17, &[])];
        expected.extend((0..10).map(|band| device_frame(GET, 0x15, &[band])));
        expected.push(device_frame(GET, 0x16, &[]));
        assert_eq!(ex.frames(), expected);
        for r in &ex.sent {
            assert!(matches!(r.packet, Packet::HidOutput { report_id: 0, .. }));
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 300));
        }
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Setting { id: SettingId::EqPreset, value: 0x07 })));
        assert_eq!(d.value(SettingId::EqPreset), Some(0x07));
        assert_eq!(d.eq().unwrap().bands, BTR15_FLAT);
    }

    /// The tested BTR15 does not answer `0x1A` or `0x18`: the driver treats the EQ as on and uses 10 bands.
    #[test]
    fn fixed_switch_and_known_band_count_are_never_read_or_written() {
        let mut device = device();
        let mut d = driver();
        let ex = run_init(&mut d, |f| device.answer(f));
        assert!(ex.frames().iter().all(|f| f[4] != 0x1A && f[4] != 0x18));
        for value in [0, 1] {
            assert_eq!(d.set(SettingId::EqEnabled, value), Err(Error::Unsupported(SettingId::EqEnabled)));
        }
        let eq = d.eq().unwrap();
        let mut sent = d.set_eq(&eq).unwrap();
        sent.extend(d.set(SettingId::EqPreset, 0x0B).unwrap());
        assert!(sent.iter().all(|r| r.packet.data()[4] != 0x1A && r.packet.data()[4] != 0x18));
    }

    #[test]
    fn apply_writes_without_waiting_reads_back_and_saves_last() {
        let mut device = device();
        let mut d = connected(&mut device);
        let mut eq = d.eq().unwrap();
        eq.bands[2] = EqBand { filter: FilterType::Peaking, ..EqBand::peaking(1000.0, 1.41, -3.5) };
        eq.preamp_db = 3.0;
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, 0x15); 10], vec![(true, 0x17)], vec![(false, 0x15); 10], vec![(false, 0x17)]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(true, 0x19)]].concat());
        let frames = ex.frames();
        // Frames for band 2 (−3.5 dB, 1000 Hz, Q 1.41, peaking), +3.0 dB global gain and "save USER1".
        assert_eq!(frames[2], device_frame(SET, 0x15, &hex("02 FF DD 03 E8 00 8D 00")));
        assert_eq!(frames[10], device_frame(SET, 0x17, &hex("00 1E")));
        assert_eq!(frames[22], device_frame(SET, 0x19, &[0x07]));
        for r in ex.sent.iter().filter(|r| r.packet.data()[0] == SET[0]) {
            assert!(matches!(r.packet, Packet::HidOutput { report_id: 0, .. }));
            assert_eq!((r.reply.is_none(), r.retries, r.settle_ms), (true, 0, 300));
        }
        assert_eq!(device.bands[2], RawBand { gain: -35, freq_hz: 1000, q: 141, filter_type: 0 });
        assert_eq!(d.eq().unwrap(), eq);
    }

    #[test]
    fn only_peaking_filters_within_twelve_db() {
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
        assert_eq!(requests[0].packet.data(), device_frame(SET, 0x16, &[0x09]));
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

    /// Every frame the driver sends at connect, for each preset and for an apply: EQ reads and writes on
    /// unnumbered report 0, never an EQ switch or band-count read.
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
            assert!(matches!(r.packet, Packet::HidOutput { report_id: 0, .. }), "{data:02X?}");
            assert_eq!(data.len(), 8 + usize::from(data[5]), "{data:02X?}");
            assert_eq!(&data[2..4], &[0, 0], "{data:02X?}");
            let allowed: &[u8] =
                if data[..2] == GET { &[0x15, 0x16, 0x17] } else { &[0x15, 0x16, 0x17, 0x19] };
            assert!(allowed.contains(&data[4]), "{data:02X?}");
        }
    }

}
