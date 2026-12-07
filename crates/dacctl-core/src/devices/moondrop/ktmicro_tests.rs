//! Tests of the MOONDROP KTMicro register protocol.
//!
//! No device has been seen yet. Expected write frames are the bytes the official web app MOONDROP HUB 1.11.2
//! builds, worked out with JavaScript's `Math` and `DataView` from its rules (docs/protocols/moondrop/ktmicro.md).
//! Replies use the documented layout and are made up: the address and command echoed in bytes 0 and 4 are
//! assumed (devicePEQ), the bytes the official app does not read are invented.

use super::*;
use crate::devices::moondrop::chu_ii_dsp::{CHU_II_DSP, CHU_II_DSP_PROFILE};
use crate::devices::moondrop::old_fashioned::{OLD_FASHIONED, OLD_FASHIONED_PROFILE};
use crate::devices::moondrop::{MODELS, VENDOR_ID};
use crate::registry::{hid_filters, identify};
use crate::transport::{HidDeviceInfo, HidFilter};

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

fn data(requests: &[Request]) -> Vec<Vec<u8>> {
    requests.iter().map(|r| r.packet.data().to_vec()).collect()
}

/// The ten band register reads, in the official app's order.
const READS: [&str; 10] = [
    "26 00 00 00 52 00 00 00 00 00",
    "27 00 00 00 52 00 00 00 00 00",
    "28 00 00 00 52 00 00 00 00 00",
    "29 00 00 00 52 00 00 00 00 00",
    "2A 00 00 00 52 00 00 00 00 00",
    "2B 00 00 00 52 00 00 00 00 00",
    "2C 00 00 00 52 00 00 00 00 00",
    "2D 00 00 00 52 00 00 00 00 00",
    "2E 00 00 00 52 00 00 00 00 00",
    "2F 00 00 00 52 00 00 00 00 00",
];

const SAVE: &str = "00 00 00 00 53 00 00 00 00 00";

/// A reply padded to a 63-byte input report with `filler` (made up: what the device's buffer held).
fn report(head: &str, filler: u8) -> Vec<u8> {
    let mut r = hex(head);
    r.resize(63, filler);
    r
}

/// A simulated device that keeps bytes 6–9 of each band register as written and answers a read by echoing the
/// request's address and command with them. Its start values are made up: the official default bands.
struct Sim {
    registers: [[u8; 4]; 10],
    writes: Vec<Vec<u8>>,
}

impl Sim {
    fn new() -> Sim {
        let mut registers = [[0u8; 4]; 10];
        for (i, freq) in [20u16, 112, 632, 3557, 20_000].into_iter().enumerate() {
            let [f0, f1] = freq.to_le_bytes();
            registers[2 * i] = [0, 0, f0, f1];
            registers[2 * i + 1] = [0xC3, 0x02, 0, 0];
        }
        Sim { registers, writes: Vec::new() }
    }

    fn answer(&mut self, request: &[u8]) -> Option<Vec<u8>> {
        let slot = usize::from(request[0].checked_sub(0x26)?);
        match request[4] {
            0x57 => {
                self.writes.push(request.to_vec());
                self.registers.get_mut(slot)?.copy_from_slice(&request[6..10]);
                None
            }
            0x52 => {
                let mut r = request.to_vec();
                r[6..10].copy_from_slice(self.registers.get(slot)?);
                r.resize(63, 0x5A);
                Some(r)
            }
            _ => None,
        }
    }

    /// Sends requests the way the runner does, feeding each reply to the driver.
    fn run(&mut self, driver: &mut KtmicroDriver, requests: Vec<Request>) {
        for request in requests {
            if request.packet.data()[4] == 0x53 {
                self.writes.push(request.packet.data().to_vec());
            }
            if let Some(reply) = self.answer(request.packet.data()) {
                assert!(request.is_reply(REPORT_ID, &reply), "{:02X?}", request.packet.data());
                driver.handle_input(REPORT_ID, &reply);
            }
        }
    }
}

fn connected(profile: &'static Profile) -> (KtmicroDriver, Sim) {
    let mut driver = KtmicroDriver::new(profile);
    let mut sim = Sim::new();
    let requests = driver.init_requests();
    sim.run(&mut driver, requests);
    (driver, sim)
}

fn eq(bands: &[(f64, f64, f64)]) -> Eq {
    Eq { preamp_db: 0.0, bands: bands.iter().map(|&(f, q, g)| EqBand::peaking(f, q, g)).collect(), preset: None }
}

