//! TANCHJIM's USB-C DSP earphones and the DSP M cable: OLA II DSP, BUNNY G (the official app's BUNNY FOR
//! GAMING) and DSP M. The official app puts the earphones in its `TTGK_WIRED_EARPHONES` group and drives
//! all three like the STARGATE II: same frames, same 8-band EQ editor limits, same save sequence. The
//! earphones have a microphone gain screen; DSP M has none. The app's USB entries for the RITA and RITA AT
//! headphones are left out: nothing shows that those appear as USB HID devices.
//!
//! Spec: `docs/protocols/tanchjim/ttgk-wired.md`. The protocol is in [`super::ttgk`].

use crate::driver::Driver;
use crate::eq::{EqBand, EqSpec, FilterType, Limits};
use crate::model::{DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidFilter, HidId};

use super::VENDOR_ID;
use super::ttgk::{Profile, Query, TtgkDriver};

/// The PID the official app maps to DSP M (its VID/PID table for devices in firmware recovery, which
/// also holds the STARGATE II's real PID). Not seen on a device.
pub const PRODUCT_ID_DSP_M: u16 = 0x129D;

/// The earphones' PIDs are unknown: they are found by product string among WalkPlay's devices, as the
/// official app finds them by product string. That they use WalkPlay's VID is a guess (the STARGATE II
/// and DSP M do; devicePEQ lists the OLA II DSP among WalkPlay devices).
const BY_PRODUCT_STRING: &[HidFilter] = &[HidFilter::vendor(VENDOR_ID)];

const MIC_GAIN: &[SettingSpec] = &[
    // Whole dB, -15 to +15, as the official app's microphone screen offers it for TTGK devices. Written
    // when the slider is released (each write also saves to flash).
    SettingSpec {
        id: SettingId::MicGain,
        label: "Microphone Gain",
        kind: SettingKind::Range { min: -15, max: 15, step: 1 },
        unit: Unit::DB,
    },
];

/// The official app reads the version and the EQ when the device opens, and the microphone gain when its
/// microphone screen opens.
const WITH_MIC: &[Query] = &[Query::Version, Query::Eq, Query::MicGain];
/// DSP M: the official app hides the microphone screen (`NO_MICROPHONE`).
const WITHOUT_MIC: &[Query] = &[Query::Version, Query::Eq];

const fn band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 0.75, 0.0)
}

/// dacctl's flat setting, as for the STARGATE II: the official app has no default EQ for these models.
const FLAT: &[EqBand] =
    &[band(31.0), band(62.0), band(125.0), band(250.0), band(500.0), band(1000.0), band(4000.0), band(16_000.0)];

/// The official app's EQ editor gives every TTGK device that is not a Bluetooth headset the STARGATE II's
/// limits, and these three 8 bands (`getEqPointNum`). Gain in tenths of a dB, Q in hundredths.
static EQ: EqSpec = EqSpec {
    bands: 8,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -10.0, max: 10.0, step: 0.1 },
    q: Limits { min: 0.1, max: 5.0, step: 0.01 },
    // The app's Preamp setting, whole dB (its default range; only over-ear Bluetooth headphones and REVO
    // get another).
    preamp_db: Limits { min: -8.0, max: 4.0, step: 1.0 },
    // The app computes the coefficients for 96 kHz.
    sample_rate_hz: 96_000.0,
    default_bands: FLAT,
    // Official, game and community presets come from TANCHJIM's server. The virtual channel curves built
    // into the app are left out: the app writes them with whatever preset number was set last and a low
    // pass type byte on the fifth band (docs/protocols/tanchjim/ttgk-wired.md).
    presets: &[],
    // The app writes peaking coefficients only.
    filter_types: &[FilterType::Peaking],
    device_presets: None,
};

static OLA_II_DSP_PROFILE: Profile = Profile { model: &OLA_II_DSP, queries: WITH_MIC };
static BUNNY_G_PROFILE: Profile = Profile { model: &BUNNY_G, queries: WITH_MIC };
static DSP_M_PROFILE: Profile = Profile { model: &DSP_M, queries: WITHOUT_MIC };

