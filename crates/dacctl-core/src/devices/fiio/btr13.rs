//! FiiO BTR13.
//!
//! Spec: `docs/protocols/fiio/btr13.md`. The protocol is in [`super::hid`]. Unverified: built from the
//! official FiiO Control web app (4.5.2) and not yet checked on a device.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};

use super::APP_FILTERS;
use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, WriteConfirm};

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the BTR13, in its order (it has no preset 10). Only USER1–USER3
/// can be edited.
const BTR13_PRESETS: &[Choice] = &[
    choice(0, "jazz", "Jazz"),
    choice(1, "pop", "Pop"),
    choice(2, "rock", "Rock"),
    choice(3, "dance", "Dance"),
    choice(4, "rnb", "R&B"),
    choice(5, "classic", "Classic"),
    choice(6, "hip_hop", "Hip-Hop"),
    choice(7, "user1", "USER1"),
    choice(8, "user2", "USER2"),
    choice(9, "user3", "USER3"),
    choice(11, "close_eq", "Close EQ"),
];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (what its Reset writes on a BTR13): Q 1.00, 0 dB, peaking.
const BTR13_FLAT: &[EqBand] = &[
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

/// Ranges as the official app allows them for the BTR13. Peaking filters only: the official app offers
/// all seven types but reads every band of a BTR13 as peaking, whatever type the device reports, so
/// whether a BTR13 keeps other types is unknown. The band count comes from a review; the driver checks
/// the device's own count before touching the bands.
static BTR13_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: BTR13_FLAT,
    presets: &[],
    filter_types: &[FilterType::Peaking],
    device_presets: Some(DevicePresets { editable: &[7, 8, 9] }),
};

/// No `eq_enabled`: the official app has no EQ switch for the BTR13.
const BTR13_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(BTR13_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's legacy path on report `0x07`: frames as long as they are, writes not awaited,
/// 100 ms between frames, no EQ switch, band filters read as peaking, and its "Save to device" (`0x19`)
/// at the end of an apply.
static BTR13_PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::None,
    write_confirm: WriteConfirm::None,
    frame_gap_ms: 100,
    eq_switch: EqSwitch::Fixed,
    reread_on_enable: false,
    filter_read_as_peaking: true,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

fn open_btr13() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BTR13, &BTR13_PROFILE))
}

/// FiiO BTR13 (`docs/protocols/fiio/btr13.md`). Its product id is unknown: found by product string.
pub static BTR13: DeviceModel = DeviceModel {
    id: "fiio.btr13",
    vendor: "FiiO",
    name: "BTR13",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO BTR13"],
    name_filters: APP_FILTERS,
    settings: BTR13_SETTINGS,
    eq: Some(&BTR13_EQ),
    open: open_btr13,
};

