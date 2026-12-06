//! What the SNOWSKY and JadeAudio models of the official FiiO app have in common: SNOWSKY Melody, TINY A,
//! TINY B and RETRO NANO, JadeAudio JIEZI and JA11. The official app (FiiO Control 4.5.2) drives them on its
//! legacy path and shows no EQ switch for them; "Close EQ" is one of their presets.
//!
//! Specs: `docs/protocols/fiio/<model>.md`. The protocol is in [`super::hid`]. None of these models has been
//! checked on a device: everything here follows the official web app.

use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, SettingId, SettingKind, SettingSpec, Unit};

use super::hid::{EqSwitch, Padding, Profile, REPORT_ID, WriteConfirm};

/// The official app's legacy path for a model without an EQ switch: frames exactly as long as they are,
/// writes sent without waiting for anything, its 100 ms queue interval between frames, no `0x1A` at all, and
/// every Apply ends with its "save to device" (`0x19 [preset]`), which writes the device's flash.
pub(super) const LEGACY_NO_SWITCH: Profile = Profile {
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

pub(super) const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's presets for the SNOWSKY Melody, TINY A, TINY B and JadeAudio JIEZI, in its order.
/// USER1–USER3 (160–162) can be edited; Close EQ (240) turns the EQ off and is read-only like the others.
pub(super) const SNOWSKY_PRESETS: &[Choice] = &[
    choice(0, "jazz", "Jazz"),
    choice(1, "pop", "Pop"),
    choice(2, "rock", "Rock"),
    choice(3, "dance", "Dance"),
    choice(4, "rnb", "R&B"),
    choice(5, "classic", "Classic"),
    choice(6, "hip_hop", "Hip-Hop"),
    choice(0xA0, "user1", "USER1"),
    choice(0xA1, "user2", "USER2"),
    choice(0xA2, "user3", "USER3"),
    choice(0xF0, "close_eq", "Close EQ"),
];

/// USER1–USER3, the presets whose bands and global gain the official app lets the user change (all models
/// here but the JA11).
pub(super) const USER_PRESETS: &[u8] = &[0xA0, 0xA1, 0xA2];

/// The `eq_preset` setting, the only one these models have.
pub(super) const fn preset_setting(presets: &'static [Choice]) -> SettingSpec {
    SettingSpec { id: SettingId::EqPreset, label: "EQ Preset", kind: SettingKind::Choice(presets), unit: Unit::NONE }
}

const fn flat(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (the values its reset writes on some models): 32 Hz to 16 kHz, Q 1.00,
/// 0 dB, peaking. Models with fewer bands take the first ones.
pub(super) const FLAT_BANDS: &[EqBand] = &[
    flat(32.0),
    flat(64.0),
    flat(125.0),
    flat(250.0),
    flat(500.0),
    flat(1000.0),
    flat(2000.0),
    flat(4000.0),
    flat(8000.0),
    flat(16_000.0),
];

/// An EQ as the official app allows it: one band per default band, 20–20000 Hz, Q 0.25–8, band and global
/// gain from `min_gain_db` to +12 dB in 0.1 dB steps, and the given filters. The device computes its own
/// coefficients; the sample rate is only for drawing the response.
pub(super) const fn eq_spec(
    default_bands: &'static [EqBand],
    min_gain_db: f64,
    filter_types: &'static [FilterType],
    editable: &'static [u8],
) -> EqSpec {
    let gain = Limits { min: min_gain_db, max: 12.0, step: 0.1 };
    EqSpec {
        bands: default_bands.len(),
        freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
        gain_db: gain,
        q: Limits { min: 0.25, max: 8.0, step: 0.01 },
        preamp_db: gain,
        sample_rate_hz: 96_000.0,
        default_bands,
        presets: &[],
        filter_types,
        device_presets: Some(DevicePresets { editable }),
    }
}

/// The six models against what the official web app (FiiO Control 4.5.2) does for them. Not checked on a
/// device: expected write frames are the official app's bytes (docs/protocols/fiio/hid.md), and replies are
/// built the way its parser reads them, in the two reply styles real FiiO devices are known to use.
#[cfg(test)]
mod tests {
    use super::super::hid::RawBand;
    use super::super::testing::{FLAT_FREQS, GET, SET, SimDevice, device_frame, frame, hex, run, run_init};
    use super::super::{
        APP_FILTERS, jadeaudio_ja11, jadeaudio_jiezi, snowsky_melody, snowsky_retro_nano, snowsky_tiny_a,
        snowsky_tiny_b,
    };
    use super::*;
    use crate::driver::{Driver, Error, Update};
    use crate::eq::Eq;
    use crate::model::DeviceModel;
    use crate::registry;
    use crate::transport::{HidDeviceInfo, Packet, Request};

    const BAND: u8 = 0x15;
    const PRESET: u8 = 0x16;
    const GLOBAL_GAIN: u8 = 0x17;
    const BAND_COUNT: u8 = 0x18;
    const SAVE: u8 = 0x19;
    const SWITCH: u8 = 0x1A;

    /// One model and what the official app says about it.
    struct Case {
        model: &'static DeviceModel,
        profile: &'static Profile,
        product_name: &'static str,
        report_id: u8,
        bands: usize,
        min_gain_db: f64,
        filters: &'static [FilterType],
        /// The official preset table: value and label, in the app's order.
        presets: &'static [(i32, &'static str)],
        editable: &'static [u8],
        close_eq: i32,
    }

    const SNOWSKY_TABLE: &[(i32, &str)] = &[
        (0, "Jazz"),
        (1, "Pop"),
        (2, "Rock"),
        (3, "Dance"),
        (4, "R&B"),
        (5, "Classic"),
        (6, "Hip-Hop"),
        (160, "USER1"),
        (161, "USER2"),
        (162, "USER3"),
        (240, "Close EQ"),
    ];

    const RETRO_NANO_TABLE: &[(i32, &str)] = &[
        (0, "Jazz"),
        (1, "Pop"),
        (2, "Rock"),
        (3, "Dance"),
        (4, "R&B"),
        (5, "Classic"),
        (6, "Hip-Hop"),
        (8, "Retro"),
        (9, "De-essing 1"),
        (10, "De-essing 2"),
        (160, "USER1"),
        (161, "USER2"),
        (162, "USER3"),
        (11, "Close EQ"),
    ];

    const JA11_TABLE: &[(i32, &str)] = &[(0, "Vocal"), (1, "Classic"), (2, "Bass"), (3, "USER1"), (4, "Close EQ")];

    const fn snowsky(
        model: &'static DeviceModel,
        profile: &'static Profile,
        product_name: &'static str,
        min_gain_db: f64,
    ) -> Case {
        Case {
            model,
            profile,
            product_name,
            report_id: 0x07,
            bands: 10,
            min_gain_db,
            filters: &FilterType::ALL,
            presets: SNOWSKY_TABLE,
            editable: &[160, 161, 162],
            close_eq: 240,
        }
    }

    const CASES: &[Case] = &[
        snowsky(&snowsky_melody::MELODY, &snowsky_melody::MELODY_PROFILE, "SNOWSKY Melody", -24.0),
        snowsky(&snowsky_tiny_a::TINY_A, &snowsky_tiny_a::TINY_A_PROFILE, "SNOWSKY TINY A", -12.0),
        snowsky(&snowsky_tiny_b::TINY_B, &snowsky_tiny_b::TINY_B_PROFILE, "SNOWSKY TINY B", -12.0),
        Case {
            presets: RETRO_NANO_TABLE,
            close_eq: 11,
            ..snowsky(&snowsky_retro_nano::RETRO_NANO, &snowsky_retro_nano::RETRO_NANO_PROFILE, "RETRO NANO", -12.0)
        },
        snowsky(&jadeaudio_jiezi::JIEZI, &jadeaudio_jiezi::JIEZI_PROFILE, "JadeAudio JIEZI", -12.0),
        Case {
            model: &jadeaudio_ja11::JA11,
            profile: &jadeaudio_ja11::JA11_PROFILE,
            product_name: "JadeAudio JA11",
            report_id: 0x02,
            bands: 5,
            min_gain_db: -12.0,
            filters: &[FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf],
            presets: JA11_TABLE,
            editable: &[3],
            close_eq: 4,
        },
    ];

    impl Case {
        /// A simulated device with this model's band count, on its first user preset. Its state is invented.
        fn device(&self) -> SimDevice {
            let mut device = SimDevice::new(self.bands);
            device.preset = self.editable[0];
            device
        }

        /// A driver that has read `device`, with the frames it sent.
        fn connect(&self, device: &mut SimDevice) -> (Box<dyn Driver>, Vec<Vec<u8>>) {
            let mut d = self.model.open();
            let frames = run_init(d.as_mut(), |f| device.answer(f)).frames();
            (d, frames)
        }

        fn values(&self) -> impl Iterator<Item = i32> + '_ {
            self.presets.iter().map(|&(value, _)| value)
        }
    }

    /// Every request is a frame of its own length (`8 + payload`) on the model's report, as the official
    /// app's legacy path sends them.
    fn assert_unpadded_on(report_id: u8, sent: &[Request]) {
        for r in sent {
            assert!(matches!(r.packet, Packet::HidOutput { .. }), "{:?}", r.packet);
            assert_eq!(r.packet.report_id(), report_id);
            let data = r.packet.data();
            assert_eq!(data.len(), 8 + usize::from(data[5]), "{data:02X?}");
        }
    }

    #[test]
    fn models_match_the_official_app() {
        for case in CASES {
            let m = case.model;
            assert_eq!((m.vendor, m.verified, m.hid_ids, m.name_filters), ("FiiO", false, &[][..], APP_FILTERS));
            assert_eq!(m.product_names, [case.product_name]);
            // The preset is the only setting: no EQ switch.
            assert_eq!(m.settings.len(), 1, "{}", m.id);
            assert!(m.setting(SettingId::EqEnabled).is_none());
            let SettingKind::Choice(choices) = m.setting(SettingId::EqPreset).unwrap().kind else { panic!() };
            let table: Vec<_> = choices.iter().map(|c| (c.value, c.label)).collect();
            assert_eq!(table, case.presets, "{}", m.id);
            assert!(table.contains(&(case.close_eq, "Close EQ")));

            let spec = m.eq.unwrap();
            assert_eq!(spec.bands, case.bands);
            let gain = Limits { min: case.min_gain_db, max: 12.0, step: 0.1 };
            assert_eq!((spec.gain_db, spec.preamp_db), (gain, gain), "{}", m.id);
            assert_eq!(spec.q, Limits { min: 0.25, max: 8.0, step: 0.01 });
            assert_eq!(spec.freq_hz, Limits { min: 20.0, max: 20_000.0, step: 1.0 });
            assert_eq!(spec.filter_types, case.filters, "{}", m.id);
            assert_eq!(spec.device_presets.as_ref().unwrap().editable, case.editable);
            let flat: Vec<_> =
                FLAT_FREQS[..case.bands].iter().map(|&f| EqBand::peaking(f64::from(f), 1.0, 0.0)).collect();
            assert_eq!(spec.default_bands, flat);

            let p = case.profile;
            assert_eq!((p.report_id, p.padding, p.write_confirm), (case.report_id, Padding::None, WriteConfirm::None));
            assert_eq!((p.frame_gap_ms, p.eq_switch, p.preset_settle_ms), (100, EqSwitch::Fixed, 1000));
            assert!(p.save_after_apply && !p.filter_read_as_peaking, "{}", m.id);
        }
    }

    #[test]
    fn models_are_found_by_product_string() {
        let find = |vendor_id, product_id, product_name: &str| {
            registry::identify(&HidDeviceInfo { vendor_id, product_id, product_name }).map(|m| m.id)
        };
        for case in CASES {
            let id = Some(case.model.id);
            assert_eq!(find(0x2972, 0x7777, case.product_name), id);
            assert_eq!(find(0x2972, 0x0001, &format!(" {} ", case.product_name.to_uppercase())), id);
            assert_eq!(find(0x3302, 0x3BC0, case.product_name), id);
            // Not outside the official app's filters, and never the bootloader.
            assert_eq!(find(0x1234, 0x7777, case.product_name), None);
            assert_eq!(find(0x0666, 0x0888, case.product_name), None);
        }
        assert_eq!(find(0x2972, 0x7777, "SNOWSKY TINY"), None);
    }

    // The official app's frames for these models (docs/protocols/fiio/hid.md), at sequence 0.
    #[test]
    fn frames_match_the_official_app() {
        for (head, cmd, payload, expected) in [
            (GET, BAND_COUNT, &[][..], "BB 0B 00 00 18 00 15 EE"),
            (GET, BAND, &[0], "BB 0B 00 00 15 01 00 76 EE"),
            (GET, PRESET, &[], "BB 0B 00 00 16 00 C9 EE"),
            (GET, GLOBAL_GAIN, &[], "BB 0B 00 00 17 00 0D EE"),
            (SET, PRESET, &[0xA0], "AA 0A 00 00 16 01 A0 CC EE"),
            (SET, SAVE, &[0xA0], "AA 0A 00 00 19 01 A0 93 EE"),
            (SET, PRESET, &[0xF0], "AA 0A 00 00 16 01 F0 17 EE"),
            (SET, PRESET, &[0x08], "AA 0A 00 00 16 01 08 A1 EE"),
            (SET, PRESET, &[0x03], "AA 0A 00 00 16 01 03 81 EE"),
            (SET, BAND, &[0, 0, 0, 0, 0x20, 0, 0x64, 0], "AA 0A 00 00 15 08 00 00 00 00 20 00 64 00 CC EE"),
            (SET, BAND, &[2, 0xFF, 0xDD, 0x03, 0xE8, 0, 0x8D, 1], "AA 0A 00 00 15 08 02 FF DD 03 E8 00 8D 01 30 EE"),
            (SET, GLOBAL_GAIN, &[0xFF, 0xC4], "AA 0A 00 00 17 02 FF C4 C6 EE"),
        ] {
            assert_eq!(frame(head, 0, cmd, payload), hex(expected));
        }
    }

    #[test]
    fn connecting_reads_the_eq_without_the_switch_in_frames_of_their_own_length() {
        for case in CASES {
            let mut device = case.device();
            let mut d = case.model.open();
            let ex = run_init(d.as_mut(), |f| device.answer(f));
            let n = case.bands as u8;
            let mut expected = vec![frame(GET, 0, BAND_COUNT, &[])];
            expected.extend((0..n).map(|band| frame(GET, 1 + u16::from(band), BAND, &[band])));
            expected.push(frame(GET, u16::from(n) + 1, PRESET, &[]));
            expected.push(frame(GET, u16::from(n) + 2, GLOBAL_GAIN, &[]));
            assert_eq!(ex.frames(), expected, "{}", case.model.id);
            assert_unpadded_on(case.report_id, &ex.sent);
            for r in &ex.sent {
                assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100));
            }
            let preset = case.editable[0];
            assert_eq!(ex.updates.last(), Some(&Update::Eq));
            assert_eq!(d.value(SettingId::EqPreset), Some(i32::from(preset)));
            assert_eq!(d.value(SettingId::EqEnabled), None);
            let flat = case.model.eq.unwrap().default_bands.to_vec();
            assert_eq!(d.eq(), Some(Eq { preamp_db: 0.0, bands: flat, preset: Some(preset) }));
        }
        // The JA11's first frame on report 2, exactly as the official app sends it.
        let d = jadeaudio_ja11::JA11.open();
        let first = d.init_requests().remove(0);
        assert_eq!(first.packet, Packet::HidOutput { report_id: 0x02, data: hex("BB 0B 00 00 18 00 15 EE") });
    }

    #[test]
    fn every_preset_can_be_chosen_then_read_back() {
        for case in CASES {
            let mut device = case.device();
            let (mut d, init) = case.connect(&mut device);
            let mut seq = init.len() as u16;
            for value in case.values() {
                let requests = d.set(SettingId::EqPreset, value).unwrap();
                assert_eq!(requests[0].packet.data(), frame(SET, seq, PRESET, &[value as u8]), "{}", case.model.id);
                assert_eq!((requests[0].reply.is_none(), requests[0].retries, requests[0].settle_ms), (true, 0, 1000));
                let ex = run(d.as_mut(), requests, |f| device.answer(f));
                let expected = [
                    vec![(true, PRESET), (false, PRESET)],
                    vec![(false, BAND); case.bands],
                    vec![(false, GLOBAL_GAIN)],
                ];
                assert_eq!(ex.commands(), expected.concat());
                assert_unpadded_on(case.report_id, &ex.sent);
                assert_eq!((i32::from(device.preset), d.value(SettingId::EqPreset)), (value, Some(value)));
                seq += ex.sent.len() as u16;
            }
            // Presets the official app does not list for the model are refused.
            for value in [5, 7, 11, 12, 0xA3, 0xF0, 0xFF] {
                if !case.values().any(|v| v == value) {
                    let refused = d.set(SettingId::EqPreset, value);
                    assert_eq!(refused, Err(Error::OutOfRange { id: SettingId::EqPreset, value }));
                }
            }
        }
    }

    #[test]
    fn apply_writes_the_user_preset_reads_it_back_and_saves_last() {
        for case in CASES {
            for &user in case.editable {
                let mut device = case.device();
                device.preset = user;
                let (mut d, init) = case.connect(&mut device);
                let mut eq = d.eq().unwrap();
                eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
                eq.preamp_db = -6.0;
                let requests = d.set_eq(&eq).unwrap();
                let ex = run(d.as_mut(), requests, |f| device.answer(f));
                let n = case.bands;
                let expected = [
                    vec![(true, BAND); n],
                    vec![(true, GLOBAL_GAIN)],
                    vec![(false, BAND); n],
                    vec![(false, GLOBAL_GAIN), (true, SAVE)],
                ];
                assert_eq!(ex.commands(), expected.concat(), "{}", case.model.id);
                assert_unpadded_on(case.report_id, &ex.sent);
                // The official app's frames: band 2 at −3.5 dB, 1000 Hz, Q 1.41, low shelf; global gain
                // −6.0 dB; and "save to device" of the selected user preset as the very last frame.
                let seq = |i: usize| (init.len() + i) as u16;
                let frames = ex.frames();
                assert_eq!(frames[2], frame(SET, seq(2), BAND, &hex("02 FF DD 03 E8 00 8D 01")));
                assert_eq!(frames[n], frame(SET, seq(n), GLOBAL_GAIN, &hex("FF C4")));
                assert_eq!(frames.last().unwrap(), &frame(SET, seq(frames.len() - 1), SAVE, &[user]));
                for r in ex.sent.iter().filter(|r| r.packet.data()[..2] == SET) {
                    assert_eq!((r.reply.is_none(), r.retries, r.settle_ms), (true, 0, 100));
                }
                assert_eq!(device.bands[2], RawBand { gain: -35, freq_hz: 1000, q: 141, filter_type: 1 });
                assert_eq!(device.global_gain, -60);
                assert_eq!(d.eq().unwrap(), eq);
            }
        }
    }

    #[test]
    fn built_in_presets_and_close_eq_cannot_be_changed() {
        for case in CASES {
            for value in case.values().filter(|&v| !case.editable.contains(&(v as u8))) {
                let mut device = case.device();
                device.preset = value as u8;
                let (mut d, _) = case.connect(&mut device);
                let eq = d.eq().unwrap();
                let refused = d.set_eq(&eq);
                assert!(matches!(&refused, Err(Error::InvalidEq(m)) if m.contains("built-in")), "{refused:?}");
                assert!(device.writes.is_empty());
            }
        }
    }

    #[test]
    fn values_outside_the_official_ranges_are_refused() {
        for case in CASES {
            let mut device = case.device();
            let (mut d, _) = case.connect(&mut device);
            let eq = d.eq().unwrap();
            let changed = |change: &dyn Fn(&mut Eq)| {
                let mut eq = eq.clone();
                change(&mut eq);
                eq
            };
            let mut bad = vec![
                changed(&|eq| eq.bands[0].gain_db = case.min_gain_db - 0.1),
                changed(&|eq| eq.bands[0].gain_db = 12.1),
                changed(&|eq| eq.preamp_db = 12.1),
                changed(&|eq| eq.preamp_db = case.min_gain_db - 0.1),
                changed(&|eq| eq.bands[1].q = 0.24),
                changed(&|eq| eq.bands[1].q = 8.01),
                changed(&|eq| eq.bands[0].freq_hz = 19.0),
                changed(&|eq| eq.bands[0].freq_hz = 20_001.0),
                changed(&|eq| {
                    eq.bands.pop();
                }),
            ];
            if case.filters.len() < FilterType::ALL.len() {
                bad.push(changed(&|eq| eq.bands[0].filter = FilterType::BandPass));
            }
            for eq in bad {
                assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))), "{}: {eq:?}", case.model.id);
            }
            // The ends of the ranges are taken.
            let ends = changed(&|eq| {
                eq.bands[0].gain_db = case.min_gain_db;
                eq.bands[1].gain_db = 12.0;
                eq.preamp_db = case.min_gain_db;
            });
            assert!(d.set_eq(&ends).is_ok());
        }
    }

    #[test]
    fn the_eq_switch_is_never_read_or_written() {
        for case in CASES {
            let mut device = case.device();
            device.eq_on = false;
            let (mut d, init) = case.connect(&mut device);
            assert!(init.iter().all(|f| f[4] != SWITCH));
            assert_eq!(d.set(SettingId::EqEnabled, 1), Err(Error::Unsupported(SettingId::EqEnabled)));
            assert_eq!(d.set(SettingId::EqEnabled, 0), Err(Error::Unsupported(SettingId::EqEnabled)));
            // A switch frame from the device changes nothing: the EQ counts as on.
            assert!(d.handle_input(case.report_id, &device_frame(GET, SWITCH, &[0])).is_empty());
            assert!(d.set(SettingId::EqPreset, i32::from(case.editable[0])).is_ok());
            assert!(device.writes.is_empty());
        }
    }

    #[test]
    fn a_band_count_the_model_does_not_expect_leaves_the_eq_alone() {
        for case in CASES {
            for count in [case.bands - 1, case.bands + 1, 0] {
                let mut device = case.device();
                device.band_count = count as u8;
                let mut d = case.model.open();
                let ex = run_init(d.as_mut(), |f| device.answer(f));
                assert_eq!(ex.commands(), [(false, BAND_COUNT), (false, PRESET), (false, GLOBAL_GAIN)]);
                let expected = format!("reports {count} EQ bands, but dacctl expects {}", case.bands);
                assert!(matches!(&ex.updates[0], Update::Warning(m) if m.contains(&expected)), "{:?}", ex.updates);
                assert_eq!(d.eq(), None);
                assert_eq!(d.set_eq(&case.model.eq.unwrap().default_eq()), Err(Error::EqNotReady));
                assert_eq!(d.set(SettingId::EqPreset, 0), Err(Error::NotReady(SettingId::EqPreset)));
                assert!(device.writes.is_empty());
            }
        }
    }

    /// Bytes that followed `EE` in a real KA15's replies (devicePEQ capture `fiio_fiio_ka15.json`,
    /// 2026-05-03): stale data from earlier frames.
    const KA15_STALE: &str = "00 14 00 3C 00 F6 EE";

    /// `reply` as a real KA15 sends it (same capture): the request's sequence number, a valid CRC, stale
    /// bytes after `EE`, in a 63-byte report. Which style these models use is not known.
    fn ka15_style(request: &[u8], reply: Vec<u8>) -> Vec<u8> {
        let seq = u16::from_be_bytes([request[2], request[3]]);
        let payload = &reply[6..6 + usize::from(reply[5])];
        let mut out = frame([reply[0], reply[1]], seq, reply[4], payload);
        out.extend(hex(KA15_STALE));
        out.resize(63, 0);
        out
    }

    /// `reply` as a real BTR25 (63-byte reports) or KA17 (32-byte reports) sends it: sequence `00 00`,
    /// CRC `00`, zero-padded.
    fn zero_style(mut reply: Vec<u8>, len: usize) -> Vec<u8> {
        reply.resize(len, 0);
        reply
    }

    #[test]
    fn replies_in_either_known_style_are_read() {
        for case in CASES {
            for style in ["KA15", "BTR25", "KA17"] {
                let mut device = case.device();
                device.bands[1] = RawBand { gain: 20, freq_hz: 64, q: 71, filter_type: 1 };
                // A KA15 also echoes writes, with a sequence number and a CRC; the others are answered
                // without echoes.
                device.echo_writes = style == "KA15";
                let mut answer = |f: &[u8]| {
                    let reply = device.answer(f)?;
                    Some(match style {
                        "KA15" => ka15_style(f, reply),
                        "BTR25" => zero_style(reply, 63),
                        _ => zero_style(reply, 32),
                    })
                };
                let mut d = case.model.open();
                run_init(d.as_mut(), &mut answer);
                let eq = d.eq().unwrap_or_else(|| panic!("{} with {style} replies", case.model.id));
                assert_eq!(eq.bands[1], EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(64.0, 0.71, 2.0) });
                // Echoed writes do not change what is read back.
                let mut changed = eq.clone();
                changed.bands[0].gain_db = 1.5;
                let requests = d.set_eq(&changed).unwrap();
                run(d.as_mut(), requests, &mut answer);
                assert_eq!(d.eq().unwrap(), changed, "{} with {style} replies", case.model.id);
            }
        }
        // A real KA15's reply to a band read (same capture) reads the same for these models.
        let mut d = snowsky_melody::MELODY.open();
        let mut device = SimDevice::new(10);
        run_init(d.as_mut(), |f| device.answer(f));
        d.handle_input(0x07, &hex("BB 0B 00 43 15 08 00 00 2A 00 14 00 3C 00 52 EE"));
        assert_eq!(d.eq().unwrap().bands[0], EqBand::peaking(20.0, 0.6, 4.2));
    }

    /// Whatever the user does, only the EQ commands the official app sends these models go out, on the
    /// model's report, and the flash save only as the last frame of an Apply on a user preset.
    #[test]
    fn only_the_official_eq_commands_are_ever_sent() {
        for case in CASES {
            let mut device = case.device();
            let mut d = case.model.open();
            let mut sent = run_init(d.as_mut(), |f| device.answer(f)).sent;
            for value in case.values() {
                let requests = d.set(SettingId::EqPreset, value).unwrap();
                sent.extend(run(d.as_mut(), requests, |f| device.answer(f)).sent);
                assert!(d.set(SettingId::EqEnabled, 1).is_err());
                let eq = d.eq().unwrap();
                if let Ok(requests) = d.set_eq(&eq) {
                    let ex = run(d.as_mut(), requests, |f| device.answer(f));
                    let saves: Vec<_> = ex.commands().into_iter().filter(|&(_, cmd)| cmd == SAVE).collect();
                    assert_eq!((saves.len(), ex.commands().last()), (1, Some(&(true, SAVE))));
                    sent.extend(ex.sent);
                }
            }
            assert_unpadded_on(case.report_id, &sent);
            for r in &sent {
                let data = r.packet.data();
                let allowed: &[u8] = match data[..2] {
                    [0xAA, 0x0A] => &[BAND, PRESET, GLOBAL_GAIN, SAVE],
                    [0xBB, 0x0B] => &[BAND_COUNT, BAND, PRESET, GLOBAL_GAIN],
                    _ => &[],
                };
                assert!(allowed.contains(&data[4]), "{}: {data:02X?}", case.model.id);
            }
            let saved: Vec<u8> = device.writes.iter().filter(|w| w[4] == SAVE).map(|w| w[6]).collect();
            assert_eq!(saved, case.editable, "{}", case.model.id);
        }
    }
}
