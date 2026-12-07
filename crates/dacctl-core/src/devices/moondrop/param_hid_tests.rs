//! Tests of the MOONDROP parameter HID protocol layer.
//!
//! No MM3A or Gaming Maestro headset has been seen yet. Expected write frames are the bytes the official web
//! app MOONDROP HUB 1.11.2 builds, worked out from its encoders (`mt`, `vt`, the classes' `writeSinglePEQ`)
//! re-implemented in JavaScript (docs/protocols/moondrop/param-hid.md); the expected pre-gains are the
//! documented examples of the official app's automatic pre-gain (docs/protocols/moondrop/hid.md). Replies use
//! the documented layout and are made up: the simulated device below answers with the values written to it,
//! its stale bytes are invented.

use std::collections::VecDeque;

use super::*;
use crate::devices::moondrop::gaming_maestro::GAMING_MAESTRO_PROFILE;
use crate::devices::moondrop::gm01_pro::GM01_PRO_PROFILE;
use crate::devices::moondrop::mm3a::MM3A_PROFILE;
use crate::eq::FilterType;
use crate::transport::Packet;

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

fn frames(list: &[&str]) -> Vec<Vec<u8>> {
    list.iter().map(|f| hex(f)).collect()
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

/// Band frames the official app writes for its default 10 bands (20, 43, 93, 200, 431, 928, 2000, 4309, 9283,
/// 20000 Hz, peaking, Q 0.707 → 0.71, 0 dB).
const FLAT_10: [&str; 10] = [
    "01 09 0B 00 00 00 00 14 00 B6 00 00 00 02",
    "01 09 0B 00 01 00 00 2B 00 B6 00 00 00 02",
    "01 09 0B 00 02 00 00 5D 00 B6 00 00 00 02",
    "01 09 0B 00 03 00 00 C8 00 B6 00 00 00 02",
    "01 09 0B 00 04 00 00 AF 01 B6 00 00 00 02",
    "01 09 0B 00 05 00 00 A0 03 B6 00 00 00 02",
    "01 09 0B 00 06 00 00 D0 07 B6 00 00 00 02",
    "01 09 0B 00 07 00 00 D5 10 B6 00 00 00 02",
    "01 09 0B 00 08 00 00 43 24 B6 00 00 00 02",
    "01 09 0B 00 09 00 00 20 4E B6 00 00 00 02",
];

/// The same for 8 bands (20, 54, 144, 386, 1036, 2779, 7455, 20000 Hz).
const FLAT_8: [&str; 8] = [
    "01 09 0B 00 00 00 00 14 00 B6 00 00 00 02",
    "01 09 0B 00 01 00 00 36 00 B6 00 00 00 02",
    "01 09 0B 00 02 00 00 90 00 B6 00 00 00 02",
    "01 09 0B 00 03 00 00 82 01 B6 00 00 00 02",
    "01 09 0B 00 04 00 00 0C 04 B6 00 00 00 02",
    "01 09 0B 00 05 00 00 DB 0A B6 00 00 00 02",
    "01 09 0B 00 06 00 00 1F 1D B6 00 00 00 02",
    "01 09 0B 00 07 00 00 20 4E B6 00 00 00 02",
];

fn band(filter: FilterType, freq_hz: f64, q: f64, gain_db: f64) -> EqBand {
    EqBand { freq_hz, q, gain_db, filter }
}

/// Every filter shape and the rounding of gain and Q, and the frames the official app writes for it.
fn edited_bands() -> Vec<EqBand> {
    vec![
        band(FilterType::LowShelf, 105.0, 0.7, 4.5),
        band(FilterType::Peaking, 250.0, 1.41, -3.2),
        band(FilterType::Peaking, 1000.0, 2.0, 2.5),
        band(FilterType::HighShelf, 8000.0, 0.8, 3.0),
        band(FilterType::LowPass, 18_000.0, 0.71, 0.0),
        band(FilterType::HighPass, 25.0, 0.5, 0.0),
        band(FilterType::Peaking, 3150.0, 4.33, -6.0),
        band(FilterType::Peaking, 12_000.0, 0.6, 1.1),
        // 2.35 dB → 2.4 dB (614/256), Q 0.707 → 0.71 (182/256).
        band(FilterType::Peaking, 5000.0, 0.707, 2.35),
        band(FilterType::Peaking, 20_000.0, 10.0, 12.0),
    ]
}

const EDITED_FRAMES: [&str; 10] = [
    "01 09 0B 00 00 00 00 69 00 B3 00 80 04 01",
    "01 09 0B 00 01 00 00 FA 00 69 01 CD FC 02",
    "01 09 0B 00 02 00 00 E8 03 00 02 80 02 02",
    "01 09 0B 00 03 00 00 40 1F CD 00 00 03 03",
    "01 09 0B 00 04 00 00 50 46 B6 00 00 00 04",
    "01 09 0B 00 05 00 00 19 00 80 00 00 00 05",
    "01 09 0B 00 06 00 00 4E 0C 54 04 00 FA 02",
    "01 09 0B 00 07 00 00 E0 2E 9A 00 1A 01 02",
    "01 09 0B 00 08 00 00 88 13 B6 00 66 02 02",
    "01 09 0B 00 09 00 00 20 4E 00 0A 00 0C 02",
];

/// A simulated device that answers in the documented reply layout. Its state is invented.
struct Sim {
    /// Firmware reply bytes from byte 3 on; byte 2 is their length, the rest of the report zeros.
    firmware: Vec<u8>,
    /// The receiver's link status, on headsets; `None` for the speakers, which do not answer `0x31`.
    linked: Option<bool>,
    /// Whether the receiver answers the link status read at all.
    answers_link: bool,
    eq_index: u8,
    /// Each band's values as band frames carry them: frequency, Q, gain (LE), filter type.
    bands: Vec<[u8; 7]>,
    pre_gain: [u8; 2],
    filler: u8,
    writes: Vec<Vec<u8>>,
    /// The headset leaves its receiver once this many writes have arrived.
    unlink_after_writes: Option<usize>,
}

impl Sim {
    fn new(bands: &[&str], eq_index: u8, linked: Option<bool>) -> Sim {
        Sim {
            firmware: b"1.2.3".to_vec(),
            linked,
            answers_link: true,
            eq_index,
            bands: bands.iter().map(|f| hex(f)[7..14].try_into().unwrap()).collect(),
            pre_gain: [0, 0],
            filler: 0xA5,
            writes: Vec::new(),
            unlink_after_writes: None,
        }
    }

    fn speaker() -> Sim {
        Sim::new(&FLAT_8, 0, None)
    }

    fn headset() -> Sim {
        Sim::new(&FLAT_10, 99, Some(true))
    }

    fn answer(&mut self, request: &[u8]) -> Option<Vec<u8>> {
        let (op, cmd) = (request[0], request[1]);
        if op == WRITE {
            self.writes.push(request.to_vec());
            match cmd {
                CMD_EQ_ACTIVE => self.eq_index = request[3],
                CMD_EQ_UPDATE => self.bands[usize::from(request[4])] = request[7..14].try_into().unwrap(),
                CMD_PRE_GAIN => self.pre_gain = [request[3], request[4]],
                _ => {}
            }
            if self.unlink_after_writes == Some(self.writes.len()) {
                self.linked = Some(false);
            }
            return None;
        }
        Some(match cmd {
            CMD_DONGLE_STATUS => {
                let linked = self.linked?;
                if !self.answers_link {
                    return None;
                }
                report(&[READ, cmd, 1, u8::from(linked)], self.filler)
            }
            CMD_FIRMWARE_VERSION => {
                let mut r = vec![READ, cmd, self.firmware.len() as u8];
                r.extend_from_slice(&self.firmware);
                report(&r, 0)
            }
            CMD_EQ_ACTIVE => report(&[READ, cmd, 1, self.eq_index], self.filler),
            CMD_EQ_UPDATE => {
                let mut r = vec![READ, cmd, BAND_PAYLOAD_LEN as u8, 0, request[4], 0, 0];
                r.extend_from_slice(&self.bands[usize::from(request[4])]);
                report(&r, self.filler)
            }
            CMD_PRE_GAIN => report(&[READ, cmd, 2, self.pre_gain[0], self.pre_gain[1]], self.filler),
            _ => return None,
        })
    }
}

/// Sends requests as a platform runner does, answering with the simulated device, and returns every request
/// sent and every update.
fn run(d: &mut ParamHidDriver, sim: &mut Sim, requests: Vec<Request>) -> (Vec<Request>, Vec<Update>) {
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

fn connect(profile: &'static Profile, sim: &mut Sim) -> (ParamHidDriver, Vec<Request>, Vec<Update>) {
    let mut d = ParamHidDriver::new(profile);
    let requests = d.init_requests();
    let (sent, updates) = run(&mut d, sim, requests);
    (d, sent, updates)
}

fn band_reads(count: u8) -> Vec<Vec<u8>> {
    (0..count).map(|i| vec![0x80, 0x09, 0x02, 0x00, i]).collect()
}

const PING: &str = "80 31 00";

fn settle(sent: &[Request]) -> Vec<u32> {
    sent.iter().map(|r| r.settle_ms).collect()
}

/// An EQ of flat bands but one peaking band at 1000 Hz, Q 1, +6 dB, whose automatic pre-gain is −6.5 dB
/// (`01 23 02 80 F9`, docs/protocols/moondrop/hid.md).
fn one_boost(bands: usize, at: usize) -> Eq {
    let defaults = if bands == 10 { DEFAULT_BANDS_10 } else { DEFAULT_BANDS_8 };
    let mut eq = Eq { preamp_db: 0.0, bands: defaults.to_vec(), preset: None };
    eq.bands[at] = EqBand::peaking(1000.0, 1.0, 6.0);
    eq
}

#[test]
fn the_mm3a_reads_like_the_official_app() {
    // Firmware (the gate), EQ index, the bands, the pre-gain. Every frame is padded to the output report.
    let (d, sent, updates) = connect(&MM3A_PROFILE, &mut Sim::speaker());
    let mut expected = frames(&["80 0C 00", "80 0F 00"]);
    expected.extend(band_reads(8));
    expected.push(hex("80 23 00"));
    assert_eq!(data(&sent), expected);
    let mut waits = vec![0, 0];
    waits.extend([50; 8]);
    waits.push(0);
    assert_eq!(settle(&sent), waits);
    for r in &sent {
        assert!(matches!(r.packet, Packet::HidOutputPadded { report_id: REPORT_ID, .. }));
        assert_eq!((r.timeout_ms, r.retries), (2000, 1));
    }
    assert_eq!(d.firmware(), Some("1.2.3"));
    assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 0 }));
    assert!(!updates.iter().any(|u| matches!(u, Update::Warning(_))));
    assert_eq!((d.eq_index(), d.pre_gain()), (Some(0), Some(0)));
    let eq = d.eq().unwrap();
    assert_eq!((eq.preamp_db, eq.preset), (0.0, Some(0)));
    let freqs: Vec<_> = eq.bands.iter().map(|b| b.freq_hz).collect();
    assert_eq!(freqs, [20.0, 54.0, 144.0, 386.0, 1036.0, 2779.0, 7455.0, 20_000.0]);
    assert!(eq.bands.iter().all(|b| b.q == 182.0 / 256.0 && b.gain_db == 0.0 && b.filter == FilterType::Peaking));
    assert_eq!(d.value(SettingId::EqPreset), Some(0));
}

