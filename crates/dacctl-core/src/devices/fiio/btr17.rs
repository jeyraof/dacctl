//! FiiO BTR17.
//!
//! Spec: `docs/protocols/fiio/btr17.md`. The protocol is in [`super::hid`]. Unverified: built from the
//! official FiiO Control web app (4.5.2) and not yet checked on a device.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};

use super::APP_FILTERS;
use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, WriteConfirm};

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the BTR17, in its order. Only USER1–USER10 can be edited.
const BTR17_PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    choice(0x06, "hip_hop", "Hip-Hop"),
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

/// The official app's flat bands (what its Reset writes on a BTR17): Q 1.00, 0 dB, peaking.
const BTR17_FLAT: &[EqBand] = &[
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

/// Ranges and filter types as the official app allows them for the BTR17. The device computes its own
/// coefficients; the sample rate is only for drawing the response.
static BTR17_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: BTR17_FLAT,
    presets: &[],
    filter_types: &[FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf],
    device_presets: Some(DevicePresets { editable: &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9] }),
};

/// No `eq_enabled`: the official app has no EQ switch for the BTR17 (turning its EQ off disconnects it,
/// per the app's changelog).
const BTR17_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(BTR17_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's legacy path on report `0x07`: frames as long as they are, writes not awaited,
/// 100 ms between frames, and its "Save to device" (`0x19`) at the end of an apply. Like the official
/// app, it reads the EQ switch once at connect, ignores the value and never writes it.
static BTR17_PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::None,
    write_confirm: WriteConfirm::None,
    frame_gap_ms: 100,
    eq_switch: EqSwitch::CheckOnly { require_on: false },
    reread_on_enable: false,
    filter_read_as_peaking: false,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

fn open_btr17() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&BTR17, &BTR17_PROFILE))
}

/// FiiO BTR17 (`docs/protocols/fiio/btr17.md`). Its product id is unknown: found by product string.
pub static BTR17: DeviceModel = DeviceModel {
    id: "fiio.btr17",
    vendor: "FiiO",
    name: "BTR17",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO BTR17"],
    name_filters: APP_FILTERS,
    settings: BTR17_SETTINGS,
    eq: Some(&BTR17_EQ),
    open: open_btr17,
};

