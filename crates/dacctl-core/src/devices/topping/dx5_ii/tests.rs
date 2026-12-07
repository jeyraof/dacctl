//! DX5 II driver tests. Write frames are the official app's bytes (its frame builder, module 59170, run on the
//! official setters' arguments; `docs/protocols/topping/dx5-ii.md`). No DX5 II has been seen on a real device:
//! the simulated device's replies follow the official parser's layouts, and what it sends by itself is an
//! assumption, marked where it is made.

use super::*;
use crate::devices::topping::testing::{Device, Wire, device_frame, device_words, hex, sent};
use crate::eq::FilterType;

/// The official frame bytes of a write (`22 33 20 01 01 cmd value 00 00 66 77 00`).
fn frame(cmd: u16, data: u32) -> Vec<u8> {
    Frame::write(cmd, data).report(LAYOUT, false).to_vec()
}

fn config(name: &str, gain: i8) -> PeqConfig {
    let mut bands = [peq::RawBand::OFF; peq::BANDS];
    bands[0] = peq::RawBand { enabled: gain != 0, filter: 1, gain, freq_hz: 1000, q: 14100 };
    PeqConfig {
        name: name.into(),
        filter_num: 11,
        enabled_l: true,
        enabled_r: true,
        preamp_l: peq::PREAMP_UNITY,
        preamp_r: peq::PREAMP_UNITY,
        bands_l: bands,
        bands_r: bands,
    }
}

/// A simulated DX5 II. Its state is invented; replies follow the official parser's layouts. Assumptions: it
/// answers reads in order (after what it is still sending), reports a change of power and a recalled scene with
/// the same command, and reports the PEQ switch and (`v243`) the V2.43 values after the settings block (the
/// official app never asks for them).
struct Sim {
    version: u32,
    words: Vec<u32>,
    configs: Vec<PeqConfig>,
    current: u32,
    peq_on: bool,
    /// Sends the PEQ configs by itself after the settings block, which the official app waits 1.2 s for.
    passive_upload: bool,
    /// `0x713E`, `0x713F`, `0x7140`, `0x7141` (V2.43), sent after the settings block.
    v243: Option<[u32; 4]>,
    /// Assumption, as a real DX1 II does: `0x1101` makes it send its state first (about 4.6 s), the version among
    /// it when `dump_version`; reads are answered after that.
    dump: bool,
    dump_version: bool,
    /// A new config (`0x110B`) or a rename (`0x110C`) on its way.
    incoming: Vec<u32>,
    renaming: Option<usize>,
    writes: Vec<(u16, u32)>,
}

impl Sim {
    fn new() -> Sim {
        let mut words = vec![0u32; 52];
        words[0] = 1; // on
        words[1..9].copy_from_slice(&[0x2035_5844, 0x0000_4949, 0, 0, 0, 0, 0, 0]); // "DX5 II"
        words[9] = 60; // −30 dB in 0.5 dB steps
        words[11] = 0; // USB
        words[12] = 0; // ALL
        words[13] = 1; // high gain
        words[14] = 2; // home screen FFT
        words[15] = 2; // theme Peru
        words[16] = 0; // power trigger: signal
        words[17] = (-15i32) as u32; // balance L 1.5 dB
        words[18] = 3; // F-4
        words[19] = 0; // preamp
        words[20] = 1; // Bluetooth on
        words[21] = 1; // aptX
        words[22] = 1; // remote on
        words[23] = 1; // knob: output select
        words[24] = 1; // UAC 2.0
        words[25] = 1; // medium brightness
        words[26] = 0; // English
        words[27] = 2; // 48 kHz (code)
        words[28] = 1; // manual input switching
        words[29] = 0; // S/PDIF mode 1
        words[30] = 0x0F; // every input
        words[31] = 0x07; // ALL, HP ALL, LINE ALL
        words[32] = 0; // 0.5 dB steps
        words[33] = 1; // inverted
        words[34] = 1; // volume memory: output
        words[35] = 1;
        words[36] = 1;
        words[37] = 1; // DC detection high
        words[38] = 0; // +4 dBu
        words[39] = 0; // VU bar all on
        words[40] = 0; // A: input select
        words[41] = 1; // B: output select
        words[42] = 1; // simple crossfeed
        words[43] = 1; // C1 (mask)
        words[44] = 4; // S3 (mask)
        words[48] = 30; // 30 s
        words[49] = 0;
        words[50] = 0;
        words[51] = 0; // double press: input select
        Sim {
            version: 0x0240,
            words,
            configs: vec![config("devconfig1", 30), config("Bass", -20)],
            current: 1,
            peq_on: true,
            passive_upload: false,
            v243: None,
            dump: false,
            dump_version: false,
            incoming: Vec::new(),
            renaming: None,
            writes: Vec::new(),
        }
    }

