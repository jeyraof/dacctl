//! Tests of the gaming IEM models on the MOONDROP HID layer: RAYS, Marigold, POSITION, E.S. combo.
//!
//! No such device has been seen. Expected write frames are the bytes the official web app MOONDROP HUB 1.11.2
//! builds for these models, worked out from its model settings (PEQ slot, presets, pre-gain, firmware gate)
//! and its algorithm with JavaScript's `Math` (a re-implementation of the bundle's formulas and of its
//! WebAssembly pre-gain, docs/protocols/moondrop/hid.md). Replies come from the parent module's simulated
//! device, whose state is invented.

use super::*;
use crate::devices::moondrop::es_combo::ES_COMBO_PROFILE;
use crate::devices::moondrop::marigold::MARIGOLD_PROFILE;
use crate::devices::moondrop::position::POSITION_PROFILE;
use crate::devices::moondrop::rays::RAYS_PROFILE;

/// The four models with the PEQ slot (EQ index) the official app gives each.
static MODELS: [(&Profile, u8); 4] =
    [(&RAYS_PROFILE, 7), (&MARIGOLD_PROFILE, 7), (&POSITION_PROFILE, 7), (&ES_COMBO_PROFILE, 4)];

/// An EQ with the filter shapes the official editor offers these models (no shelves).
fn gaming_eq() -> Eq {
    let band = |filter, freq_hz, q, gain_db| EqBand { freq_hz, q, gain_db, filter };
    Eq {
        preamp_db: -2.5,
        bands: vec![
            band(FilterType::HighPass, 25.0, 0.5, 0.0),
            band(FilterType::Peaking, 60.0, 0.8, 3.5),
            band(FilterType::Peaking, 250.0, 1.41, -3.2),
            band(FilterType::Peaking, 1000.0, 2.0, 2.5),
            band(FilterType::Peaking, 3150.0, 4.33, -6.0),
            band(FilterType::Peaking, 5000.0, 3.0, 4.0),
            band(FilterType::Peaking, 12_000.0, 0.6, 1.1),
            band(FilterType::LowPass, 18_000.0, 0.71, 0.0),
        ],
        preset: None,
    }
}

/// The band frames the official app writes for [`gaming_eq`], without their last byte (the PEQ slot).
const GAMING_FRAMES: [&str; 8] = [
    "01 09 21 00 00 00 00 7F 39 E5 3F 01 8D 35 80 7F 39 E5 3F 64 6D CA 7F 66 87 35 C0 19 00 80 00 00 00 05 00",
    "01 09 21 00 01 00 00 E4 47 10 40 93 DE 41 80 17 1A AE 3F 6D 21 BE 7F 06 9E 41 C0 3C 00 CD 00 80 03 02 00",
    "01 09 21 00 02 00 00 25 06 DD 3F 2C 59 E7 80 D3 FB 3F 3F D4 A6 18 7F 08 FE E2 C0 FA 00 69 01 CD FC 02 00",
    "01 09 21 00 03 00 00 9F 4A 4C 40 89 AB 0E 82 BE 37 EA 3D 77 54 F1 7D A3 7D C9 C1 E8 03 00 02 80 02 02 00",
    "01 09 21 00 04 00 00 F5 EE F7 3E 5D 4B C2 86 46 49 E5 3C A3 B4 3D 79 C6 C7 22 C4 4E 0C 54 04 00 FA 02 00",
    "01 09 21 00 05 00 00 EB 26 87 41 1E 87 BD 8B F6 54 3F 39 E2 78 42 74 1E 84 39 C5 88 13 00 03 00 04 02 00",
    "01 09 21 00 06 00 00 0A C2 13 43 36 25 B9 C5 49 B0 56 0F CA DA 46 3A AD 8D 95 ED E0 2E 9A 00 1A 01 02 00",
    "01 09 21 00 07 00 00 AF BB F7 0B 5E 77 EF 17 AF BB F7 0B 5C 02 AD 1D E8 0E 74 F2 50 46 B6 00 00 00 04 00",
];

/// Band frames with the PEQ slot in byte 35.
fn in_slot(list: &[&str], peq: u8) -> Vec<Vec<u8>> {
    list.iter()
        .map(|f| {
            let mut frame = hex(f);
            if frame.len() == 36 {
                frame[35] = peq;
            } else {
                frame.push(peq);
            }
            frame
        })
        .collect()
}