// Expected write frames are the official app's (FiiO Control 4.5.2, docs/protocols/fiio/hid.md); not yet
// checked on a device. No capture of a BTR17 is known: the replies here are shaped like a KA17's (sequence
// 00 00, CRC 00) and their values are invented.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::VENDOR_ID;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::eq::Eq;
    use crate::registry::identify;
    use crate::transport::{HidDeviceInfo, Packet};

    const BAND: u8 = 0x15;
    const PRESET: u8 = 0x16;
    const GLOBAL_GAIN: u8 = 0x17;
    const BAND_COUNT: u8 = 0x18;
    const SAVE: u8 = 0x19;
    const SWITCH: u8 = 0x1A;

    fn driver() -> FiioDriver {
        FiioDriver::new(&BTR17, &BTR17_PROFILE)
    }

    /// A device as the official app finds it at connect, with its EQ switch reading off.
    fn sim(preset: u8) -> SimDevice {
        let mut device = SimDevice::new(10);
        device.eq_on = false;
        device.preset = preset;
        device
    }

    /// A driver that knows a device's state from its replies alone, without having sent a frame: its
    /// next frame has sequence number 0, as in the official app's examples.
    fn primed(device: &mut SimDevice) -> FiioDriver {
        let mut d = driver();
        let reads = [SWITCH, BAND_COUNT, PRESET, GLOBAL_GAIN].map(|cmd| frame(GET, 0, cmd, &[]));
        for read in reads.into_iter().chain((0..10).map(|band| frame(GET, 0, BAND, &[band]))) {
            d.handle_input(REPORT_ID, &device.answer(&read).unwrap());
        }
        d
    }

    /// Reads and writes the official app sends a BTR17, and nothing else: the EQ switch is only read, the
    /// band count never written.
    fn official(commands: &[(bool, u8)]) -> bool {
        commands.iter().all(|&c| matches!(c, (false, BAND..=BAND_COUNT | SWITCH) | (true, BAND..=GLOBAL_GAIN | SAVE)))
    }

    #[test]
    fn init_reads_the_switch_first_and_ignores_it() {
        let mut d = driver();
        let mut device = sim(0xA0);
        let ex = run_init(&mut d, |f| device.answer(f));
        let mut expected = vec![frame(GET, 0, SWITCH, &[]), frame(GET, 1, BAND_COUNT, &[])];
        expected.extend((0..10).map(|band| frame(GET, 2 + u16::from(band), BAND, &[band])));
        expected.extend([frame(GET, 12, PRESET, &[]), frame(GET, 13, GLOBAL_GAIN, &[])]);
        assert_eq!(ex.frames(), expected);
        assert_eq!(ex.frames()[0], hex("BB 0B 00 00 1A 00 84 EE"));
        for r in &ex.sent {
            assert!(
                matches!(&r.packet, Packet::HidOutput { report_id: REPORT_ID, data } if data.len() == 8 + usize::from(data[5]))
            );
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
        }
        // The switch read off, but the EQ counts as on and there is no switch to show.
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Setting { id: SettingId::EqEnabled, .. })));
        assert_eq!(d.value(SettingId::EqEnabled), None);
        assert_eq!(d.value(SettingId::EqPreset), Some(0xA0));
        assert_eq!(d.eq().unwrap().bands, BTR17_FLAT);

        // Without an answer to the switch read, the other reads still follow.
        let mut d = driver();
        let mut device = sim(0xA0);
        let ex = run_init(&mut d, |f| if f[4] == SWITCH { None } else { device.answer(f) });
        assert_eq!(ex.sent.len(), 14);
        assert!(d.eq().is_some());
    }

    /// Turning the EQ off disconnects a BTR17 (official changelog): nothing writes the switch.
    #[test]
    fn the_eq_switch_is_never_written() {
        let mut device = sim(0xA0);
        let mut d = driver();
        let mut commands = run_init(&mut d, |f| device.answer(f)).commands();
        for value in [0, 1] {
            assert_eq!(d.set(SettingId::EqEnabled, value), Err(Error::Unsupported(SettingId::EqEnabled)));
        }
        let requests = d.set(SettingId::EqPreset, 0xA1).unwrap();
        commands.extend(run(&mut d, requests, |f| device.answer(f)).commands());
        let mut eq = d.eq().unwrap();
        eq.bands[1].gain_db = 2.0;
        let requests = d.set_eq(&eq).unwrap();
        commands.extend(run(&mut d, requests, |f| device.answer(f)).commands());
        assert!(official(&commands));
        assert_eq!(commands.iter().filter(|&&c| c == (false, SWITCH)).count(), 1);
        assert!(device.writes.iter().all(|w| w[4] != SWITCH));
        assert!(!device.eq_on);
    }

    #[test]
    fn apply_writes_the_bands_and_global_gain_reads_back_and_saves_last() {
        let mut device = sim(0xA0);
        let mut d = primed(&mut device);
        let mut eq = d.eq().unwrap();
        eq.bands[0] = EqBand::peaking(1000.0, 1.41, -3.5);
        eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
        eq.bands[9] = EqBand { filter: FilterType::HighShelf, ..EqBand::peaking(8000.0, 0.71, -24.0) };
        eq.preamp_db = -6.0;
        let requests = d.set_eq(&eq).unwrap();
        // The official app's frames (sequence 0 onwards) and "save USER1" last.
        assert_eq!(requests[0].packet.data(), hex("AA 0A 00 00 15 08 00 FF DD 03 E8 00 8D 00 E8 EE"));
        assert_eq!(requests[2].packet.data(), frame(SET, 2, BAND, &hex("02 FF DD 03 E8 00 8D 01")));
        assert_eq!(requests[9].packet.data(), frame(SET, 9, BAND, &hex("09 FF 10 1F 40 00 47 02")));
        assert_eq!(requests[10].packet.data(), frame(SET, 10, GLOBAL_GAIN, &hex("FF C4")));
        assert_eq!(requests.last().unwrap().packet.data(), frame(SET, 22, SAVE, &[0xA0]));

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

        // The official app's limits for the BTR17: gain −24 to +12 dB, and no band pass filter.
        let mut refused = |eq: &Eq| matches!(d.set_eq(eq), Err(Error::InvalidEq(_)));
        let mut bad = eq.clone();
        bad.bands[9].gain_db = -24.1;
        assert!(refused(&bad));
        bad.bands[9].gain_db = 12.1;
        assert!(refused(&bad));
        let mut bad = eq.clone();
        bad.bands[4].filter = FilterType::BandPass;
        assert!(refused(&bad));
        assert!(refused(&Eq { preamp_db: 12.5, ..eq }));
    }

    #[test]
    fn presets_are_the_official_ones_and_only_user_presets_can_be_edited() {
        let mut d = primed(&mut sim(0xA0));
        let user1 = d.set(SettingId::EqPreset, 0xA0).unwrap();
        assert_eq!(
            user1[0].packet,
            Packet::HidOutput { report_id: REPORT_ID, data: hex("AA 0A 00 00 16 01 A0 CC EE") }
        );
        assert_eq!((user1[0].reply.is_none(), user1[0].settle_ms), (true, 1000));
        let mut d = primed(&mut sim(0xA0));
        let bypass = d.set(SettingId::EqPreset, 0xF0).unwrap();
        assert_eq!(bypass[0].packet.data(), hex("AA 0A 00 00 16 01 F0 17 EE"));
        assert_eq!(d.set(SettingId::EqPreset, 0x08), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 8 }));

        for preset in [0x00, 0x06, 0xA0, 0xA5, 0xA9, 0xF0] {
            let mut device = sim(preset);
            let mut d = driver();
            run_init(&mut d, |f| device.answer(f));
            let result = d.set_eq(&d.eq().unwrap());
            if (0xA0..=0xA9).contains(&preset) {
                assert!(result.is_ok(), "USER preset {preset}");
            } else {
                assert!(matches!(result, Err(Error::InvalidEq(m)) if m.contains("built-in")), "preset {preset}");
            }
        }
    }

    #[test]
    fn a_device_reporting_another_band_count_gets_no_eq() {
        let mut d = driver();
        let mut device = sim(0xA0);
        device.band_count = 8;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [(false, SWITCH), (false, BAND_COUNT), (false, PRESET), (false, GLOBAL_GAIN)]);
        assert!(matches!(&ex.updates[0], Update::Warning(m) if m.contains("reports 8 EQ bands")));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&BTR17_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 0xA1), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }

    #[test]
    fn found_by_product_string() {
        let found = |vendor_id, product_name| {
            identify(&HidDeviceInfo { vendor_id, product_id: 0x7777, product_name }).map(|m| m.id)
        };
        assert_eq!(found(VENDOR_ID, "FIIO BTR17"), Some("fiio.btr17"));
        assert_eq!(found(VENDOR_ID, "FIIO BTR17 Pro"), None);
        assert_eq!(found(0x1234, "FIIO BTR17"), None);
    }
}