#[test]
fn the_mm3a_leaves_the_eq_alone_below_firmware_1_2_3() {
    let versions: &[(&[u8], bool)] = &[
        (b"1.2.3", true),
        (b"1.2.4", true),
        (b"1.3", true),
        (b"1.10.0", true),
        (b"2", true),
        (b"1.2.3.0", true),
        (b"1.2.2", false),
        (b"1.2", false),
        (b"0.9.9", false),
        // Not dot-separated numbers: dacctl cannot compare it, and leaves the EQ alone.
        (b"V1.2.5", false),
        (b"", false),
        // The official app reads every non-zero byte to the end of the report: bytes left after the version.
        (b"1.2.5\0\x40\xF1", false),
    ];
    for &(firmware, allowed) in versions {
        let mut sim = Sim::speaker();
        sim.firmware = firmware.to_vec();
        let (mut d, sent, updates) = connect(&MM3A_PROFILE, &mut sim);
        let label = String::from_utf8_lossy(firmware);
        let warned = updates.iter().any(|u| matches!(u, Update::Warning(_)));
        assert_eq!(warned, !allowed, "{label}");
        if allowed {
            assert_eq!(sent.len(), 11, "{label}");
            continue;
        }
        // Only the firmware version went out; nothing is known or writable.
        assert_eq!(data(&sent), frames(&["80 0C 00"]), "{label}");
        assert_eq!((d.eq(), d.eq_index(), d.value(SettingId::EqPreset)), (None, None, None), "{label}");
        assert_eq!(d.set_eq(&one_boost(8, 4)), Err(Error::EqNotReady), "{label}");
        assert!(matches!(d.set(SettingId::EqPreset, 1), Err(Error::NotAllowed { .. })), "{label}");
        assert!(matches!(d.set(SettingId::EqPreset, 63), Err(Error::NotAllowed { .. })), "{label}");
        assert!(sim.writes.is_empty());
    }
    // The warnings say why.
    let warning = |firmware: &[u8]| {
        let mut d = ParamHidDriver::new(&MM3A_PROFILE);
        let mut reply = vec![READ, CMD_FIRMWARE_VERSION, firmware.len() as u8];
        reply.extend_from_slice(firmware);
        d.handle_input(REPORT_ID, &report(&reply, 0))
    };
    assert_eq!(
        warning(b"1.2.2"),
        vec![
            Update::Firmware("1.2.2".into()),
            Update::Warning(
                "The MM3A's firmware 1.2.2 is older than 1.2.3. The official app asks to update it with the MOONDROP \
                 app before it changes the EQ, so dacctl leaves the EQ alone."
                    .into()
            ),
        ]
    );
    assert!(matches!(&warning(b"V1.3")[1], Update::Warning(m) if m.contains("could not be read as numbers")));
}