    fn upload(&self) -> Vec<Vec<u8>> {
        let mut out = vec![
            device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32),
            device_frame(cmd::UPLOAD, 2, 1, self.current),
        ];
        for c in &self.configs {
            out.extend(device_words(cmd::UPLOAD, &c.words(), 0));
        }
        out
    }

    /// What it sends on `0x1101` (assumed): its settings one by one and its PEQ configs, about 290 frames.
    fn dump_frames(&self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if self.dump_version {
            out.push(device_frame(cmd::SOFTWARE_VERSION, 1, 1, self.version));
        }
        for f in FIELDS.iter().filter(|f| f.word.is_some()) {
            out.push(device_frame(f.cmd, 1, 1, self.words[f.word.unwrap()]));
        }
        for _ in 0..2 {
            out.extend(self.upload());
        }
        out
    }

    fn receive_frame(&mut self, f: Frame) -> Vec<Vec<u8>> {
        if f.protocol_type == hid::WRITE_NACK {
            self.writes.push((f.cmd, f.data));
        }
        match (f.cmd, f.protocol_type) {
            (cmd::CONNECT_STATE, _) if self.dump => self.dump_frames(),
            (cmd::SOFTWARE_VERSION, hid::READ_NACK) => vec![device_frame(cmd::SOFTWARE_VERSION, 1, 1, self.version)],
            (CMD_GET_SETTINGS, hid::READ_NACK) => {
                let mut out = device_words(CMD_GET_SETTINGS, &self.words, 0);
                out.push(device_frame(CMD_PEQ_STATE, 1, 1, u32::from(self.peq_on)));
                if let Some(v) = self.v243 {
                    out.extend(
                        [CMD_REMOTE_MUTE, CMD_PEQ_OPTIONS, CMD_PCM_OPTIONS, CMD_XFEED_OPTIONS]
                            .iter()
                            .zip(v)
                            .map(|(&c, d)| device_frame(c, 1, 1, d)),
                    );
                }
                if self.passive_upload && self.words[0] == 1 {
                    out.extend(self.upload());
                }
                out
            }
            (CMD_GET_SAMPLING, hid::WRITE_NACK) => vec![device_frame(CMD_GET_SAMPLING, 1, 1, self.words[27])],
            (CMD_PEQ_PREVIEW_STATE, hid::READ_NACK) => device_words(CMD_PEQ_PREVIEW_STATE, &[0x0000_FF00, 0, 0], 0),
            (cmd::AGREEMENT_CONFIG, _) if f.data == 1 => self.upload(),
            (CMD_POWER, _) => {
                self.words[0] = f.data;
                vec![device_frame(CMD_POWER, 1, 1, f.data)]
            }
            (CMD_CALL_C1 | CMD_CALL_C2, _) => {
                self.words[9] = 40; // the scene's −20 dB (invented)
                vec![device_frame(f.cmd, 1, 1, 1)]
            }
            (cmd::SWITCH_MCU_CONFIG, _) => {
                self.current = f.data;
                Vec::new()
            }
            (CMD_PEQ_STATE, _) => {
                self.peq_on = f.data == 1;
                Vec::new()
            }
            (cmd::DOWNLOAD_SINGLE_CONFIG, _) => {
                self.incoming.push(f.data);
                if self.incoming.len() == usize::from(f.total) {
                    let mut words = std::mem::take(&mut self.incoming);
                    words.resize(78, 0);
                    self.configs.push(PeqConfig::parse(&words).unwrap());
                }
                Vec::new()
            }
            (cmd::RENAME_CONFIG_INDEX, _) => {
                self.renaming = Some(f.data as usize);
                self.incoming.clear();
                Vec::new()
            }
            (cmd::RENAME_CONFIG_NAME, _) => {
                self.incoming.push(f.data);
                if self.incoming.len() == 4
                    && let Some(slot) = self.renaming.take()
                {
                    self.configs[slot].name = hid::text_from_words(&std::mem::take(&mut self.incoming));
                }
                Vec::new()
            }
            (CMD_XFEED_CONV, hid::WRITE_NACK) => {
                self.words[W_XFEED_CONV_MASK] = 1 << f.data;
                Vec::new()
            }
            (CMD_XFEED_SIMPLE, hid::WRITE_NACK) => {
                self.words[W_XFEED_SIMPLE_MASK] = 1 << f.data;
                Vec::new()
            }
            (CMD_XFEED_TYPE, hid::WRITE_NACK) => {
                self.words[W_XFEED_TYPE] = f.data;
                Vec::new()
            }
            (CMD_VOLUME, hid::WRITE_NACK) => {
                self.words[W_VOLUME] = f.data;
                Vec::new()
            }
            (c, hid::WRITE_NACK) if (0x9101..=0x9B0A).contains(&c) => {
                let (band, param) = (usize::from((c >> 8) as u8 & 0x0F) - 1, (c & 0xFF) as u8);
                let config = &mut self.configs[self.current as usize];
                let bands = if param <= 5 { &mut config.bands_l } else { &mut config.bands_r };
                let b = &mut bands[band];
                match (param - 1) % 5 {
                    0 => b.filter = f.data as u8,
                    1 => b.freq_hz = f.data,
                    2 => b.gain = f.data as i32 as i8,
                    3 => b.q = f.data,
                    _ => b.enabled = f.data == 1,
                }
                Vec::new()
            }
            (peq::CMD_PREAMP_L, _) => {
                self.configs[self.current as usize].preamp_l = f.data;
                Vec::new()
            }
            (peq::CMD_PREAMP_R, _) => {
                self.configs[self.current as usize].preamp_r = f.data;
                Vec::new()
            }
            (c, hid::WRITE_NACK) => {
                if let Some(word) = FIELDS.iter().find(|x| x.cmd == c).and_then(|x| x.word) {
                    self.words[word] = f.data;
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

impl Device for Sim {
    fn receive(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
        let f = hid::parse(report).expect("a TOPPING frame");
        self.receive_frame(f)
    }
}

/// Connects as the web runner does and lets the device send everything it was asked for.
fn connect(sim: Sim) -> Wire<Sim> {
    let mut wire = Wire::new(DX5_II.open(), sim);
    assert_eq!(wire.init(), 0);
    wire.wait(4000);
    assert!(wire.quiet());
    wire
}

/// Sends what a change needs and lets the device answer.
fn apply(wire: &mut Wire<Sim>, requests: Vec<Request>) {
    wire.run(requests);
    wire.wait(1000);
}

/// One keepalive tick as the web runner does it: the interval, then what the driver says at that moment.
fn beat(wire: &mut Wire<Sim>) {
    wire.wait(HEARTBEAT_MS);
    let keepalive = wire.driver.keepalive().expect("a keepalive");
    wire.run(keepalive.requests);
}

fn frames(wire: &Wire<Sim>) -> Vec<(u16, u32)> {
    wire.frames().into_iter().map(|f| (f.cmd, f.data)).collect()
}

fn frames_of(requests: &[Request]) -> Vec<(u16, u32)> {
    requests.iter().map(sent).map(|f| (f.cmd, f.data)).collect()
}

fn warnings(updates: &[Update]) -> Vec<&str> {
    updates.iter().filter_map(|u| if let Update::Warning(w) = u { Some(w.as_str()) } else { None }).collect()
}

/// The official session (`3er7:6443–6481`): `0x1101` = 2, the version at 700 ms, and, once it is known, the
/// settings reads and the PEQ configs 1.2 s later. Nothing waits for an answer.
#[test]
fn connects_send_only_in_the_official_order() {
    let wire = connect(Sim::new());
    assert_eq!(frames(&wire), [(0x1101, 2), (0x1202, 0), (0x710C, 0), (0x710F, 0), (0x7137, 0), (0x1120, 1)]);
    let requests: Vec<&Request> = wire.sent.iter().map(|(_, r)| r).collect();
    assert!(requests.iter().all(|r| r.reply.is_none()));
    assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 02 00 00 66 77 00"));
    assert_eq!(requests[1].packet.data(), hex("22 33 10 01 01 12 02 00 00 00 00 00 00 66 77 00"));
    assert_eq!(requests[2].packet.data(), hex("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00"));
    assert_eq!(requests[3].packet.data(), hex("22 33 20 01 01 71 0F 00 00 00 00 00 00 66 77 00"));
    assert_eq!(requests[4].packet.data(), hex("22 33 10 01 01 71 37 00 00 00 00 00 00 66 77 00"));
    assert_eq!(requests[5].packet.data(), hex("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00"));
    assert_eq!(requests.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [700, 900, 30, 20, 1200, 0]);
    // The version at 700 ms; the settings reads after its 900 ms (the official app's 1600 ms read is skipped).
    let at: Vec<u32> = wire.sent.iter().map(|&(t, _)| t).collect();
    assert_eq!(at[1], 716);
    assert!((1600..1700).contains(&at[2]), "{at:?}");
    let d = &wire.driver;
    assert_eq!(d.firmware(), Some("2.40"));
    assert_eq!(d.device_name().as_deref(), Some("DX5 II"));
    let values: Vec<_> = DX5_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
    assert_eq!(
        values,
        [
            (SettingId::Power, Some(1)),
            (SettingId::Mute, Some(0)),
            (SettingId::Volume, Some(-300)),
            (SettingId::SampleRate, Some(48_000)),
            (SettingId::EqEnabled, Some(1)),
            (SettingId::EqPreset, Some(1)),
            (SettingId::Crossfeed, Some(5)),
            (SettingId::Gain, Some(1)),
            (SettingId::Input, Some(0)),
            (SettingId::Output, Some(0)),
            (SettingId::InputSwitchMode, Some(1)),
            (SettingId::InputOptions, Some(0x0F)),
            (SettingId::UacMode, Some(1)),
            (SettingId::BluetoothMode, Some(1)),
            (SettingId::BluetoothConnected, None),
            (SettingId::BluetoothAptx, Some(1)),
            (SettingId::SpdifMode, Some(0)),
            (SettingId::OutputOptions, Some(0x07)),
            (SettingId::DigitalFilter, Some(3)),
            (SettingId::Balance, Some(-15)),
            (SettingId::VolumeStep, Some(0)),
            (SettingId::Polarity, Some(1)),
            (SettingId::LineOutMode, Some(0)),
            (SettingId::DeviceLanguage, Some(0)),
            (SettingId::ThemeColor, Some(2)),
            (SettingId::HomeScreen, Some(2)),
            (SettingId::ScreenBrightness, Some(1)),
            (SettingId::ScreenTimeout, Some(30)),
            (SettingId::ScreenOffDisplay, Some(0)),
            (SettingId::VuMeterReference, Some(0)),
            (SettingId::LevelMeter, Some(0)),
            (SettingId::PowerTrigger, Some(0)),
            (SettingId::TriggerOutput, Some(0)),
            (SettingId::VolumeMemory, Some(1)),
            (SettingId::EqMemory, Some(1)),
            (SettingId::CrossfeedMemory, Some(1)),
            (SettingId::RemoteControl, Some(1)),
            (SettingId::KnobFunction, Some(1)),
            (SettingId::KnobDoubleFunction, Some(0)),
            (SettingId::RemoteMuteMode, None),
            (SettingId::RemoteButtonA, Some(0)),
            (SettingId::RemoteButtonB, Some(1)),
            (SettingId::DcDetectSensitivity, Some(1)),
            (SettingId::PcmFilterOptions, None),
            (SettingId::PeqOptions, None),
            (SettingId::CrossfeedOptions, None),
        ]
    );
    let eq = d.eq().unwrap();
    assert_eq!((eq.preset, eq.preamp_db, eq.bands[0]), (Some(1), 0.0, EqBand::peaking(1000.0, 1.41, -2.0)));
    assert!(wire.updates.contains(&Update::Firmware("2.40".into())));
    assert!(warnings(&wire.updates).is_empty());
    assert_eq!(wire.unanswered, 0);
}

#[test]
fn waits_for_configs_the_device_sends_by_itself() {
    let wire = connect(Sim { passive_upload: true, ..Sim::new() });
    assert!(!wire.frames().iter().any(|f| f.cmd == cmd::AGREEMENT_CONFIG));
    assert!(wire.driver.eq().is_some());
}

/// Assumption (a real DX1 II does it, 2026-12-07): the device sends its whole state first, about 4.6 s, and
/// answers the version reads only then. dacctl sends the official reads without waiting, so nothing goes
/// unanswered; the version starts the session once, though three answers come; the heartbeat runs throughout.
#[test]
fn a_device_that_sends_its_state_first_stalls_nothing() {
    let mut wire = Wire::new(DX5_II.open(), Sim { dump: true, ..Sim::new() });
    assert_eq!(wire.init(), 0);
    // The three version reads at 700, 1600 and 2400 ms, all during the dump; nothing else yet.
    assert_eq!(frames(&wire), [(0x1101, 2), (0x1202, 0), (0x1202, 0), (0x1202, 0)]);
    assert_eq!(wire.driver.firmware(), None);
    // Until the version comes, the keepalive is the official 5 s version read.
    let keepalive = wire.driver.keepalive().unwrap();
    assert_eq!((keepalive.interval_ms, frames_of(&keepalive.requests)), (5000, vec![(0x1202, 0)]));
    // The dump ends at about 4.6 s and the three answers follow; at 8 s the heartbeat goes out, and the reads the
    // version queued follow it.
    beat(&mut wire);
    wire.wait(4000);
    beat(&mut wire);
    wire.wait(1000);
    assert_eq!(wire.unanswered, 0);
    let after_connect: Vec<(u16, u32)> = frames(&wire)[4..].to_vec();
    assert_eq!(after_connect, [(0x7134, 1), (0x710C, 0), (0x710F, 0), (0x7137, 0), (0x1120, 1), (0x7134, 1)]);
    let d = &wire.driver;
    assert_eq!(d.firmware(), Some("2.40"));
    assert!(
        DX5_II
            .settings
            .iter()
            .filter(|s| s.id != SettingId::BluetoothConnected)
            .all(|s| { d.value(s.id).is_some() || field_of(s.id).is_some_and(|f| f.since == Since::V243) })
    );
    assert!(d.eq().is_some());
    assert!(warnings(&wire.updates).is_empty());
}

/// The same, with the version first in the dump: the session starts at once, and the version reads the official
/// app would skip are skipped.
#[test]
fn a_version_in_the_dump_starts_the_session_at_once() {
    let mut wire = Wire::new(DX5_II.open(), Sim { dump: true, dump_version: true, ..Sim::new() });
    assert_eq!(wire.init(), 0);
    wire.wait(6000);
    assert_eq!(wire.unanswered, 0);
    // The dump's volume memory frame makes the official app read the block again (`3er7:7192–7200`).
    assert_eq!(frames(&wire), [(0x1101, 2), (0x710C, 0), (0x710F, 0), (0x7137, 0), (0x710C, 0)]);
    beat(&mut wire);
    wire.wait(4000);
    // The dump's own configs came in after the block, so none are asked for.
    assert_eq!(frames(&wire)[5..], [(0x7134, 1)]);
    assert!(wire.driver.eq().is_some());
}

/// Below V2.37 the official app reads the version three times and stops (`35691` `q`, `3er7:6461–6481`).
#[test]
fn leaves_old_firmware_alone() {
    let mut wire = connect(Sim { version: 0x0236, ..Sim::new() });
    assert_eq!(frames(&wire), [(0x1101, 2), (0x1202, 0), (0x1202, 0), (0x1202, 0)]);
    assert_eq!(warnings(&wire.updates).len(), 1);
    assert!(warnings(&wire.updates)[0].contains("V2.36"));
    assert_eq!(wire.driver.keepalive(), None);
    assert_eq!(wire.driver.set(SettingId::Gain, 0), Err(Error::NotReady(SettingId::Gain)));
    // Nothing but the version counts before the firmware is known to be supported.
    assert_eq!(wire.driver.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 1, 2)), vec![]);
    assert_eq!(wire.driver.unavailable(SettingId::Gain), Some("Update the firmware to use device controls"));
}

#[test]
fn keeps_a_heartbeat_once_supported() {
    assert_eq!(DX5_II.open().keepalive(), None);
    let mut wire = connect(Sim::new());
    let keepalive = wire.driver.keepalive().unwrap();
    assert_eq!(keepalive.interval_ms, 5000);
    assert_eq!(keepalive.requests.len(), 1);
    assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 01 71 34 00 00 00 01 00 00 66 77 00"));
    assert!(keepalive.requests[0].reply.is_none());
    beat(&mut wire);
    assert_eq!(frames(&wire).last(), Some(&(0x7134, 1)));
}

/// Re-reading is a new connect: the session is announced and the version read again, and it starts once more.
#[test]
fn reads_everything_again_on_a_new_connect() {
    let mut wire = connect(Sim::new());
    let before = wire.sent.len();
    assert_eq!(wire.init(), 0);
    wire.wait(4000);
    let again: Vec<(u16, u32)> = frames(&wire)[before..].to_vec();
    assert_eq!(again, [(0x1101, 2), (0x1202, 0), (0x710C, 0), (0x710F, 0), (0x7137, 0), (0x1120, 1)]);
}

/// The official profile's disconnect command (`1h15:659–666`).
#[test]
fn ends_the_session_on_close() {
    assert!(DX5_II.open().close_requests().is_empty());
    let wire = connect(Sim::new());
    let close = wire.driver.close_requests();
    assert_eq!(close.len(), 1);
    assert_eq!(close[0].packet.data(), hex("22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00"));
    assert!(close[0].reply.is_none());
}

/// Every setting as the official setters send it: one write frame (`as()`, `3er7:6148–6211`).
#[test]
fn writes_settings_with_their_own_commands() {
    let mut wire = connect(Sim { v243: Some([0, 0x7, 0xFF, 0x7F]), ..Sim::new() });
    let d = &mut wire.driver;
    let mut one = |id, value| {
        let requests = d.set(id, value).unwrap_or_else(|e| panic!("{id:?} = {value}: {e}"));
        assert_eq!(requests.len(), 1, "{id:?}");
        requests[0].packet.data().to_vec()
    };
    for (id, value, bytes) in [
        (SettingId::Mute, 1, "22 33 20 01 01 71 03 00 00 00 01 00 00 66 77 00"),
        (SettingId::Output, 4, "22 33 20 01 01 71 05 00 00 00 04 00 00 66 77 00"),
        (SettingId::Gain, 0, "22 33 20 01 01 71 17 00 00 00 00 00 00 66 77 00"),
        (SettingId::InputSwitchMode, 0, "22 33 20 01 01 71 1A 00 00 00 00 00 00 66 77 00"),
        (SettingId::InputOptions, 0b0101, "22 33 20 01 01 71 1B 00 00 00 05 00 00 66 77 00"),
        (SettingId::UacMode, 0, "22 33 20 01 01 71 09 00 00 00 00 00 00 66 77 00"),
        (SettingId::BluetoothMode, 2, "22 33 20 01 01 71 06 00 00 00 02 00 00 66 77 00"),
        (SettingId::BluetoothAptx, 0, "22 33 20 01 01 71 07 00 00 00 00 00 00 66 77 00"),
        (SettingId::SpdifMode, 1, "22 33 20 01 01 71 28 00 00 00 01 00 00 66 77 00"),
        (SettingId::OutputOptions, 0x7F, "22 33 20 01 01 71 1C 00 00 00 7F 00 00 66 77 00"),
        (SettingId::DigitalFilter, 7, "22 33 20 01 01 71 0D 00 00 00 07 00 00 66 77 00"),
        (SettingId::Balance, -95, "22 33 20 01 01 71 16 FF FF FF A1 00 00 66 77 00"),
        (SettingId::Balance, 50, "22 33 20 01 01 71 16 00 00 00 32 00 00 66 77 00"),
        (SettingId::VolumeStep, 1, "22 33 20 01 01 71 1E 00 00 00 01 00 00 66 77 00"),
        (SettingId::Polarity, 0, "22 33 20 01 01 71 1D 00 00 00 00 00 00 66 77 00"),
        (SettingId::LineOutMode, 1, "22 33 20 01 01 71 0E 00 00 00 01 00 00 66 77 00"),
        (SettingId::DeviceLanguage, 3, "22 33 20 01 01 71 19 00 00 00 03 00 00 66 77 00"),
        (SettingId::ThemeColor, 8, "22 33 20 01 01 71 14 00 00 00 08 00 00 66 77 00"),
        (SettingId::HomeScreen, 1, "22 33 20 01 01 71 13 00 00 00 01 00 00 66 77 00"),
        (SettingId::ScreenBrightness, 2, "22 33 20 01 01 71 0A 00 00 00 02 00 00 66 77 00"),
        (SettingId::ScreenTimeout, 60, "22 33 20 01 01 71 3A 00 00 00 3C 00 00 66 77 00"),
        (SettingId::ScreenOffDisplay, 1, "22 33 20 01 01 71 3B 00 00 00 01 00 00 66 77 00"),
        (SettingId::VuMeterReference, 1, "22 33 20 01 01 71 1F 00 00 00 01 00 00 66 77 00"),
        (SettingId::LevelMeter, 3, "22 33 20 01 01 71 20 00 00 00 03 00 00 66 77 00"),
        (SettingId::PowerTrigger, 2, "22 33 20 01 01 71 15 00 00 00 02 00 00 66 77 00"),
        (SettingId::TriggerOutput, 1, "22 33 20 01 01 71 3C 00 00 00 01 00 00 66 77 00"),
        (SettingId::VolumeMemory, 2, "22 33 20 01 01 71 21 00 00 00 02 00 00 66 77 00"),
        (SettingId::EqMemory, 0, "22 33 20 01 01 71 22 00 00 00 00 00 00 66 77 00"),
        (SettingId::CrossfeedMemory, 0, "22 33 20 01 01 71 29 00 00 00 00 00 00 66 77 00"),
        (SettingId::RemoteControl, 0, "22 33 20 01 01 71 08 00 00 00 00 00 00 66 77 00"),
        (SettingId::KnobFunction, 13, "22 33 20 01 01 71 18 00 00 00 0D 00 00 66 77 00"),
        (SettingId::KnobDoubleFunction, 5, "22 33 20 01 01 71 3D 00 00 00 05 00 00 66 77 00"),
        (SettingId::RemoteMuteMode, 1, "22 33 20 01 01 71 3E 00 00 00 01 00 00 66 77 00"),
        (SettingId::RemoteButtonA, 2, "22 33 20 01 01 71 23 00 00 00 02 00 00 66 77 00"),
        (SettingId::RemoteButtonB, 15, "22 33 20 01 01 71 24 00 00 00 0F 00 00 66 77 00"),
        (SettingId::DcDetectSensitivity, 0, "22 33 20 01 01 71 2A 00 00 00 00 00 00 66 77 00"),
        (SettingId::PcmFilterOptions, 0x81, "22 33 20 01 01 71 40 00 00 00 81 00 00 66 77 00"),
        // OFF (bit 0) is the firmware's: dacctl's value leaves it out, and it goes out with the mask.
        (SettingId::PeqOptions, 0x0C, "22 33 20 01 01 71 3F 00 00 00 0D 00 00 66 77 00"),
        (SettingId::CrossfeedOptions, 0x42, "22 33 20 01 01 71 41 00 00 00 43 00 00 66 77 00"),
    ] {
        assert_eq!(one(id, value), hex(bytes), "{id:?} = {value}");
    }
    assert_eq!(d.value(SettingId::Balance), Some(50));
    assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
    assert_eq!(d.set(SettingId::Balance, 100), Err(Error::OutOfRange { id: SettingId::Balance, value: 100 }));
    assert_eq!(d.set(SettingId::InputOptions, 0), Err(Error::OutOfRange { id: SettingId::InputOptions, value: 0 }));
    assert_eq!(d.set(SettingId::PeqOptions, 1), Err(Error::OutOfRange { id: SettingId::PeqOptions, value: 1 }));
    assert_eq!(d.set(SettingId::SampleRate, 0), Err(Error::OutOfRange { id: SettingId::SampleRate, value: 0 }));
}

/// Power with the official frame: frame number 0 and a CRC (`3er7:10016–10020`). Waking: the device says it is on,
/// and the official app announces the session again, reads the settings, reads them again 700, 1800 and 3600 ms
/// later, and asks for the PEQ configs 1.2 s after the first block (`3er7:7049–7072`, `nS`).
#[test]
fn standby_and_waking_as_the_official_app() {
    let mut wire = connect(Sim::new());
    let standby = wire.driver.set(SettingId::Power, 0).unwrap();
    assert_eq!(standby[0].packet.data(), hex("22 33 20 01 00 71 01 00 00 00 00 DC 65 66 77 00"));
    apply(&mut wire, standby);
    assert_eq!(wire.driver.value(SettingId::Power), Some(0));
    assert_eq!(wire.driver.unavailable(SettingId::Gain), Some("Wake the device before changing settings"));
    assert!(matches!(wire.driver.set(SettingId::Gain, 0), Err(Error::NotAllowed { .. })));
    assert_eq!(wire.driver.action_unavailable(ActionId::SceneRecall), Some("Wake the device before changing settings"));
    assert_eq!(wire.driver.unavailable(SettingId::Power), None);
    let wake = wire.driver.set(SettingId::Power, 1).unwrap();
    assert_eq!(wake[0].packet.data(), hex("22 33 20 01 00 71 01 00 00 00 01 1C A4 66 77 00"));
    assert_eq!(wire.driver.unavailable(SettingId::Power), Some("Waking device"));
    let before = wire.sent.len();
    wire.run(wake);
    wire.wait(6000);
    let woke: Vec<(u16, u32)> = frames(&wire)[before..].to_vec();
    assert_eq!(
        woke,
        [
            (0x7101, 1),
            (0x1101, 2),
            (0x710C, 0),
            (0x710F, 0),
            (0x7137, 0),
            (0x710C, 0),
            (0x710F, 0),
            (0x7137, 0),
            (0x1120, 1),
            (0x710C, 0),
            (0x710F, 0),
            (0x7137, 0),
            (0x710C, 0),
            (0x710F, 0),
            (0x7137, 0),
        ]
    );
    let settles: Vec<u32> = wire.sent[before..].iter().map(|(_, r)| r.settle_ms).collect();
    assert_eq!(settles, [0, 80, 30, 20, 700, 30, 20, 450, 600, 30, 20, 1750, 30, 20, 0]);
    // 700, 1800 and 3600 ms after the first reads.
    let at = |i: usize| wire.sent[before + i].0 - wire.sent[before + 4].0;
    assert!(
        (700..800).contains(&at(5)) && (1800..1950).contains(&at(9)) && (3600..3800).contains(&at(12)),
        "{}",
        at(12)
    );
    assert_eq!(wire.driver.value(SettingId::Power), Some(1));
    assert!(wire.driver.set(SettingId::Gain, 0).is_ok());
}

/// The block says standby: no PEQ configs are asked for, and only the power button works.
#[test]
fn connects_to_a_device_in_standby() {
    let mut sim = Sim::new();
    sim.words[0] = 0;
    let wire = connect(sim);
    assert!(!wire.frames().iter().any(|f| f.cmd == cmd::AGREEMENT_CONFIG));
    assert_eq!(wire.driver.value(SettingId::Power), Some(0));
    assert_eq!(wire.driver.value(SettingId::SampleRate), Some(0));
    assert!(wire.driver.unavailable(SettingId::Volume).is_some());
    assert_eq!(wire.driver.unavailable(SettingId::Power), None);
}

/// The volume: the device's value is twice the attenuation with 0.5 dB steps, the attenuation with 1 dB steps
/// (`3er7:5621–5640`); writes go out at most every 120 ms (`nX`).
#[test]
fn writes_and_reads_the_volume_by_its_step() {
    let mut wire = connect(Sim::new());
    let requests = wire.driver.set(SettingId::Volume, -300).unwrap();
    assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 71 02 00 00 00 3C 00 00 66 77 00"));
    assert_eq!(requests[0].settle_ms, 120);
    apply(&mut wire, requests);
    let requests = wire.driver.set(SettingId::Volume, -995 + 5).unwrap();
    assert_eq!(sent(&requests[0]).data, 198);
    // −/+ by 0.5 dB.
    assert_eq!(wire.driver.step(SettingId::Volume, -300, true), Some(-295));
    assert_eq!(wire.driver.step(SettingId::Volume, 0, true), Some(0));
    // With 1 dB steps the device's value is the attenuation; a half dB rounds as the official app rounds it.
    apply(&mut wire, requests);
    beat(&mut wire);
    let d = &mut wire.driver;
    d.handle_input(0, &device_frame(CMD_VOLUME_STEP, 1, 1, 1));
    assert_eq!(
        d.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 30)),
        vec![Update::Setting { id: SettingId::Volume, value: -300 }]
    );
    let requests = d.set(SettingId::Volume, -305).unwrap();
    assert_eq!(sent(&requests[0]).data, 31);
    assert_eq!(d.value(SettingId::Volume), Some(-310));
    assert_eq!(d.step(SettingId::Volume, -305, true), Some(-300));
    assert_eq!(d.step(SettingId::Volume, -305, false), Some(-320));
}

