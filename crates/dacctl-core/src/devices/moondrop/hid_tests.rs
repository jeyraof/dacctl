//! Tests of the MOONDROP HID protocol layer.
//!
//! No MOONDROP device has been seen yet. Expected write frames are the bytes the official web app MOONDROP HUB
//! 1.11.2 builds, worked out from its algorithm with JavaScript's `Math` (a re-implementation of the bundle's
//! formulas, docs/protocols/moondrop/hid.md); the expected pre-gains likewise from its WebAssembly module as
//! read from its text form. Replies use the documented layout and are made up: the simulated device below
//! answers with the bytes of the frames written to it, its stale bytes are invented.

use std::collections::VecDeque;

use super::*;
use crate::devices::moondrop::dawn_pro_2::DAWN_PRO_2_PROFILE;
use crate::devices::moondrop::dha15::DHA15_PROFILE;
use crate::devices::moondrop::freedsp_mini::FREEDSP_MINI_PROFILE;
use crate::devices::moondrop::freedsp_pro::FREEDSP_PRO_PROFILE;
use crate::devices::moondrop::moonriver_3::MOONRIVER_3_PROFILE;

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

fn data(requests: &[Request]) -> Vec<Vec<u8>> {
    requests.iter().map(|r| r.packet.data().to_vec()).collect()
}

/// A reply padded to a 63-byte input report with `filler`, standing for what the device's buffer held.
fn report(head: &[u8], filler: u8) -> Vec<u8> {
    let mut r = head.to_vec();
    r.resize(63, filler);
    r
}

/// Band frames the official app writes for its default bands (20, 54, 144, 386, 1036, 2779, 7455, 20000 Hz,
/// peaking, Q 0.707 → 0.71, 0 dB) into PEQ slot 7.
const FLAT_FRAMES: [&str; 8] = [
    "01 09 21 00 00 00 00 00 00 00 40 EB 34 1E 80 43 D2 E1 3F 15 CB E1 7F BD 2D 1E C0 14 00 B6 00 00 00 02 00 07",
    "01 09 21 00 01 00 00 00 00 00 40 1B 8F 51 80 28 A5 AE 3F E5 70 AE 7F D8 5A 51 C0 36 00 B6 00 00 00 02 00 07",
    "01 09 21 00 02 00 00 00 00 00 40 CB 7E D9 80 51 F3 27 3F 35 81 26 7F AF 0C D8 C0 90 00 B6 00 00 00 02 00 07",
    "01 09 21 00 03 00 00 00 00 00 40 25 02 47 82 F2 43 C3 3D DB FD B8 7D 0E BC 3C C2 82 01 B6 00 00 00 02 00 07",
    "01 09 21 00 04 00 00 00 00 00 40 EC 29 1C 86 CA B4 2B 3A 14 D6 E3 79 36 4B D4 C5 0C 04 B6 00 00 00 02 00 07",
    "01 09 21 00 05 00 00 00 00 00 40 CC E8 55 90 EE 8A 89 31 34 17 AA 6F 12 75 76 CE DB 0A B6 00 00 00 02 00 07",
    "01 09 21 00 06 00 00 00 00 00 40 0B BE FF AA 7A 05 3B 20 F5 41 00 55 86 FA C4 DF 1F 1D B6 00 00 00 02 00 07",
    "01 09 21 00 07 00 00 00 00 00 40 4C 7C 48 EC 2A 19 2E 0C B4 83 B7 13 D6 E6 D1 F3 20 4E B6 00 00 00 02 00 07",
];

/// An EQ with every filter shape, and the frames the official app writes for it.
fn edited_eq() -> Eq {
    let band = |filter, freq_hz, q, gain_db| EqBand { freq_hz, q, gain_db, filter };
    Eq {
        preamp_db: -2.5,
        bands: vec![
            band(FilterType::LowShelf, 105.0, 0.7, 4.5),
            band(FilterType::Peaking, 250.0, 1.41, -3.2),
            band(FilterType::Peaking, 1000.0, 2.0, 2.5),
            band(FilterType::HighShelf, 8000.0, 0.8, 3.0),
            band(FilterType::LowPass, 18_000.0, 0.71, 0.0),
            band(FilterType::HighPass, 25.0, 0.5, 0.0),
            band(FilterType::Peaking, 3150.0, 4.33, -6.0),
            band(FilterType::Peaking, 12_000.0, 0.6, 1.1),
        ],
        preset: None,
    }
}