// Expected write frames are the official app's (FiiO Control 4.5.2, docs/protocols/fiio/hid.md); not yet
// checked on a device. No capture of a BTR13 is known: the replies here are shaped like a KA17's (sequence
// 00 00, CRC 00) and their values are invented.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::VENDOR_ID;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, device_frame, frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::registry::identify;
    use crate::transport::{HidDeviceInfo, Packet};

    const BAND: u8 = 0x15;
    const PRESET: u8 = 0x16;
    const GLOBAL_GAIN: u8 = 0x17;
    const BAND_COUNT: u8 = 0x18;
    const SAVE: u8 = 0x19;

    fn driver() -> FiioDriver {
        FiioDriver::new(&BTR13, &BTR13_PROFILE)
    }

    /// A driver that knows a device's state from its replies alone, without having sent a frame: its
    /// next frame has sequence number 0, as in the official app's examples.
    fn primed(device: &mut SimDevice) -> FiioDriver {
        let mut d = driver();
        let reads = [frame(GET, 0, BAND_COUNT, &[]), frame(GET, 0, PRESET, &[]), frame(GET, 0, GLOBAL_GAIN, &[])];
        for read in reads.into_iter().chain((0..10).map(|band| frame(GET, 0, BAND, &[band]))) {
            d.handle_input(REPORT_ID, &device.answer(&read).unwrap());
        }
        d
    }

    /// Reads and writes the official app sends a BTR13, and nothing else: no EQ switch, no band count
    /// write.
    fn official(commands: &[(bool, u8)]) -> bool {
        commands.iter().all(|&c| matches!(c, (false, BAND..=BAND_COUNT) | (true, BAND..=GLOBAL_GAIN | SAVE)))
    }

    #[test]
    fn init_reads_without_the_switch_in_unpadded_frames() {
        let mut d = driver();
        let mut device = SimDevice::new(10);
        device.preset = 11;
        let ex = run_init(&mut d, |f| device.answer(f));
        let mut expected = vec![frame(GET, 0, BAND_COUNT, &[])];
        expected.extend((0..10).map(|band| frame(GET, 1 + u16::from(band), BAND, &[band])));
        expected.extend([frame(GET, 11, PRESET, &[]), frame(GET, 12, GLOBAL_GAIN, &[])]);
        assert_eq!(ex.frames(), expected);
        assert_eq!(ex.frames()[0], hex("BB 0B 00 00 18 00 15 EE"));
        for r in &ex.sent {
            assert!(
                matches!(&r.packet, Packet::HidOutput { report_id: REPORT_ID, data } if data.len() == 8 + usize::from(data[5]))
            );
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
        }
        assert_eq!(d.value(SettingId::EqPreset), Some(11));
        assert_eq!(d.value(SettingId::EqEnabled), None);
        assert_eq!(d.eq().unwrap().bands, BTR13_FLAT);
    }

    /// As the official app, the filter type byte of a BTR13 band reply is ignored.
    #[test]
    fn band_filters_are_read_as_peaking() {
        let mut d = primed(&mut SimDevice::new(10));
        let shelf = device_frame(GET, BAND, &hex("03 FF E2 00 FA 00 8D 01"));
        d.handle_input(REPORT_ID, &shelf);
        assert_eq!(d.eq().unwrap().bands[3], EqBand::peaking(250.0, 1.41, -3.0));
    }

    #[test]
    fn apply_writes_peaking_bands_and_the_global_gain_reads_back_and_saves_last() {
        let mut device = SimDevice::new(10);
        device.preset = 7;
        let mut d = primed(&mut device);
        let mut eq = d.eq().unwrap();
        eq.bands[0] = EqBand::peaking(1000.0, 1.41, -3.5);
        eq.preamp_db = -6.0;
        let requests = d.set_eq(&eq).unwrap();
        // The official app's frames: band 0 as a peaking filter at sequence 0, the global gain, and "save
        // USER1" last.
        assert_eq!(requests[0].packet.data(), hex("AA 0A 00 00 15 08 00 FF DD 03 E8 00 8D 00 E8 EE"));
        assert_eq!(requests[10].packet.data(), frame(SET, 10, GLOBAL_GAIN, &hex("FF C4")));
        assert_eq!(requests.last().unwrap().packet.data(), frame(SET, 22, SAVE, &[7]));

        let mut d = driver();
        run_init(&mut d, |f| device.answer(f));
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, BAND); 10], vec![(true, GLOBAL_GAIN)], vec![(false, BAND); 10]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(false, GLOBAL_GAIN), (true, SAVE)]].concat());
        for r in ex.sent.iter().filter(|r| r.packet.data()[0] == SET[0]) {
            assert_eq!((r.packet.report_id(), r.reply.is_none(), r.settle_ms), (REPORT_ID, true, 100));
        }
        assert_eq!(d.eq().unwrap(), eq);

        // Other filter types are refused before anything is sent.
        eq.bands[0].filter = FilterType::LowShelf;
        assert_eq!(d.set_eq(&eq), Err(Error::InvalidEq("band 1: this device has no low shelf filter".into())));
    }

    #[test]
    fn presets_are_the_official_ones_and_only_user_presets_can_be_edited() {
        let requests = primed(&mut SimDevice::new(10)).set(SettingId::EqPreset, 11).unwrap();
        assert_eq!(
            requests[0].packet,
            Packet::HidOutput { report_id: REPORT_ID, data: hex("AA 0A 00 00 16 01 0B 43 EE") }
        );
        assert_eq!((requests[0].reply.is_none(), requests[0].settle_ms), (true, 1000));
        let mut d = driver();
        let mut device = SimDevice::new(10);
        run_init(&mut d, |f| device.answer(f));
        assert_eq!(d.set(SettingId::EqPreset, 10), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 10 }));
        let requests = d.set(SettingId::EqPreset, 8).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert!(official(&ex.commands()));
        assert_eq!((device.preset, d.value(SettingId::EqPreset)), (8, Some(8)));

        for preset in [0, 6, 7, 8, 9, 11] {
            device.preset = preset;
            let mut d = driver();
            run_init(&mut d, |f| device.answer(f));
            let result = d.set_eq(&d.eq().unwrap());
            if (7..=9).contains(&preset) {
                assert!(result.is_ok(), "USER preset {preset}");
            } else {
                assert!(matches!(result, Err(Error::InvalidEq(m)) if m.contains("built-in")), "preset {preset}");
            }
        }
    }

    /// The band count is a review's: a device reporting another count keeps its EQ untouched.
    #[test]
    fn a_device_reporting_another_band_count_gets_no_eq() {
        let mut d = driver();
        let mut device = SimDevice::new(10);
        device.band_count = 5;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [(false, BAND_COUNT), (false, PRESET), (false, GLOBAL_GAIN)]);
        assert!(matches!(&ex.updates[0], Update::Warning(m) if m.contains("reports 5 EQ bands")));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&BTR13_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 8), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }

    #[test]
    fn found_by_product_string() {
        let found = |vendor_id, product_name| {
            identify(&HidDeviceInfo { vendor_id, product_id: 0x7777, product_name }).map(|m| m.id)
        };
        assert_eq!(found(VENDOR_ID, "FIIO BTR13"), Some("fiio.btr13"));
        assert_eq!(found(VENDOR_ID, "FIIO BTR13 Pro"), None);
        assert_eq!(found(0x1234, "FIIO BTR13"), None);
    }
}