/// Changing the volume step keeps the shown volume (the official app reads the device's reports with the step the
/// device reported).
#[test]
fn a_new_volume_step_keeps_the_shown_volume() {
    let mut wire = connect(Sim::new());
    {
        let requests = wire.driver.set(SettingId::VolumeStep, 1).unwrap();
        apply(&mut wire, requests);
    }
    assert_eq!(wire.driver.value(SettingId::Volume), Some(-300));
    // A report of 30 still reads with the step the device reported (0.5 dB) until it reports the new one.
    wire.driver.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 30));
    assert_eq!(wire.driver.value(SettingId::Volume), Some(-150));
    wire.driver.handle_input(0, &device_frame(CMD_VOLUME_STEP, 1, 1, 1));
    wire.driver.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 30));
    assert_eq!(wire.driver.value(SettingId::Volume), Some(-300));
}

/// After a volume write the device's reports of another value are dropped until it reports the one written (the
/// official app drops them for 1.32 s; dacctl until a heartbeat).
#[test]
fn drops_stale_volume_reports_after_a_write() {
    let mut wire = connect(Sim::new());
    {
        let requests = wire.driver.set(SettingId::Volume, -200).unwrap();
        apply(&mut wire, requests);
    }
    wire.driver.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 50));
    assert_eq!(wire.driver.value(SettingId::Volume), Some(-200));
    wire.driver.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 40));
    wire.driver.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 50));
    assert_eq!(wire.driver.value(SettingId::Volume), Some(-250));
    // Until a heartbeat, at the latest.
    {
        let requests = wire.driver.set(SettingId::Volume, -100).unwrap();
        apply(&mut wire, requests);
    }
    beat(&mut wire);
    wire.driver.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 70));
    assert_eq!(wire.driver.value(SettingId::Volume), Some(-350));
}

