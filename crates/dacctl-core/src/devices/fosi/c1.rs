//! Fosi Audio C1 ("StepSense" gaming DAC and headphone amp).
//!
//! Spec: `docs/protocols/fosi/c1.md`. The protocol is in [`super::hid`]; the C1's command table gives some
//! numbers other meanings than the DS3's (`0x9A` and `0x9B` are its microphone volume), so its commands
//! are listed here. Only the official page's simple one-byte settings are offered: output volume, gain
//! and the microphone switches. Its game engine (StepSense, blast suppression, game EQ and saved game
//! configs), voice changer and the EQ it reads but never edits are left out.

use crate::driver::Driver;
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::HidId;

use super::hid::{BandCount, ByteSetting, FosiDriver, Gate, Profile, Step};

/// The C1's second USB vendor id (official app: `C1_UAC1`, `C1_UAC2`). The first is [`super::VENDOR_ID`].
pub const VENDOR_ID_ALT: u16 = 0x152B;
/// The C1's two USB product ids, under either vendor id (official app: `UAC1` and `UAC2`).
pub const PRODUCT_IDS: [u16; 2] = [0x26C1, 0x27C1];

/// Command bytes of the official app's C1 table (`mt`) that dacctl sends.
pub mod cmd {
    pub const SET_OUTPUT_VOLUME: u8 = 0x93;
    pub const GET_OUTPUT_VOLUME: u8 = 0x94;
    pub const SET_MIC_VOLUME: u8 = 0x9A;
    pub const GET_MIC_VOLUME: u8 = 0x9B;
    pub const SET_GAIN_MODE: u8 = 0xA0;
    pub const GET_GAIN_MODE: u8 = 0xA1;
    pub const GET_FIRMWARE_VERSION: u8 = 0xA6;
    pub const SET_MUTE_SWITCH: u8 = 0xB1;
    pub const GET_MUTE_SWITCH: u8 = 0xB2;
    pub const SET_LISTEN_SWITCH: u8 = 0xB3;
    pub const GET_LISTEN_SWITCH: u8 = 0xB4;
    pub const SET_NS_MODULE_ENABLE: u8 = 0xC1;
    pub const GET_NS_MODULE_ENABLE: u8 = 0xC2;
}

/// How often and how far apart the official page reads the microphone volume back until it is the one
/// written: every 50 ms for 500 ms.
const MIC_VOLUME_TRIES: u8 = 10;
const MIC_VOLUME_GAP_MS: u32 = 50;

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

/// The official page's "Low Gain" and "High Gain" buttons.
const GAIN: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

const SETTINGS: &[SettingSpec] = &[
    // The official page's playback slider: 0 to 67 (shown as a percentage).
    spec(SettingId::Volume, "Volume", SettingKind::Range { min: 0, max: 67, step: 1 }),
    spec(SettingId::Gain, "Gain", SettingKind::Choice(GAIN)),
    // The official page's "Mute" button, inverted: `1` is the microphone on (`docs/protocols/fosi/c1.md`).
    spec(SettingId::MicInput, "Mic", SettingKind::Toggle),
    // The official page's microphone slider: 0 to 25 (shown as a percentage).
    spec(SettingId::MicVolume, "Mic Volume", SettingKind::Range { min: 0, max: 25, step: 1 }),
    spec(SettingId::MicMonitor, "Mic Monitor", SettingKind::Toggle),
    spec(SettingId::MicNoiseReduction, "Mic Noise Reduction", SettingKind::Toggle),
];

/// A setting the official page writes and then reads back with its read command, never reading the
/// write's reply. `parsed` tells whether the official parser takes a reply to the write as the value.
const fn read_back(id: SettingId, get: u8, set: u8, parsed: bool, after_set: &'static [Step]) -> ByteSetting {
    ByteSetting { id, get, set, index: None, set_reply_has_value: parsed, after_set, gate: Gate::Always }
}