const EDITED_FRAMES: [&str; 8] = [
    "01 09 21 00 00 00 00 68 D1 18 40 0E FB A7 80 E3 32 40 3F 92 38 58 7F 54 2F A7 C0 69 00 B3 00 80 04 01 00 07",
    "01 09 21 00 01 00 00 25 06 DD 3F 2C 59 E7 80 D3 FB 3F 3F D4 A6 18 7F 08 FE E2 C0 FA 00 69 01 CD FC 02 00 07",
    "01 09 21 00 02 00 00 9F 4A 4C 40 89 AB 0E 82 BE 37 EA 3D 77 54 F1 7D A3 7D C9 C1 E8 03 00 02 80 02 02 00 07",
    "01 09 21 00 03 00 00 87 83 A9 54 E4 CD 3F 92 17 7B 33 27 4B 04 A3 4B 34 2F 40 E6 40 1F CD 00 00 03 03 00 07",
    "01 09 21 00 04 00 00 AF BB F7 0B 5E 77 EF 17 AF BB F7 0B 5C 02 AD 1D E8 0E 74 F2 50 46 B6 00 00 00 04 00 07",
    "01 09 21 00 05 00 00 7F 39 E5 3F 01 8D 35 80 7F 39 E5 3F 64 6D CA 7F 66 87 35 C0 19 00 80 00 00 00 05 00 07",
    "01 09 21 00 06 00 00 F5 EE F7 3E 5D 4B C2 86 46 49 E5 3C A3 B4 3D 79 C6 C7 22 C4 4E 0C 54 04 00 FA 02 00 07",
    "01 09 21 00 07 00 00 0A C2 13 43 36 25 B9 C5 49 B0 56 0F CA DA 46 3A AD 8D 95 ED E0 2E 9A 00 1A 01 02 00 07",
];

/// A simulated device that answers in the documented reply layout. Its state is invented: it starts on the
/// official default bands in PEQ slot 7, with firmware `0.6` and both gains at 0.
struct Sim {
    /// Firmware reply bytes from byte 3 on; the rest of the report is zeros.
    firmware: Vec<u8>,
    eq_index: u8,
    bands: Vec<Vec<u8>>,
    pre_gain: [u8; 2],
    global_gain: [u8; 2],
    /// What the device's buffer holds after each reply's own bytes (WalkPlay devices reuse it).
    filler: u8,
    writes: Vec<Vec<u8>>,
}

impl Sim {
    fn new() -> Sim {
        Sim {
            firmware: b"0.6".to_vec(),
            eq_index: 7,
            bands: FLAT_FRAMES.iter().map(|f| hex(f)).collect(),
            pre_gain: [0, 0],
            global_gain: [0, 0],
            filler: 0xA5,
            writes: Vec::new(),
        }
    }

    fn answer(&mut self, request: &[u8]) -> Option<Vec<u8>> {
        let (op, cmd) = (request[0], request[1]);
        if op == WRITE {
            self.writes.push(request.to_vec());
            match cmd {
                CMD_EQ_ACTIVE => self.eq_index = request[3],
                CMD_EQ_UPDATE => self.bands[usize::from(request[4])] = request.to_vec(),
                CMD_PRE_GAIN => self.pre_gain = [request[3], request[4]],
                CMD_DAC_OFFSET => self.global_gain = [request[3], request[4]],
                _ => {}
            }
            return None;
        }
        Some(match cmd {
            CMD_FIRMWARE_VERSION => {
                let mut r = vec![READ, cmd, self.firmware.len() as u8];
                r.extend_from_slice(&self.firmware);
                report(&r, 0)
            }
            CMD_EQ_ACTIVE => report(&[READ, cmd, 1, self.eq_index], self.filler),
            CMD_EQ_UPDATE => {
                let mut r = self.bands[usize::from(request[4])].clone();
                r[..4].copy_from_slice(&[READ, cmd, 2, 0]);
                report(&r, self.filler)
            }
            CMD_PRE_GAIN => report(&[READ, cmd, 2, self.pre_gain[0], self.pre_gain[1]], self.filler),
            CMD_DAC_OFFSET => report(&[READ, cmd, 2, self.global_gain[0], self.global_gain[1]], self.filler),
            _ => return None,
        })
    }
}