/// Line mode DAC with a line output: the official screen locks the volume and shows 0.0 dB; a line output locks
/// the gain (`Wi`, `06qg:3019–3025`).
#[test]
fn locks_the_volume_and_gain_by_the_output() {
    let mut wire = connect(Sim::new());
    let d = &mut wire.driver;
    d.handle_input(0, &device_frame(CMD_LINE_MODE, 1, 1, 1));
    assert_eq!(d.unavailable(SettingId::Volume), None);
    assert_eq!(d.confirmation(SettingId::Output, 5), Some(&LINE_OUTPUT_CONFIRM));
    assert_eq!(d.confirmation(SettingId::Output, 1), None);
    d.handle_input(0, &device_frame(CMD_OUTPUT, 1, 1, 5));
    assert_eq!(d.value(SettingId::Volume), Some(0));
    assert_eq!(d.unavailable(SettingId::Volume), Some("Line out volume is fixed in LO-D mode"));
    assert!(matches!(d.set(SettingId::Volume, -100), Err(Error::NotAllowed { .. })));
    assert_eq!(d.unavailable(SettingId::Gain), Some("High gain is unavailable for line out"));
    // The device's volume reports are not taken meanwhile, as in the official app.
    d.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 20));
    d.handle_input(0, &device_frame(CMD_LINE_MODE, 1, 1, 0));
    assert_eq!(d.value(SettingId::Volume), Some(-300));
    assert_eq!(d.unavailable(SettingId::Volume), None);
    assert_eq!(d.unavailable(SettingId::Gain), Some("High gain is unavailable for line out"));
}

