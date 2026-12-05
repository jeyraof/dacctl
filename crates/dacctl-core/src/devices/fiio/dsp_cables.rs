//! What FiiO's IEMs and DSP cables have in common: the FX17, FP3, LS-TC2, OAK NANO and FX25. The
//! official app (FiiO Control web app 4.5.2) drives them on its legacy path, shows an EQ switch for
//! them, and gives them the same preset table. Each model file holds its ranges and EQ switch mode.
//!
//! Specs: `docs/protocols/fiio/{fx17,fp3,ls-tc2,oak-nano,fx25}.md`. The protocol is in [`super::hid`].

use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, SettingId, SettingKind, SettingSpec, Unit};

use super::hid::{EqSwitch, Padding, Profile, REPORT_ID, WriteConfirm};

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for these models, in its order. Only USER1 can be edited.
const PRESETS: &[Choice] = &[
    choice(0x00, "jazz", "Jazz"),
    choice(0x01, "pop", "Pop"),
    choice(0x02, "rock", "Rock"),
    choice(0x03, "dance", "Dance"),
    choice(0x04, "rnb", "R&B"),
    choice(0x05, "classic", "Classic"),
    // The official English text says "Hip-Pop".
    choice(0x06, "hip_hop", "Hip-Hop"),
    choice(0xA0, "user1", "USER1"),
];

/// Every one of these models has the official app's EQ switch.
pub(super) const SETTINGS: &[SettingSpec] = &[
    SettingSpec { id: SettingId::EqEnabled, label: "EQ", kind: SettingKind::Toggle, unit: Unit::NONE },
    SettingSpec { id: SettingId::EqPreset, label: "EQ Preset", kind: SettingKind::Choice(PRESETS), unit: Unit::NONE },
];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (its reset values: peaking, Q 1.00, 0 dB) for the first 8 frequencies.
const FLAT: &[EqBand] = &[
    flat_band(32.0),
    flat_band(64.0),
    flat_band(125.0),
    flat_band(250.0),
    flat_band(500.0),
    flat_band(1000.0),
    flat_band(2000.0),
    flat_band(4000.0),
];

/// Peaking, low shelf and high shelf: the official app's filter list for the FP3, LS-TC2, OAK NANO and
/// FX25, and dacctl's for the FX17 too (see `fx17.rs`).
const FILTERS: &[FilterType] = &[FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf];

/// 8 bands (product pages and FiiO's announcement; a guess for the FX25), so the driver leaves the EQ
/// alone if the device reports another count. `gain_db` is the model's band and global gain range in
/// the official app. The device computes its own coefficients; the sample rate is only for drawing.
pub(super) const fn eq_spec(gain_db: Limits) -> EqSpec {
    EqSpec {
        bands: 8,
        freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
        gain_db,
        q: Limits { min: 0.25, max: 8.0, step: 0.01 },
        preamp_db: gain_db,
        sample_rate_hz: 96_000.0,
        default_bands: FLAT,
        presets: &[],
        filter_types: FILTERS,
        device_presets: Some(DevicePresets { editable: &[0xA0] }),
    }
}

/// The official app's legacy path: report `0x07`, frames exactly as long as they are, writes not
/// awaited, its 100 ms queue interval, and its "save to device" (`0x19`) at the end of an Apply. After
/// the EQ is turned on, the EQ is read again, as the official app does.
pub(super) const fn profile(eq_switch: EqSwitch) -> Profile {
    Profile {
        report_id: REPORT_ID,
        padding: Padding::None,
        write_confirm: WriteConfirm::None,
        frame_gap_ms: 100,
        eq_switch,
        reread_on_enable: true,
        filter_read_as_peaking: false,
        save_after_apply: true,
        preset_settle_ms: 1000,
    }
}

// Expected frames are the official app's bytes (FiiO Control web app 4.5.2; frames and CRCs as in
// docs/protocols/fiio/hid.md and the model docs). No device of these models has been checked: replies
// come from `SimDevice`, in the format the official app parses and a real BTR25 sends.
#[cfg(test)]
mod tests {
    use super::super::fp3::FP3;
    use super::super::fx17::FX17;
    use super::super::fx25::FX25;
    use super::super::ls_tc2::LS_TC2;
    use super::super::oak_nano::OAK_NANO;
    use super::*;
    use crate::devices::fiio::testing::{Exchange, GET, SET, SimDevice, frame, hex, run, run_init};
    use crate::driver::{Driver, Error, Update};
    use crate::eq::Eq;
    use crate::model::DeviceModel;
    use crate::registry::identify;
    use crate::transport::{HidDeviceInfo, Packet, Request};