/// Sends requests as a platform runner does, answering with the simulated device, and returns every request
/// sent and every update.
fn run(d: &mut MoondropDriver, sim: &mut Sim, requests: Vec<Request>) -> (Vec<Request>, Vec<Update>) {
    let mut sent = Vec::new();
    let mut updates = Vec::new();
    let mut queue: VecDeque<Request> = requests.into();
    while let Some(request) = queue.pop_front() {
        if let Some(reply) = sim.answer(request.packet.data()) {
            assert!(request.is_reply(REPORT_ID, &reply), "reply to {:02X?}", request.packet.data());
            updates.extend(d.handle_input(REPORT_ID, &reply));
        }
        sent.push(request);
        for next in d.take_requests().into_iter().rev() {
            queue.push_front(next);
        }
    }
    (sent, updates)
}

fn connect(profile: &'static Profile, sim: &mut Sim) -> (MoondropDriver, Vec<Request>, Vec<Update>) {
    let mut d = MoondropDriver::new(profile);
    let requests = d.init_requests();
    let (sent, updates) = run(&mut d, sim, requests);
    (d, sent, updates)
}

const BAND_READS: [&str; 8] = [
    "80 09 02 00 00",
    "80 09 02 00 01",
    "80 09 02 00 02",
    "80 09 02 00 03",
    "80 09 02 00 04",
    "80 09 02 00 05",
    "80 09 02 00 06",
    "80 09 02 00 07",
];

fn frames(list: &[&str]) -> Vec<Vec<u8>> {
    list.iter().map(|f| hex(f)).collect()
}

#[test]
fn init_reads_like_the_official_app() {
    // Firmware, EQ index, the bands, pre-gain, global gain. Every frame is padded to the output report.
    let (d, sent, _) = connect(&MOONRIVER_3_PROFILE, &mut Sim::new());
    let mut expected = frames(&["80 0C 00", "80 0F 00"]);
    expected.extend(frames(&BAND_READS));
    expected.extend(frames(&["80 23 00", "80 03 00"]));
    assert_eq!(data(&sent), expected);
    for r in &sent {
        assert!(matches!(r.packet, Packet::HidOutputPadded { report_id: REPORT_ID, .. }));
        assert_eq!((r.timeout_ms, r.retries), (2000, 1));
        let settle = if r.packet.data()[1] == CMD_EQ_UPDATE { 50 } else { 0 };
        assert_eq!(r.settle_ms, settle, "{:02X?}", r.packet.data());
    }
    assert_eq!(d.firmware(), Some("0.6"));
    assert_eq!(d.eq_index(), Some(7));
    assert_eq!(d.pre_gain(), Some(0));
    let eq = d.eq().unwrap();
    assert_eq!(eq.preamp_db, 0.0);
    assert_eq!(eq.preset, None, "no presets on the MOONRIVER3");
    let freqs: Vec<_> = eq.bands.iter().map(|b| b.freq_hz).collect();
    assert_eq!(freqs, [20.0, 54.0, 144.0, 386.0, 1036.0, 2779.0, 7455.0, 20_000.0]);
    // Q 0.707 is stored as 0.71 → 182/256.
    assert!(eq.bands.iter().all(|b| b.q == 182.0 / 256.0 && b.gain_db == 0.0 && b.filter == FilterType::Peaking));
}

#[test]
fn the_dha15_reads_no_eq_index_and_no_pre_gain() {
    let (d, sent, _) = connect(&DHA15_PROFILE, &mut Sim::new());
    let mut expected = frames(&["80 0C 00"]);
    expected.extend(frames(&BAND_READS));
    expected.push(hex("80 03 00"));
    assert_eq!(data(&sent), expected);
    assert_eq!((d.eq_index(), d.pre_gain()), (None, None));
    assert!(d.eq().is_some());
}