/// The crossfeed: the kind, then the room or variant (`ej`, `06qg:3164–3191`). The block holds the room and the
/// variant as bit masks, the reports as numbers (`3er7:5800–5808`); UAC 1.0 has none (`setDx5iiCrossfeedType`).
#[test]
fn writes_and_reads_the_crossfeed() {
    let mut wire = connect(Sim::new());
    assert_eq!(wire.driver.value(SettingId::Crossfeed), Some(5));
    let d = &mut wire.driver;
    let off = d.set(SettingId::Crossfeed, 0).unwrap();
    assert_eq!(off.iter().map(|r| r.packet.data().to_vec()).collect::<Vec<_>>(), [frame(CMD_XFEED_TYPE, 2)]);
    let c2 = d.set(SettingId::Crossfeed, 2).unwrap();
    assert_eq!(
        c2.iter().map(|r| r.packet.data().to_vec()).collect::<Vec<_>>(),
        [
            hex("22 33 20 01 01 71 2B 00 00 00 00 00 00 66 77 00"),
            hex("22 33 20 01 01 71 2C 00 00 00 01 00 00 66 77 00")
        ]
    );
    let s4 = d.set(SettingId::Crossfeed, 6).unwrap();
    assert_eq!(frames_of(&s4), [(CMD_XFEED_TYPE, 1), (CMD_XFEED_SIMPLE, 3)]);
    d.handle_input(0, &device_frame(CMD_XFEED_TYPE, 1, 1, 0));
    d.handle_input(0, &device_frame(CMD_XFEED_CONV, 1, 1, 0));
    assert_eq!(d.value(SettingId::Crossfeed), Some(1));
    d.handle_input(0, &device_frame(CMD_UAC, 1, 1, 0));
    assert_eq!(d.value(SettingId::Crossfeed), Some(0));
    assert_eq!(d.unavailable(SettingId::Crossfeed), Some("Crossfeed is unavailable in UAC1.0 mode"));
    assert!(matches!(d.set(SettingId::Crossfeed, 1), Err(Error::NotAllowed { .. })));
}