#[test]
fn the_mm3a_waits_for_its_firmware_version() {
    // No reply to the firmware version: nothing else goes out.
    let mut d = ParamHidDriver::new(&MM3A_PROFILE);
    assert_eq!(data(&d.init_requests()), frames(&["80 0C 00"]));
    assert!(d.take_requests().is_empty());
    assert!(d.take_requests().is_empty());
    assert_eq!(d.eq(), None);
}

#[test]
fn the_gm01_pro_reads_the_link_status_before_every_call() {
    let (d, sent, updates) = connect(&GM01_PRO_PROFILE, &mut Sim::headset());
    let mut expected = frames(&[PING, "80 0C 00", PING]);
    expected.extend(band_reads(10));
    expected.extend(frames(&[PING, "80 23 00", PING, "80 0F 00"]));
    assert_eq!(data(&sent), expected);
    // The official app waits 50 ms after each link status read and each band read.
    let mut waits = vec![50, 0, 50];
    waits.extend([50; 10]);
    waits.extend([50, 0, 50, 0]);
    assert_eq!(settle(&sent), waits);
    assert!(sent.iter().all(|r| matches!(r.packet, Packet::HidOutputPadded { report_id: REPORT_ID, .. })));
    assert!(!updates.iter().any(|u| matches!(u, Update::Warning(_))));
    assert_eq!(d.firmware(), Some("1.2.3"));
    assert_eq!((d.eq_index(), d.pre_gain()), (Some(99), Some(0)));
    let eq = d.eq().unwrap();
    assert_eq!(eq.preset, None, "always the PEQ, no presets");
    let freqs: Vec<_> = eq.bands.iter().map(|b| b.freq_hz).collect();
    assert_eq!(freqs, [20.0, 43.0, 93.0, 200.0, 431.0, 928.0, 2000.0, 4309.0, 9283.0, 20_000.0]);
    assert_eq!(d.value(SettingId::EqPreset), None);
}