#[test]
fn the_freedsp_pro_reads_the_pre_gain_only_from_firmware_0_6() {
    for (firmware, gated) in [("0.6", true), ("0.10", true), ("1.0", true), ("0.5", false), ("0.5.9", false)] {
        let mut sim = Sim::new();
        sim.firmware = firmware.as_bytes().to_vec();
        let (d, sent, _) = connect(&FREEDSP_PRO_PROFILE, &mut sim);
        let reads_pre_gain = sent.iter().any(|r| r.packet.data()[1] == CMD_PRE_GAIN);
        assert_eq!(reads_pre_gain, gated, "firmware {firmware}");
        assert_eq!(d.pre_gain().is_some(), gated, "firmware {firmware}");
        // The pre-gain read comes after the bands, as in the official app.
        if gated {
            assert_eq!(sent[sent.len() - 2].packet.data(), &[0x80, 0x23, 0x00]);
        }
    }
}

#[test]
fn the_firmware_gate_reads_the_version_as_the_official_app_does() {
    let gate = |reply: &[u8]| {
        let mut d = MoondropDriver::new(&FREEDSP_PRO_PROFILE);
        let shown = d.handle_input(REPORT_ID, &report(reply, 0));
        (d.firmware_gate, shown)
    };
    assert_eq!(gate(&[0x80, 0x0C, 0x03, b'0', b'.', b'6']), (true, vec![Update::Firmware("0.6".into())]));
    // Not a dot-separated number: the official app keeps its default (no pre-gain).
    assert!(!gate(&[0x80, 0x0C, 0x04, b'V', b'0', b'.', b'6']).0);
    assert!(!gate(&[0x80, 0x0C, 0x00]).0);
    // The official app reads every non-zero byte to the end of the report, so bytes left in the buffer after
    // the version keep the gate shut. dacctl shows the version up to the first 00.
    let stale = gate(&[0x80, 0x0C, 0x03, b'0', b'.', b'6', 0x00, 0x00, 0x40, 0xF1]);
    assert_eq!(stale, (false, vec![Update::Firmware("0.6".into())]));
    // Padding spaces are trimmed, as in the official app.
    assert!(gate(&[0x80, 0x0C, 0x04, b'0', b'.', b'7', b' ']).0);
    // Models without a gate ignore the version for the pre-gain.
    let mut d = MoondropDriver::new(&FREEDSP_MINI_PROFILE);
    d.handle_input(REPORT_ID, &report(&[0x80, 0x0C, 0x03, b'0', b'.', b'1'], 0));
    assert!(d.pre_gain_read() && d.pre_gain_written());
}

#[test]
fn versions_compare_number_by_number() {
    assert!(version_at_least("0.6", "0.6") && version_at_least("0.10", "0.6") && version_at_least("1", "0.6"));
    assert!(!version_at_least("0.5", "0.6") && !version_at_least("0", "0.6"));
    assert!(version_at_least("0.6.0", "0.6") && version_at_least("0.6", "0.6.0"));
    assert!(is_numeric_version("0.6") && is_numeric_version("12"));
    for bad in ["", "0.", ".6", "0..6", "v0.6", "0.6a", "0,6"] {
        assert!(!is_numeric_version(bad), "{bad}");
    }
}