/// The sample rate: a code (1–16) or Hz from the block or the device's report; after an input change the official
/// app clears it and reads it 400 ms later (`nh`, `3er7:4922–4933`).
#[test]
fn reads_the_sample_rate_again_after_an_input_change() {
    let mut wire = connect(Sim::new());
    assert_eq!(wire.driver.value(SettingId::SampleRate), Some(48_000));
    let requests = wire.driver.set(SettingId::Input, 2).unwrap();
    assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 71 04 00 00 00 02 00 00 66 77 00"));
    assert_eq!(requests[0].settle_ms, 400);
    assert_eq!(wire.driver.value(SettingId::SampleRate), Some(0));
    // A report of the old input's rate before the read goes out is dropped.
    wire.driver.handle_input(0, &device_frame(CMD_GET_SAMPLING, 1, 1, 6));
    assert_eq!(wire.driver.value(SettingId::SampleRate), Some(0));
    wire.device.words[27] = 96_000;
    let before = wire.sent.len();
    apply(&mut wire, requests);
    assert_eq!(frames(&wire)[before..], [(0x7104, 2), (0x710F, 0)]);
    assert_eq!(wire.driver.value(SettingId::SampleRate), Some(96_000));
    // The device switching inputs itself: the same read, after the next request.
    let d = &mut wire.driver;
    d.handle_input(0, &device_frame(CMD_INPUT, 1, 1, 3));
    assert_eq!(d.value(SettingId::SampleRate), Some(0));
    assert_eq!(frames_of(&d.take_requests()), [(0x710F, 0)]);
    // On the Bluetooth input with Bluetooth off the official screen shows no rate.
    d.handle_input(0, &device_frame(CMD_GET_SAMPLING, 1, 1, 1));
    assert_eq!(d.value(SettingId::SampleRate), Some(44_100));
    d.handle_input(0, &device_frame(CMD_BLUETOOTH, 1, 1, 0));
    assert_eq!(d.value(SettingId::SampleRate), Some(0));
    assert_eq!(sample_rate_hz(13), 11_289_600);
    assert_eq!(sample_rate_hz(352_800), 352_800);
    assert_eq!(sample_rate_hz(17), 0);
}

/// Scenes C1–C2 (`3er7:10741–10768`); a recalled scene, reported by the device, makes the official app read the
/// settings again and drop a volume report on its own meanwhile (`3er7:7077–7079`, `iY`).
#[test]
fn recalls_and_saves_scenes() {
    let mut wire = connect(Sim::new());
    let save = wire.driver.act(ActionId::SceneSave, 1).unwrap();
    assert_eq!(save[0].packet.data(), hex("22 33 20 01 01 71 36 00 00 00 01 00 00 66 77 00"));
    assert_eq!(wire.driver.action_confirmation(ActionId::SceneSave, 0), Some(&SCENE_SAVE_CONFIRM));
    assert_eq!(wire.driver.action_confirmation(ActionId::SceneRecall, 0), None);
    let recall = wire.driver.act(ActionId::SceneRecall, 0).unwrap();
    assert_eq!(recall[0].packet.data(), hex("22 33 20 01 01 71 11 00 00 00 01 00 00 66 77 00"));
    let before = wire.sent.len();
    apply(&mut wire, recall);
    assert_eq!(frames(&wire)[before..], [(0x7111, 1), (0x710C, 0), (0x710F, 0), (0x7137, 0)]);
    assert_eq!(wire.driver.value(SettingId::Volume), Some(-200));
    assert!(matches!(wire.driver.act(ActionId::SceneRecall, 2), Err(Error::ActionNotAllowed { .. })));
    // A volume report on its own right after a recall is dropped until the block comes.
    let d = &mut wire.driver;
    d.act(ActionId::SceneRecall, 1).unwrap();
    d.handle_input(0, &device_frame(CMD_VOLUME, 1, 1, 10));
    assert_eq!(d.value(SettingId::Volume), Some(-200));
}

/// A volume memory change the device reports makes the official app read the block again (`3er7:7192–7200`).
#[test]
fn reads_the_block_after_a_volume_memory_report() {
    let mut wire = connect(Sim::new());
    let d = &mut wire.driver;
    d.handle_input(0, &device_frame(CMD_VOLUME_MEMORY, 1, 1, 0));
    assert_eq!(d.value(SettingId::VolumeMemory), Some(0));
    assert_eq!(frames_of(&d.take_requests()), [(0x710C, 0)]);
}

/// The V2.40 settings come with the version, a 52-word block or one of their reports; the V2.43 ones only once
/// the device reports `0x7141` (`3er7:7256–7307`). The key functions follow the firmware's list (`2xrl:9018–9103`).
#[test]
fn offers_the_firmware_dependent_settings_as_the_official_app() {
    let mut sim = Sim { version: 0x0239, ..Sim::new() };
    sim.words.truncate(45);
    let mut wire = connect(sim);
    let d = &mut wire.driver;
    assert_eq!(d.value(SettingId::ScreenTimeout), None);
    assert_eq!(d.unavailable(SettingId::ScreenTimeout), Some("this setting needs DX5 II firmware V2.40 or later"));
    assert_eq!(
        d.action_unavailable(ActionId::BtPairingClear),
        Some("this setting needs DX5 II firmware V2.40 or later")
    );
    assert!(d.choice_unavailable(SettingId::BluetoothMode, 2));
    assert!(!d.choice_unavailable(SettingId::BluetoothMode, 1));
    assert!(d.choice_unavailable(SettingId::KnobFunction, 13));
    assert!(!d.choice_unavailable(SettingId::KnobFunction, 10));
    assert!(matches!(d.set(SettingId::RemoteButtonA, 14), Err(Error::NotAllowed { .. })));
    d.handle_input(0, &device_frame(CMD_BT_STATE, 1, 1, 1));
    assert_eq!(d.value(SettingId::BluetoothConnected), Some(1));
    assert_eq!(d.unavailable(SettingId::ScreenTimeout), None);
    assert_eq!(d.action_unavailable(ActionId::BtPairingClear), None);
    assert!(!d.choice_unavailable(SettingId::BluetoothMode, 2));
    assert_eq!(d.unavailable(SettingId::RemoteMuteMode), Some("this setting needs DX5 II firmware V2.43 or later"));
    for (c, data) in [(CMD_REMOTE_MUTE, 1), (CMD_PEQ_OPTIONS, 0x0B), (CMD_PCM_OPTIONS, 0x0F), (CMD_XFEED_OPTIONS, 0x7F)]
    {
        d.handle_input(0, &device_frame(c, 1, 1, data));
    }
    assert_eq!(d.unavailable(SettingId::RemoteMuteMode), None);
    assert_eq!(
        [SettingId::RemoteMuteMode, SettingId::PeqOptions, SettingId::PcmFilterOptions, SettingId::CrossfeedOptions]
            .map(|id| d.value(id)),
        [Some(1), Some(0x0A), Some(0x0F), Some(0x7E)]
    );
    assert!(d.choice_unavailable(SettingId::KnobDoubleFunction, 10));
    assert!(d.choice_unavailable(SettingId::RemoteButtonB, 12));
    assert!(!d.choice_unavailable(SettingId::RemoteButtonB, 15));
}

/// The manual cycle range shows in the official screen with manual switching (or in the V2.43 dialog).
#[test]
fn locks_the_manual_input_range_with_auto_switching() {
    let mut wire = connect(Sim::new());
    let d = &mut wire.driver;
    assert_eq!(d.unavailable(SettingId::InputOptions), None);
    d.handle_input(0, &device_frame(CMD_INPUT_MODE, 1, 1, 0));
    assert!(d.unavailable(SettingId::InputOptions).is_some());
    d.handle_input(0, &device_frame(CMD_XFEED_OPTIONS, 1, 1, 0x7F));
    assert_eq!(d.unavailable(SettingId::InputOptions), None);
}

/// The official writers refuse a PEQ or crossfeed range without OFF (`3er7:10495–10530`).
#[test]
fn keeps_off_in_the_peq_and_crossfeed_ranges() {
    let mut wire = connect(Sim { v243: Some([0, 0x06, 0xFF, 0x7F]), ..Sim::new() });
    let d = &mut wire.driver;
    assert_eq!(d.value(SettingId::PeqOptions), Some(0x06));
    assert!(matches!(d.set(SettingId::PeqOptions, 0x04), Err(Error::NotAllowed { .. })));
    assert_eq!(frames_of(&d.set(SettingId::CrossfeedOptions, 0x02).unwrap()), [(CMD_XFEED_OPTIONS, 0x03)]);
}