#[test]
fn the_gaming_maestro_is_the_same_headset_class() {
    let (d, sent, _) = connect(&GAMING_MAESTRO_PROFILE, &mut Sim::headset());
    assert_eq!(sent.len(), 17);
    assert_eq!(d.eq().unwrap().bands.len(), 10);
}

#[test]
fn an_unlinked_headset_gets_nothing_but_the_link_status_read() {
    for profile in [&GM01_PRO_PROFILE, &GAMING_MAESTRO_PROFILE] {
        let mut sim = Sim::headset();
        sim.linked = Some(false);
        let (mut d, sent, updates) = connect(profile, &mut sim);
        assert_eq!(data(&sent), frames(&[PING]));
        assert_eq!(
            updates,
            vec![Update::Warning(format!(
                "The {} headset is not connected to its receiver. Turn it on, wait until it connects, then re-read \
                 the settings.",
                profile.model.name
            ))]
        );
        assert_eq!((d.eq(), d.firmware()), (None, None));
        assert_eq!(d.set_eq(&one_boost(10, 5)), Err(Error::EqNotReady));
        assert!(sim.writes.is_empty());

        // No reply to the link status read: nothing else either.
        let mut sim = Sim::headset();
        sim.answers_link = false;
        let (d, sent, _) = connect(profile, &mut sim);
        assert_eq!(data(&sent), frames(&[PING]));
        assert_eq!(d.eq(), None);
    }
}