#[test]
fn band_replies_are_matched_by_band_and_read_from_their_own_bytes() {
    let mut d = MoondropDriver::new(&MOONRIVER_3_PROFILE);
    let reads = d.connect_reads();
    let mut reply = hex(EDITED_FRAMES[3]);
    reply[..4].copy_from_slice(&[0x80, 0x09, 0x02, 0x00]);
    // Bytes 5, 6, 34 and 35 are not read: make them stale.
    reply[5] = 0x36;
    reply[34] = 0x5A;
    reply[35] = 0x01;
    let reply = report(&reply, 0xA5);
    let matching: Vec<_> = reads.iter().filter(|r| r.is_reply(REPORT_ID, &reply)).collect();
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0].packet.data(), &[0x80, 0x09, 0x02, 0x00, 0x03]);
    assert!(d.handle_input(REPORT_ID, &reply).is_empty(), "not every band is known yet");
    assert_eq!(
        d.bands[3].unwrap().band(),
        EqBand { freq_hz: 8000.0, q: 205.0 / 256.0, gain_db: 3.0, filter: FilterType::HighShelf }
    );
    // Other reports and other report ids are not replies, and are ignored.
    assert!(!reads[0].is_reply(0x01, &report(&[0x80, 0x0F, 0x01, 0x07], 0)));
    assert!(d.handle_input(0x01, &report(&[0x80, 0x0F, 0x01, 0x03], 0)).is_empty());
    assert!(d.handle_input(REPORT_ID, &report(&[0x01, 0x0F, 0x01, 0x03], 0)).is_empty());
    assert_eq!(d.eq_index(), None);
}

#[test]
fn unsolicited_volume_reports_are_ignored() {
    let mut d = MoondropDriver::new(&FREEDSP_MINI_PROFILE);
    let mut reads = d.init_requests();
    reads.extend(d.take_requests());
    for volume in [report(&[0x80, 0x24, 0x01, 0x1E], 0), report(&[0x01, 0x24, 0x01, 0x1E], 0)] {
        assert!(d.handle_input(REPORT_ID, &volume).is_empty());
        assert!(reads.iter().all(|r| !r.is_reply(REPORT_ID, &volume)));
    }
    assert_eq!((d.eq_index(), d.eq()), (None, None));
}

#[test]
fn gains_are_read_as_signed_8_8() {
    let mut sim = Sim::new();
    sim.global_gain = (-640i16).to_le_bytes(); // -2.5 dB
    sim.pre_gain = (-1024i16).to_le_bytes(); // -4 dB
    let (d, _, updates) = connect(&MOONRIVER_3_PROFILE, &mut sim);
    assert_eq!(d.eq().unwrap().preamp_db, -2.5);
    assert_eq!(d.pre_gain(), Some(-1024));
    assert_eq!(updates.last(), Some(&Update::Eq), "the EQ is known once the global gain is in");
}

#[test]
fn disabled_and_unknown_filter_codes_read_as_peaking() {
    let raw = |filter| RawBand { freq_hz: 1000, q: 256, gain: 768, filter };
    assert_eq!(raw(0).band(), EqBand::peaking(1000.0, 1.0, 0.0), "disabled: flat");
    assert_eq!(raw(9).band(), EqBand::peaking(1000.0, 1.0, 3.0));
    assert_eq!(raw(4).band().filter, FilterType::LowPass);
    assert_eq!(raw(5).band().filter, FilterType::HighPass);
    assert_eq!(raw(1).band().filter, FilterType::LowShelf);
}

#[test]
fn apply_matches_the_official_sequence() {
    let mut sim = Sim::new();
    let (mut d, _, _) = connect(&MOONRIVER_3_PROFILE, &mut sim);
    let requests = d.set_eq(&edited_eq()).unwrap();
    let mut expected = vec![hex("01 0F 01 07")];
    expected.extend(frames(&EDITED_FRAMES));
    // Band commit, the automatic pre-gain (-4 dB: highest boost 3.86 dB), global gain -2.5 dB, flash save.
    expected.extend(frames(&["01 0A 04 00 00 FF FF", "01 23 02 00 FC", "01 03 02 80 FD", "01 01 00"]));
    // The official read-back: bands, pre-gain, global gain, EQ index.
    expected.extend(frames(&BAND_READS));
    expected.extend(frames(&["80 23 00", "80 03 00", "80 0F 00"]));
    assert_eq!(data(&requests), expected);
    let settle: Vec<_> = requests.iter().map(|r| r.settle_ms).collect();
    assert_eq!(settle[..13], [150, 25, 25, 25, 25, 25, 25, 25, 25, 50, 50, 50, 200]);
    assert!(requests[..13].iter().all(|r| r.reply.is_none() && r.packet.pads_to_report_size()));
    assert!(requests[13..].iter().all(|r| r.reply.is_some()));

    // The device keeps what was written; reading it back gives the rounded values.
    let (_, updates) = run(&mut d, &mut sim, requests);
    assert!(updates.contains(&Update::Eq));
    let eq = d.eq().unwrap();
    assert_eq!(eq.preamp_db, -2.5);
    assert_eq!(d.pre_gain(), Some(-1024));
    let first = eq.bands[0];
    assert_eq!(
        (first.freq_hz, first.q, first.gain_db, first.filter),
        (105.0, 179.0 / 256.0, 4.5, FilterType::LowShelf)
    );
    // Applying what was read back writes the same bands again.
    let again = d.set_eq(&eq).unwrap();
    assert_eq!(data(&again[1..9]), frames(&EDITED_FRAMES));
}