/// Unknown values keep the last known one, as the official tables drop them.
#[test]
fn ignores_values_the_official_app_does_not_know() {
    let mut wire = connect(Sim::new());
    let d = &mut wire.driver;
    assert_eq!(d.handle_input(0, &device_frame(CMD_LANGUAGE, 1, 1, 9)), vec![]);
    assert_eq!(d.value(SettingId::DeviceLanguage), Some(0));
    assert_eq!(
        d.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 1, 5)),
        vec![Update::Setting { id: SettingId::DigitalFilter, value: 5 }]
    );
    // A balance word reads as the official app reads it: signed, in steps of 5 within ±95.
    d.handle_input(0, &device_frame(CMD_BALANCE, 1, 1, (-120i32) as u32));
    assert_eq!(d.value(SettingId::Balance), Some(-95));
    // Another report id, or not a frame.
    assert_eq!(d.handle_input(1, &device_frame(CMD_PCM_FILTER, 1, 1, 1)), vec![]);
    assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
}

/// The PEQ switch and config as the official selector sends them (`setPeqEnabled`, `selectPeqConfig`,
/// `3er7:10853–10888`, `11441–11475`): the config first (120 ms) when it changes, then the switch.
#[test]
fn switches_the_peq_and_its_config_as_the_official_selector() {
    let mut wire = connect(Sim::new());
    let d = &mut wire.driver;
    let other = d.set(SettingId::EqPreset, 0).unwrap();
    assert_eq!(frames_of(&other), [(cmd::SWITCH_MCU_CONFIG, 0)]);
    assert_eq!(other[0].packet.data(), hex("22 33 20 01 01 11 0E 00 00 00 00 00 00 66 77 00"));
    assert_eq!(other[0].settle_ms, 120);
    assert!(d.set(SettingId::EqPreset, 0).unwrap().is_empty());
    let off = d.set(SettingId::EqEnabled, 0).unwrap();
    assert_eq!(off[0].packet.data(), hex("22 33 20 01 01 71 32 00 00 00 00 00 00 66 77 00"));
    // A late report of the old state is dropped.
    d.handle_input(0, &device_frame(CMD_PEQ_STATE, 1, 1, 1));
    assert_eq!(d.value(SettingId::EqEnabled), Some(0));
    // With the PEQ off, choosing a config turns it on with that config.
    assert_eq!(frames_of(&d.set(SettingId::EqPreset, 1).unwrap()), [(cmd::SWITCH_MCU_CONFIG, 1), (CMD_PEQ_STATE, 1)]);
    assert_eq!(d.value(SettingId::EqEnabled), Some(1));
    assert!(matches!(d.set(SettingId::EqPreset, 2), Err(Error::NotAllowed { .. })));
    assert!(d.choice_unavailable(SettingId::EqPreset, 2));
}

