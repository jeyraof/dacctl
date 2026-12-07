//! TANCHJIM SPACE II, SPACE PRO and SPACE PRO AT, USB-C DAC/amp dongles with 3.5 mm and 4.4 mm outputs.
//! The official app treats the three alike (its `isSPACEII`): the same settings, ranges and frames.
//!
//! Spec: `docs/protocols/tanchjim/space-ii.md`, `space-pro.md`, `space-pro-at.md`. The protocol is in
//! [`super::ttgk`].

use crate::driver::Driver;
use crate::eq::{EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidFilter, HidId};

use super::VENDOR_ID;
use super::ttgk::{Profile, Query, TtgkDriver};

/// The SPACE II's PID in the official app's table (`StarGate2Command.getDeviceByVidPid`).
pub const PRODUCT_ID_SPACE_II: u16 = 0x4381;
/// The SPACE PRO's PID: in the official app's table, and seen on a real SPACE PRO (devicePEQ capture).
pub const PRODUCT_ID_SPACE_PRO: u16 = 0x4367;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's digital filters for the SPACE series, with its English names (the device's numbers
/// start at 1).
const DIGITAL_FILTERS: &[Choice] = &[
    choice(1, "low_latency", "Low latency fast steep descent"),
    choice(2, "fast_steep", "Fast descent with phase compensation"),
    choice(3, "slow_descent", "Low latency slow descent"),
    choice(4, "slow_steep", "Slow descent with phase compensation"),
    choice(5, "non_over_sampling", "Non over-sampling filter"),
];

/// The official app's "Low gain 2Vrms" and "High gain 4Vrms".
const GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

/// The official app's "DAC mode" (Chinese: DAC output mode). Class AB and Class H are the classes of the
/// DAC's headphone amplifier supply, like iBasso's "DAC Analog Supply".
const DAC_OUTPUT_MODES: &[Choice] = &[choice(0, "class_ab", "Class AB"), choice(1, "class_h", "Class H")];

/// In the order of the official app's device screen. Its volume (`80 85`, `01 85 01 <v>`) is left out: the
/// app follows every volume change with a flash save (`01 04`), and dacctl's volume slider writes while it
/// is dragged (docs/protocols/tanchjim/space-ii.md).
const SETTINGS: &[SettingSpec] = &[
    SettingSpec { id: SettingId::Gain, label: "Gain", kind: SettingKind::Choice(GAIN), unit: Unit::NONE },
    SettingSpec {
        id: SettingId::DigitalFilter,
        label: "Digital Filter",
        kind: SettingKind::Choice(DIGITAL_FILTERS),
        unit: Unit::NONE,
    },
    // Whole dB, -15 to +15, as the official app's microphone screen offers it for TTGK devices. Written
    // when the slider is released (each write also saves to flash).
    SettingSpec {
        id: SettingId::MicGain,
        label: "Microphone Gain",
        kind: SettingKind::Range { min: -15, max: 15, step: 1 },
        unit: Unit::DB,
    },
    SettingSpec {
        id: SettingId::AmpMode,
        label: "DAC Output Mode",
        kind: SettingKind::Choice(DAC_OUTPUT_MODES),
        unit: Unit::NONE,
    },
    // The app's "DAC DRE optimization" switch.
    SettingSpec { id: SettingId::Dre, label: "DRE Optimization", kind: SettingKind::Toggle, unit: Unit::NONE },
    // Whole dB. The app's slider goes to ±127 dB for TTGK devices; a WalkPlay device (NiceHCK Octave)
    // mishandles 48 dB and more, so dacctl stops at ±47 until a real SPACE shows more works.
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -47, max: 47, step: 1 },
        unit: Unit::DB,
    },
];

const fn band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.71, 0.0)
}

/// The official app's reset EQ for the SPACE series (`Space2Command.DEFAULT_EFFECT_EQ`, the toolbar's
/// reset in its sound settings): ten flat bands, Q 0.71, global gain 0 dB.
const FLAT: &[EqBand] = &[
    band(31.0),
    band(62.0),
    band(125.0),
    band(250.0),
    band(500.0),
    band(1000.0),
    band(2000.0),
    band(4000.0),
    band(8000.0),
    band(16_000.0),
];