/// A simulated device of a model, playing its PEQ slot.
fn sim_in(peq: u8) -> Sim {
    let mut sim = Sim::new();
    sim.eq_index = peq;
    sim
}

/// The official read-back after a write: bands, pre-gain (when read), global gain, EQ index.
fn read_back(pre_gain: bool) -> Vec<Vec<u8>> {
    let mut out = frames(&BAND_READS);
    if pre_gain {
        out.push(hex("80 23 00"));
    }
    out.extend(frames(&["80 03 00", "80 0F 00"]));
    out
}

fn preset_choices(profile: &Profile) -> Vec<(i32, &'static str)> {
    match profile.model.setting(SettingId::EqPreset).map(|s| &s.kind) {
        Some(SettingKind::Choice(choices)) => choices.iter().map(|c| (c.value, c.label)).collect(),
        other => panic!("{}: {other:?}", profile.model.id),
    }
}

#[test]
fn the_models_are_set_up_as_in_the_official_app() {
    let ids: Vec<_> = MODELS.iter().map(|(p, _)| (p.model.id, p.model.name)).collect();
    assert_eq!(
        ids,
        [
            ("moondrop.rays", "RAYS"),
            ("moondrop.marigold", "Marigold"),
            ("moondrop.position", "POSITION"),
            ("moondrop.es-combo", "E.S. combo"),
        ]
    );
    let pids: Vec<_> = MODELS.iter().map(|(p, _)| p.model.hid_ids[0].product_id).collect();
    assert_eq!(pids, [283, 284, 291, 39125]);
    for (profile, peq) in MODELS {
        let model = profile.model;
        assert_eq!(profile.peq_index, peq, "{}", model.id);
        assert!(profile.eq_index && profile.global_gain, "{}", model.id);
        assert!(!model.verified, "{}", model.id);
        let spec = model.eq.unwrap();
        // The official editor leaves out both shelves (`disabledFilterType`).
        assert_eq!(spec.filter_types, [FilterType::Peaking, FilterType::LowPass, FilterType::HighPass], "{}", model.id);
        assert_eq!(spec.device_presets.as_ref().unwrap().editable, [peq], "{}", model.id);
        assert_eq!((spec.bands, spec.default_bands), (8, DEFAULT_BANDS_8), "{}", model.id);
    }
    assert_eq!(RAYS_PROFILE.pre_gain, PreGain::FromFirmware { min: "0.2" });
    for profile in [&MARIGOLD_PROFILE, &POSITION_PROFILE, &ES_COMBO_PROFILE] {
        assert_eq!(profile.pre_gain, PreGain::ReadWrite, "{}", profile.model.id);
    }
    // Presets by EQ index in the official listing order, then the PEQ slot.
    let custom = |peq| (peq, "Custom");
    assert_eq!(
        preset_choices(&RAYS_PROFILE),
        [(0, "Default"), (3, "FPS1"), (4, "FPS2"), (1, "Music game"), (2, "Triple A game"), custom(7)]
    );
    assert_eq!(preset_choices(&MARIGOLD_PROFILE), [(0, "Default"), (1, "Triple A game"), (2, "FPS"), custom(7)]);
    assert_eq!(preset_choices(&POSITION_PROFILE), [(0, "Default"), custom(7)]);
    assert_eq!(
        preset_choices(&ES_COMBO_PROFILE),
        [(0, "FPS1"), (1, "FPS2"), (2, "Movie and 3A game"), (3, "Music game"), custom(4)]
    );
}

#[test]
fn they_read_like_the_official_app() {
    // Firmware (dacctl reads it on every model), EQ index, the bands, pre-gain, global gain. The simulated
    // RAYS reports firmware 0.6, past its 0.2 gate.
    for (profile, peq) in MODELS {
        let (d, sent, updates) = connect(profile, &mut sim_in(peq));
        let mut expected = frames(&["80 0C 00", "80 0F 00"]);
        expected.extend(frames(&BAND_READS));
        expected.extend(frames(&["80 23 00", "80 03 00"]));
        assert_eq!(data(&sent), expected, "{}", profile.model.id);
        assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: i32::from(peq) }));
        assert_eq!(d.eq().unwrap().preset, Some(peq), "{}", profile.model.id);
        assert_eq!(d.pre_gain(), Some(0), "{}", profile.model.id);
    }
}