#[test]
fn the_mm3a_applies_with_the_official_sequence() {
    let mut sim = Sim::speaker();
    let (mut d, _, _) = connect(&MM3A_PROFILE, &mut sim);
    let requests = d.set_eq(&one_boost(8, 4)).unwrap();
    // Everything at once: no gates after connecting.
    assert_eq!(requests.len(), 22);
    let (sent, _) = run(&mut d, &mut sim, requests);
    let mut expected = frames(&["01 0F 01 3F", "01 23 02 00 80"]);
    let mut bands = frames(&FLAT_8);
    bands[4] = hex("01 09 0B 00 04 00 00 E8 03 00 01 00 06 02");
    expected.extend(bands);
    expected.extend(frames(&["01 23 02 80 F9", "01 01 00"]));
    expected.extend(band_reads(8));
    expected.extend(frames(&["80 23 00", "80 0F 00"]));
    assert_eq!(data(&sent), expected);
    // EQ index 150 ms; pre-gain 50; bands 25 each; pre-gain 50; flash save 200; reads.
    let mut waits = vec![150, 50];
    waits.extend([25; 8]);
    waits.extend([50, 200]);
    waits.extend([50; 8]);
    waits.extend([0, 0]);
    assert_eq!(settle(&sent), waits);
    assert!(sent.iter().all(|r| matches!(r.packet, Packet::HidOutputPadded { report_id: REPORT_ID, .. })));
    // Read back as written.
    assert_eq!((d.eq_index(), d.pre_gain()), (Some(63), Some(-6 * 256 - 128)));
    let eq = d.eq().unwrap();
    assert_eq!(eq.preset, Some(63));
    assert_eq!(eq.bands[4], EqBand::peaking(1000.0, 1.0, 6.0));
    assert_eq!(sim.eq_index, 63);
}

#[test]
fn the_gm01_pro_applies_with_a_link_status_read_before_every_call() {
    let mut sim = Sim::headset();
    let (mut d, _, _) = connect(&GM01_PRO_PROFILE, &mut sim);
    let requests = d.set_eq(&one_boost(10, 5)).unwrap();
    // Only the first link status read now; each call follows its reply.
    assert_eq!(data(&requests), frames(&[PING]));
    let (sent, updates) = run(&mut d, &mut sim, requests);
    assert!(!updates.iter().any(|u| matches!(u, Update::Warning(_))));
    let mut expected = frames(&[PING, "01 0F 01 63", PING]);
    let mut bands = frames(&FLAT_10);
    bands[5] = hex("01 09 0B 00 05 00 00 E8 03 00 01 00 06 02");
    expected.extend(bands);
    expected.extend(frames(&[PING, "01 23 02 80 F9", PING, "01 01 00", "01 04 00", PING]));
    expected.extend(band_reads(10));
    expected.extend(frames(&[PING, "80 23 00", PING, "80 0F 00"]));
    assert_eq!(data(&sent), expected);
    // EQ index 150 ms; bands 25 each and 50 more after the last; pre-gain 50; each flash save 200.
    let mut waits = vec![50, 150, 50];
    waits.extend([25; 9]);
    waits.push(75);
    waits.extend([50, 50, 50, 200, 200, 50]);
    waits.extend([50; 10]);
    waits.extend([50, 0, 50, 0]);
    assert_eq!(settle(&sent), waits);
    assert_eq!((d.eq_index(), d.pre_gain()), (Some(99), Some(-6 * 256 - 128)));
    assert_eq!(d.eq().unwrap().bands[5], EqBand::peaking(1000.0, 1.0, 6.0));
}