#[test]
fn the_flat_eq_writes_the_official_default_bands() {
    let (mut d, _, _) = connect(&DAWN_PRO_2_PROFILE, &mut Sim::new());
    let flat = DAWN_PRO_2_PROFILE.model.eq.unwrap().default_eq();
    let requests = d.set_eq(&flat).unwrap();
    assert_eq!(data(&requests[1..9]), frames(&FLAT_FRAMES));
    // No band boosts: pre-gain 0.
    assert_eq!(
        data(&requests[9..13]),
        frames(&["01 0A 04 00 00 FF FF", "01 23 02 00 00", "01 03 02 00 00", "01 01 00"])
    );
}

#[test]
fn the_dha15_writes_a_pre_gain_it_never_reads_and_no_eq_index() {
    let (mut d, _, _) = connect(&DHA15_PROFILE, &mut Sim::new());
    let requests = d.set_eq(&edited_eq()).unwrap();
    let mut expected = frames(&EDITED_FRAMES);
    expected.extend(frames(&["01 0A 04 00 00 FF FF", "01 23 02 00 FC", "01 03 02 80 FD", "01 01 00"]));
    expected.extend(frames(&BAND_READS));
    expected.push(hex("80 03 00"));
    assert_eq!(data(&requests), expected);
    assert_eq!(requests[0].settle_ms, 25);
}

#[test]
fn the_freedsp_pro_writes_the_pre_gain_only_from_firmware_0_6() {
    let mut sim = Sim::new();
    sim.firmware = b"0.5".to_vec();
    let (mut d, _, _) = connect(&FREEDSP_PRO_PROFILE, &mut sim);
    let requests = d.set_eq(&edited_eq()).unwrap();
    assert!(requests.iter().all(|r| r.packet.data()[1] != CMD_PRE_GAIN));
    assert_eq!(data(&requests[9..12]), frames(&["01 0A 04 00 00 FF FF", "01 03 02 80 FD", "01 01 00"]));

    let (mut d, _, _) = connect(&FREEDSP_PRO_PROFILE, &mut Sim::new());
    let requests = d.set_eq(&edited_eq()).unwrap();
    assert_eq!(requests[10].packet.data(), &hex("01 23 02 00 FC")[..]);
    assert_eq!(requests.iter().filter(|r| r.packet.data()[..2] == [0x80, 0x23]).count(), 1, "read back too");
}

#[test]
fn choosing_a_preset_sends_the_official_selection() {
    let mut sim = Sim::new();
    let (mut d, _, updates) = connect(&FREEDSP_MINI_PROFILE, &mut sim);
    assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 7 }));
    assert_eq!(d.eq().unwrap().preset, Some(7));
    let requests = d.set(SettingId::EqPreset, 2).unwrap();
    let mut expected = frames(&["01 0F 01 02", "01 23 02 00 00", "01 03 02 00 00", "01 01 00"]);
    expected.extend(frames(&BAND_READS));
    expected.extend(frames(&["80 23 00", "80 03 00", "80 0F 00"]));
    assert_eq!(data(&requests), expected);
    assert_eq!(requests.iter().take(4).map(|r| r.settle_ms).collect::<Vec<_>>(), [150, 50, 50, 200]);
    assert_eq!(d.value(SettingId::EqPreset), Some(2));
    let (_, updates) = run(&mut d, &mut sim, requests);
    assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 2 }));
    // The bands are shown whatever the preset, as the official app shows them; the preset number tells.
    assert_eq!(d.eq().unwrap().preset, Some(2));

    // Without the gate passed, the FREEDSP PRO sends no pre-gain.
    let mut sim = Sim::new();
    sim.firmware = b"0.5".to_vec();
    let (mut d, _, _) = connect(&FREEDSP_PRO_PROFILE, &mut sim);
    let requests = d.set(SettingId::EqPreset, 0).unwrap();
    assert_eq!(data(&requests[..3]), frames(&["01 0F 01 00", "01 03 02 00 00", "01 01 00"]));
}