/// An edited EQ for the CHU II DSP, and the band writes the official app sends for it.
fn edited() -> Eq {
    eq(&[(105.0, 0.7, 2.5), (250.0, 1.41, -3.2), (1000.0, 2.0, 0.15), (3150.0, 4.33, -12.0), (20_000.0, 0.2, 3.0)])
}

const EDITED_WRITES: [&str; 10] = [
    "26 00 00 00 57 00 19 00 69 00",
    "27 00 00 00 57 00 BC 02 00 00",
    "28 00 00 00 57 00 E0 FF FA 00",
    "29 00 00 00 57 00 82 05 00 00",
    "2A 00 00 00 57 00 02 00 E8 03",
    "2B 00 00 00 57 00 D0 07 00 00",
    "2C 00 00 00 57 00 88 FF 4E 0C",
    "2D 00 00 00 57 00 EA 10 00 00",
    "2E 00 00 00 57 00 1E 00 20 4E",
    "2F 00 00 00 57 00 C8 00 00 00",
];

#[test]
fn connect_reads_every_band_register_in_the_official_order() {
    for profile in [&CHU_II_DSP_PROFILE, &OLD_FASHIONED_PROFILE] {
        let requests = KtmicroDriver::new(profile).init_requests();
        assert_eq!(data(&requests), READS.map(hex));
        for (request, addr) in requests.iter().zip(0x26u8..) {
            assert_eq!(
                request.packet,
                Packet::HidOutputPadded { report_id: 0x4B, data: request.packet.data().to_vec() }
            );
            assert_eq!(
                request.reply,
                Some(ReplyMatch::Bytes { report_id: 0x4B, bytes: vec![(0, addr), (4, 0x52)] }),
                "the reply echoes the address (assumed) and the read command"
            );
            assert_eq!((request.timeout_ms, request.retries, request.settle_ms), (2000, 1, 200));
        }
    }
}

#[test]
fn reads_the_bands_from_the_bytes_the_official_app_reads() {
    let mut d = KtmicroDriver::new(&CHU_II_DSP_PROFILE);
    // Gain registers: gain is byte 6 only (int8); byte 7 is stale (made up: AA). Q registers: bytes 6–7 only.
    let replies = [
        "26 00 00 00 52 00 19 AA 69 00",
        "27 00 00 00 52 00 BC 02 EE EE",
        "28 00 00 00 52 00 E0 AA FA 00",
        "29 00 00 00 52 00 82 05 EE EE",
        "2A 00 00 00 52 00 02 AA E8 03",
        "2B 00 00 00 52 00 D0 07 EE EE",
        "2C 00 00 00 52 00 88 AA 4E 0C",
        "2D 00 00 00 52 00 EA 10 EE EE",
        "2E 00 00 00 52 00 1E AA 20 4E",
    ];
    for reply in replies {
        assert_eq!(d.handle_input(0x4B, &report(reply, 0xA5)), vec![]);
        assert_eq!(d.eq(), None);
    }
    assert_eq!(d.handle_input(0x4B, &report("2F 00 00 00 52 00 C8 00 EE EE", 0xA5)), vec![Update::Eq]);
    let expected =
        eq(&[(105.0, 0.7, 2.5), (250.0, 1.41, -3.2), (1000.0, 2.0, 0.2), (3150.0, 4.33, -12.0), (20_000.0, 0.2, 3.0)]);
    assert_eq!(d.eq(), Some(expected));
    // A 10-byte report is enough (the official app needs 10 bytes).
    assert_eq!(d.handle_input(0x4B, &hex("26 00 00 00 52 00 F6 FF 64 00")), vec![Update::Eq]);
    assert_eq!(d.eq().unwrap().bands[0], EqBand::peaking(100.0, 0.7, -1.0));
}

#[test]
fn ignores_reports_that_are_not_band_register_replies() {
    let (mut d, _) = connected(&OLD_FASHIONED_PROFILE);
    let before = d.eq();
    for (id, r) in [
        (0x01, report("26 00 00 00 52 00 0A 00 E8 03", 0)), // another report id
        (0x4B, report("26 00 00 00 57 00 0A 00 E8 03", 0)), // a write, not a read reply
        (0x4B, report("26 00 00 00 53 00 0A 00 E8 03", 0)), // the save command
        (0x4B, report("24 00 00 00 52 00 03 00 00 00", 0)), // a register below the bands
        (0x4B, report("30 00 00 00 52 00 0A 00 E8 03", 0)), // a register above them
        (0x4B, hex("26 00 00 00 52 00 0A 00 E8")),          // shorter than a frame
    ] {
        assert_eq!(d.handle_input(id, &r), vec![]);
        assert_eq!(d.eq(), before);
    }
}