    const ALL: [&DeviceModel; 5] = [&FX17, &FP3, &LS_TC2, &OAK_NANO, &FX25];
    /// The models whose switch the official app checks before reading anything (connect pre-check).
    const READS_NEED_ON: [&DeviceModel; 4] = [&FX17, &FP3, &LS_TC2, &OAK_NANO];

    const BAND: u8 = 0x15;
    const PRESET: u8 = 0x16;
    const GAIN: u8 = 0x17;
    const COUNT: u8 = 0x18;
    const SAVE: u8 = 0x19;
    const SWITCH: u8 = 0x1A;

    const fn read(cmd: u8) -> (bool, u8) {
        (false, cmd)
    }

    const fn write(cmd: u8) -> (bool, u8) {
        (true, cmd)
    }

    /// Band count, every band, preset and global gain, as read after the switch.
    fn eq_reads() -> Vec<(bool, u8)> {
        [vec![read(COUNT)], vec![read(BAND); 8], vec![read(PRESET), read(GAIN)]].concat()
    }

    /// A device of the model with 8 flat bands, the EQ on and USER1 selected. Its state is invented.
    fn device(model: &DeviceModel) -> SimDevice {
        let mut device = SimDevice::new(8);
        device.preset = 0xA0;
        device.reads_need_on = READS_NEED_ON.iter().any(|m| m.id == model.id);
        device
    }

    fn connect(model: &DeviceModel, device: &mut SimDevice) -> (Box<dyn Driver>, Exchange) {
        let mut d = model.open();
        let ex = run_init(d.as_mut(), |f| device.answer(f));
        (d, ex)
    }

    fn hexes(frames: &[&str]) -> Vec<Vec<u8>> {
        frames.iter().map(|f| hex(f)).collect()
    }

