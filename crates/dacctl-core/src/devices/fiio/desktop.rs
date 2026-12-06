//! What FiiO's desktop models on the official app's legacy path share: the K13, K13 R2R, BR15 R2R and
//! AIR AMP. Each model file declares its model and profile from these.
//!
//! Source: the official FiiO Control web app 4.5.2 (static analysis), not checked on any of these
//! devices. Spec: `docs/protocols/fiio/hid.md` and the model docs `docs/protocols/fiio/k13.md`,
//! `k13-r2r.md`, `br15-r2r.md`, `air-amp.md`.

use crate::eq::{DevicePresets, EqBand, EqSpec, FilterType, Limits};
use crate::model::{Choice, SettingId, SettingKind, SettingSpec, Unit};

use super::hid::{EqSwitch, Padding, Profile, REPORT_ID, WriteConfirm};

pub(super) const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's preset table for the K13, K13 R2R and BR15 R2R, in its order: Bypass first.
/// Only the USER presets can be edited.
pub(super) const BYPASS_FIRST_PRESETS: &[Choice] = &[
    choice(0xF0, "bypass", "Bypass"),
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

/// USER1…USER10, the presets the official app lets the user edit on these models.
const EDITABLE: &[u8] = &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9];

const fn flat_band(freq_hz: f64) -> EqBand {
    EqBand::peaking(freq_hz, 1.0, 0.0)
}