#[test]
fn a_reply_is_matched_by_its_address_and_the_read_command() {
    let requests = KtmicroDriver::new(&OLD_FASHIONED_PROFILE).init_requests();
    let (first, second) = (&requests[0], &requests[1]);
    assert!(first.is_reply(0x4B, &report("26 00 00 00 52 00 00 00 14 00", 0x77)));
    // A late reply to the gain register is not the Q register's reply, and the other way round.
    assert!(!second.is_reply(0x4B, &report("26 00 00 00 52 00 00 00 14 00", 0)));
    assert!(!first.is_reply(0x4B, &report("27 00 00 00 52 00 C3 02 00 00", 0)));
    // Not a read reply, another report id.
    assert!(!first.is_reply(0x4B, &report("26 00 00 00 57 00 00 00 14 00", 0)));
    assert!(!first.is_reply(0x00, &report("26 00 00 00 52 00 00 00 14 00", 0)));
}

#[test]
fn applies_with_the_official_writes_save_and_read_back() {
    let (mut d, mut sim) = connected(&CHU_II_DSP_PROFILE);
    let requests = d.set_eq(&edited()).unwrap();
    let mut expected: Vec<Vec<u8>> = EDITED_WRITES.map(hex).to_vec();
    expected.push(hex(SAVE));
    expected.extend(READS.map(hex));
    assert_eq!(data(&requests), expected);
    for (i, request) in requests.iter().enumerate() {
        assert!(matches!(request.packet, Packet::HidOutputPadded { report_id: 0x4B, .. }));
        assert_eq!(request.settle_ms, 200, "frame {i}");
        assert_eq!(request.reply.is_some(), i > 10, "only the read-back waits for replies (frame {i})");
    }
    // The state is what the device stores until the read-back confirms it.
    let stored =
        eq(&[(105.0, 0.7, 2.5), (250.0, 1.41, -3.2), (1000.0, 2.0, 0.2), (3150.0, 4.33, -12.0), (20_000.0, 0.2, 3.0)]);
    assert_eq!(d.eq(), Some(stored.clone()));
    sim.run(&mut d, requests);
    assert_eq!(d.eq(), Some(stored));
    assert_eq!(sim.writes.len(), 11);
    assert_eq!(sim.writes.last(), Some(&hex(SAVE)));
}

#[test]
fn the_official_default_bands_reset_the_device() {
    let (mut d, _) = connected(&OLD_FASHIONED_PROFILE);
    let spec = OLD_FASHIONED.eq.unwrap();
    assert_eq!(d.eq(), Some(spec.default_eq()), "the simulated device starts flat");
    let requests = d.set_eq(&spec.default_eq()).unwrap();
    // 20, 112, 632, 3557, 20000 Hz, Q 0.707 (707 = C3 02), 0 dB.
    assert_eq!(
        data(&requests[..10]),
        [
            "26 00 00 00 57 00 00 00 14 00",
            "27 00 00 00 57 00 C3 02 00 00",
            "28 00 00 00 57 00 00 00 70 00",
            "29 00 00 00 57 00 C3 02 00 00",
            "2A 00 00 00 57 00 00 00 78 02",
            "2B 00 00 00 57 00 C3 02 00 00",
            "2C 00 00 00 57 00 00 00 E5 0D",
            "2D 00 00 00 57 00 C3 02 00 00",
            "2E 00 00 00 57 00 00 00 20 4E",
            "2F 00 00 00 57 00 C3 02 00 00",
        ]
        .map(hex)
    );
}

