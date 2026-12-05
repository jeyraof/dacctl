//! FiiO KA15.
//!
//! Spec: `docs/protocols/fiio/ka15.md`. The protocol is in [`super::hid`]. Unverified: built from the
//! official FiiO Control web app (4.5.2) and not yet checked on a device.

use crate::driver::Driver;
use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::hid::{EqSwitch, FiioDriver, Padding, Profile, REPORT_ID, WriteConfirm};
use super::{APP_FILTERS, VENDOR_ID};

/// A real KA15's product id (devicePEQ capture, 2026-05-03). The official app goes by product string.
pub const PRODUCT_ID_KA15: u16 = 0x0104;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the KA15, in its order. Only USER1–USER3 can be edited.
const KA15_PRESETS: &[Choice] = &[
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
    choice(10, "close_eq", "Close EQ"),
];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands: Q 1.00, 0 dB, peaking.
const KA15_FLAT: &[EqBand] = &[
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

/// Ranges as the official app allows them for the KA15. The device computes its own coefficients; the
/// sample rate is only for drawing the response.
static KA15_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.25, max: 8.0, step: 0.01 },
    preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 96_000.0,
    default_bands: KA15_FLAT,
    presets: &[],
    filter_types: &FilterType::ALL,
    device_presets: Some(DevicePresets { editable: &[7, 8, 9] }),
};

/// No `eq_enabled`: the official app has no EQ switch for the KA15.
const KA15_SETTINGS: &[SettingSpec] = &[SettingSpec {
    id: SettingId::EqPreset,
    label: "EQ Preset",
    kind: SettingKind::Choice(KA15_PRESETS),
    unit: Unit::NONE,
}];

/// The official app's legacy path on report `0x07`: frames as long as they are, writes not awaited (a real
/// KA15 echoes them, the driver ignores the echoes), 100 ms between frames, no EQ switch, and its "Save
/// to device" (`0x19`) at the end of an apply.
static KA15_PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::None,
    write_confirm: WriteConfirm::None,
    frame_gap_ms: 100,
    eq_switch: EqSwitch::Fixed,
    reread_on_enable: false,
    filter_read_as_peaking: false,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

fn open_ka15() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&KA15, &KA15_PROFILE))
}