/// The official app's flat bands (its reset table): 10 peaking bands, Q 1.00, 0 dB.
const FLAT: &[EqBand] = &[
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

/// The EQ as the official app allows it on these models, with the filters it allows for the model. The
/// band count comes from the product pages ("10-band PEQ"); the driver leaves the EQ alone if a device
/// reports another. Gain ranges are the app's default (−24…+12 dB; it has no values of its own for these
/// models). The device computes its own coefficients; the sample rate is only for drawing the response.
pub(super) const fn eq_spec(filter_types: &'static [FilterType]) -> EqSpec {
    EqSpec {
        bands: 10,
        freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
        gain_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
        q: Limits { min: 0.25, max: 8.0, step: 0.01 },
        preamp_db: Limits { min: -24.0, max: 12.0, step: 0.1 },
        sample_rate_hz: 96_000.0,
        default_bands: FLAT,
        presets: &[],
        filter_types,
        device_presets: Some(DevicePresets { editable: EDITABLE }),
    }
}

/// The EQ switch and the preset choice, the two settings the official app offers on these models.
pub(super) const fn settings(presets: &'static [Choice]) -> [SettingSpec; 2] {
    [
        SettingSpec { id: SettingId::EqEnabled, label: "EQ", kind: SettingKind::Toggle, unit: Unit::NONE },
        SettingSpec {
            id: SettingId::EqPreset,
            label: "EQ Preset",
            kind: SettingKind::Choice(presets),
            unit: Unit::NONE,
        },
    ]
}

/// The official app's legacy path for these models: frames sent as they are (8 + payload bytes) on
/// report `0x07`, writes not awaited, 200 ms between commands (its queue interval for them; changelog
/// "K13 R2R command interval 200 ms", "BR15 R2R added delay"). The EQ switch is shown, and turning it on
/// reads the EQ again. Its "Save to device" (`0x19`) ends each apply, as the app saves user presets.
pub(super) const PROFILE: Profile = Profile {
    report_id: REPORT_ID,
    padding: Padding::None,
    write_confirm: WriteConfirm::None,
    frame_gap_ms: 200,
    eq_switch: EqSwitch::Toggle,
    reread_on_enable: true,
    filter_read_as_peaking: false,
    save_after_apply: true,
    preset_settle_ms: 1000,
};

#[cfg(test)]
mod tests {
    use crate::devices::fiio::testing::{GET, SET, SimDevice, device_frame, frame, hex, run, run_init};
    use crate::devices::fiio::{air_amp::AIR_AMP, br15_r2r::BR15_R2R, k13::K13, k13_r2r::K13_R2R};
    use crate::driver::{Driver, Error, Update};
    use crate::eq::{EqBand, FilterType};
    use crate::model::{DeviceModel, SettingId, SettingKind};
    use crate::transport::{HidDeviceInfo, Packet, Request};

    const MODELS: [&DeviceModel; 4] = [&K13, &K13_R2R, &BR15_R2R, &AIR_AMP];

    const SWITCH: u8 = 0x1A;
    const COUNT: u8 = 0x18;
    const PRESET: u8 = 0x16;
    const BAND: u8 = 0x15;
    const GAIN: u8 = 0x17;
    const SAVE: u8 = 0x19;

    /// The commands of the reads of the whole EQ after the switch: band count, bands, preset, global gain.
    fn eq_reads() -> Vec<(bool, u8)> {
        [vec![(false, COUNT)], vec![(false, BAND); 10], vec![(false, PRESET), (false, GAIN)]].concat()
    }

    /// The official app sends only these commands on report `0x07` for these models, frames as long as
    /// they are, and never writes the band count.
    fn assert_official(sent: &[Request]) {
        for r in sent {
            let Packet::HidOutput { report_id, data } = &r.packet else { panic!("padded: {:?}", r.packet) };
            assert_eq!(*report_id, 0x07);
            assert_eq!(data.len(), 8 + usize::from(data[5]), "{data:02X?}");
            assert!([SWITCH, COUNT, PRESET, BAND, GAIN, SAVE].contains(&data[4]), "{data:02X?}");
            assert!(!(data[0] == SET[0] && data[4] == COUNT), "band count written: {data:02X?}");
        }
    }

    /// A driver that has learned the whole EQ (on, USER1, flat) from frames the device sent unasked, so
    /// that its next frame is sequence 0, as in the official app's frames in docs/protocols/fiio/hid.md.
    fn primed(model: &DeviceModel) -> Box<dyn Driver> {
        let mut d = model.open();
        let mut device = SimDevice::new(10);
        device.preset = 0xA0;
        let reads = [frame(GET, 0, SWITCH, &[]), frame(GET, 0, COUNT, &[])].into_iter();
        let bands = (0..10).map(|band| frame(GET, 0, BAND, &[band]));
        let rest = [frame(GET, 0, PRESET, &[]), frame(GET, 0, GAIN, &[])];
        for read in reads.chain(bands).chain(rest) {
            d.handle_input(0x07, &device.answer(&read).unwrap());
        }
        assert!(d.eq().is_some());
        d
    }

    fn preset_values(model: &DeviceModel) -> Vec<i32> {
        let Some(SettingKind::Choice(choices)) = model.setting(SettingId::EqPreset).map(|s| s.kind) else {
            panic!("{}: no preset choice", model.id)
        };
        choices.iter().map(|c| c.value).collect()
    }

    #[test]
    fn identified_by_exact_product_string_under_the_app_filters() {
        let found = |pid, name| {
            crate::identify(&HidDeviceInfo { vendor_id: 0x2972, product_id: pid, product_name: name }).map(|m| m.id)
        };
        for (name, id) in [
            ("FIIO K13", "fiio.k13"),
            ("FIIO K13 R2R", "fiio.k13-r2r"),
            ("FIIO BR15 R2R", "fiio.br15-r2r"),
            ("FIIO AIR AMP", "fiio.air-amp"),
            (" FIIO K13 R2R ", "fiio.k13-r2r"),
        ] {
            assert_eq!(found(0x7777, name), Some(id), "{name}");
        }
        // The official app matches substrings too ("FIIO K13" is part of "FIIO K13 R2R"); dacctl does not.
        assert_eq!(found(0x7777, "FIIO K13 R2R Pro"), None);
        assert_eq!(found(0x7777, "FIIO BR15"), None);
    }

    // Official app 4.5.2: these models read the switch first, then the band count, every band, the
    // preset and the global gain, in frames of their own length, 200 ms apart.
    #[test]
    fn init_reads_the_switch_then_the_eq_in_unpadded_frames_200_ms_apart() {
        for model in MODELS {
            let mut d = model.open();
            let mut device = SimDevice::new(10);
            device.preset = 0xA0;
            let ex = run_init(d.as_mut(), |f| device.answer(f));
            let mut expected = vec![frame(GET, 0, SWITCH, &[]), frame(GET, 1, COUNT, &[])];
            expected.extend((0..10).map(|band| frame(GET, 2 + u16::from(band), BAND, &[band])));
            expected.extend([frame(GET, 12, PRESET, &[]), frame(GET, 13, GAIN, &[])]);
            assert_eq!(ex.frames(), expected, "{}", model.id);
            // The official app's first read (docs/protocols/fiio/hid.md).
            assert_eq!(ex.frames()[0], hex("BB 0B 00 00 1A 00 84 EE"));
            assert_official(&ex.sent);
            for r in &ex.sent {
                assert_eq!(r.settle_ms, 200, "{}", model.id);
            }
            assert_eq!(d.value(SettingId::EqEnabled), Some(1));
            assert_eq!(d.value(SettingId::EqPreset), Some(0xA0));
            assert_eq!(d.eq().unwrap().bands, model.eq.unwrap().default_bands);
            assert!(device.writes.is_empty(), "{}: wrote at connect", model.id);
        }
    }

    // With the EQ off every read is still made, as the official app does; turning the EQ on writes the
    // switch and reads the switch, band count, bands, preset and global gain again.
    #[test]
    fn the_switch_is_written_without_waiting_and_turning_it_on_reads_the_eq_again() {
        for model in MODELS {
            let mut d = model.open();
            let mut device = SimDevice::new(10);
            device.eq_on = false;
            device.preset = 0xA0;
            let ex = run_init(d.as_mut(), |f| device.answer(f));
            assert_eq!(ex.commands(), [vec![(false, SWITCH)], eq_reads()].concat());
            assert_eq!(ex.updates[0], Update::Setting { id: SettingId::EqEnabled, value: 0 });
            let refused = d.set(SettingId::EqPreset, 0xA1);
            assert!(matches!(refused, Err(Error::NotAllowed { .. })), "{}: {refused:?}", model.id);
            let refused = d.set_eq(&d.eq().unwrap());
            assert!(matches!(refused, Err(Error::InvalidEq(_))), "{}: {refused:?}", model.id);
            assert!(device.writes.is_empty());

            let requests = d.set(SettingId::EqEnabled, 1).unwrap();
            assert_eq!((requests[0].reply.is_none(), requests[0].retries, requests[0].settle_ms), (true, 0, 200));
            let ex = run(d.as_mut(), requests, |f| device.answer(f));
            assert_eq!(ex.frames()[0], frame(SET, 14, SWITCH, &[1]));
            assert_eq!(ex.commands(), [vec![(true, SWITCH), (false, SWITCH)], eq_reads()].concat());
            assert_official(&ex.sent);
            assert!(device.eq_on);
            assert_eq!(d.value(SettingId::EqEnabled), Some(1));
            assert!(ex.updates.contains(&Update::Eq));

            let requests = d.set(SettingId::EqEnabled, 0).unwrap();
            let ex = run(d.as_mut(), requests, |f| device.answer(f));
            assert_eq!(ex.frames()[0], frame(SET, 29, SWITCH, &[0]));
            assert_eq!(ex.commands(), [(true, SWITCH), (false, SWITCH)]);
            assert_eq!((device.eq_on, d.value(SettingId::EqEnabled)), (false, Some(0)));
        }
        // The official app's frames at sequence 0 (docs/protocols/fiio/hid.md).
        let mut d = K13.open();
        assert_eq!(d.set(SettingId::EqEnabled, 1).unwrap()[0].packet.data(), hex("AA 0A 00 00 1A 01 01 86 EE"));
        let mut d = K13.open();
        assert_eq!(d.set(SettingId::EqEnabled, 0).unwrap()[0].packet.data(), hex("AA 0A 00 00 1A 01 00 D8 EE"));
    }

    #[test]
    fn preset_tables_follow_the_official_app() {
        let bypass_first: Vec<i32> = [vec![240], (0..=6).collect(), vec![8, 9, 10], (160..=169).collect()].concat();
        for model in [&K13, &K13_R2R, &BR15_R2R] {
            assert_eq!(preset_values(model), bypass_first, "{}", model.id);
        }
        // The AIR AMP lists Bypass last and has no preset 7 (devicePEQ's "Monitor" is not in the official table).
        let bypass_last: Vec<i32> = [(0..=6).collect(), vec![8, 9, 10], (160..=169).collect(), vec![240]].concat();
        assert_eq!(preset_values(&AIR_AMP), bypass_last);
        for model in MODELS {
            let editable = model.eq.unwrap().device_presets.as_ref().unwrap().editable;
            assert_eq!(editable, (160..=169).collect::<Vec<u8>>(), "{}", model.id);
            let mut d = primed(model);
            assert_eq!(d.set(SettingId::EqPreset, 7), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 7 }));
        }
    }

    // Official app 4.5.2: choosing a preset writes it, waits 1 s, then reads the preset, the bands and
    // the global gain.
    #[test]
    fn choosing_a_preset_writes_it_then_reads_it_back() {
        for (value, expected) in [
            (0xF0, "AA 0A 00 00 16 01 F0 17 EE"),
            (0x08, "AA 0A 00 00 16 01 08 A1 EE"),
            (0xA0, "AA 0A 00 00 16 01 A0 CC EE"),
        ] {
            for model in MODELS {
                let mut d = primed(model);
                let requests = d.set(SettingId::EqPreset, value).unwrap();
                assert_eq!(requests[0].packet.data(), hex(expected), "{}", model.id);
                assert_eq!((requests[0].reply.is_none(), requests[0].retries, requests[0].settle_ms), (true, 0, 1000));
                let commands: Vec<_> =
                    requests.iter().map(|r| (r.packet.data()[0] == SET[0], r.packet.data()[4])).collect();
                let reads = [vec![(true, PRESET), (false, PRESET)], vec![(false, BAND); 10], vec![(false, GAIN)]];
                assert_eq!(commands, reads.concat());
                assert_official(&requests);
            }
        }
        let mut d = K13.open();
        let mut device = SimDevice::new(10);
        run_init(d.as_mut(), |f| device.answer(f));
        let requests = d.set(SettingId::EqPreset, 0x08).unwrap();
        run(d.as_mut(), requests, |f| device.answer(f));
        assert_eq!((device.preset, d.value(SettingId::EqPreset)), (0x08, Some(0x08)));
    }

    // Official app 4.5.2, "Save to device" on a user preset: the bands, then `0x19 [preset]`. dacctl also
    // writes the global gain and reads everything back before the save, which comes last.
    #[test]
    fn apply_writes_the_bands_and_gain_reads_them_back_and_saves_last() {
        for model in MODELS {
            let mut d = primed(model);
            let mut eq = d.eq().unwrap();
            eq.bands[2] = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(1000.0, 1.41, -3.5) };
            eq.preamp_db = -6.0;
            let requests = d.set_eq(&eq).unwrap();
            let frames: Vec<_> = requests.iter().map(|r| r.packet.data().to_vec()).collect();
            // The official app's frames: band 0 flat at 32 Hz, band 2 −3.5 dB at 1000 Hz, Q 1.41, low shelf,
            // global gain −6.0 dB, then "save USER1".
            assert_eq!(frames[0], hex("AA 0A 00 00 15 08 00 00 00 00 20 00 64 00 CC EE"));
            assert_eq!(frames[2], frame(SET, 2, BAND, &hex("02 FF DD 03 E8 00 8D 01")));
            assert_eq!(frames[10], frame(SET, 10, GAIN, &hex("FF C4")));
            assert_eq!(frames[22], frame(SET, 22, SAVE, &[0xA0]));
            assert_eq!(frames.len(), 23);
            let commands: Vec<_> = frames.iter().map(|f| (f[0] == SET[0], f[4])).collect();
            let expected = [vec![(true, BAND); 10], vec![(true, GAIN)], vec![(false, BAND); 10], vec![(false, GAIN)]];
            assert_eq!(commands, [expected.concat(), vec![(true, SAVE)]].concat(), "{}", model.id);
            for r in requests.iter().filter(|r| r.packet.data()[0] == SET[0]) {
                assert_eq!((r.reply.is_none(), r.retries, r.settle_ms), (true, 0, 200));
            }
            assert_official(&requests);
        }

        // Through a runner: the device holds the values, and the save goes to the selected preset.
        let mut d = AIR_AMP.open();
        let mut device = SimDevice::new(10);
        device.preset = 0xA9;
        run_init(d.as_mut(), |f| device.answer(f));
        let mut eq = d.eq().unwrap();
        eq.bands[9] = EqBand { filter: FilterType::HighShelf, ..EqBand::peaking(12_000.0, 0.7, 4.5) };
        eq.preamp_db = -4.5;
        let requests = d.set_eq(&eq).unwrap();
        let ex = run(d.as_mut(), requests, |f| device.answer(f));
        assert_eq!(device.writes.last().unwrap()[4..7], [SAVE, 1, 0xA9]);
        assert_eq!(d.eq().unwrap(), eq);
        assert_official(&ex.sent);
    }

    #[test]
    fn built_in_presets_cannot_be_changed() {
        for model in MODELS {
            let mut d = model.open();
            let mut device = SimDevice::new(10);
            device.preset = 0xF0;
            run_init(d.as_mut(), |f| device.answer(f));
            let refused = d.set_eq(&d.eq().unwrap());
            assert!(
                matches!(refused, Err(Error::InvalidEq(ref m)) if m.contains("built-in")),
                "{}: {refused:?}",
                model.id
            );
        }
    }

    // Official app 4.5.2: the BR15 R2R's filter list has no band pass (changelog "BR15 BandPass blocked");
    // the other three take all seven filters.
    #[test]
    fn the_br15_r2r_refuses_band_pass() {
        let filters = |m: &DeviceModel| m.eq.unwrap().filter_types.to_vec();
        let without_band_pass: Vec<_> = FilterType::ALL.into_iter().filter(|&t| t != FilterType::BandPass).collect();
        assert_eq!(filters(&BR15_R2R), without_band_pass);
        for model in MODELS {
            let mut d = primed(model);
            let mut eq = d.eq().unwrap();
            eq.bands[4].filter = FilterType::BandPass;
            let result = d.set_eq(&eq);
            if model.id == BR15_R2R.id {
                assert!(matches!(result, Err(Error::InvalidEq(ref m)) if m.contains("band pass")), "{result:?}");
            } else {
                assert_eq!(filters(model), FilterType::ALL);
                assert_eq!(result.unwrap()[4].packet.data()[13], 0x03, "{}", model.id);
            }
        }
    }

    #[test]
    fn a_band_count_other_than_10_leaves_the_eq_alone() {
        for model in MODELS {
            let mut d = model.open();
            let mut device = SimDevice::new(10);
            device.band_count = 8;
            device.preset = 0xA0;
            let ex = run_init(d.as_mut(), |f| device.answer(f));
            assert_eq!(ex.commands(), [(false, SWITCH), (false, COUNT), (false, PRESET), (false, GAIN)]);
            assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(m) if m.contains("reports 8 EQ bands"))));
            assert_eq!(d.eq(), None);
            assert_eq!(d.set_eq(&model.eq.unwrap().default_eq()), Err(Error::EqNotReady));
            assert_eq!(d.set(SettingId::EqPreset, 0xA1), Err(Error::NotReady(SettingId::EqPreset)));
            assert!(device.writes.is_empty(), "{}", model.id);
        }
    }

    /// Replies in the KA15 style (the request's sequence number, a valid CRC, stale bytes after `EE`) are
    /// read as well as BTR25-style ones: how these models reply is not known.
    #[test]
    fn replies_with_or_without_a_sequence_number_are_read() {
        let mut d = K13_R2R.open();
        let mut device = SimDevice::new(10);
        run_init(d.as_mut(), |read| {
            let mut reply = device.answer(read)?;
            reply[2..4].copy_from_slice(&read[2..4]);
            let end = 8 + usize::from(reply[5]);
            reply[end - 2] = crate::devices::fiio::hid::crc8(&reply[..end - 2]);
            reply.extend(hex("00 14 00 3C 00 F6 EE"));
            Some(reply)
        });
        assert_eq!(d.eq().unwrap().bands.len(), 10);
        assert_eq!(
            d.handle_input(0x07, &device_frame(GET, PRESET, &[0x09])).first(),
            Some(&Update::Setting { id: SettingId::EqPreset, value: 9 })
        );
    }
}