/// Gains are `Math.round(dB × 10)`, Qs `Math.round(Q × 1000)`, frequencies whole hertz: halves round up, also
/// below zero (−0.25 dB → −2, −0.05 dB → 0, not −3 and −1).
#[test]
fn rounds_as_the_official_app() {
    let (mut d, _) = connected(&OLD_FASHIONED_PROFILE);
    let requests = d
        .set_eq(&eq(&[
            (99.6, 1.2345, -0.25),
            (200.0, 9.9995, -0.05),
            (300.4, 0.1005, 0.05),
            (400.0, 10.0, -11.95),
            (500.0, 1.0, 2.95),
        ]))
        .unwrap();
    assert_eq!(
        data(&requests[..10]),
        [
            "26 00 00 00 57 00 FE FF 64 00",
            "27 00 00 00 57 00 D3 04 00 00",
            "28 00 00 00 57 00 00 00 C8 00",
            "29 00 00 00 57 00 10 27 00 00",
            "2A 00 00 00 57 00 01 00 2C 01",
            "2B 00 00 00 57 00 65 00 00 00",
            "2C 00 00 00 57 00 89 FF 90 01",
            "2D 00 00 00 57 00 10 27 00 00",
            "2E 00 00 00 57 00 1E 00 F4 01",
            "2F 00 00 00 57 00 E8 03 00 00",
        ]
        .map(hex)
    );
    let bands = d.eq().unwrap().bands;
    assert_eq!(bands[0], EqBand::peaking(100.0, 1.235, -0.2));
    assert_eq!(bands[1], EqBand::peaking(200.0, 10.0, 0.0));
}

#[test]
fn applies_nothing_before_every_band_is_read() {
    let mut d = KtmicroDriver::new(&CHU_II_DSP_PROFILE);
    assert_eq!(d.set_eq(&edited()), Err(Error::EqNotReady));
    let mut sim = Sim::new();
    let mut requests = d.init_requests();
    requests.pop();
    sim.run(&mut d, requests);
    assert_eq!(d.eq(), None);
    assert_eq!(d.set_eq(&edited()), Err(Error::EqNotReady));
    assert!(sim.writes.is_empty());
}

#[test]
fn refuses_values_outside_the_models_ranges() {
    let (mut chu, _) = connected(&CHU_II_DSP_PROFILE);
    let (mut old, _) = connected(&OLD_FASHIONED_PROFILE);
    let with = |change: &dyn Fn(&mut Eq)| {
        let mut e = edited();
        change(&mut e);
        e
    };
    for bad in [
        with(&|e| e.bands[0].gain_db = 3.1),
        with(&|e| e.bands[0].gain_db = -12.1),
        with(&|e| e.bands[0].gain_db = f64::NAN),
        with(&|e| e.bands[1].freq_hz = 19.0),
        with(&|e| e.bands[1].freq_hz = 20_001.0),
        with(&|e| e.bands[2].q = 10.01),
        with(&|e| e.bands[2].q = 0.0),
        with(&|e| e.preamp_db = -1.0),
        with(&|e| e.bands[3].filter = FilterType::LowShelf),
        with(&|e| {
            e.bands.pop();
        }),
    ] {
        for d in [&mut chu, &mut old] {
            let before = d.eq();
            assert!(matches!(d.set_eq(&bad), Err(Error::InvalidEq(_))), "{bad:?}");
            assert_eq!(d.eq(), before, "a refused EQ changes nothing");
        }
    }
    // The CHU II DSP's Q starts at 0.2, the OLD FASHIONED's at 0.1 (the official app's default).
    let low_q = with(&|e| e.bands[4].q = 0.15);
    assert!(matches!(chu.set_eq(&low_q), Err(Error::InvalidEq(_))));
    let requests = old.set_eq(&low_q).unwrap();
    assert_eq!(requests[9].packet.data(), hex("2F 00 00 00 57 00 96 00 00 00"));
    // The edges are taken.
    assert!(chu.set_eq(&with(&|e| e.bands[0] = EqBand::peaking(20.0, 10.0, -12.0))).is_ok());
    assert!(chu.set_eq(&with(&|e| e.bands[0] = EqBand::peaking(20_000.0, 0.2, 3.0))).is_ok());
}

/// The KTMicro safety condition: nothing but the official app's band registers, read and write commands and
/// save, whatever the EQ.
#[test]
fn never_addresses_anything_but_the_band_registers() {
    let check = |requests: &[Request]| {
        for request in requests {
            let frame = request.packet.data();
            assert_eq!(frame.len(), 10, "{frame:02X?}");
            assert_eq!(request.packet.report_id(), 0x4B);
            assert_eq!(&frame[1..4], &[0, 0, 0], "{frame:02X?}");
            assert_eq!(frame[5], 0, "{frame:02X?}");
            match frame[4] {
                0x52 => assert!((0x26..=0x2F).contains(&frame[0]) && frame[6..] == [0; 4], "{frame:02X?}"),
                0x57 => assert!((0x26..=0x2F).contains(&frame[0]), "{frame:02X?}"),
                0x53 => assert_eq!(frame, hex(SAVE).as_slice()),
                other => panic!("command {other:02X} in {frame:02X?}"),
            }
        }
    };
    for profile in [&CHU_II_DSP_PROFILE, &OLD_FASHIONED_PROFILE] {
        let (mut d, _) = connected(profile);
        check(&d.init_requests());
        for e in [edited(), profile.model.eq.unwrap().default_eq()] {
            let requests = d.set_eq(&e).unwrap();
            assert_eq!(requests.iter().filter(|r| r.packet.data()[4] == 0x53).count(), 1, "one save per Apply");
            check(&requests);
        }
        assert_eq!(d.set(SettingId::Volume, 10), Err(Error::Unsupported(SettingId::Volume)));
        assert_eq!(d.set(SettingId::EqPreset, 0), Err(Error::Unsupported(SettingId::EqPreset)));
        assert_eq!(d.take_requests(), vec![]);
        assert_eq!((d.value(SettingId::Volume), d.firmware()), (None, None));
    }
}

