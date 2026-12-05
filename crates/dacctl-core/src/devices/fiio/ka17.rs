//! FiiO KA17.
//!
//! Spec: `docs/protocols/fiio/ka17.md`. The protocol is in [`super::hid`]. Unverified: built from the
//! official FiiO Control web app (4.5.2) and not yet checked on a device.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::hid::{EqSwitch, FiioDriver, Padding, Profile, WriteConfirm};
use super::{APP_FILTERS, VENDOR_ID};

/// A real KA17's product id (devicePEQ capture, 2026-05-03). The official app goes by product string.
pub const PRODUCT_ID_KA17: u16 = 0x0093;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the KA17, in its order. The KA17 numbers its user presets 4, 8
/// and 9; only they can be edited.
const KA17_PRESETS: &[Choice] = &[
    choice(0, "jazz", "Jazz"),
    choice(1, "pop", "Pop"),
    choice(2, "rock", "Rock"),
    choice(3, "dance", "Dance"),
    choice(5, "rnb", "R&B"),
    choice(6, "classic", "Classic"),
    choice(7, "hip_hop", "Hip-Hop"),
    choice(4, "user1", "USER1"),
    choice(8, "user2", "USER2"),
    choice(9, "user3", "USER3"),
    choice(10, "bypass", "Bypass"),
];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (what its Reset writes on a KA17): Q 1.00, 0 dB, peaking.
const KA17_FLAT: &[EqBand] = &[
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

/// Ranges as the official app allows them for the KA17. The device computes its own coefficients; the
/// sample rate is only for drawing the response.
static KA17_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: KA17_FLAT,
    presets: &[],
    filter_types: &FilterType::ALL,
    device_presets: Some(DevicePresets { editable: &[4, 8, 9] }),
};

/// No `eq_enabled`: the official app has no EQ switch for the KA17.
const KA17_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(KA17_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's legacy path on report `0x01`: frames as long as they are, writes not awaited,
/// 200 ms between frames (its queue interval for the KA17), no EQ switch, and its "Save to device"
/// (`0x19`) at the end of an apply.
static KA17_PROFILE: Profile = Profile {
    report_id: 0x01,
    padding: Padding::None,
    write_confirm: WriteConfirm::None,
    frame_gap_ms: 200,
    eq_switch: EqSwitch::Fixed,
    reread_on_enable: false,
    filter_read_as_peaking: false,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

fn open_ka17() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&KA17, &KA17_PROFILE))
}

/// FiiO KA17 (`docs/protocols/fiio/ka17.md`).
pub static KA17: DeviceModel = DeviceModel {
    id: "fiio.ka17",
    vendor: "FiiO",
    name: "KA17",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_KA17 }],
    // devicePEQ also names a "FIIO KA17 (MQA HID)"; the official app's substring rule takes it as a KA17.
    product_names: &["FIIO KA17", "FIIO KA17 (MQA HID)"],
    name_filters: APP_FILTERS,
    settings: KA17_SETTINGS,
    eq: Some(&KA17_EQ),
    open: open_ka17,
};