#[test]
fn choosing_custom_applies_the_bands_read_from_the_device() {
    let mut sim = Sim::new();
    sim.eq_index = 1;
    sim.global_gain = (-640i16).to_le_bytes();
    let (mut d, _, _) = connect(&FREEDSP_MINI_PROFILE, &mut sim);
    assert_eq!(d.value(SettingId::EqPreset), Some(1));
    let requests = d.set(SettingId::EqPreset, 7).unwrap();
    let mut expected = vec![hex("01 0F 01 07")];
    expected.extend(frames(&FLAT_FRAMES));
    expected.extend(frames(&["01 0A 04 00 00 FF FF", "01 23 02 00 00", "01 03 02 80 FD", "01 01 00"]));
    assert_eq!(data(&requests[..13]), expected);
    assert_eq!(d.value(SettingId::EqPreset), Some(7));
}

#[test]
fn writes_wait_for_the_device_state() {
    let mut d = MoondropDriver::new(&FREEDSP_MINI_PROFILE);
    let flat = FREEDSP_MINI_PROFILE.model.eq.unwrap().default_eq();
    assert_eq!(d.set_eq(&flat), Err(Error::EqNotReady));
    assert_eq!(d.set(SettingId::EqPreset, 1), Err(Error::NotReady(SettingId::EqPreset)));
    assert_eq!(d.set(SettingId::EqPreset, 5), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 5 }));
    assert_eq!(d.set(SettingId::Volume, 5), Err(Error::Unsupported(SettingId::Volume)));
    let mut d = MoondropDriver::new(&MOONRIVER_3_PROFILE);
    assert_eq!(d.set(SettingId::EqPreset, 0), Err(Error::Unsupported(SettingId::EqPreset)));
    assert_eq!(d.value(SettingId::EqPreset), None);
}

#[test]
fn eq_writes_are_checked() {
    let (mut d, _, _) = connect(&MOONRIVER_3_PROFILE, &mut Sim::new());
    let flat = MOONRIVER_3_PROFILE.model.eq.unwrap().default_eq();
    let before = d.eq();
    let invalid = |d: &mut MoondropDriver, eq: &Eq| match d.set_eq(eq) {
        Err(Error::InvalidEq(reason)) => reason,
        other => panic!("{other:?}"),
    };
    let edit = |f: &dyn Fn(&mut Eq)| {
        let mut eq = flat.clone();
        f(&mut eq);
        eq
    };
    assert_eq!(invalid(&mut d, &edit(&|e| e.bands[0].gain_db = 12.1)), "band 1: gain must be -18 to 12 dB");
    assert_eq!(invalid(&mut d, &edit(&|e| e.bands[1].q = 0.05)), "band 2: Q must be 0.1 to 10");
    assert_eq!(invalid(&mut d, &edit(&|e| e.bands[2].freq_hz = 19.0)), "band 3: frequency must be 20 to 20000 Hz");
    assert_eq!(invalid(&mut d, &edit(&|e| e.preamp_db = 0.5)), "preamp must be -18 to 0 dB");
    assert_eq!(
        invalid(&mut d, &edit(&|e| e.bands[3].filter = FilterType::BandPass)),
        "band 4: this device has no band pass filter"
    );
    assert_eq!(
        invalid(
            &mut d,
            &edit(&|e| {
                e.bands.pop();
            })
        ),
        "expected 8 bands, got 7"
    );
    // In range, but b0 = 3.1 does not fit in Q2.30 (the official app would send it wrapped around).
    assert_eq!(
        invalid(&mut d, &edit(&|e| e.bands[7] = EqBand::peaking(20_000.0, 0.1, 12.0))),
        "band 8: filter is too strong for the device (lower the gain or raise the Q)"
    );
    // A shelf whose Q, the slope here, is too high for its gain has no coefficients (the official app would
    // send zeros).
    let shelf = EqBand { filter: FilterType::LowShelf, ..EqBand::peaking(100.0, 10.0, 12.0) };
    assert_eq!(
        invalid(&mut d, &edit(&|e| e.bands[0] = shelf)),
        "band 1: the Q is too high for a shelf with this much gain (lower the Q or the gain)"
    );
    // A rejected write leaves the known state alone.
    assert_eq!(d.eq(), before);
}