#[test]
fn a_headset_that_leaves_mid_apply_gets_nothing_more() {
    let mut sim = Sim::headset();
    let (mut d, _, _) = connect(&GM01_PRO_PROFILE, &mut sim);
    // The headset leaves its receiver right after the EQ index write.
    sim.unlink_after_writes = Some(1);
    let requests = d.set_eq(&one_boost(10, 5)).unwrap();
    let (sent, updates) = run(&mut d, &mut sim, requests);
    assert_eq!(data(&sent), frames(&[PING, "01 0F 01 63", PING]));
    assert!(matches!(&updates[0], Update::Warning(m) if m.contains("not connected to its receiver")));
    // What the device holds is unknown again until it is read.
    assert!(updates.contains(&Update::Eq));
    assert_eq!(d.eq(), None);
    assert_eq!(d.set_eq(&one_boost(10, 5)), Err(Error::EqNotReady));
}

#[test]
fn band_frames_carry_only_the_values_rounded_as_the_official_app_does() {
    let mut sim = Sim::headset();
    let (mut d, _, _) = connect(&GM01_PRO_PROFILE, &mut sim);
    let eq = Eq { preamp_db: 0.0, bands: edited_bands(), preset: None };
    let requests = d.set_eq(&eq).unwrap();
    let (sent, _) = run(&mut d, &mut sim, requests);
    let written: Vec<_> = data(&sent).into_iter().filter(|f| f[..2] == [WRITE, CMD_EQ_UPDATE]).collect();
    assert_eq!(written, frames(&EDITED_FRAMES));
    // Read back at the device's resolution: Q and gain in 1/256, the shelves and pass filters as written.
    let read = d.eq().unwrap();
    assert_eq!(read.bands[0], band(FilterType::LowShelf, 105.0, 179.0 / 256.0, 4.5));
    assert_eq!(read.bands[4].filter, FilterType::LowPass);
    assert_eq!(read.bands[5].filter, FilterType::HighPass);
    assert_eq!(read.bands[8], band(FilterType::Peaking, 5000.0, 182.0 / 256.0, 614.0 / 256.0));
}

#[test]
fn band_replies_are_read_at_bytes_7_to_13() {
    let mut d = ParamHidDriver::new(&GM01_PRO_PROFILE);
    // Stale bytes after byte 13 and in bytes 5–6 are not read. Filter 0 (disabled) reads as a flat peaking band.
    let reply = report(&hex("80 09 0B 00 03 77 77 E8 03 00 01 00 06 03"), 0xEE);
    d.handle_input(REPORT_ID, &reply);
    assert_eq!(d.bands[3].unwrap().band(), band(FilterType::HighShelf, 1000.0, 1.0, 6.0));
    let disabled = report(&hex("80 09 0B 00 04 00 00 E8 03 00 01 00 06 00"), 0);
    d.handle_input(REPORT_ID, &disabled);
    assert_eq!(d.bands[4].unwrap().band(), EqBand::peaking(1000.0, 1.0, 0.0));
    // Too short, another report id, a band out of range, an OTA frame (byte 1 `4F`): ignored.
    assert!(d.handle_input(REPORT_ID, &hex("80 09 0B 00 05 00 00 E8 03")).is_empty());
    assert!(d.handle_input(0x01, &reply).is_empty());
    assert!(d.handle_input(REPORT_ID, &report(&hex("80 09 0B 00 0A"), 0)).is_empty());
    assert!(d.handle_input(REPORT_ID, &report(&hex("01 4F 03 06 50 03"), 0)).is_empty());
    assert_eq!(d.bands.iter().filter(|b| b.is_some()).count(), 2);
}