    /// Frames the official app builds for these models, unpadded: 8 bytes plus the payload, on report
    /// `0x07`. Writes go out without waiting for a reply.
    fn assert_legacy_frames(ex: &Exchange) {
        for r in &ex.sent {
            let data = r.packet.data();
            assert!(matches!(r.packet, Packet::HidOutput { report_id: 0x07, .. }), "{:02X?}", r.packet);
            assert_eq!(data.len(), 8 + usize::from(data[5]), "{data:02X?}");
            if data[..2] == SET {
                assert_eq!((r.reply.is_none(), r.retries), (true, 0), "{data:02X?}");
                assert_eq!(r.settle_ms, if data[4] == PRESET { 1000 } else { 100 }, "{data:02X?}");
            } else {
                assert_eq!(data[..2], GET);
                assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 2, 100), "{data:02X?}");
            }
        }
    }

    #[test]
    fn models_follow_the_official_app() {
        let gain_min = |m: &DeviceModel| m.eq.unwrap().gain_db.min;
        for (model, min, name) in [
            (&FX17, -24.0, "FIIO FX17"),
            (&FP3, -24.0, "FIIO FP3"),
            (&LS_TC2, -12.0, "FIIO LS-TC2"),
            (&OAK_NANO, -24.0, "OAK NANO"),
            (&FX25, -12.0, "FIIO FX25"),
        ] {
            let spec = model.eq.unwrap();
            assert_eq!((model.vendor, model.verified, model.hid_ids), ("FiiO", false, &[][..]), "{}", model.id);
            assert_eq!(model.product_names[0], name);
            assert_eq!(gain_min(model), min, "{}", model.id);
            assert_eq!((spec.gain_db.max, spec.preamp_db), (12.0, spec.gain_db), "{}", model.id);
            assert_eq!(spec.filter_types, FILTERS, "{}", model.id);
            let Some(SettingSpec { kind: SettingKind::Choice(presets), .. }) = model.setting(SettingId::EqPreset)
            else {
                panic!("{}: no preset choice", model.id)
            };
            let values: Vec<_> = presets.iter().map(|c| c.value).collect();
            assert_eq!(values, [0, 1, 2, 3, 4, 5, 6, 160], "{}", model.id);
            assert_eq!(spec.device_presets.as_ref().unwrap().editable, [0xA0]);
            assert!(model.setting(SettingId::EqEnabled).is_some(), "{}", model.id);
        }
        assert_eq!(LS_TC2.product_names, ["FIIO LS-TC2", "FIIO DSP Audio"]);
    }

    /// The official app picks these models by USB product string under its picker filters; the LS-TC2
    /// may also call itself `FIIO DSP Audio`, and the official app's substring rule takes `FIIO OAK NANO`
    /// for an OAK NANO.
    #[test]
    fn identified_by_product_string_under_the_official_filters() {
        let found = |vendor_id, product_id, product_name| {
            identify(&HidDeviceInfo { vendor_id, product_id, product_name }).map(|m| m.id)
        };
        for (name, id) in [
            ("FIIO FX17", "fiio.fx17"),
            ("FIIO FP3", "fiio.fp3"),
            ("FIIO LS-TC2", "fiio.ls-tc2"),
            ("FIIO DSP Audio", "fiio.ls-tc2"),
            ("OAK NANO", "fiio.oak-nano"),
            ("Oak Nano", "fiio.oak-nano"),
            ("FIIO OAK NANO", "fiio.oak-nano"),
            ("FIIO FX25", "fiio.fx25"),
        ] {
            assert_eq!(found(0x2972, 0x1234, name), Some(id), "{name}");
            assert_eq!(found(0x3302, 0x3BC1, name), Some(id), "{name}");
            assert_eq!(found(0x1234, 0x1234, name), None, "{name}");
        }
        assert_eq!(found(0x2972, 0x1234, "FIIO FX17 Pro"), None);
    }

    #[test]
    fn switch_frames_are_the_official_apps() {
        for model in ALL {
            for (value, expected) in [(1, "AA 0A 00 00 1A 01 01 86 EE"), (0, "AA 0A 00 00 1A 01 00 D8 EE")] {
                let mut d = model.open();
                let requests = d.set(SettingId::EqEnabled, value).unwrap();
                assert_eq!(requests[0].packet.data(), hex(expected), "{}", model.id);
                assert_eq!(requests[1].packet.data(), frame(GET, 1, SWITCH, &[]), "{}", model.id);
            }
        }
    }

    #[test]
    fn with_the_eq_on_everything_is_read_in_unpadded_frames() {
        for model in ALL {
            let mut device = device(model);
            let (d, ex) = connect(model, &mut device);
            assert_eq!(
                ex.frames(),
                hexes(&[
                    "BB 0B 00 00 1A 00 84 EE",
                    "BB 0B 00 01 18 00 BE EE",
                    "BB 0B 00 02 15 01 00 71 EE",
                    "BB 0B 00 03 15 01 01 A0 EE",
                    "BB 0B 00 04 15 01 02 C4 EE",
                    "BB 0B 00 05 15 01 03 15 EE",
                    "BB 0B 00 06 15 01 04 1E EE",
                    "BB 0B 00 07 15 01 05 CF EE",
                    "BB 0B 00 08 15 01 06 B7 EE",
                    "BB 0B 00 09 15 01 07 66 EE",
                    "BB 0B 00 0A 16 00 A3 EE",
                    "BB 0B 00 0B 17 00 CC EE",
                ]),
                "{}",
                model.id
            );
            assert_legacy_frames(&ex);
            assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(1), Some(160)));
            // The device's flat bands are the official app's flat table.
            let eq = d.eq().unwrap();
            assert_eq!((eq.bands.as_slice(), eq.preamp_db, eq.preset), (FLAT, 0.0, Some(0xA0)), "{}", model.id);
            assert!(device.writes.is_empty(), "{}: connecting writes nothing", model.id);
        }
    }

    /// The official app turns these models' EQ on by itself when it reads off at connect (OAK NANO: the
    /// device does not answer other commands then). dacctl only reads the switch and leaves it to the user.
    #[test]
    fn with_the_eq_off_only_the_switch_is_read_until_the_user_turns_it_on() {
        for model in READS_NEED_ON {
            let mut device = device(model);
            device.eq_on = false;
            let (mut d, ex) = connect(model, &mut device);
            assert_eq!(ex.frames(), hexes(&["BB 0B 00 00 1A 00 84 EE"]), "{}", model.id);
            assert_eq!(ex.updates, [Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
            assert!(device.writes.is_empty(), "{}: no automatic EQ on", model.id);
            assert_eq!(d.eq(), None);
            let refused = d.set(SettingId::EqPreset, 160);
            assert!(matches!(refused, Err(Error::NotAllowed { id: SettingId::EqPreset, .. })), "{refused:?}");
            let refused = d.set_eq(&model.eq.unwrap().default_eq());
            assert_eq!(refused, Err(Error::InvalidEq("turn the EQ on first".into())));

            // Turning it on writes the switch, reads it back, then reads the rest of the EQ.
            let requests = d.set(SettingId::EqEnabled, 1).unwrap();
            let ex = run(d.as_mut(), requests, |f| device.answer(f));
            assert_eq!(
                ex.frames(),
                hexes(&[
                    "AA 0A 00 01 1A 01 01 09 EE",
                    "BB 0B 00 02 1A 00 CB EE",
                    "BB 0B 00 03 18 00 F1 EE",
                    "BB 0B 00 04 15 01 00 78 EE",
                    "BB 0B 00 05 15 01 01 A9 EE",
                    "BB 0B 00 06 15 01 02 C3 EE",
                    "BB 0B 00 07 15 01 03 12 EE",
                    "BB 0B 00 08 15 01 04 0B EE",
                    "BB 0B 00 09 15 01 05 DA EE",
                    "BB 0B 00 0A 15 01 06 B0 EE",
                    "BB 0B 00 0B 15 01 07 61 EE",
                    "BB 0B 00 0C 16 00 72 EE",
                    "BB 0B 00 0D 17 00 1D EE",
                ]),
                "{}",
                model.id
            );
            assert_legacy_frames(&ex);
            assert!(device.eq_on);
            assert_eq!(d.value(SettingId::EqEnabled), Some(1));
            assert_eq!(d.eq().unwrap().bands, FLAT);

            // Turning it off reads only the switch back.
            let requests = d.set(SettingId::EqEnabled, 0).unwrap();
            let ex = run(d.as_mut(), requests, |f| device.answer(f));
            assert_eq!(ex.frames(), hexes(&["AA 0A 00 0E 1A 01 00 CD EE", "BB 0B 00 0F 1A 00 DB EE"]));
            assert_eq!((device.eq_on, d.value(SettingId::EqEnabled)), (false, Some(0)));

            // No reply to the switch: nothing else is read.
            let mut d = model.open();
            assert_eq!(run_init(d.as_mut(), |_| None).sent.len(), 1, "{}", model.id);
        }
    }

    /// The official app does not check the FX25's switch before reading: everything is read at connect.
    #[test]
    fn the_fx25_reads_everything_with_the_eq_off_too() {
        let mut device = device(&FX25);
        device.eq_on = false;
        let (mut d, ex) = connect(&FX25, &mut device);
        assert_eq!(ex.commands(), [vec![read(SWITCH)], eq_reads()].concat());
        assert_eq!(ex.updates[0], Update::Setting { id: SettingId::EqEnabled, value: 0 });
        assert_eq!(d.value(SettingId::EqPreset), Some(160));
        assert!(matches!(d.set(SettingId::EqPreset, 0), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.set_eq(&d.eq().unwrap()), Err(Error::InvalidEq(_))));
        assert!(device.writes.is_empty());

        // Turning it on reads the whole EQ again, as the official app does.
        let requests = d.set(SettingId::EqEnabled, 1).unwrap();
        let ex = run(d.as_mut(), requests, |f| device.answer(f));
        assert_eq!(ex.commands(), [vec![write(SWITCH), read(SWITCH)], eq_reads()].concat());
        assert_eq!(ex.frames()[0], hex("AA 0A 00 0C 1A 01 01 94 EE"));
        assert_legacy_frames(&ex);
        assert!(device.eq_on);
    }

    #[test]
    fn apply_writes_the_bands_and_global_gain_reads_them_back_and_saves_user1_last() {
        for model in ALL {
            let mut device = device(model);
            let (mut d, _) = connect(model, &mut device);
            let mut eq = d.eq().unwrap();
            eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
            eq.preamp_db = 3.0;
            let requests = d.set_eq(&eq).unwrap();
            let ex = run(d.as_mut(), requests, |f| device.answer(f));
            let expected =
                [vec![write(BAND); 8], vec![write(GAIN)], vec![read(BAND); 8], vec![read(GAIN), write(SAVE)]];
            assert_eq!(ex.commands(), expected.concat(), "{}", model.id);
            let frames = ex.frames();
            // Band 0 unchanged (32 Hz, 0 dB, Q 1.00, peaking), band 2 1000 Hz −3.5 dB Q 1.41 low shelf,
            // global gain +3.0 dB, then the reads and "save USER1" as the last frame.
            assert_eq!(frames[0], hex("AA 0A 00 0C 15 08 00 00 00 00 20 00 64 00 4D EE"), "{}", model.id);
            assert_eq!(frames[2], hex("AA 0A 00 0E 15 08 02 FF DD 03 E8 00 8D 01 02 EE"), "{}", model.id);
            assert_eq!(frames[8], hex("AA 0A 00 14 17 02 00 1E 0D EE"), "{}", model.id);
            assert_eq!(frames[9], hex("BB 0B 00 15 15 01 00 CF EE"), "{}", model.id);
            assert_eq!(frames[17], hex("BB 0B 00 1D 17 00 57 EE"), "{}", model.id);
            assert_eq!(frames[18], hex("AA 0A 00 1E 19 01 A0 BE EE"), "{}", model.id);
            assert_legacy_frames(&ex);
            assert_eq!(device.writes.last().unwrap(), &hex("AA 0A 00 1E 19 01 A0 BE EE"));
            assert_eq!((device.global_gain, d.eq().unwrap()), (30, eq), "{}", model.id);
        }
    }

    #[test]
    fn only_user1_can_be_edited() {
        for model in ALL {
            let mut device = device(model);
            device.preset = 0x02;
            let (mut d, _) = connect(model, &mut device);
            let eq = d.eq().unwrap();
            let refused = d.set_eq(&eq);
            assert!(matches!(&refused, Err(Error::InvalidEq(m)) if m.contains("built-in")), "{refused:?}");
            assert_eq!(d.set(SettingId::EqPreset, 7), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 7 }));
            assert_eq!(
                d.set(SettingId::EqPreset, 0xA1),
                Err(Error::OutOfRange { id: SettingId::EqPreset, value: 0xA1 })
            );

            // Choosing USER1 waits 1 s without a reply, then reads it back; then it can be edited.
            let requests = d.set(SettingId::EqPreset, 0xA0).unwrap();
            let ex = run(d.as_mut(), requests, |f| device.answer(f));
            assert_eq!(
                ex.commands(),
                [vec![write(PRESET), read(PRESET)], vec![read(BAND); 8], vec![read(GAIN)]].concat()
            );
            assert_eq!(ex.frames()[..2], hexes(&["AA 0A 00 0C 16 01 A0 DE EE", "BB 0B 00 0D 16 00 D9 EE"]));
            assert_legacy_frames(&ex);
            assert_eq!((device.preset, d.value(SettingId::EqPreset)), (0xA0, Some(0xA0)));
            assert!(d.set_eq(&d.eq().unwrap()).is_ok(), "{}", model.id);
        }
    }

    #[test]
    fn filters_and_gains_stay_in_the_official_ranges() {
        for model in ALL {
            let mut device = device(model);
            let (mut d, _) = connect(model, &mut device);
            let spec = model.eq.unwrap();
            let base = d.eq().unwrap();
            let with = |f: &dyn Fn(&mut Eq)| {
                let mut eq = base.clone();
                f(&mut eq);
                eq
            };
            for filter in [FilterType::BandPass, FilterType::LowPass, FilterType::HighPass, FilterType::AllPass] {
                let eq = with(&|eq| eq.bands[0].filter = filter);
                assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(m)) if m.contains("has no")), "{}", model.id);
            }
            for filter in [FilterType::LowShelf, FilterType::HighShelf] {
                assert!(d.set_eq(&with(&|eq| eq.bands[7].filter = filter)).is_ok(), "{}", model.id);
            }
            let (min, max) = (spec.gain_db.min, spec.gain_db.max);
            assert!(d.set_eq(&with(&|eq| eq.bands[1].gain_db = min)).is_ok(), "{}", model.id);
            assert!(d.set_eq(&with(&|eq| eq.preamp_db = max)).is_ok(), "{}", model.id);
            for bad in [
                with(&|eq| eq.bands[1].gain_db = min - 0.1),
                with(&|eq| eq.bands[1].gain_db = max + 0.1),
                with(&|eq| eq.preamp_db = min - 0.1),
                with(&|eq| eq.bands[3].q = 8.01),
                with(&|eq| eq.bands[3].q = 0.24),
                with(&|eq| eq.bands[4].freq_hz = 19.0),
                with(&|eq| eq.bands[4].freq_hz = 20_001.0),
                with(&|eq| eq.bands.push(EqBand::peaking(8000.0, 1.0, 0.0))),
            ] {
                assert!(matches!(d.set_eq(&bad), Err(Error::InvalidEq(_))), "{}: {bad:?}", model.id);
            }
            assert!(device.writes.is_empty(), "{}", model.id);
        }
    }

    /// Product pages give 8 bands (the FX25's count is a guess). A device that reports another count
    /// gets no band reads or writes.
    #[test]
    fn a_band_count_other_than_8_leaves_the_eq_alone() {
        for model in ALL {
            for bands in [10, 5] {
                let mut device = device(model);
                device.bands = SimDevice::new(bands).bands;
                device.band_count = bands as u8;
                let (mut d, ex) = connect(model, &mut device);
                assert_eq!(ex.commands(), [read(SWITCH), read(COUNT), read(PRESET), read(GAIN)], "{}", model.id);
                let expected = format!("reports {bands} EQ bands, but dacctl expects 8 for the {}", model.name);
                assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(m) if m.contains(&expected))));
                assert_eq!(d.eq(), None);
                assert_eq!(d.set_eq(&model.eq.unwrap().default_eq()), Err(Error::EqNotReady));
                assert_eq!(d.set(SettingId::EqPreset, 0), Err(Error::NotReady(SettingId::EqPreset)));
                assert!(device.writes.is_empty(), "{}", model.id);
            }
        }
    }

    /// A whole session sends only the official app's EQ commands: switch, band count, preset, bands,
    /// global gain and save. The band count is never written, and nothing goes to another report.
    #[test]
    fn a_session_sends_only_the_official_eq_commands() {
        for model in ALL {
            let mut device = device(model);
            device.eq_on = false;
            let (mut d, init) = connect(model, &mut device);
            let mut sent = init.sent;
            let mut step = |d: &mut Box<dyn Driver>, requests: Vec<Request>| {
                sent.extend(run(d.as_mut(), requests, |f| device.answer(f)).sent);
            };
            let requests = d.set(SettingId::EqEnabled, 1).unwrap();
            step(&mut d, requests);
            let requests = d.set(SettingId::EqPreset, 0).unwrap();
            step(&mut d, requests);
            let requests = d.set(SettingId::EqPreset, 0xA0).unwrap();
            step(&mut d, requests);
            let mut eq = d.eq().unwrap();
            eq.bands[5].gain_db = -6.0;
            let requests = d.set_eq(&eq).unwrap();
            step(&mut d, requests);
            let requests = d.set(SettingId::EqEnabled, 0).unwrap();
            step(&mut d, requests);
            let ex = Exchange { sent, updates: Vec::new() };
            assert_legacy_frames(&ex);
            for (is_write, cmd) in ex.commands() {
                let allowed: &[u8] =
                    if is_write { &[SWITCH, PRESET, BAND, GAIN, SAVE] } else { &[SWITCH, COUNT, PRESET, BAND, GAIN] };
                assert!(allowed.contains(&cmd), "{}: {is_write} {cmd:02X}", model.id);
            }
            // Writes: the switch on, two presets, 8 bands, the global gain, the save, the switch off.
            let saves: Vec<_> = device.writes.iter().filter(|w| w[4] == SAVE).collect();
            assert_eq!((device.writes.len(), saves.len()), (14, 1), "{}", model.id);
            assert_eq!(device.bands[5].gain, -60);
        }
    }
}