fn open_ola_ii_dsp() -> Box<dyn Driver> {
    Box::new(TtgkDriver::new(&OLA_II_DSP_PROFILE))
}

fn open_bunny_g() -> Box<dyn Driver> {
    Box::new(TtgkDriver::new(&BUNNY_G_PROFILE))
}

fn open_dsp_m() -> Box<dyn Driver> {
    Box::new(TtgkDriver::new(&DSP_M_PROFILE))
}

/// OLA II with its Type-C DSP cable (inline microphone). PID unknown: found by product string.
pub static OLA_II_DSP: DeviceModel = DeviceModel {
    id: "tanchjim.ola-ii-dsp",
    vendor: "TANCHJIM",
    name: "OLA II DSP",
    verified: false,
    hid_ids: &[],
    product_names: &["TANCHJIM-OLA II DSP"],
    name_filters: BY_PRODUCT_STRING,
    settings: MIC_GAIN,
    eq: Some(&EQ),
    open: open_ola_ii_dsp,
};

/// BUNNY G, USB-C only, with a microphone. The official app and its USB product string call it BUNNY
/// FOR GAMING. PID unknown: found by product string.
pub static BUNNY_G: DeviceModel = DeviceModel {
    id: "tanchjim.bunny-g",
    vendor: "TANCHJIM",
    name: "BUNNY G",
    verified: false,
    hid_ids: &[],
    product_names: &["BUNNY FOR GAMING"],
    name_filters: BY_PRODUCT_STRING,
    settings: MIC_GAIN,
    eq: Some(&EQ),
    open: open_bunny_g,
};