/// Limits of the official app's EQ editor for TTGK devices, as for the STARGATE II, with ten bands.
static SPACE_EQ: EqSpec = EqSpec {
    bands: 10,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -10.0, max: 10.0, step: 0.1 },
    q: Limits { min: 0.1, max: 5.0, step: 0.01 },
    preamp_db: Limits { min: -8.0, max: 4.0, step: 1.0 },
    sample_rate_hz: 96_000.0,
    default_bands: FLAT,
    // Official, community and game EQs come from TANCHJIM's server; none ship in the app.
    presets: &[],
    filter_types: &[FilterType::Peaking],
    device_presets: None,
};

/// The official app's reads, in its order: its device screen (`Space2Command.getBaseInfo`: version,
/// microphone gain, digital filter, gain, DAC output mode, DRE, balance; the app also reads the volume
/// after the version, which dacctl does not offer), then the EQ, which it reads when its sound settings
/// open.
const QUERIES: &[Query] = &[
    Query::Version,
    Query::MicGain,
    Query::DigitalFilter,
    Query::Gain,
    Query::DacMode,
    Query::Dre,
    Query::Balance,
    Query::Eq,
];

static SPACE_II_PROFILE: Profile = Profile { model: &SPACE_II, queries: QUERIES };
static SPACE_PRO_PROFILE: Profile = Profile { model: &SPACE_PRO, queries: QUERIES };
static SPACE_PRO_AT_PROFILE: Profile = Profile { model: &SPACE_PRO_AT, queries: QUERIES };

fn open_space_ii() -> Box<dyn Driver> {
    Box::new(TtgkDriver::new(&SPACE_II_PROFILE))
}

fn open_space_pro() -> Box<dyn Driver> {
    Box::new(TtgkDriver::new(&SPACE_PRO_PROFILE))
}

fn open_space_pro_at() -> Box<dyn Driver> {
    Box::new(TtgkDriver::new(&SPACE_PRO_AT_PROFILE))
}

pub static SPACE_II: DeviceModel = DeviceModel {
    id: "tanchjim.space-ii",
    vendor: "TANCHJIM",
    name: "SPACE II",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_SPACE_II }],
    product_names: &["TANCHJIM-SPACE II"],
    name_filters: &[],
    settings: SETTINGS,
    eq: Some(&SPACE_EQ),
    open: open_space_ii,
};

pub static SPACE_PRO: DeviceModel = DeviceModel {
    id: "tanchjim.space-pro",
    vendor: "TANCHJIM",
    name: "SPACE PRO",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_SPACE_PRO }],
    product_names: &["TANCHJIM-SPACE PRO"],
    name_filters: &[],
    settings: SETTINGS,
    eq: Some(&SPACE_EQ),
    open: open_space_pro,
};