#[test]
fn the_automatic_pre_gain_matches_the_official_module() {
    let one = |filter, freq_hz, q, gain_db| auto_pre_gain(&[EqBand { freq_hz, q, gain_db, filter }]);
    // Highest boost + 0.001 dB, rounded up to 0.5 dB: a +6 dB peak (5.999998 dB on the grid) needs -6.5 dB.
    assert_eq!(one(FilterType::Peaking, 1000.0, 1.0, 6.0), -6.5);
    assert_eq!(one(FilterType::Peaking, 1000.0, 1.0, 12.0), -12.5);
    assert_eq!(one(FilterType::LowShelf, 100.0, 0.71, 6.0), -6.0);
    assert_eq!(one(FilterType::HighShelf, 10_000.0, 0.71, 6.0), -6.0);
    // Cuts only: none.
    assert_eq!(one(FilterType::Peaking, 1000.0, 1.0, -6.0), 0.0);
    assert_eq!(auto_pre_gain(&[]), 0.0);
    // A pass filter's gain shapes nothing, but a positive one still makes the module look: the slight peak of a
    // Q 0.71 low pass then needs -0.5 dB.
    assert_eq!(one(FilterType::LowPass, 1000.0, 0.71, 3.0), -0.5);
    assert_eq!(one(FilterType::LowPass, 1000.0, 0.71, 0.0), 0.0);
    let edited: Vec<_> =
        edited_eq().bands.iter().map(|b| quantize_band(b, MOONRIVER_3_PROFILE.model.eq.unwrap())).collect();
    assert_eq!(auto_pre_gain(&edited), -4.0);
}

#[test]
fn target_frequencies_span_20_hz_to_20_khz() {
    let f = target_frequencies(20.0, 20_000.0, 2000);
    assert_eq!(f.len(), 2000);
    assert!((f[0] - 20.0).abs() < 1e-9 && (f[1999] - 20_000.0).abs() < 1e-6);
    assert!((f[1] - 20.069_231_658_599_9).abs() < 1e-9);
    assert_eq!(target_frequencies(20.0, 20_000.0, 1), [20.0]);
    assert!(target_frequencies(20.0, 20.0, 10).is_empty());
}

#[test]
fn values_are_rounded_as_in_the_official_app() {
    // `Math.round`: halves up, also below zero.
    assert_eq!(
        (js_round(2.5), js_round(-2.5), js_round(-2.6), js_round(0.499_999_999_999_999_94)),
        (3.0, -2.0, -3.0, 0.0)
    );
    let gain = STANDARD_EQ.gain_db;
    for (value, raw) in [(-2.25, -563), (0.3, 77), (2.35, 614), (-18.0, -4608), (12.0, 3072), (-0.05, 0)] {
        assert_eq!(fixed_8_8(quantize(value, gain)), raw, "gain {value}");
    }
    let q = STANDARD_EQ.q;
    for (value, raw) in [(0.707, 182), (0.705, 182), (4.335, 1111), (10.0, 2560)] {
        assert_eq!(fixed_8_8(quantize(value, q)), raw, "Q {value}");
    }
    assert_eq!(fixed_8_8(quantize(-128.0, PRE_GAIN_LIMITS)), -32768);
}

#[path = "gaming_iems_tests.rs"]
mod gaming_iems;