/// FiiO KA15 (`docs/protocols/fiio/ka15.md`).
pub static KA15: DeviceModel = DeviceModel {
    id: "fiio.ka15",
    vendor: "FiiO",
    name: "KA15",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_KA15 }],
    product_names: &["FIIO KA15"],
    name_filters: APP_FILTERS,
    settings: KA15_SETTINGS,
    eq: Some(&KA15_EQ),
    open: open_ka15,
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

    // Reports a real KA15 sent to devicePEQ (devicePEQ capture 2026-05-03, `fiio_fiio_ka15.json`,
    // cross-check; not seen by dacctl). Input report 7, 63 bytes: these, then zeros. They carry the
    // device's own sequence number (devicePEQ sends 00 00) and a valid CRC, and bytes of earlier frames
    // follow `EE`. The device sent them out of order (the global gain's number comes before the bands').
    const REAL_PRESET_USER3: &str = "BB 0B 00 3F 16 01 09 DC EE 00 14 00 3C 00 F6 EE";
    const REAL_BAND_COUNT: &str = "BB 0B 00 41 18 01 0A 77 EE 00 14 00 3C 00 F6 EE";
    const REAL_BANDS: [&str; 10] = [
        "BB 0B 00 43 15 08 00 00 2A 00 14 00 3C 00 52 EE",
        "BB 0B 00 44 15 08 01 00 0C 00 38 01 22 00 F5 EE",
        "BB 0B 00 45 15 08 02 FF E1 00 96 00 46 00 F6 EE",
        "BB 0B 00 46 15 08 03 00 76 01 AE 01 7E 00 88 EE",
        "BB 0B 00 47 15 08 04 FF D9 03 02 00 5A 00 9A EE",
        "BB 0B 00 48 15 08 05 00 13 0B 54 01 74 00 31 EE",
        "BB 0B 00 49 15 08 06 00 43 13 88 00 64 00 19 EE",
        "BB 0B 00 4A 15 08 07 00 1A 1C 20 01 EC 00 AC EE",
        "BB 0B 00 4B 15 08 08 00 00 00 64 00 64 00 56 EE",
        "BB 0B 00 4C 15 08 09 00 00 00 64 00 64 00 0C EE",
    ];
    const REAL_GLOBAL_GAIN: &str = "BB 0B 00 42 17 02 00 00 AC EE 14 00 3C 00 F6 EE";
    /// Its echoes of a global gain and a band write, and its answer to `0x19` (same capture).
    const REAL_ECHOES: [&str; 3] =
        ["AA 0A 00 5A 17 02 00 00 C4 EE", "AA 0A 00 5F 15 08 03 00 76 01 AE 01 7F 00 FB EE", "00 EE 00 66"];

    fn report(s: &str) -> Vec<u8> {
        let mut r = hex(s);
        r.resize(63, 0);
        r
    }

    /// The real KA15's reply to a read.
    fn real_reply(request: &[u8]) -> Option<Vec<u8>> {
        Some(report(match request[4] {
            BAND_COUNT => REAL_BAND_COUNT,
            BAND => REAL_BANDS[usize::from(request[6])],
            PRESET => REAL_PRESET_USER3,
            GLOBAL_GAIN => REAL_GLOBAL_GAIN,
            _ => return None,
        }))
    }

    fn driver() -> FiioDriver {
        FiioDriver::new(&KA15, &KA15_PROFILE)
    }

    /// A driver that knows the real KA15's state from its replies alone, without having sent a frame:
    /// its next frame has sequence number 0, as in the official app's examples.
    fn primed() -> FiioDriver {
        let mut d = driver();
        for r in [REAL_BAND_COUNT, REAL_PRESET_USER3, REAL_GLOBAL_GAIN].into_iter().chain(REAL_BANDS) {
            d.handle_input(REPORT_ID, &report(r));
        }
        d
    }

    /// Reads and writes the official app sends a KA15, and nothing else: no EQ switch, no band count write.
    fn official(commands: &[(bool, u8)]) -> bool {
        commands.iter().all(|&c| matches!(c, (false, BAND..=BAND_COUNT) | (true, BAND..=GLOBAL_GAIN | SAVE)))
    }

    #[test]
    fn init_reads_the_real_state_in_unpadded_frames() {
        let mut d = driver();
        let ex = run_init(&mut d, real_reply);
        let mut expected = vec![frame(GET, 0, BAND_COUNT, &[])];
        expected.extend((0..10).map(|band| frame(GET, 1 + u16::from(band), BAND, &[band])));
        expected.extend([frame(GET, 11, PRESET, &[]), frame(GET, 12, GLOBAL_GAIN, &[])]);
        assert_eq!(ex.frames(), expected);
        for r in &ex.sent {
            assert!(
                matches!(&r.packet, Packet::HidOutput { report_id: REPORT_ID, data } if data.len() == 8 + usize::from(data[5]))
            );
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
        }
        assert!(ex.updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 9 }));
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db), (Some(9), 0.0));
        assert_eq!(eq.bands[0], EqBand::peaking(20.0, 0.6, 4.2));
        assert_eq!(eq.bands[2], EqBand::peaking(150.0, 0.7, -3.1));
        assert_eq!(eq.bands[3], EqBand::peaking(430.0, 3.82, 11.8));
        assert_eq!(eq.bands[9], EqBand::peaking(100.0, 1.0, 0.0));
        // The real values are within the official app's ranges, so they can be applied back as they are.
        assert_eq!(KA15_EQ.validate(&eq), Ok(()));
    }

    #[test]
    fn write_echoes_and_the_save_answer_change_nothing() {
        let mut d = primed();
        let before = d.eq();
        for r in REAL_ECHOES {
            assert!(d.handle_input(REPORT_ID, &report(r)).is_empty());
        }
        assert_eq!(d.eq(), before);
    }

    #[test]
    fn preset_change_sends_the_official_frame_without_waiting_then_reads_back() {
        let requests = primed().set(SettingId::EqPreset, 7).unwrap();
        assert_eq!(
            requests[0].packet,
            Packet::HidOutput { report_id: REPORT_ID, data: hex("AA 0A 00 00 16 01 07 E0 EE") }
        );
        assert_eq!((requests[0].reply.is_none(), requests[0].retries, requests[0].settle_ms), (true, 0, 1000));
        let commands: Vec<_> = requests.iter().map(|r| r.packet.data()[4]).collect();
        assert_eq!(commands, [vec![PRESET, PRESET], vec![BAND; 10], vec![GLOBAL_GAIN]].concat());

        // Close EQ is one of its presets.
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
        // From the real state (USER3).
        let mut d = primed();
        let mut eq = d.eq().unwrap();
        eq.bands[0] = flat_band(32.0);
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests[0].packet.data(), hex("AA 0A 00 00 15 08 00 00 00 00 20 00 64 00 CC EE"));
        assert_eq!(requests.last().unwrap().packet.data(), frame(SET, 22, SAVE, &[9]));

        let mut d = driver();
        let mut device = SimDevice::new(10);
        device.preset = 7;
        run_init(&mut d, |f| device.answer(f));
        let mut eq = d.eq().unwrap();
        eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
        eq.preamp_db = 3.0;
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(&mut d, requests, |f| device.answer(f));
        let expected = [vec![(true, BAND); 10], vec![(true, GLOBAL_GAIN)], vec![(false, BAND); 10]];
        assert_eq!(ex.commands(), [expected.concat(), vec![(false, GLOBAL_GAIN), (true, SAVE)]].concat());
        // The init took sequence numbers 0–12.
        let frames = ex.frames();
        assert_eq!(frames[2], frame(SET, 15, BAND, &hex("02 FF DD 03 E8 00 8D 01")));
        assert_eq!(frames[10], frame(SET, 23, GLOBAL_GAIN, &hex("00 1E")));
        assert_eq!(frames[22], frame(SET, 35, SAVE, &[7]));
        for r in ex.sent.iter().filter(|r| r.packet.data()[0] == SET[0]) {
            assert_eq!((r.packet.report_id(), r.reply.is_none(), r.settle_ms), (REPORT_ID, true, 100));
        }
        assert_eq!(d.eq().unwrap(), eq);
        assert_eq!(device.writes.last(), frames.last());
    }

    #[test]
    fn built_in_presets_and_close_eq_cannot_be_edited() {
        for preset in 0..=10 {
            let mut d = driver();
            let mut device = SimDevice::new(10);
            device.preset = preset;
            run_init(&mut d, |f| device.answer(f));
            let result = d.set_eq(&d.eq().unwrap());
            if (7..=9).contains(&preset) {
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
        device.band_count = 8;
        let ex = run_init(&mut d, |f| device.answer(f));
        assert_eq!(ex.commands(), [(false, BAND_COUNT), (false, PRESET), (false, GLOBAL_GAIN)]);
        assert!(matches!(&ex.updates[0], Update::Warning(m) if m.contains("reports 8 EQ bands")));
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&KA15_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::EqPreset, 8), Err(Error::NotReady(SettingId::EqPreset)));
        assert!(device.writes.is_empty());
    }

    #[test]
    fn found_by_product_id_or_product_string() {
        let found = |product_id, product_name| {
            identify(&HidDeviceInfo { vendor_id: VENDOR_ID, product_id, product_name }).map(|m| m.id)
        };
        assert_eq!(found(PRODUCT_ID_KA15, ""), Some("fiio.ka15"));
        assert_eq!(found(0x7777, "FIIO KA15"), Some("fiio.ka15"));
        assert_eq!(found(0x7777, " fiio ka15 "), Some("fiio.ka15"));
    }
}