/// The "Asano Tanch" edition of the SPACE PRO. Its PID is unknown (the official app picks the model by
/// product string, and its PID table maps every other `0x3302` PID to it), so it is found by product
/// string among TANCHJIM's (WalkPlay's) devices.
pub static SPACE_PRO_AT: DeviceModel = DeviceModel {
    id: "tanchjim.space-pro-at",
    vendor: "TANCHJIM",
    name: "SPACE PRO AT",
    verified: false,
    hid_ids: &[],
    product_names: &["TANCHJIM-SPACE PRO AT"],
    name_filters: &[HidFilter::vendor(VENDOR_ID)],
    settings: SETTINGS,
    eq: Some(&SPACE_EQ),
    open: open_space_pro_at,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::tanchjim::ttgk::{CUSTOM_EQ, FRAME_LEN, REPORT_ID};
    use crate::driver::{Error, Update};
    use crate::eq::Eq;
    use crate::transport::{Packet, Request};

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// A 63-byte frame or input report: `head`, then zeros.
    fn frame(head: &[u8]) -> Vec<u8> {
        let mut out = head.to_vec();
        out.resize(FRAME_LEN, 0);
        out
    }

    fn setting(id: SettingId, value: i32) -> Update {
        Update::Setting { id, value }
    }

    /// A value of every setting: its first or its last.
    fn some_value(spec: &SettingSpec, last: bool) -> i32 {
        match spec.kind {
            SettingKind::Range { min, max, .. } => {
                if last {
                    max
                } else {
                    min
                }
            }
            SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
            SettingKind::Toggle => i32::from(!last),
            SettingKind::Choice(choices) => choices[if last { choices.len() - 1 } else { 0 }].value,
        }
    }

    // Expected frames below are what the official app (TANCHJIM 2.5.8) sends for the same input, worked
    // out from its frame strings (docs/protocols/tanchjim/ttgk.md, "SPACE 계열").

    #[test]
    fn init_queries_match_the_official_app() {
        for model in [&SPACE_II, &SPACE_PRO, &SPACE_PRO_AT] {
            let requests = model.open().init_requests();
            // The official app also reads the volume (`80 85`) after the version; dacctl does not.
            let mut expected = vec![
                frame(&[0x80, 0x0C]),
                frame(&[0x80, 0x02]),
                frame(&[0x80, 0x11]),
                frame(&[0x80, 0x19]),
                frame(&[0x80, 0x1D]),
                frame(&[0x80, 0x32]),
                frame(&[0x80, 0x16, 0x02, 0x00]),
                frame(&[0x80, 0x16, 0x02, 0x01]),
            ];
            expected.extend((0..10).map(|i| frame(&[0x80, 0x09, 0x1F, 0x00, i])));
            expected.push(frame(&[0x80, 0x03, 0x02, 0x00, 0x00]));
            assert_eq!(data(&requests), expected, "{}", model.id);
            for r in &requests {
                assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
                assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (300, 1, 20));
            }
        }
    }

    #[test]
    fn balance_replies_match_their_channel() {
        let requests = SPACE_II.open().init_requests();
        let left = frame(&[0x80, 0x16, 0x02, 0x00, 0x00, 0xFC]);
        let right = frame(&[0x80, 0x16, 0x02, 0x01, 0x00, 0x00]);
        assert!(requests[6].is_reply(REPORT_ID, &left) && !requests[6].is_reply(REPORT_ID, &right));
        assert!(requests[7].is_reply(REPORT_ID, &right) && !requests[7].is_reply(REPORT_ID, &left));
        assert!(requests[2].is_reply(REPORT_ID, &frame(&[0x80, 0x11, 0x00, 0x01])));
        assert!(!requests[2].is_reply(REPORT_ID, &frame(&[0x80, 0x19, 0x00, 0x01])));
    }

    // Replies below are from a real SPACE PRO, firmware 1.0, VID 0x3302, PID 0x4367 (devicePEQ capture
    // `walkplay_schemeno16_tanchjim_space_pro.json`, community, real device, 2026-05-03). devicePEQ sent
    // its own, shorter queries, so byte 2 and the bytes after each reply's fields hold what was left in
    // the device's buffer.

    const REAL_VERSION: &str =
        "80 0C 00 31 2E 30 00 00 00 00 40 B6 B3 EB 85 EA 5A 57 3A 4A 4C 14 7A 16 A5 A8 C5 E8 03 B5 00 00 00 02 00 65";
    const REAL_BANDS: [&str; 10] = [
        "80 09 00 00 00 00 00 00 00 00 40 5D A4 5D 80 81 A0 A2 3F A3 5B A2 7F 7F 5F 5D C0 3E 00 B6 00 00 00 02 00 65",
        "80 09 00 00 01 00 00 00 00 00 40 1D CC BC 80 03 4B 44 3F E3 33 43 7F FD B4 BB C0 7D 00 B6 00 00 00 02 00 65",
        "80 09 00 00 02 00 00 00 00 00 40 8C 99 79 81 94 BC 8A 3E 74 66 86 7E 6C 43 75 C1 FA 00 B6 00 00 00 02 00 65",
        "80 09 00 00 03 00 00 00 00 00 40 E3 2B F3 82 52 FA 1D 3D 1D D4 0C 7D AE 05 E2 C2 F4 01 B6 00 00 00 02 00 65",
        "80 09 00 00 04 00 00 00 00 00 40 EE DC E5 85 E8 34 5D 3A 12 23 1A 7A 18 CB A2 C5 E8 03 B6 00 00 00 02 00 65",
        "80 09 00 00 05 00 00 00 00 00 40 08 35 C7 8B 4E 87 39 35 F8 CA 38 74 B2 78 C6 CA D0 07 B6 00 00 00 02 00 65",
        "80 09 00 00 06 00 00 00 00 00 40 C3 29 6C 97 BA 3E 44 2C 3D D6 93 68 46 C1 BB D3 A0 0F B6 00 00 00 02 00 65",
        "80 09 00 00 07 00 00 00 00 00 40 BB 29 04 AE AB AA AA 1E 45 D6 FB 51 55 55 55 E1 40 1F B6 00 00 00 02 00 65",
        "80 09 00 00 08 00 00 00 00 00 40 44 D3 3E D8 78 59 82 0F BC 2C C1 27 88 A6 7D F0 80 3E B6 00 00 00 02 00 65",
        "80 09 00 00 09 00 00 00 00 00 40 B6 B3 EB 85 EA 5A 57 3A 4A 4C 14 7A 16 A5 A8 C5 E8 03 B5 00 00 00 02 00 65",
    ];
    /// Global gain 0 dB. Bytes from 10 on are left over from the band 9 reply.
    const REAL_PREAMP: &str =
        "80 03 02 00 00 00 00 00 00 00 40 B6 B3 EB 85 EA 5A 57 3A 4A 4C 14 7A 16 A5 A8 C5 E8 03 B5 00 00 00 02 00 65";

    fn space_pro_with_real_eq() -> Box<dyn Driver> {
        let mut d = SPACE_PRO.open();
        for band in REAL_BANDS {
            d.handle_input(REPORT_ID, &frame(&hex(band)));
        }
        d.handle_input(REPORT_ID, &frame(&hex(REAL_PREAMP)));
        d
    }

    #[test]
    fn version_and_eq_from_real_replies() {
        let mut d = SPACE_PRO.open();
        assert_eq!(d.handle_input(REPORT_ID, &frame(&hex(REAL_VERSION))), vec![Update::Firmware("1.0".into())]);
        for band in REAL_BANDS {
            assert!(d.handle_input(REPORT_ID, &frame(&hex(band))).is_empty());
        }
        assert_eq!(d.handle_input(REPORT_ID, &frame(&hex(REAL_PREAMP))), vec![Update::Eq]);
        let freqs = [62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0, 1000.0];
        assert_eq!(
            d.eq(),
            Some(Eq {
                preamp_db: 0.0,
                // Q 182/256 and (band 9) 181/256, both 0.71 as the official app shows them.
                bands: freqs.iter().map(|&f| EqBand::peaking(f, 0.71, 0.0)).collect(),
                preset: Some(0x65),
            })
        );
    }

    /// Bands 0 to 8 hold the coefficients of Q 0.71, so writing them back as read gives the device's bytes.
    /// Band 9 was stored with another Q (181/256); written back from the rounded 0.71, as the official app
    /// would, it gets the coefficients of band 4 (also 1 kHz, Q 182/256).
    #[test]
    fn band_frames_reproduce_the_real_device_bytes() {
        let mut d = space_pro_with_real_eq();
        let requests = d.set_eq(&d.eq().unwrap()).unwrap();
        assert_eq!(requests.len(), 13);
        for (i, band) in REAL_BANDS.iter().enumerate() {
            let frame = requests[i].packet.data();
            assert_eq!(frame.len(), 63);
            assert_eq!(&frame[..7], &[0x01, 0x09, 0x18, 0x00, i as u8, 0x00, 0x00]);
            if i < 9 {
                assert_eq!(&frame[7..36], &hex(band)[7..36], "band {i}");
            }
        }
        let band9 = requests[9].packet.data();
        assert_eq!(&band9[7..27], &hex(REAL_BANDS[4])[7..27]);
        assert_ne!(&band9[7..27], &hex(REAL_BANDS[9])[7..27]);
        assert_eq!(&band9[27..36], &hex("E8 03 B6 00 00 00 02 00 65")[..]);
        // Global gain and the save sequence, as for every TTGK device.
        let mut dac = vec![0x01, 0x03, 0x02, 0x00, 0x00];
        dac.resize(34, 0);
        assert_eq!(
            data(&requests[10..]),
            vec![dac, frame(&[0x01, 0x0A, 0x04, 0x00, 0x00, 0xFF, 0xFF]), frame(&[0x01, 0x01])]
        );
    }

    #[test]
    fn eq_writes_use_the_peaking_type_and_the_custom_preset_number() {
        let mut d = space_pro_with_real_eq();
        let mut eq = d.eq().unwrap();
        eq.bands[2].gain_db = -3.5;
        eq.preset = None;
        let requests = d.set_eq(&eq).unwrap();
        // 250 Hz, Q 0.71, -3.5 dB (80 FC), peaking, the custom EQ's number 20.
        assert_eq!(requests[2].packet.data()[27..36], [0xFA, 0x00, 0xB6, 0x00, 0x80, 0xFC, 0x02, 0x00, CUSTOM_EQ]);
        for r in &requests[..10] {
            assert_eq!(r.packet.data()[33], 0x02);
        }
    }

    #[test]
    fn one_byte_settings_read_and_write() {
        let mut d = SPACE_II.open();
        // Value in byte 3, as the official app reads it.
        let replies = [
            ([0x80, 0x11, 0x00, 0x02], setting(SettingId::DigitalFilter, 2)),
            ([0x80, 0x19, 0x00, 0x01], setting(SettingId::Gain, 1)),
            ([0x80, 0x1D, 0x00, 0x00], setting(SettingId::AmpMode, 0)),
            // DRE: 00 is on.
            ([0x80, 0x32, 0x00, 0x00], setting(SettingId::Dre, 1)),
        ];
        for (reply, update) in replies {
            assert_eq!(d.handle_input(REPORT_ID, &frame(&reply)), vec![update]);
        }
        assert_eq!(d.handle_input(REPORT_ID, &frame(&[0x80, 0x32, 0x00, 0x01])), vec![setting(SettingId::Dre, 0)]);
        assert_eq!(d.value(SettingId::Dre), Some(0));

        // DAC settings: one frame each, no save, 700 ms to settle.
        let writes = [
            (SettingId::DigitalFilter, 5, [0x01, 0x11, 0x01, 0x05]),
            (SettingId::Gain, 0, [0x01, 0x19, 0x01, 0x00]),
            (SettingId::AmpMode, 1, [0x01, 0x1D, 0x01, 0x01]),
            (SettingId::Dre, 1, [0x01, 0x32, 0x01, 0x00]),
            (SettingId::Dre, 0, [0x01, 0x32, 0x01, 0x01]),
        ];
        for (id, value, expected) in writes {
            let requests = d.set(id, value).unwrap();
            assert_eq!(data(&requests), vec![frame(&expected)], "{id:?}");
            assert_eq!(requests[0].settle_ms, 700);
            assert_eq!(d.value(id), Some(value));
        }
        // The official app's choices only.
        assert_eq!(
            d.set(SettingId::DigitalFilter, 0),
            Err(Error::OutOfRange { id: SettingId::DigitalFilter, value: 0 })
        );
        assert_eq!(d.set(SettingId::Dre, 2), Err(Error::OutOfRange { id: SettingId::Dre, value: 2 }));
    }

    /// The app's volume (`80 85`, `01 85 01 <v>` with `01 04`) is not offered: never read, written or
    /// taken from a reply.
    #[test]
    fn volume_is_not_offered() {
        for model in [&SPACE_II, &SPACE_PRO, &SPACE_PRO_AT] {
            assert!(model.setting(SettingId::Volume).is_none(), "{}", model.id);
            let mut d = model.open();
            assert!(d.init_requests().iter().all(|r| r.packet.data()[1] != 0x85));
            assert!(d.handle_input(REPORT_ID, &frame(&[0x80, 0x85, 0x00, 0x20])).is_empty());
            assert_eq!(d.value(SettingId::Volume), None);
            assert_eq!(d.set(SettingId::Volume, 30), Err(Error::Unsupported(SettingId::Volume)));
        }
    }

    #[test]
    fn values_the_model_does_not_offer_stay_unknown() {
        let mut d = SPACE_PRO.open();
        let replies = [
            [0x80, 0x11, 0x00, 0x00],
            [0x80, 0x11, 0x00, 0x06],
            [0x80, 0x32, 0x00, 0x02],
            [0x80, 0x19, 0x00, 0x02],
            [0x80, 0x1D, 0x00, 0x02],
        ];
        for reply in replies {
            assert!(d.handle_input(REPORT_ID, &frame(&reply)).is_empty(), "{reply:02X?}");
        }
        for id in [SettingId::DigitalFilter, SettingId::Dre, SettingId::Gain, SettingId::AmpMode] {
            assert_eq!(d.value(id), None);
            assert_eq!(d.set(id, 1), Err(Error::NotReady(id)));
        }
    }

    #[test]
    fn balance_from_both_channels() {
        let mut d = SPACE_II.open();
        // Whole dB in byte 5; byte 4 is not read (a WalkPlay device leaves it as it was).
        assert!(d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x00, 0xF5, 0x00])).is_empty());
        assert_eq!(
            d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x01, 0x00, 0xFC])),
            vec![setting(SettingId::Balance, -4)]
        );
        // Left attenuated by 25 dB: leans right.
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x00, 0x00, 0xE7]));
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x01, 0x00, 0x00]));
        assert_eq!(d.value(SettingId::Balance), Some(25));
        // Beyond dacctl's range: shown at its end.
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x00, 0x00, 0x9C]));
        assert_eq!(d.value(SettingId::Balance), Some(47));
        // Not a channel.
        assert!(d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x02, 0x00, 0x00])).is_empty());
    }

    #[test]
    fn balance_writes_attenuate_one_channel() {
        let mut d = SPACE_PRO_AT.open();
        assert_eq!(d.set(SettingId::Balance, 3), Err(Error::NotReady(SettingId::Balance)));
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x00]));
        assert_eq!(d.set(SettingId::Balance, 3), Err(Error::NotReady(SettingId::Balance)));
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x01]));
        let mut set = |v| {
            let requests = d.set(SettingId::Balance, v).unwrap();
            assert!(requests.iter().all(|r| r.reply.is_none() && r.settle_ms == 400));
            data(&requests)
        };
        // Right: the left channel at -10 dB (dB × 256, little endian), then the right at 0.
        assert_eq!(
            set(10),
            vec![frame(&[0x01, 0x16, 0x04, 0x00, 0x00, 0xF6]), frame(&[0x01, 0x16, 0x04, 0x01, 0x00, 0x00])]
        );
        // Left: the left channel at 0, then the right at -3 dB.
        assert_eq!(
            set(-3),
            vec![frame(&[0x01, 0x16, 0x04, 0x00, 0x00, 0x00]), frame(&[0x01, 0x16, 0x04, 0x01, 0x00, 0xFD])]
        );
        // Centre: right first, as the official app sends it.
        assert_eq!(
            set(0),
            vec![frame(&[0x01, 0x16, 0x04, 0x01, 0x00, 0x00]), frame(&[0x01, 0x16, 0x04, 0x00, 0x00, 0x00])]
        );
        assert_eq!(set(-47)[1], frame(&[0x01, 0x16, 0x04, 0x01, 0x00, 0xD1]));
        assert_eq!(d.value(SettingId::Balance), Some(-47));
        assert_eq!(d.set(SettingId::Balance, 48), Err(Error::OutOfRange { id: SettingId::Balance, value: 48 }));
    }

    /// The official app writes the balance as dB × 256 in bytes 4..5 (little endian) and reads it back from
    /// bytes 5..6 as one big-endian number ÷ 256. For whole dB both agree only on byte 5, the dB as int8,
    /// with byte 6 left 00 by the zero-padded query, which is what dacctl reads.
    #[test]
    fn balance_reply_reads_as_the_official_app_reads_it() {
        let app_read = |r: &[u8]| f32::from(i16::from_be_bytes([r[5], r[6]])) / 256.0;
        for db in -47..=47i32 {
            let [lo, hi] = ((db * 256) as i16).to_le_bytes();
            assert_eq!(lo, 0);
            let reply = frame(&[0x80, 0x16, 0x02, 0x01, lo, hi]);
            assert_eq!(app_read(&reply), db as f32);
            let mut d = SPACE_II.open();
            d.handle_input(REPORT_ID, &frame(&[0x80, 0x16, 0x02, 0x00]));
            d.handle_input(REPORT_ID, &reply);
            assert_eq!(d.value(SettingId::Balance), Some(db), "{db} dB");
        }
    }

    #[test]
    fn mic_gain_as_on_every_ttgk_device() {
        let mut d = SPACE_II.open();
        assert_eq!(
            d.handle_input(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0x05])),
            vec![setting(SettingId::MicGain, 5)]
        );
        assert_eq!(
            data(&d.set(SettingId::MicGain, -2).unwrap()),
            vec![
                frame(&[0x01, 0x02, 0x02, 0x00, 0xFE]),
                frame(&[0x01, 0x0A, 0x04, 0x00, 0x00, 0xFF, 0xFF]),
                frame(&[0x01, 0x01])
            ]
        );
    }

    #[test]
    fn nothing_is_written_before_it_is_read() {
        let mut d = SPACE_II.open();
        for spec in SETTINGS {
            assert_eq!(d.set(spec.id, some_value(spec, false)), Err(Error::NotReady(spec.id)), "{:?}", spec.id);
        }
        assert_eq!(d.set_eq(&SPACE_EQ.default_eq()), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::DacMode, 0), Err(Error::Unsupported(SettingId::DacMode)));
    }

    #[test]
    fn flat_eq_is_the_official_reset() {
        let flat = SPACE_EQ.default_eq();
        assert!(SPACE_EQ.validate(&flat).is_ok());
        assert_eq!(flat.preamp_db, 0.0);
        let freqs: Vec<f64> = flat.bands.iter().map(|b| b.freq_hz).collect();
        assert_eq!(freqs, [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0]);
        assert!(flat.bands.iter().all(|b| b.q == 0.71 && b.gain_db == 0.0));
    }

    /// Only the commands the official app sends to the SPACE series outside its firmware update screen,
    /// in its frame lengths, and none of its volume frames (`80 85`, `01 85`, `01 04`).
    #[test]
    fn only_known_commands_are_sent() {
        let allowed = [
            [0x80, 0x0C],
            [0x80, 0x02],
            [0x80, 0x11],
            [0x80, 0x19],
            [0x80, 0x1D],
            [0x80, 0x32],
            [0x80, 0x16],
            [0x80, 0x09],
            [0x80, 0x03],
            [0x01, 0x02],
            [0x01, 0x11],
            [0x01, 0x19],
            [0x01, 0x1D],
            [0x01, 0x32],
            [0x01, 0x16],
            [0x01, 0x09],
            [0x01, 0x03],
            [0x01, 0x0A],
            [0x01, 0x01],
        ];
        let mut d = space_pro_with_real_eq();
        let replies = [
            [0x80, 0x02, 0x02, 0x00],
            [0x80, 0x11, 0x00, 0x01],
            [0x80, 0x19, 0x00, 0x00],
            [0x80, 0x1D, 0x00, 0x00],
            [0x80, 0x32, 0x00, 0x00],
            [0x80, 0x16, 0x02, 0x00],
            [0x80, 0x16, 0x02, 0x01],
        ];
        for reply in replies {
            d.handle_input(REPORT_ID, &frame(&reply));
        }
        let mut requests = d.init_requests();
        requests.extend(d.set_eq(&d.eq().unwrap()).unwrap());
        for spec in SETTINGS {
            requests.extend(d.set(spec.id, some_value(spec, true)).unwrap());
        }
        for r in &requests {
            let head = [r.packet.data()[0], r.packet.data()[1]];
            assert_eq!(r.packet.report_id(), REPORT_ID);
            assert_eq!(r.packet.data().len(), if head == [0x01, 0x03] { 34 } else { 63 }, "{head:02X?}");
            assert!(allowed.contains(&head), "{:02X?}", r.packet.data());
        }
    }
}