pub(super) static C1_PROFILE: Profile = Profile {
    // The reads of the official page's connect sequence (`C1View`) for the settings above, in its order.
    // The page also reads the EQ, the game engine and the voice changer, which dacctl leaves out, and
    // writes the game engine's switches back when its game mode is on; dacctl does neither.
    init: &[
        Step::Read(cmd::GET_FIRMWARE_VERSION),
        Step::Read(cmd::GET_OUTPUT_VOLUME),
        Step::Read(cmd::GET_GAIN_MODE),
        Step::Read(cmd::GET_MIC_VOLUME),
        Step::Read(cmd::GET_NS_MODULE_ENABLE),
        Step::Read(cmd::GET_MUTE_SWITCH),
        Step::Read(cmd::GET_LISTEN_SWITCH),
    ],
    settings: &[
        read_back(SettingId::Volume, cmd::GET_OUTPUT_VOLUME, cmd::SET_OUTPUT_VOLUME, true, &[Step::ReadBack]),
        read_back(SettingId::Gain, cmd::GET_GAIN_MODE, cmd::SET_GAIN_MODE, true, &[Step::ReadBack]),
        // The official page reads nothing after this write; dacctl reads the switch back.
        read_back(SettingId::MicInput, cmd::GET_MUTE_SWITCH, cmd::SET_MUTE_SWITCH, false, &[Step::ReadBack]),
        read_back(
            SettingId::MicVolume,
            cmd::GET_MIC_VOLUME,
            cmd::SET_MIC_VOLUME,
            true,
            &[Step::ReadBackUntil { tries: MIC_VOLUME_TRIES, gap_ms: MIC_VOLUME_GAP_MS }],
        ),
        // The official page also reads the microphone switch again after the monitor is turned off.
        read_back(
            SettingId::MicMonitor,
            cmd::GET_LISTEN_SWITCH,
            cmd::SET_LISTEN_SWITCH,
            false,
            &[Step::ReadBack, Step::Read(cmd::GET_MUTE_SWITCH)],
        ),
        read_back(
            SettingId::MicNoiseReduction,
            cmd::GET_NS_MODULE_ENABLE,
            cmd::SET_NS_MODULE_ENABLE,
            true,
            &[Step::ReadBack],
        ),
    ],
    // No EQ: the official page reads the C1's EQ modes but never changes them.
    eq_switch_after: &[],
    excludes_eq: None,
    eq_modes: (0, 0),
    custom_modes: &[],
    bands: BandCount { base: 0, extended: None },
    default_freqs: &[],
    // The official page shows no volume warning for the C1.
    volume_warning_above: None,
};

fn open() -> Box<dyn Driver> {
    Box::new(FosiDriver::new(&C1, &C1_PROFILE))
}