// Expected write frames are the official app's (FiiO Control 4.5.2, docs/protocols/fiio/hid.md); not yet
// checked on a device.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fiio::testing::{GET, SET, SimDevice, frame, hex, run, run_init};
    use crate::driver::{Error, Update};
    use crate::registry::identify;
    use crate::transport::{HidDeviceInfo, Packet};

    const BAND: u8 = 0x15;
    const PRESET: u8 = 0x16;
    const GLOBAL_GAIN: u8 = 0x17;
    const BAND_COUNT: u8 = 0x18;
    const SAVE: u8 = 0x19;

    // Replies a real KA17 sent to devicePEQ (devicePEQ capture 2026-05-03, `fiio_fiio_ka17.json`,
    // cross-check; not seen by dacctl). Input report 1, 32 bytes: these, then zeros.
    const REAL_PRESET_USER1: &str = "BB 0B 00 00 16 01 04 00 EE";
    const REAL_BAND_COUNT: &str = "BB 0B 00 00 18 01 0A 00 EE";
    const REAL_BANDS: [&str; 10] = [
        "BB 0B 00 00 15 08 00 FF E2 00 14 01 2C 00 00 EE",
        "BB 0B 00 00 15 08 01 00 14 00 40 00 47 00 00 EE",
        "BB 0B 00 00 15 08 02 00 14 00 7D 00 47 00 00 EE",
        "BB 0B 00 00 15 08 03 00 1E 00 FA 00 47 00 00 EE",
        "BB 0B 00 00 15 08 04 00 28 01 F4 00 47 00 00 EE",
        "BB 0B 00 00 15 08 05 00 32 03 E8 00 47 00 00 EE",
        "BB 0B 00 00 15 08 06 00 1E 07 D0 00 47 00 00 EE",
        "BB 0B 00 00 15 08 07 00 14 0F A0 00 47 00 00 EE",
        "BB 0B 00 00 15 08 08 00 0A 1F 40 00 47 00 00 EE",
        "BB 0B 00 00 15 08 09 00 0A 3E 80 00 47 00 00 EE",
    ];
    const REAL_GLOBAL_GAIN: &str = "BB 0B 00 00 17 02 FF FC 00 EE";

    fn report(s: &str) -> Vec<u8> {
        let mut r = hex(s);
        r.resize(32, 0);
        r
    }

    /// The real KA17's reply to a read.
    fn real_reply(request: &[u8]) -> Option<Vec<u8>> {
        Some(report(match request[4] {
            BAND_COUNT => REAL_BAND_COUNT,
            BAND => REAL_BANDS[usize::from(request[6])],
            PRESET => REAL_PRESET_USER1,
            GLOBAL_GAIN => REAL_GLOBAL_GAIN,
            _ => return None,
        }))
    }

    fn driver() -> FiioDriver {
        FiioDriver::new(&KA17, &KA17_PROFILE)
    }

    /// A driver that knows the real KA17's state from its replies alone, without having sent a frame:
    /// its next frame has sequence number 0, as in the official app's examples.
    fn primed() -> FiioDriver {
        let mut d = driver();
        for r in [REAL_BAND_COUNT, REAL_PRESET_USER1, REAL_GLOBAL_GAIN].into_iter().chain(REAL_BANDS) {
            d.handle_input(0x01, &report(r));
        }
        d
    }

    /// Reads and writes the official app sends a KA17, and nothing else: no EQ switch, no band count write.
    fn official(commands: &[(bool, u8)]) -> bool {
        commands.iter().all(|&c| matches!(c, (false, BAND..=BAND_COUNT) | (true, BAND..=GLOBAL_GAIN | SAVE)))
    }

    #[test]
    fn init_reads_the_real_state_in_unpadded_report_1_frames_200_ms_apart() {
        let mut d = driver();
        let ex = run_init(&mut d, real_reply);
        let mut expected = vec![frame(GET, 0, BAND_COUNT, &[])];
        expected.extend((0..10).map(|band| frame(GET, 1 + u16::from(band), BAND, &[band])));
        expected.extend([frame(GET, 11, PRESET, &[]), frame(GET, 12, GLOBAL_GAIN, &[])]);
        assert_eq!(ex.frames(), expected);
        assert_eq!(ex.frames()[0], hex("BB 0B 00 00 18 00 15 EE"));
        assert_eq!(ex.frames()[1], hex("BB 0B 00 01 15 01 00 F9 EE"));
        for r in &ex.sent {
            assert!(
                matches!(&r.packet, Packet::HidOutput { report_id: 0x01, data } if data.len() == 8 + usize::from(data[5]))
            );
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 200));
        }
        assert!(ex.updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 4 }));
        assert_eq!(ex.updates.last(), Some(&Update::Eq));
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db), (Some(4), -0.4));
        assert_eq!(eq.bands[0], EqBand::peaking(20.0, 3.0, -3.0));
        assert_eq!(eq.bands[1], EqBand::peaking(64.0, 0.71, 2.0));
        assert_eq!(eq.bands[5], EqBand::peaking(1000.0, 0.71, 5.0));
        assert_eq!(eq.bands[9], EqBand::peaking(16_000.0, 0.71, 1.0));
        assert_eq!(d.value(SettingId::EqEnabled), None);
    }

    #[test]
    fn preset_change_sends_the_official_frame_without_waiting_then_reads_back() {
        let requests = primed().set(SettingId::EqPreset, 4).unwrap();
        assert_eq!(requests[0].packet, Packet::HidOutput { report_id: 0x01, data: hex("AA 0A 00 00 16 01 04 02 EE") });
        assert_eq!((requests[0].reply.is_none(), requests[0].retries, requests[0].settle_ms), (true, 0, 1000));
        let commands: Vec<_> = requests.iter().map(|r| r.packet.data()[4]).collect();
        assert_eq!(commands, [vec![PRESET, PRESET], vec![BAND; 10], vec![GLOBAL_GAIN]].concat());

        let mut d = driver();
        let mut device = SimDevice::new(10);
        run_init(&mut d, |f| device.answer(f));
        let requests = d.set(SettingId::EqPreset, 10).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        assert!(official(&ex.commands()));
        assert_eq!((device.preset, d.value(SettingId::EqPreset)), (10, Some(10)));
        assert_eq!(d.set(SettingId::EqPreset, 11), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 11 }));
    }

    #[test]
    fn apply_writes_the_bands_and_global_gain_reads_back_and_saves_last() {
        // From the real state (USER1): the official app's first band frame, at sequence 0.
        let mut d = primed();
        let mut eq = d.eq().unwrap();
        eq.bands[0] = flat_band(32.0);
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests[0].packet.data(), hex("AA 0A 00 00 15 08 00 00 00 00 20 00 64 00 CC EE"));
        assert_eq!(requests.last().unwrap().packet.data(), frame(SET, 22, SAVE, &[4]));

        let mut d = driver();
        let mut device = SimDevice::new(10);
        device.preset = 8;
        run_init(&mut d, |f| device.answer(f));
        let mut eq = d.eq().unwrap();
        eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
        eq.preamp_db = -6.0;
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, BAND); 10], vec![(true, GLOBAL_GAIN)], vec![(false, BAND); 10]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(false, GLOBAL_GAIN), (true, SAVE)]].concat());
        // The init took sequence numbers 0–12.
        let frames = ex.frames();
        assert_eq!(frames[2], frame(SET, 15, BAND, &hex("02 FF DD 03 E8 00 8D 01")));
        assert_eq!(frames[10], frame(SET, 23, GLOBAL_GAIN, &hex("FF C4")));
        assert_eq!(frames[22], frame(SET, 35, SAVE, &[8]));
        for r in ex.sent.iter().filter(|r| r.packet.data()[0] == SET[0]) {
            assert_eq!((r.packet.report_id(), r.reply.is_none(), r.settle_ms), (0x01, true, 200));
        }
        assert_eq!(d.eq().unwrap(), eq);
        assert_eq!(device.writes.last(), frames.last());
    }

    #[test]
    fn built_in_presets_and_bypass_cannot_be_edited() {
        for preset in [0, 4, 7, 8, 9, 10] {
            let mut d = driver();
            let mut device = SimDevice::new(10);
            device.preset = preset;
            run_init(&mut d, |f| device.answer(f));
            let result = d.set_eq(&d.eq().unwrap());
            if [4, 8, 9].contains(&preset) {
                assert!(result.is_ok(), "USER preset {preset}");
            } else {
                assert!(matches!(result, Err(Error::InvalidEq(m)) if m.contains("built-in")), "preset {preset}");
            }
        }
    }

    #[test]
    fn a_device_reporting_another_band_count_gets_no_eq() {
        let mut d = driver();
        let mut device = SimDevice::new(10);
        device.band_count = 5;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [(false, BAND_COUNT), (false, PRESET), (false, GLOBAL_GAIN)]);
        assert!(matches!(&ex.updates[0], Update::Warning(m) if m.contains("reports 5 EQ bands")));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&KA17_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 8), Err(Error::NotReady(SettingId::EqPreset)));
    }

    #[test]
    fn found_by_product_id_or_product_string() {
        let found = |product_id, product_name| {
            identify(&HidDeviceInfo { vendor_id: VENDOR_ID, product_id, product_name }).map(|m| m.id)
        };
        assert_eq!(found(PRODUCT_ID_KA17, ""), Some("fiio.ka17"));
        assert_eq!(found(0x7777, "FIIO KA17"), Some("fiio.ka17"));
        assert_eq!(found(0x7777, "FIIO KA17 (MQA HID)"), Some("fiio.ka17"));
    }
}