#[test]
fn the_headset_shows_its_firmware_up_to_the_reply_length() {
    // The official app reads the headset class's version up to the length in byte 2.
    let mut d = ParamHidDriver::new(&GM01_PRO_PROFILE);
    let reply = report(&hex("80 0C 05 31 2E 30 2E 33 41 42"), 0);
    assert_eq!(d.handle_input(REPORT_ID, &reply), vec![Update::Firmware("1.0.3".into())]);
    // No length: up to the first 00.
    let reply = report(&hex("80 0C 00 31 2E 31"), 0);
    assert_eq!(d.handle_input(REPORT_ID, &reply), vec![Update::Firmware("1.1".into())]);
}

#[test]
fn the_mm3a_chooses_presets_with_the_official_selection() {
    let mut sim = Sim::speaker();
    let (mut d, _, _) = connect(&MM3A_PROFILE, &mut sim);
    // A preset: its EQ index, a flash save, the read-back. With the PEQ overlay no pre-gain is written.
    let requests = d.set(SettingId::EqPreset, 2).unwrap();
    let (sent, updates) = run(&mut d, &mut sim, requests);
    let mut expected = frames(&["01 0F 01 02", "01 01 00"]);
    expected.extend(band_reads(8));
    expected.extend(frames(&["80 23 00", "80 0F 00"]));
    assert_eq!(data(&sent), expected);
    let mut waits = vec![150, 200];
    waits.extend([50; 8]);
    waits.extend([0, 0]);
    assert_eq!(settle(&sent), waits);
    assert!(updates.contains(&Update::Setting { id: SettingId::EqPreset, value: 2 }));
    assert_eq!((d.value(SettingId::EqPreset), d.eq().unwrap().preset), (Some(2), Some(2)));
    // The PEQ slot ("Custom"): the official editor's custom mode selection, the same frames with index 63.
    let requests = d.set(SettingId::EqPreset, 63).unwrap();
    let (sent, _) = run(&mut d, &mut sim, requests);
    assert_eq!(data(&sent)[..2], frames(&["01 0F 01 3F", "01 01 00"])[..]);
    assert_eq!(sent.len(), 12);
    assert_eq!(sim.eq_index, 63);
    assert_eq!(d.eq().unwrap().preset, Some(63));
    // Nothing else is a choice; the headsets have none.
    assert_eq!(d.set(SettingId::EqPreset, 4), Err(Error::OutOfRange { id: SettingId::EqPreset, value: 4 }));
    let mut gm = ParamHidDriver::new(&GM01_PRO_PROFILE);
    assert_eq!(gm.set(SettingId::EqPreset, 1), Err(Error::Unsupported(SettingId::EqPreset)));
}

#[test]
fn presets_and_apply_need_the_device_state_first() {
    let mut d = ParamHidDriver::new(&MM3A_PROFILE);
    assert!(matches!(d.set(SettingId::EqPreset, 1), Err(Error::NotAllowed { .. })));
    assert_eq!(d.set_eq(&one_boost(8, 4)), Err(Error::EqNotReady));
    // Firmware read and allowed, EQ index not yet.
    d.handle_input(REPORT_ID, &report(&hex("80 0C 05 31 2E 32 2E 33"), 0));
    assert_eq!(d.set(SettingId::EqPreset, 1), Err(Error::NotReady(SettingId::EqPreset)));
    assert_eq!(d.set_eq(&one_boost(8, 4)), Err(Error::EqNotReady));
    let mut gm = ParamHidDriver::new(&GM01_PRO_PROFILE);
    assert_eq!(gm.set_eq(&one_boost(10, 4)), Err(Error::EqNotReady));
}