/// Fosi Audio C1 (`docs/protocols/fosi/c1.md`), by its four USB ids. No other model uses them.
pub static C1: DeviceModel = DeviceModel {
    id: "fosi.c1",
    vendor: "Fosi Audio",
    name: "C1",
    verified: false,
    hid_ids: &[
        HidId { vendor_id: super::VENDOR_ID, product_id: PRODUCT_IDS[0] },
        HidId { vendor_id: super::VENDOR_ID, product_id: PRODUCT_IDS[1] },
        HidId { vendor_id: VENDOR_ID_ALT, product_id: PRODUCT_IDS[0] },
        HidId { vendor_id: VENDOR_ID_ALT, product_id: PRODUCT_IDS[1] },
    ],
    product_names: &["Fosi Audio C1", "Fosi StepSense C1", "Fosi C1", "C1"],
    name_filters: &[],
    settings: SETTINGS,
    eq: None,
    open,
};

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::driver::{Error, Update};
    use crate::transport::{Packet, Request};

    // Expected frames are those the official Fosi Audio Control Center web app (https://cc.fosiaudio.com/,
    // bundle index-BFhAKBy3.js with the C1 page chunk C1View-DnVJIBUc.js, index.html Last-Modified
    // 2026-12-04, downloaded 2026-12-07) builds for the C1; replies follow its parser. None of this has
    // been checked on a real C1.

    const REPORT_ID: u8 = super::super::hid::REPORT_ID;
    const FRAME_LEN: usize = super::super::hid::FRAME_LEN;

    /// A simulated C1 that answers as the official parser expects. Its state is invented.
    struct Sim {
        volume: u8,
        gain: u8,
        mic_volume: u8,
        /// The official app's `muteSwitch`: `1` is the microphone on.
        mute_switch: u8,
        listen: u8,
        ns: u8,
        /// Microphone volume reads that still report the old value after a write (a slow device).
        stale_mic_reads: u8,
        old_mic_volume: u8,
        /// Answers writes in the feature report too (the official page never reads those replies).
        answers_writes: bool,
        /// The feature report the device holds.
        feature: Vec<u8>,
    }

    impl Sim {
        fn new() -> Sim {
            Sim {
                volume: 40,
                gain: 1,
                mic_volume: 20,
                mute_switch: 1,
                listen: 0,
                ns: 1,
                stale_mic_reads: 0,
                old_mic_volume: 0,
                answers_writes: true,
                feature: Vec::new(),
            }
        }

        fn take(&mut self, frame: &[u8]) {
            assert_eq!((frame.len(), frame[0]), (FRAME_LEN, 0x77));
            let (c, p) = (frame[1], frame[2]);
            let body = match c {
                cmd::GET_FIRMWARE_VERSION => vec![0x01, 0x03, 0x02],
                cmd::GET_OUTPUT_VOLUME => vec![self.volume],
                cmd::SET_OUTPUT_VOLUME => {
                    self.volume = p;
                    vec![p]
                }
                cmd::GET_GAIN_MODE => vec![self.gain],
                cmd::SET_GAIN_MODE => {
                    self.gain = p;
                    vec![p]
                }
                cmd::GET_MIC_VOLUME if self.stale_mic_reads > 0 => {
                    self.stale_mic_reads -= 1;
                    vec![self.old_mic_volume]
                }
                cmd::GET_MIC_VOLUME => vec![self.mic_volume],
                cmd::SET_MIC_VOLUME => {
                    self.old_mic_volume = self.mic_volume;
                    self.mic_volume = p;
                    vec![p]
                }
                cmd::GET_MUTE_SWITCH => vec![self.mute_switch],
                cmd::SET_MUTE_SWITCH => {
                    self.mute_switch = p;
                    vec![0]
                }
                cmd::GET_LISTEN_SWITCH => vec![self.listen],
                cmd::SET_LISTEN_SWITCH => {
                    self.listen = p;
                    vec![0]
                }
                cmd::GET_NS_MODULE_ENABLE => vec![self.ns],
                cmd::SET_NS_MODULE_ENABLE => {
                    self.ns = p;
                    vec![p]
                }
                other => panic!("command 0x{other:02X} is not one dacctl may send to a C1"),
            };
            let is_write = matches!(
                c,
                cmd::SET_OUTPUT_VOLUME
                    | cmd::SET_GAIN_MODE
                    | cmd::SET_MIC_VOLUME
                    | cmd::SET_MUTE_SWITCH
                    | cmd::SET_LISTEN_SWITCH
                    | cmd::SET_NS_MODULE_ENABLE
            );
            if !is_write || self.answers_writes {
                // As WebHID returns the feature report: report id, then the 63-byte frame.
                let mut v = vec![REPORT_ID, 0x77, c];
                v.extend(body);
                v.resize(FRAME_LEN + 1, 0);
                self.feature = v;
            }
        }
    }

    /// The frames sent and the updates of a run, or the frame that got no reply.
    type Run = Result<(Vec<Vec<u8>>, Vec<Update>), Vec<u8>>;

    /// Runs `requests` as the web runner does: sends each, and for a feature reply reads the feature report
    /// until it is the reply, resending as often as the request allows.
    fn run(d: &mut FosiDriver, sim: &mut Sim, requests: Vec<Request>) -> Run {
        let (mut sent, mut updates) = (Vec::new(), Vec::new());
        let mut queue: VecDeque<Request> = requests.into();
        while let Some(request) = queue.pop_front() {
            let data = request.packet.data().to_vec();
            assert!(matches!(request.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
            let mut answered = request.reply.is_none();
            for _ in 0..=request.retries {
                sim.take(&data);
                sent.push(data.clone());
                if answered {
                    break;
                }
                let reply = request.feature_data(REPORT_ID, &sim.feature).to_vec();
                updates.extend(d.handle_input(REPORT_ID, &reply));
                answered = request.is_reply(REPORT_ID, &reply);
                if answered {
                    break;
                }
            }
            if !answered {
                return Err(data);
            }
            for next in d.take_requests().into_iter().rev() {
                queue.push_front(next);
            }
        }
        Ok((sent, updates))
    }

    fn heads(frames: &[Vec<u8>]) -> Vec<String> {
        frames
            .iter()
            .map(|fr| {
                assert!(fr[3..].iter().all(|&b| b == 0), "{fr:02X?}");
                fr[..3].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
            })
            .collect()
    }

    fn connected(sim: &mut Sim) -> FosiDriver {
        let mut d = FosiDriver::new(&C1, &C1_PROFILE);
        let first = d.init_requests();
        run(&mut d, sim, first).unwrap();
        d
    }

    #[test]
    fn connect_reads_like_the_official_page() {
        let mut sim = Sim::new();
        let mut d = FosiDriver::new(&C1, &C1_PROFILE);
        let first = d.init_requests();
        let (sent, _) = run(&mut d, &mut sim, first).unwrap();
        assert_eq!(heads(&sent), ["77 A6 00", "77 94 00", "77 A1 00", "77 9B 00", "77 C2 00", "77 B2 00", "77 B4 00"]);
        assert_eq!(d.firmware(), Some("1.3.2"));
        let values: Vec<_> = C1.settings.iter().map(|s| d.value(s.id)).collect();
        // Volume, gain, mic, mic volume, monitor, noise reduction.
        assert_eq!(values, [Some(40), Some(1), Some(1), Some(20), Some(0), Some(1)]);
        assert_eq!((d.value(SettingId::EqEnabled), d.eq()), (None, None));
    }

    #[test]
    fn writes_are_sent_unanswered_and_read_back_like_the_official_page() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        let cases: [(SettingId, i32, &[&str]); 6] = [
            (SettingId::Volume, 67, &["77 93 43", "77 94 00"]),
            (SettingId::Gain, 0, &["77 A0 00", "77 A1 00"]),
            (SettingId::MicInput, 0, &["77 B1 00", "77 B2 00"]),
            (SettingId::MicVolume, 7, &["77 9A 07", "77 9B 00"]),
            (SettingId::MicMonitor, 1, &["77 B3 01", "77 B4 00", "77 B2 00"]),
            (SettingId::MicNoiseReduction, 0, &["77 C1 00", "77 C2 00"]),
        ];
        for (id, value, frames) in cases {
            let requests = d.set(id, value).unwrap();
            // The write itself waits for no reply; the reads after it do.
            assert!(requests[0].reply.is_none(), "{id:?}");
            assert!(requests[1..].iter().all(|r| r.reply.is_some() && r.retries >= 1), "{id:?}");
            let (sent, _) = run(&mut d, &mut sim, requests).unwrap();
            assert_eq!(heads(&sent), frames.to_vec(), "{id:?}");
            assert_eq!(d.value(id), Some(value), "{id:?}");
        }
        assert_eq!((sim.volume, sim.gain, sim.mute_switch, sim.mic_volume, sim.listen, sim.ns), (67, 0, 0, 7, 1, 0));
    }

    #[test]
    fn a_device_that_does_not_answer_writes_is_fine() {
        let mut sim = Sim::new();
        sim.answers_writes = false;
        let mut d = connected(&mut sim);
        let requests = d.set(SettingId::MicMonitor, 1).unwrap();
        run(&mut d, &mut sim, requests).unwrap();
        assert_eq!(d.value(SettingId::MicMonitor), Some(1));
    }

    #[test]
    fn the_mic_volume_is_read_until_it_is_the_one_written() {
        let mut sim = Sim::new();
        let mut d = connected(&mut sim);
        sim.stale_mic_reads = 3;
        let requests = d.set(SettingId::MicVolume, 12).unwrap();
        assert_eq!((requests[1].retries, requests[1].timeout_ms), (MIC_VOLUME_TRIES - 1, MIC_VOLUME_GAP_MS));
        let (sent, updates) = run(&mut d, &mut sim, requests).unwrap();
        assert_eq!(heads(&sent), ["77 9A 0C", "77 9B 00", "77 9B 00", "77 9B 00", "77 9B 00"]);
        assert_eq!(updates.last(), Some(&Update::Setting { id: SettingId::MicVolume, value: 12 }));
        assert_eq!(d.value(SettingId::MicVolume), Some(12));
        // A device that never takes the value: the write fails and dacctl shows what the device reports.
        sim.stale_mic_reads = u8::MAX;
        let requests = d.set(SettingId::MicVolume, 3).unwrap();
        let err = run(&mut d, &mut sim, requests).unwrap_err();
        assert_eq!(&err[..3], [0x77, 0x9B, 0x00]);
        assert_eq!(d.value(SettingId::MicVolume), Some(12));
    }

    #[test]
    fn values_out_of_the_official_ranges_are_refused() {
        let mut d = FosiDriver::new(&C1, &C1_PROFILE);
        for (id, value) in
            [(SettingId::Volume, 68), (SettingId::MicVolume, 26), (SettingId::Gain, 2), (SettingId::MicInput, 2)]
        {
            assert!(matches!(d.set(id, value), Err(Error::OutOfRange { .. })), "{id:?}");
        }
        // Nothing to read first: every write is one byte.
        assert_eq!(d.set(SettingId::Volume, 30).unwrap()[0].packet.data()[..3], [0x77, 0x93, 30]);
        assert!(matches!(d.set(SettingId::EqEnabled, 1), Err(Error::Unsupported(_))));
        assert!(matches!(d.set(SettingId::DigitalFilter, 1), Err(Error::Unsupported(_))));
    }

    #[test]
    fn values_the_device_reports_by_itself_are_taken() {
        let mut d = FosiDriver::new(&C1, &C1_PROFILE);
        let frame = |bytes: &[u8]| {
            let mut v = bytes.to_vec();
            v.resize(FRAME_LEN, 0);
            v
        };
        // As input reports, which the official app parses like replies: the mute button, the volume.
        assert_eq!(
            d.handle_input(REPORT_ID, &frame(&[0x77, 0xB2, 0x00])),
            [Update::Setting { id: SettingId::MicInput, value: 0 }]
        );
        assert_eq!(
            d.handle_input(REPORT_ID, &frame(&[0x77, 0x94, 0x21])),
            [Update::Setting { id: SettingId::Volume, value: 0x21 }]
        );
        // A volume outside the official range is not shown, and there is no volume warning.
        assert!(d.handle_input(REPORT_ID, &frame(&[0x77, 0x94, 0x50])).is_empty());
        assert_eq!(d.value(SettingId::Volume), None);
        // The C1's 0x9A is its microphone volume write, not the DS3's USB mode information.
        assert_eq!(
            d.handle_input(REPORT_ID, &frame(&[0x77, 0x9A, 0x05])),
            [Update::Setting { id: SettingId::MicVolume, value: 5 }]
        );
    }
}