#[test]
fn the_rays_has_a_pre_gain_only_from_firmware_0_2() {
    for (firmware, gated) in [
        ("0.2", true),
        ("0.2.0", true),
        ("0.10", true),
        ("1.0", true),
        ("0.1", false),
        ("0.1.9", false),
        ("V0.3", false),
    ] {
        let mut sim = Sim::new();
        sim.firmware = firmware.as_bytes().to_vec();
        let (mut d, sent, _) = connect(&RAYS_PROFILE, &mut sim);
        let has_pre_gain = |requests: &[Request]| requests.iter().any(|r| r.packet.data()[1] == CMD_PRE_GAIN);
        assert_eq!(has_pre_gain(&sent), gated, "firmware {firmware}: read");
        assert_eq!(d.pre_gain().is_some(), gated, "firmware {firmware}");

        let apply = d.set_eq(&gaming_eq()).unwrap();
        let mut expected = vec![hex("01 0F 01 07")];
        expected.extend(in_slot(&GAMING_FRAMES, 7));
        expected.push(hex("01 0A 04 00 00 FF FF"));
        if gated {
            expected.push(hex("01 23 02 80 FB"));
        }
        expected.extend(frames(&["01 03 02 80 FD", "01 01 00"]));
        expected.extend(read_back(gated));
        assert_eq!(data(&apply), expected, "firmware {firmware}: apply");

        let preset = d.set(SettingId::EqPreset, 3).unwrap();
        let mut expected = vec![hex("01 0F 01 03")];
        if gated {
            expected.push(hex("01 23 02 00 00"));
        }
        expected.extend(frames(&["01 03 02 00 00", "01 01 00"]));
        expected.extend(read_back(gated));
        assert_eq!(data(&preset), expected, "firmware {firmware}: preset");
        assert_eq!(has_pre_gain(&preset), gated);
    }
}

#[test]
fn apply_writes_the_peq_slot_in_the_index_and_every_band_frame() {
    for (profile, peq) in MODELS {
        let mut sim = sim_in(peq);
        let (mut d, _, _) = connect(profile, &mut sim);
        let requests = d.set_eq(&gaming_eq()).unwrap();
        // PEQ slot, the bands (slot in byte 35), band commit, automatic pre-gain (-4.5 dB: highest boost
        // 4.03 dB), global gain -2.5 dB, one flash save, then the official read-back.
        let mut expected = vec![frame(WRITE, CMD_EQ_ACTIVE, &[peq])];
        expected.extend(in_slot(&GAMING_FRAMES, peq));
        expected.extend(frames(&["01 0A 04 00 00 FF FF", "01 23 02 80 FB", "01 03 02 80 FD", "01 01 00"]));
        expected.extend(read_back(true));
        assert_eq!(data(&requests), expected, "{}", profile.model.id);
        assert!(requests[1..9].iter().all(|r| r.packet.data()[35] == peq));
        let settle: Vec<_> = requests.iter().map(|r| r.settle_ms).collect();
        assert_eq!(settle[..13], [150, 25, 25, 25, 25, 25, 25, 25, 25, 50, 50, 50, 200]);

        let (_, updates) = run(&mut d, &mut sim, requests);
        assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: i32::from(peq) }));
        assert_eq!(sim.eq_index, peq);
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db), (Some(peq), -2.5), "{}", profile.model.id);
        assert_eq!(eq.bands[0].filter, FilterType::HighPass);
        assert_eq!(eq.bands[7].filter, FilterType::LowPass);
        assert_eq!(d.pre_gain(), Some(-1152));
    }
}

#[test]
fn the_es_combo_applies_into_slot_4() {
    // The official app's E.S. combo: `peqIndex` 4 in the Apply's EQ index and byte 35 of each band.
    let (mut d, _, _) = connect(&ES_COMBO_PROFILE, &mut sim_in(4));
    let requests = d.set_eq(&ES_COMBO_PROFILE.model.eq.unwrap().default_eq()).unwrap();
    assert_eq!(requests[0].packet.data(), &hex("01 0F 01 04")[..]);
    assert_eq!(data(&requests[1..9]), in_slot(&FLAT_FRAMES, 4));
    assert_eq!(
        data(&requests[9..13]),
        frames(&["01 0A 04 00 00 FF FF", "01 23 02 00 00", "01 03 02 00 00", "01 01 00"])
    );
}