#[test]
fn the_models_have_the_official_ranges() {
    for model in [&CHU_II_DSP, &OLD_FASHIONED] {
        let spec = model.eq.unwrap();
        assert_eq!(spec.bands, 5, "{}", model.id);
        assert_eq!((spec.gain_db.min, spec.gain_db.max, spec.gain_db.step), (-12.0, 3.0, 0.1), "{}", model.id);
        assert_eq!((spec.freq_hz.min, spec.freq_hz.max, spec.freq_hz.step), (20.0, 20_000.0, 1.0), "{}", model.id);
        assert_eq!((spec.q.max, spec.q.step), (10.0, 0.001), "{}", model.id);
        assert_eq!((spec.preamp_db.min, spec.preamp_db.max), (0.0, 0.0), "{}: no global gain", model.id);
        assert_eq!(spec.filter_types, [FilterType::Peaking], "{}", model.id);
        let freqs: Vec<f64> = spec.default_bands.iter().map(|b| b.freq_hz).collect();
        assert_eq!(freqs, [20.0, 112.0, 632.0, 3557.0, 20_000.0], "{}", model.id);
        assert!(spec.default_bands.iter().all(|b| b.q == 0.707 && b.gain_db == 0.0), "{}", model.id);
        assert!(model.settings.is_empty() && !model.verified, "{}", model.id);
        assert!(MODELS.iter().any(|m| m.id == model.id));
    }
    assert_eq!(CHU_II_DSP.eq.unwrap().q.min, 0.2);
    assert_eq!(OLD_FASHIONED.eq.unwrap().q.min, 0.1);
}

fn info(vendor_id: u16, product_id: u16, product_name: &str) -> HidDeviceInfo<'_> {
    HidDeviceInfo { vendor_id, product_id, product_name }
}

/// `0x31B2:0x0113` is a generic KTMicro KT0211L id that other brands' devices report too (devicePEQ lists it
/// under Kiwi Ears), so the CHU II DSP is only identified with its product string under that id.
#[test]
fn the_chu_ii_dsp_is_identified_by_its_product_string_only() {
    let found = |vid, pid, name| identify(&info(vid, pid, name)).map(|m| m.id);
    assert_eq!(found(0x31B2, 0x0113, "Chu2 DSP"), Some("moondrop.chu-ii-dsp"));
    assert_eq!(found(0x31B2, 0x0113, " chu2 dsp "), Some("moondrop.chu-ii-dsp"));
    assert_eq!(found(0x31B2, 0x0113, ""), None);
    assert_eq!(found(0x31B2, 0x0113, "Kiwi Ears-Allegro Mini"), None);
    assert_eq!(found(0x31B2, 0x0113, "Chu2 DSP Pro"), None);
    assert_eq!(found(0x31B2, 0x0111, "Chu2 DSP"), None);
    assert_eq!(found(VENDOR_ID, 0x0113, "Chu2 DSP"), None);
    // The picker offers that one id, not every KTMicro device.
    let filters = hid_filters();
    assert!(filters.contains(&HidFilter::product(0x31B2, 0x0113)));
    assert!(!filters.contains(&HidFilter::vendor(0x31B2)));
}

#[test]
fn the_old_fashioned_is_identified_by_its_product_id() {
    assert_eq!(identify(&info(0x35D8, 0x0122, "")).map(|m| m.id), Some("moondrop.old-fashioned"));
    assert_eq!(identify(&info(0x35D8, 0x0122, "Old Fashioned")).map(|m| m.id), Some("moondrop.old-fashioned"));
}