/// DSP M ("DSP-Master" on the app's picture), a USB-C DSP converter for earphones with a detachable
/// cable. No microphone.
pub static DSP_M: DeviceModel = DeviceModel {
    id: "tanchjim.dsp-m",
    vendor: "TANCHJIM",
    name: "DSP M",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_DSP_M }],
    product_names: &["TANCHJIM-DSP M"],
    name_filters: &[],
    settings: &[],
    eq: Some(&EQ),
    open: open_dsp_m,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::tanchjim::stargate_ii::STARGATE_II;
    use crate::devices::tanchjim::ttgk::{FRAME_LEN, REPORT_ID};
    use crate::driver::{Error, Update};
    use crate::eq::Eq;
    use crate::transport::{HidDeviceInfo, Request};

    static WITH_MIC_MODELS: [&DeviceModel; 2] = [&OLA_II_DSP, &BUNNY_G];
    static ALL: [&DeviceModel; 3] = [&OLA_II_DSP, &BUNNY_G, &DSP_M];

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    /// A 63-byte frame or input report: `head`, then zeros.
    fn frame(head: &[u8]) -> Vec<u8> {
        let mut out = head.to_vec();
        out.resize(FRAME_LEN, 0);
        out
    }

    /// A band reply as the TTGK documentation lays it out: band number in byte 4, frequency, Q × 256 and
    /// gain × 256 from byte 27, peaking, preset number in byte 35. Coefficients are left zero (dacctl does
    /// not read them). Made up: no capture of these models exists.
    fn band_reply(index: u8, freq_hz: u16, q: u16, gain: i16, preset: u8) -> Vec<u8> {
        let mut r = frame(&[0x80, 0x09, 0x1F, 0x00, index]);
        r[27..29].copy_from_slice(&freq_hz.to_le_bytes());
        r[29..31].copy_from_slice(&q.to_le_bytes());
        r[31..33].copy_from_slice(&gain.to_le_bytes());
        r[33] = 0x02;
        r[35] = preset;
        r
    }

    /// The OLA II DSP's default EQ as a review read it from a filter editor (pragmaticaudio.com,
    /// 2026-08): frequency, Q, gain. Used here only as plausible band values.
    const OLA_II_DEFAULT: [(u16, f64, f64); 8] = [
        (50, 0.5, 2.0),
        (551, 2.3, 2.0),
        (738, 3.6, 1.2),
        (1433, 1.1, -2.5),
        (2943, 3.7, 3.0),
        (3461, 0.7, -2.0),
        (5749, 4.0, 1.9),
        (12400, 3.0, -5.0),
    ];

    /// A driver of `model` that has read the bands above, global gain -2 dB and the custom EQ's number.
    fn read_eq(model: &'static DeviceModel) -> Box<dyn Driver> {
        let mut d = model.open();
        for (i, (freq, q, gain)) in OLA_II_DEFAULT.into_iter().enumerate() {
            let q = (q * 256.0).round() as u16;
            let gain = (gain * 256.0).round() as i16;
            d.handle_input(REPORT_ID, &band_reply(i as u8, freq, q, gain, 20));
        }
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x03, 0x02, 0x00, 0xFE, 0xFF, 0xFF]));
        d
    }

    #[test]
    fn init_queries_match_the_official_app() {
        let mut eq_queries = vec![frame(&[0x80, 0x0C])];
        eq_queries.extend((0..8).map(|i| frame(&[0x80, 0x09, 0x1F, 0x00, i])));
        eq_queries.push(frame(&[0x80, 0x03, 0x02, 0x00, 0x00]));
        for model in WITH_MIC_MODELS {
            let mut expected = eq_queries.clone();
            expected.push(frame(&[0x80, 0x02]));
            assert_eq!(data(&model.open().init_requests()), expected, "{}", model.id);
        }
        // DSP M has no microphone: the official app never reads its gain.
        assert_eq!(data(&DSP_M.open().init_requests()), eq_queries);
        for model in ALL {
            for r in model.open().init_requests() {
                assert_eq!(r.packet.report_id(), REPORT_ID);
                assert_eq!(r.packet.data().len(), 63);
                assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (300, 1, 20));
            }
        }
    }

    #[test]
    fn identifies_by_product_string_and_pid() {
        let info = |vendor_id, product_id, product_name| HidDeviceInfo { vendor_id, product_id, product_name };
        let found = |vid, pid, name| crate::identify(&info(vid, pid, name)).map(|m| m.id);
        // The official app's product strings, under WalkPlay's VID, whatever the PID.
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-OLA II DSP"), Some("tanchjim.ola-ii-dsp"));
        assert_eq!(found(0x3302, 0x7777, "BUNNY FOR GAMING"), Some("tanchjim.bunny-g"));
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-DSP M"), Some("tanchjim.dsp-m"));
        assert_eq!(found(0x3302, 0x129D, ""), Some("tanchjim.dsp-m"));
        // Whole names only, and only under WalkPlay's VID. The app's display name is not a product string.
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-BUNNY FOR GAMING"), None);
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-OLA II"), None);
        // The app's USB entries for the RITA headphones are left out.
        for name in ["TANCHJIM-RITA", "TANCHJIM-RITA DSP", "TANCHJIM-RITA AT", "TANCHJIM-RITA AT DSP"] {
            assert_eq!(found(0x3302, 0x7777, name), None);
        }
        assert_eq!(found(0x1234, 0x7777, "TANCHJIM-OLA II DSP"), None);
        // Known PIDs win over the name.
        assert_eq!(found(0x3302, 0x43D4, "TANCHJIM-OLA II DSP"), Some("tanchjim.stargate-ii"));
        // The firmware update and recovery device, whatever it is called.
        for name in ["TANCHJIM-OLA II DSP", "BUNNY FOR GAMING", "TANCHJIM-DSP M", ""] {
            assert_eq!(found(0x0666, 0x0888, name), None);
        }
        assert!(!crate::hid_filters().iter().any(|f| f.matches(0x0666, 0x0888)));
    }

    /// The same EQ gives the same frames as on the STARGATE II: bands, global gain, save sequence.
    #[test]
    fn eq_apply_matches_the_stargate_ii() {
        let mut eq = read_eq(&OLA_II_DSP).eq().unwrap();
        assert_eq!(eq.preamp_db, -2.0);
        assert_eq!(eq.bands[3], EqBand::peaking(1433.0, 1.1, -2.5));
        assert_eq!(eq.preset, Some(20));
        eq.bands[0].gain_db = 4.5;
        eq.preamp_db = -4.0;
        eq.preset = None;
        let expected = read_eq(&STARGATE_II).set_eq(&eq).unwrap();
        for model in ALL {
            let requests = read_eq(model).set_eq(&eq).unwrap();
            assert_eq!(data(&requests), data(&expected), "{}", model.id);
            assert!(requests.iter().all(|r| r.reply.is_none() && r.settle_ms == 400), "{}", model.id);
        }
        let mut dac = vec![0x01, 0x03, 0x02, 0x00, 0xFC];
        dac.resize(34, 0);
        assert_eq!(
            data(&expected[8..]),
            vec![dac, frame(&[0x01, 0x0A, 0x04, 0x00, 0x00, 0xFF, 0xFF]), frame(&[0x01, 0x01])]
        );
        // Band 0: 50 Hz, Q 0.5, +4.5 dB, peaking, the custom EQ's preset number 20.
        assert_eq!(expected[0].packet.data()[27..36], [0x32, 0x00, 0x80, 0x00, 0x80, 0x04, 0x02, 0x00, 0x14]);
    }

    #[test]
    fn eq_limits_are_the_official_apps() {
        let flat = EQ.default_eq();
        let mut d = read_eq(&BUNNY_G);
        assert!(d.set_eq(&flat).is_ok());
        let changes: [fn(&mut Eq); 6] = [
            |eq: &mut Eq| eq.bands[0].gain_db = 10.5,
            |eq: &mut Eq| eq.bands[0].q = 5.01,
            |eq: &mut Eq| eq.bands[0].q = 0.09,
            |eq: &mut Eq| eq.bands[0].freq_hz = 19.0,
            |eq: &mut Eq| eq.preamp_db = 5.0,
            |eq: &mut Eq| eq.preamp_db = -9.0,
        ];
        for change in changes {
            let mut eq = flat.clone();
            change(&mut eq);
            assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))), "{eq:?}");
        }
    }

    #[test]
    fn microphone_gain_on_the_earphones_only() {
        for model in WITH_MIC_MODELS {
            let mut d = model.open();
            assert_eq!(d.set(SettingId::MicGain, 3), Err(Error::NotReady(SettingId::MicGain)), "{}", model.id);
            assert_eq!(
                d.handle_input(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0xFB])),
                vec![Update::Setting { id: SettingId::MicGain, value: -5 }],
                "{}",
                model.id
            );
            assert_eq!(
                data(&d.set(SettingId::MicGain, 3).unwrap()),
                vec![
                    frame(&[0x01, 0x02, 0x02, 0x00, 0x03]),
                    frame(&[0x01, 0x0A, 0x04, 0x00, 0x00, 0xFF, 0xFF]),
                    frame(&[0x01, 0x01]),
                ],
                "{}",
                model.id
            );
        }
        let mut d = DSP_M.open();
        assert!(d.handle_input(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0xFB])).is_empty());
        assert_eq!(d.value(SettingId::MicGain), None);
        assert_eq!(d.set(SettingId::MicGain, 0), Err(Error::Unsupported(SettingId::MicGain)));
    }

    /// Only the commands the official app sends to these models outside its firmware update screen.
    #[test]
    fn only_known_commands_are_sent() {
        let allowed = [
            [0x80, 0x0C],
            [0x80, 0x09],
            [0x80, 0x03],
            [0x80, 0x02],
            [0x01, 0x09],
            [0x01, 0x03],
            [0x01, 0x0A],
            [0x01, 0x01],
            [0x01, 0x02],
        ];
        for model in ALL {
            let mut d = read_eq(model);
            d.handle_input(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0x00]));
            let mut requests = d.init_requests();
            requests.extend(d.set_eq(&d.eq().unwrap()).unwrap());
            if model.setting(SettingId::MicGain).is_some() {
                requests.extend(d.set(SettingId::MicGain, 1).unwrap());
            }
            for r in &requests {
                assert_eq!(r.packet.report_id(), REPORT_ID, "{}", model.id);
                let head = [r.packet.data()[0], r.packet.data()[1]];
                assert!(allowed.contains(&head), "{}: {:02X?}", model.id, r.packet.data());
            }
        }
    }
}