#[test]
fn choosing_a_preset_sends_the_official_selection() {
    for (profile, peq) in MODELS {
        for (index, _) in preset_choices(profile).into_iter().filter(|&(i, _)| i != i32::from(peq)) {
            let mut sim = sim_in(peq);
            let (mut d, _, _) = connect(profile, &mut sim);
            let requests = d.set(SettingId::EqPreset, index).unwrap();
            let mut expected = vec![frame(WRITE, CMD_EQ_ACTIVE, &[index as u8])];
            expected.extend(frames(&["01 23 02 00 00", "01 03 02 00 00", "01 01 00"]));
            expected.extend(read_back(true));
            assert_eq!(data(&requests), expected, "{} preset {index}", profile.model.id);
            assert_eq!(requests.iter().take(4).map(|r| r.settle_ms).collect::<Vec<_>>(), [150, 50, 50, 200]);
            let (_, updates) = run(&mut d, &mut sim, requests);
            assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: index }));
            assert_eq!(d.eq().unwrap().preset, Some(index as u8));
        }
    }
}

#[test]
fn choosing_custom_applies_the_bands_read_into_the_peq_slot() {
    for (profile, peq) in MODELS {
        let mut sim = sim_in(0);
        sim.global_gain = (-640i16).to_le_bytes();
        let (mut d, _, _) = connect(profile, &mut sim);
        assert_eq!(d.value(SettingId::EqPreset), Some(0));
        let requests = d.set(SettingId::EqPreset, i32::from(peq)).unwrap();
        let mut expected = vec![frame(WRITE, CMD_EQ_ACTIVE, &[peq])];
        expected.extend(in_slot(&FLAT_FRAMES, peq));
        expected.extend(frames(&["01 0A 04 00 00 FF FF", "01 23 02 00 00", "01 03 02 80 FD", "01 01 00"]));
        assert_eq!(data(&requests[..13]), expected, "{}", profile.model.id);
        assert_eq!(d.value(SettingId::EqPreset), Some(i32::from(peq)));
    }
}

#[test]
fn indexes_outside_the_official_list_are_refused() {
    let (mut d, _, _) = connect(&ES_COMBO_PROFILE, &mut sim_in(4));
    // Slot 7 is not the E.S. combo's PEQ, and 5 is no preset.
    for index in [5, 7] {
        assert_eq!(d.set(SettingId::EqPreset, index), Err(Error::OutOfRange { id: SettingId::EqPreset, value: index }));
    }
    let (mut d, _, _) = connect(&MARIGOLD_PROFILE, &mut Sim::new());
    assert_eq!(d.set(SettingId::EqPreset, 3), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 3 }));
    let (mut d, _, _) = connect(&POSITION_PROFILE, &mut Sim::new());
    assert_eq!(d.set(SettingId::EqPreset, 1), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 1 }));
}

#[test]
fn shelves_are_refused_sending_nothing() {
    for (profile, peq) in MODELS {
        let (mut d, _, _) = connect(profile, &mut sim_in(peq));
        let before = d.eq();
        for (filter, name) in [(FilterType::LowShelf, "low shelf"), (FilterType::HighShelf, "high shelf")] {
            let mut eq = gaming_eq();
            eq.bands[1].filter = filter;
            assert_eq!(
                d.set_eq(&eq),
                Err(Error::InvalidEq(format!("band 2: this device has no {name} filter"))),
                "{}",
                profile.model.id
            );
        }
        assert_eq!(d.eq(), before, "{}", profile.model.id);
    }
}

#[test]
fn a_shelf_read_from_the_device_is_shown_but_not_written_back() {
    // A band the device holds as a shelf (written by other software, say) reads as one, as the official app
    // reads it; writing it back is refused like any shelf, so choosing Custom sends nothing.
    let mut sim = sim_in(0);
    sim.bands[0] = hex(EDITED_FRAMES[0]);
    let (mut d, _, _) = connect(&MARIGOLD_PROFILE, &mut sim);
    let eq = d.eq().unwrap();
    assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
    assert_eq!(
        d.set(SettingId::EqPreset, 7),
        Err(Error::InvalidEq("band 1: this device has no low shelf filter".into()))
    );
    assert_eq!(d.value(SettingId::EqPreset), Some(0));
}