#[test]
fn apply_checks_every_value_before_sending_anything() {
    for (profile, count) in [(&MM3A_PROFILE, 8), (&GM01_PRO_PROFILE, 10)] {
        let mut sim = if count == 8 { Sim::speaker() } else { Sim::headset() };
        let (mut d, _, _) = connect(profile, &mut sim);
        let good = one_boost(count, 1);
        let bad = |change: &dyn Fn(&mut Eq)| {
            let mut eq = good.clone();
            change(&mut eq);
            eq
        };
        let rejected = [
            bad(&|e| e.bands[0].freq_hz = 19.0),
            bad(&|e| e.bands[0].freq_hz = 20_001.0),
            bad(&|e| e.bands[0].gain_db = 12.1),
            bad(&|e| e.bands[0].gain_db = -18.1),
            bad(&|e| e.bands[0].q = 0.09),
            bad(&|e| e.bands[0].q = 10.01),
            bad(&|e| e.bands[0].q = f64::NAN),
            // No global gain on these devices.
            bad(&|e| e.preamp_db = -1.0),
            bad(&|e| e.bands[0].filter = FilterType::BandPass),
            bad(&|e| e.bands.pop().map(|_| ()).unwrap()),
            // Low passes with Q 10 peak at about +20 dB each: more boost than a −128 dB pre-gain can make room
            // for. The official app would clamp the pre-gain; dacctl refuses.
            bad(&|e| {
                // Band 1 keeps its +6 dB: with no positive gain the official pre-gain is 0.
                for (_, b) in e.bands.iter_mut().enumerate().filter(|(i, _)| *i != 1) {
                    *b = band(FilterType::LowPass, 1000.0, 10.0, 0.0);
                }
            }),
        ];
        for eq in &rejected {
            assert!(matches!(d.set_eq(eq), Err(Error::InvalidEq(_))), "{eq:?}");
        }
        assert!(sim.writes.is_empty());
        // The state is untouched by the rejected EQs.
        assert_eq!(d.eq(), connect(profile, &mut if count == 8 { Sim::speaker() } else { Sim::headset() }).0.eq());
        assert!(d.set_eq(&good).is_ok());
    }
}

#[test]
fn only_documented_commands_ever_go_out() {
    // Everything dacctl sends to these devices, across connect, apply and preset choices: reads of 0x0C, 0x0F,
    // 0x09, 0x23, 0x31 and writes of 0x0F, 0x09, 0x23, 0x01, 0x04 (headsets only). Never the flash clear (0x05),
    // the update mode (0xFF), OTA frames (byte 1 0x4F), the band commit (0x0A), the global gain (0x03), the
    // SKU read (0x2C) or the receiver's firmware (0x0D).
    let mut all = Vec::new();
    for profile in [&MM3A_PROFILE, &GM01_PRO_PROFILE, &GAMING_MAESTRO_PROFILE] {
        let mut sim = if profile.reachability_check { Sim::headset() } else { Sim::speaker() };
        let (mut d, sent, _) = connect(profile, &mut sim);
        all.extend(data(&sent).into_iter().map(|f| (profile.model.id, f)));
        let eq = Eq { preamp_db: 0.0, bands: edited_bands()[..d.bands.len()].to_vec(), preset: None };
        let requests = d.set_eq(&eq).unwrap();
        let (sent, _) = run(&mut d, &mut sim, requests);
        all.extend(data(&sent).into_iter().map(|f| (profile.model.id, f)));
        if d.has_presets() {
            for preset in [0, 1, 2, 3, 63] {
                let requests = d.set(SettingId::EqPreset, preset).unwrap();
                let (sent, _) = run(&mut d, &mut sim, requests);
                all.extend(data(&sent).into_iter().map(|f| (profile.model.id, f)));
            }
        }
    }
    for (id, f) in &all {
        let allowed = match (f[0], f[1]) {
            (READ, CMD_FIRMWARE_VERSION | CMD_EQ_ACTIVE | CMD_EQ_UPDATE | CMD_PRE_GAIN) => f[2] == f.len() as u8 - 3,
            (READ, CMD_DONGLE_STATUS) => *id != "moondrop.mm3a" && f.len() == 3,
            (WRITE, CMD_EQ_ACTIVE | CMD_EQ_UPDATE | CMD_PRE_GAIN | CMD_EQ_SAVE_FLASH) => f[2] == f.len() as u8 - 3,
            (WRITE, CMD_OFFSET_SAVE_FLASH) => *id != "moondrop.mm3a" && f.len() == 3,
            _ => false,
        };
        assert!(allowed, "{id}: {f:02X?}");
    }
}