/// The official save (`savePeqConfigToDevice`, `3er7:12257–12383`; 27215 `w`): the config, preamps and switches,
/// then each band's ten values; every filter type the official editor offers.
#[test]
fn applies_an_eq_to_the_selected_config_as_the_official_app_saves_it() {
    let mut sim = Sim::new();
    sim.configs[1].bands_l[0] = peq::RawBand { enabled: true, filter: 4, gain: -10, freq_hz: 105, q: 7070 };
    sim.configs[1].bands_r[0] = sim.configs[1].bands_l[0];
    let mut wire = connect(sim);
    let mut eq = wire.driver.eq().unwrap();
    assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
    eq.preamp_db = -3.5;
    eq.bands[0].gain_db = -2.5;
    eq.bands[1] = EqBand::peaking(1000.0, 1.41, 3.0);
    eq.bands[2] = EqBand { filter: FilterType::HighPass, ..EqBand::peaking(80.0, 0.707, 0.0) };
    let requests = wire.driver.set_eq(&eq).unwrap();
    assert_eq!(sent(&requests[0]), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
    assert_eq!(requests.len(), 1 + 4 + 10 * peq::BANDS);
    assert_eq!(requests.last().unwrap().settle_ms, 10 + 20 + AFTER_SAVE_MS);
    // Band 1, left gain −2.5 dB, as the official writer sends it.
    assert_eq!(requests[5 + 2].packet.data(), hex("22 33 20 01 01 91 03 FF FF FF E7 00 00 66 77 00"));
    apply(&mut wire, requests);
    let stored = &wire.device.configs[1];
    assert_eq!(stored.preamp_l, 0x0156310D);
    assert_eq!(stored.bands_l[0], peq::RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
    assert_eq!(stored.bands_r[1], peq::RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 });
    assert_eq!(stored.bands_l[2].filter, 3);
    assert_eq!(stored.name, "Bass");
    assert!(!wire.frames().iter().any(|f| f.cmd == cmd::EQ_UI));
}

/// With the PEQ off the official app saves, then turns it off again (`3er7:12367–12371`).
#[test]
fn turns_the_peq_off_again_after_saving_with_it_off() {
    let mut wire = connect(Sim::new());
    {
        let requests = wire.driver.set(SettingId::EqEnabled, 0).unwrap();
        apply(&mut wire, requests);
    }
    let eq = wire.driver.eq().unwrap();
    let requests = wire.driver.set_eq(&eq).unwrap();
    assert_eq!(requests.len(), 1 + 4 + 10 * peq::BANDS + 1);
    assert_eq!(requests.last().unwrap().packet.data(), hex("22 33 20 01 01 71 32 00 00 00 00 00 00 66 77 00"));
    assert_eq!(requests.last().unwrap().settle_ms, AFTER_SAVE_MS);
}

#[test]
fn refuses_eqs_it_cannot_store() {
    let mut wire = connect(Sim::new());
    let d = &mut wire.driver;
    let eq = d.eq().unwrap();
    let mut loud = eq.clone();
    loud.preamp_db = 1.0;
    assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
    let mut wide = eq.clone();
    wide.bands[3].q = 25.0;
    assert!(matches!(d.set_eq(&wide), Err(Error::InvalidEq(_))));
    let mut band_pass = eq.clone();
    band_pass.bands[3].filter = FilterType::BandPass;
    assert!(matches!(d.set_eq(&band_pass), Err(Error::InvalidEq(_))));
}

#[test]
fn shows_a_config_with_separate_channels_read_only() {
    let mut sim = Sim::new();
    sim.configs[1].bands_r[0].gain = 10;
    let mut wire = connect(sim);
    assert_eq!(wire.driver.eq(), None);
    assert_eq!(wire.driver.value(SettingId::EqPreset), Some(1));
    assert!(warnings(&wire.updates).iter().any(|w| w.contains("EQ2")));
    let flat = DX5_II_EQ.default_eq();
    assert!(matches!(wire.driver.set_eq(&flat), Err(Error::InvalidEq(_))));
    wire.driver.set(SettingId::EqPreset, 0).unwrap();
    assert!(wire.driver.eq().is_some());
}

/// The official rename (`renamePeqConfig`, 27215 `w`): `0x110C`, 50 ms, `0x110D` × 4, 80 ms.
#[test]
fn renames_a_config_as_the_official_app() {
    let mut wire = connect(Sim::new());
    let requests = wire.driver.rename_eq_preset(1, "  Bass Boost Extra!!  ").unwrap();
    assert_eq!(
        requests.iter().map(|r| r.packet.data().to_vec()).collect::<Vec<_>>(),
        [
            hex("22 33 20 01 01 11 0C 00 00 00 01 00 00 66 77 00"),
            hex("22 33 20 04 00 11 0D 73 73 61 42 00 00 66 77 00"),
            hex("22 33 20 04 01 11 0D 6F 6F 42 20 00 00 66 77 00"),
            hex("22 33 20 04 02 11 0D 45 20 74 73 00 00 66 77 00"),
            hex("22 33 20 04 03 11 0D 00 00 74 78 00 00 66 77 00"),
        ]
    );
    assert_eq!(requests.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [50, 0, 0, 0, 80]);
    apply(&mut wire, requests);
    assert_eq!(wire.device.configs[1].name, "Bass Boost Ext");
    assert_eq!(wire.driver.eq_preset_name(1).as_deref(), Some("Bass Boost Ext"));
    // A clash gets "(1)"; an empty name the official fallback.
    assert_eq!(unique_name("devconfig1", &["devconfig1", "Bass"], Some("Bass"), "devconfig2"), "devconfig1(1)");
    assert_eq!(unique_name("   ", &["devconfig1", "Bass"], Some("Bass"), "devconfig2"), "devconfig2");
    assert_eq!(unique_name("Bass", &["devconfig1", "Bass"], Some("Bass"), "devconfig2"), "Bass");
}

/// The official create (`createPeqConfig`, `3er7:9424–9553`): read the list again (`0x1120`), then 74 words of a
/// copy of the selected config named "devconfigN", then its name; no `0x110E`.
#[test]
fn creates_a_config_as_the_official_app() {
    let mut wire = connect(Sim::new());
    assert_eq!(wire.driver.create_eq_preset_unavailable(), None);
    let requests = wire.driver.create_eq_preset().unwrap();
    assert_eq!(frames_of(&requests), [(cmd::AGREEMENT_CONFIG, 1)]);
    assert_eq!(wire.driver.create_eq_preset_unavailable(), Some("a new PEQ config is on its way"));
    let before = wire.sent.len();
    apply(&mut wire, requests);
    // The frames follow the fresh list, with the next heartbeat.
    beat(&mut wire);
    wire.wait(3000);
    let sent_frames = wire.frames()[before..].to_vec();
    let creates: Vec<&Frame> = sent_frames.iter().filter(|f| f.cmd == cmd::DOWNLOAD_SINGLE_CONFIG).collect();
    assert_eq!(creates.len(), 74);
    assert!(creates.iter().enumerate().all(|(i, f)| f.total == 74 && usize::from(f.cur) == i));
    assert!(!sent_frames.iter().any(|f| f.cmd == cmd::SWITCH_MCU_CONFIG));
    assert_eq!(sent_frames.iter().filter(|f| f.cmd == cmd::RENAME_CONFIG_NAME).count(), 4);
    let settles: Vec<u32> = wire.sent[before..]
        .iter()
        .filter(|(_, r)| sent(r).cmd == cmd::DOWNLOAD_SINGLE_CONFIG)
        .map(|(_, r)| r.settle_ms)
        .collect();
    assert_eq!((settles[9], settles[10], settles[73]), (20, 0, 120));
    assert_eq!(wire.device.configs.len(), 3);
    assert_eq!(wire.device.configs[2].name, "devconfig3");
    assert_eq!(wire.device.configs[2].bands_l, wire.device.configs[1].bands_l);
    assert_eq!(wire.driver.value(SettingId::EqPreset), Some(2));
    assert_eq!(wire.driver.eq_preset_name(2).as_deref(), Some("devconfig3"));
}

/// Clearing the Bluetooth pairing records: value 0, with the official question (`3er7:10330–10336`).
#[test]
fn clears_the_bluetooth_pairing_records_after_asking() {
    let mut wire = connect(Sim::new());
    assert_eq!(wire.driver.action_confirmation(ActionId::BtPairingClear, 0), Some(&BT_CLEAR_CONFIRM));
    let requests = wire.driver.act(ActionId::BtPairingClear, 0).unwrap();
    assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 71 39 00 00 00 00 00 00 66 77 00"));
    apply(&mut wire, requests);
    assert!(wire.driver.action_unavailable(ActionId::BtPairingClear).is_some());
    beat(&mut wire);
    assert_eq!(wire.driver.action_unavailable(ActionId::BtPairingClear), None);
}

/// Questions before the changes that reconnect the device or switch other equipment, and the expected reconnect of
/// a UAC switch (the official app has none for the DX5 II).
#[test]
fn asks_before_risky_changes() {
    let wire = connect(Sim::new());
    let d = &wire.driver;
    assert_eq!(d.confirmation(SettingId::UacMode, 0), Some(&UAC_CONFIRM));
    assert_eq!(d.reconnect_after(SettingId::UacMode, 0), Some(UAC_RECONNECT));
    assert_eq!(d.reconnect_after(SettingId::UacMode, 1), None);
    assert_eq!(d.confirmation(SettingId::LineOutMode, 1), Some(&LINE_DAC_CONFIRM));
    assert_eq!(d.confirmation(SettingId::LineOutMode, 0), None);
    assert_eq!(d.confirmation(SettingId::PowerTrigger, 1), Some(&POWER_TRIGGER_CONFIRM));
    assert_eq!(d.confirmation(SettingId::TriggerOutput, 1), Some(&TRIGGER_OUTPUT_CONFIRM));
    assert_eq!(d.confirmation(SettingId::DcDetectSensitivity, 0), Some(&DC_DETECT_CONFIRM));
    assert_eq!(d.confirmation(SettingId::Gain, 1), None);
}

#[test]
fn nothing_is_written_before_the_settings_are_read() {
    let mut d = DX5_II.open();
    assert_eq!(d.set(SettingId::Gain, 1), Err(Error::NotReady(SettingId::Gain)));
    assert_eq!(d.set_eq(&DX5_II_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
    assert_eq!(d.eq(), None);
    assert!(d.take_requests().is_empty());
    assert_eq!(d.unavailable(SettingId::Gain), Some("Checking the DX5 II firmware"));
}

/// The commands dacctl never sends, whatever is asked of it: factory reset, firmware update, device name, the
/// remote key execution, controller disable, USB serial, the left/right mask, the cloud preview, delete.
#[test]
fn never_sends_forbidden_commands() {
    let mut wire = connect(Sim { v243: Some([0, 0x7FF, 0xFF, 0x7F]), ..Sim::new() });
    let mut all: Vec<Request> = Vec::new();
    let d = &mut wire.driver;
    for spec in DX5_II.settings {
        let values: Vec<i32> = match spec.kind {
            SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
            SettingKind::Mask { bits, .. } => bits.iter().map(|c| c.value).collect(),
            SettingKind::Status(_) => vec![0, 1],
            SettingKind::Toggle => vec![0, 1],
            SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).collect(),
        };
        for v in values {
            if spec.id == SettingId::Power {
                continue;
            }
            if let Ok(r) = d.set(spec.id, v) {
                all.extend(r);
            }
        }
    }
    all.extend(d.set_eq(&DX5_II_EQ.default_eq()).unwrap());
    all.extend(d.keepalive().unwrap().requests);
    all.extend(d.close_requests());
    all.extend(d.rename_eq_preset(0, "x").unwrap());
    for id in [ActionId::SceneRecall, ActionId::SceneSave, ActionId::BtPairingClear] {
        all.extend(d.act(id, 0).unwrap_or_default());
    }
    all.extend(wire.sent.iter().map(|(_, r)| r.clone()));
    let forbidden = [
        0x710B, 0x712E, 0x7127, 0x7110, 0x7125, 0x7126, 0x7133, 0x7130, 0x7131, 0x110A, 0x110F, 0x1110, 0x1112, 0x111C,
        0x9E01,
    ];
    for f in all.iter().map(sent) {
        assert!(!forbidden.contains(&f.cmd), "sent {:04X}", f.cmd);
        // The preview state is only read.
        assert!(f.cmd != CMD_PEQ_PREVIEW_STATE || f.protocol_type == hid::READ_NACK);
    }
}

#[test]
fn groups_its_settings_as_the_official_screen() {
    let d = DX5_II.open();
    let mut named: Vec<SettingId> = d
        .sections()
        .iter()
        .flat_map(|s| s.items.iter())
        .filter_map(|i| if let SectionItem::Setting(id) = i { Some(*id) } else { None })
        .collect();
    named.extend([SettingId::EqEnabled, SettingId::EqPreset]);
    named.sort();
    let mut all: Vec<SettingId> = DX5_II.settings.iter().map(|s| s.id).collect();
    all.sort();
    assert_eq!(named, all);
    for action in d.actions() {
        assert!(d.sections().iter().any(|s| s.items.contains(&SectionItem::Action(action.id))));
    }
}

#[test]
fn converts_volumes_as_the_official_app() {
    assert_eq!(volume_value(-300, 0), 60);
    assert_eq!(volume_value(-995, 0), 198);
    assert_eq!(volume_value(0, 0), 0);
    assert_eq!(volume_value(-305, 1), 31);
    assert_eq!(volume_value(-990, 1), 99);
    assert_eq!(volume_tenths(60, 0), -300);
    assert_eq!(volume_tenths(250, 0), -990);
    assert_eq!(volume_tenths(31, 1), -310);
    assert_eq!(volume_tenths(150, 1), -990);
}
