//! TANCHJIM "TTGK" protocol: the WalkPlay-family HID protocol that the official TANCHJIM app speaks to its
//! TTGK devices (the app's own name, `TTGK_PROTOCOL_DEVICE`): STARGATE II, the SPACE II series, DSP M and
//! the USB DSP earphones and cables.
//!
//! Spec: `docs/protocols/tanchjim/ttgk.md`, model docs under `docs/protocols/tanchjim/`.
//!
//! Frames are output reports `0x4B` of 63 data bytes, zero-padded, as the official app sends them:
//! `[dir, cmd, len, data…]`, where `dir` is `0x80` to read and `0x01` to write. Replies are input reports
//! `0x4B` that start with `0x80 cmd`; writes get none. Like other WalkPlay devices, the device answers in
//! the buffer of the request, so only the bytes defined for each reply are read.
//!
//! The protocol differs from [`crate::devices::walkplay`] (NiceHCK) in its frame lengths, the EQ band
//! frame's length byte (`0x18`) and global gain byte, the 400 ms frame spacing and the save sequence. It
//! stays a module of its own so that the two can change apart.
//!
//! A model is a [`Profile`]: its [`DeviceModel`] (settings and EQ limits) and the queries the official app
//! sends it at connect ([`Query`]). Settings of other TTGK models get a [`Query`] variant, an arm in
//! [`TtgkDriver::handle_input`] and one in [`TtgkDriver::set`].
//!
//! The SPACE series (SPACE II, SPACE PRO, SPACE PRO AT) adds the DAC settings of the official app's
//! `Space2Command`: digital filter, output gain, DAC output mode and DRE, each one byte
//! ([`BYTE_SETTINGS`]), and the channel balance. Its volume is left out: the app follows every volume
//! change with a flash save (`01 04`), which dacctl's volume slider would send while it is dragged.

use crate::driver::{Driver, Error, Update};
use crate::eq::{Biquad, Eq, EqBand, EqSpec};
use crate::model::{DeviceModel, SettingId, SettingKind};
use crate::transport::{Packet, ReplyMatch, Request};

pub const REPORT_ID: u8 = 0x4B;
/// Data bytes of an output report, without the report id. The official app sends 64-byte frames that
/// start with the report id, zero-padded.
pub const FRAME_LEN: usize = 63;
/// The official app's global gain write is 35 bytes with the report id, not 64.
const DAC_WRITE_LEN: usize = 34;

const READ: u8 = 0x80;
const WRITE: u8 = 0x01;

// Commands. Names in comments are the official app's constants.
/// `CMD_SAVE_REG` (`01 01`), the second frame of the save sequence. NiceHCK calls it `SET_EQ_TO_FLASH`.
const CMD_SAVE_REG: u8 = 0x01;
/// Microphone gain (`CMD_GET_DIGITAL_ADC`, `saveADCCommand`).
const CMD_DIGITAL_ADC: u8 = 0x02;
/// EQ global gain (`cmdDACReadHeader`, `cmdDACWriteHeader`), whole dB.
const CMD_DAC: u8 = 0x03;
/// One EQ band (`cmdReadHeader`, `cmdWriteHeader`).
const CMD_EQ: u8 = 0x09;
/// `DSP_M_CMD_SAVE_REG` (`01 0A 04 00 00 FF FF`), the first frame of the save sequence. NiceHCK calls it
/// `EQ_DONE`.
const CMD_EQ_DONE: u8 = 0x0A;
/// `CMD_FIRMWARE_VERSION`.
const CMD_VERSION: u8 = 0x0C;
/// SPACE series: digital filter (`READ_FILTER`, `filterSettingCommand`).
const CMD_FILTER: u8 = 0x11;
/// SPACE series: channel balance (`READ_CHANNEL_BALANCE`, `channelBalanceSettingCommand`).
const CMD_CHANNEL_BALANCE: u8 = 0x16;
/// SPACE series: output gain (`READ_DAC_GAIN`, `setDacGainCommand`).
const CMD_GAIN: u8 = 0x19;
/// SPACE series: DAC output mode, Class AB or Class H (`READ_DAC_MODE`, `dacOutputModeSettingCommand`).
const CMD_DAC_MODE: u8 = 0x1D;
/// SPACE series: DRE optimization (`READ_DRE_STATE`, `setDreEnableCommand`).
const CMD_DRE: u8 = 0x32;

/// SPACE series settings held in one byte: read with `80 <cmd>`, answered in byte 3; written with
/// `01 <cmd> 01 <byte>`. The byte is the setting's value, except for DRE ([`byte_value`]).
pub const BYTE_SETTINGS: [(SettingId, u8); 4] = [
    (SettingId::DigitalFilter, CMD_FILTER),
    (SettingId::Gain, CMD_GAIN),
    (SettingId::AmpMode, CMD_DAC_MODE),
    (SettingId::Dre, CMD_DRE),
];

/// Channel numbers of the balance frames.
const LEFT: u8 = 0;
const RIGHT: u8 = 1;

/// Length bytes of the official app's frames.
const EQ_READ_LEN: u8 = 0x1F;
const EQ_WRITE_LEN: u8 = 0x18;

const REPLY_TIMEOUT_MS: u32 = 300;
const QUERY_RETRIES: u8 = 1;
/// After a reply, before the next query. The official app waits 400 ms after every frame, but each query
/// already waits for its reply here; devicePEQ read a real STARGATE II with 50 ms between queries.
const READ_GAP_MS: u32 = 20;
/// The official app's `UNIFIED_DELAY_TIME`, kept after every write.
const WRITE_GAP_MS: u32 = 400;
/// After a digital filter, output gain, DAC output mode or DRE write. The official app sends nothing
/// right after these; devicePEQ measured another WalkPlay device dropping writes for up to 600 ms after
/// such DAC settings, so dacctl waits as its WalkPlay driver does.
const DAC_SETTLE_MS: u32 = 700;

/// EQ band replies are read up to byte 35 (the preset number).
const EQ_REPLY_LEN: usize = 36;
/// Filter type byte the official app writes for a peaking band (its TTGK filter table: 1 low shelf,
/// 2 peaking, 3 high shelf, 4 low pass, 5 high pass). Its coefficients are always peaking ones.
const PEAKING: u8 = 2;
/// Preset number the official app writes with an EQ from its custom EQ editor.
pub const CUSTOM_EQ: u8 = 20;
/// Biquad coefficients are sent as signed Q2.30 fixed point.
const Q30: f64 = (1u64 << 30) as f64;
/// Longest version string read from a reply.
const VERSION_MAX_LEN: usize = 16;

/// A query the official app sends at connect. A profile lists them in the app's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// Firmware version (`80 0C`).
    Version,
    /// Every EQ band (`80 09 1F 00 <band>`), then the global gain (`80 03 02 00 00`), as the app's EQ read
    /// sends them.
    Eq,
    /// Microphone gain (`80 02`), for [`SettingId::MicGain`].
    MicGain,
    /// SPACE series: digital filter (`80 11`), for [`SettingId::DigitalFilter`].
    DigitalFilter,
    /// SPACE series: output gain (`80 19`), for [`SettingId::Gain`].
    Gain,
    /// SPACE series: DAC output mode (`80 1D`), for [`SettingId::AmpMode`].
    DacMode,
    /// SPACE series: DRE optimization (`80 32`), for [`SettingId::Dre`].
    Dre,
    /// SPACE series: channel balance, left then right (`80 16 02 00`, `80 16 02 01`), for
    /// [`SettingId::Balance`].
    Balance,
}

/// Position of a one-byte setting in [`BYTE_SETTINGS`].
fn byte_index(id: SettingId) -> Option<usize> {
    BYTE_SETTINGS.iter().position(|&(s, _)| s == id)
}

/// The setting value of a one-byte setting's device byte. DRE is inverted, as the official app reads and
/// writes it: `00` is on (`1`), `01` off (`0`); any other byte is no DRE state (`-1`, which no spec
/// accepts).
fn byte_value(id: SettingId, byte: u8) -> i32 {
    match (id, byte) {
        (SettingId::Dre, 0x00) => 1,
        (SettingId::Dre, 0x01) => 0,
        (SettingId::Dre, _) => -1,
        _ => i32::from(byte),
    }
}

/// The device byte of a one-byte setting's value (the inverse of [`byte_value`]).
fn value_byte(id: SettingId, value: i32) -> u8 {
    match id {
        SettingId::Dre => u8::from(value == 0),
        _ => value as u8,
    }
}

/// Per-channel gains `[left, right]` in whole dB for a balance value, as the official app sets them:
/// leaning right attenuates the left channel by `balance` dB and leaning left the right one.
fn balance_gains(balance: i32) -> [i32; 2] {
    if balance > 0 { [-balance, 0] } else { [0, balance] }
}

/// What differs between TTGK models. The EQ layout comes from [`DeviceModel::eq`].
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    /// Sent in this order at connect.
    pub queries: &'static [Query],
}

/// `bytes` zero-padded to `len`.
fn padded(bytes: &[u8], len: usize) -> Vec<u8> {
    let mut data = bytes.to_vec();
    data.resize(len, 0);
    data
}

/// A query frame, and its reply: `0x80 cmd` plus any `(offset, value)` bytes that tell replies to the same
/// command apart.
fn read(head: &[u8], extra: &[(usize, u8)]) -> Request {
    let mut bytes = vec![(0, READ), (1, head[1])];
    bytes.extend_from_slice(extra);
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data: padded(head, FRAME_LEN) },
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries: QUERY_RETRIES,
        settle_ms: READ_GAP_MS,
    }
}

/// A write of `len` data bytes. Writes get no reply.
fn write(head: &[u8], len: usize) -> Request {
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data: padded(head, len) },
        reply: None,
        timeout_ms: 0,
        retries: 0,
        settle_ms: WRITE_GAP_MS,
    }
}

/// A one-byte setting's write, `01 <cmd> 01 <byte>` in 63 bytes. The official app builds the digital
/// filter, gain and DAC output mode frames 66 bytes long (a padding string too many); its USB layer sends
/// the first 64 as the report and the two zero bytes left over as a vendor control request, which WebHID
/// cannot send and which carries nothing. dacctl sends the report only.
fn byte_write(cmd: u8, byte: u8) -> Request {
    Request { settle_ms: DAC_SETTLE_MS, ..write(&[WRITE, cmd, 0x01, byte], FRAME_LEN) }
}

/// The official app's save sequence (`saveReg`): `01 0A 04 00 00 FF FF`, then `01 01`, 400 ms apart. It
/// commits the values written before it to the device's flash.
fn save_requests() -> [Request; 2] {
    [write(&[WRITE, CMD_EQ_DONE, 0x04, 0x00, 0x00, 0xFF, 0xFF], FRAME_LEN), write(&[WRITE, CMD_SAVE_REG], FRAME_LEN)]
}

/// `Math.round` as the official app uses it: halves round up, also for negative numbers.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// One EQ band as the device stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StoredBand {
    freq_hz: u16,
    /// Q × 256.
    q: u16,
    /// dB × 256.
    gain: i16,
}

impl StoredBand {
    fn from_reply(r: &[u8]) -> StoredBand {
        StoredBand {
            freq_hz: u16::from_le_bytes([r[27], r[28]]),
            q: u16::from_le_bytes([r[29], r[30]]),
            gain: i16::from_le_bytes([r[31], r[32]]),
        }
    }

    /// The band as the official app reads it: Q rounded to hundredths and gain to tenths of a dB, the
    /// steps of its editor. The device keeps 1/256; the app computes coefficients from the rounded values
    /// (a real STARGATE II's coefficients match them, not the stored values).
    fn band(self) -> EqBand {
        let q = js_round(f64::from(self.q) / 256.0 * 100.0) / 100.0;
        let gain = js_round(f64::from(self.gain) / 256.0 * 10.0) / 10.0;
        EqBand::peaking(f64::from(self.freq_hz), q, gain)
    }
}

/// The 63-byte frame that writes one band, as the official app builds it: coefficients from the band as
/// given, frequency, Q and gain rounded to what the device stores (`round(x × 256)`), the peaking filter
/// type, and the preset number. Fails when a coefficient does not fit in Q2.30: the official app would
/// clamp it, and the device would get another filter.
fn band_frame(index: u8, band: &EqBand, preset: u8, sample_rate_hz: f64) -> Result<(Vec<u8>, StoredBand), String> {
    let filter = Biquad::peaking(band, sample_rate_hz);
    let coefficients = [filter.b[0], filter.b[1], filter.b[2], -filter.a[1], -filter.a[2]];
    let mut out = padded(&[WRITE, CMD_EQ, EQ_WRITE_LEN, 0x00, index, 0x00, 0x00], FRAME_LEN);
    for (k, c) in coefficients.into_iter().enumerate() {
        let v = js_round(c * Q30);
        if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&v) {
            return Err(format!(
                "band {}: filter is too strong for the device (lower the gain or raise the Q)",
                index + 1
            ));
        }
        out[7 + 4 * k..11 + 4 * k].copy_from_slice(&(v as i32).to_le_bytes());
    }
    let stored = StoredBand {
        freq_hz: band.freq_hz as u16,
        q: js_round(band.q * 256.0) as u16,
        gain: js_round(band.gain_db * 256.0) as i16,
    };
    out[27..29].copy_from_slice(&stored.freq_hz.to_le_bytes());
    out[29..31].copy_from_slice(&stored.q.to_le_bytes());
    out[31..33].copy_from_slice(&stored.gain.to_le_bytes());
    out[33] = PEAKING;
    // Byte 34 stays 00 (NiceHCK's devices keep the global gain there).
    out[35] = preset;
    Ok((out, stored))
}

/// Firmware version: ASCII from byte 3 up to the first `00` or `FF`, keeping only digits and dots. The
/// official app shows bytes 3 to 5 after a "V" ("V0.3" on a real STARGATE II).
fn parse_version(r: &[u8]) -> String {
    let text = r[3..].iter().take(VERSION_MAX_LEN).take_while(|&&b| b != 0x00 && b != 0xFF).map(|&b| b as char);
    text.filter(|c| c.is_ascii_digit() || *c == '.').collect()
}

/// Driver for TTGK devices.
#[derive(Debug)]
pub struct TtgkDriver {
    profile: &'static Profile,
    firmware: Option<String>,
    /// Microphone gain from the `DIGITAL_ADC` reply, in whole dB.
    mic_gain: Option<i8>,
    eq_bands: Vec<Option<StoredBand>>,
    /// EQ global gain from the `DAC` reply, in whole dB.
    preamp: Option<i8>,
    /// Preset number from the band replies.
    preset: Option<u8>,
    /// SPACE series: the device bytes of [`BYTE_SETTINGS`], in that order.
    bytes: [Option<u8>; BYTE_SETTINGS.len()],
    /// SPACE series: the gain of each channel `[left, right]` from the balance replies, in whole dB.
    channel_gain: [Option<i8>; 2],
}

impl TtgkDriver {
    pub fn new(profile: &'static Profile) -> Self {
        let bands = profile.model.eq.map_or(0, |eq| eq.bands);
        TtgkDriver {
            profile,
            firmware: None,
            mic_gain: None,
            eq_bands: vec![None; bands],
            preamp: None,
            preset: None,
            bytes: [None; BYTE_SETTINGS.len()],
            channel_gain: [None; 2],
        }
    }

    fn eq_spec(&self) -> Option<&'static EqSpec> {
        self.profile.model.eq
    }

    /// `[Update::Eq]` once the whole EQ is known.
    fn eq_updates(&self) -> Vec<Update> {
        if self.eq().is_some() { vec![Update::Eq] } else { Vec::new() }
    }

    fn range(&self, id: SettingId) -> Option<(i32, i32)> {
        match self.profile.model.setting(id)?.kind {
            SettingKind::Range { min, max, .. } => Some((min, max)),
            _ => None,
        }
    }

    fn supports(&self, id: SettingId) -> bool {
        self.profile.model.setting(id).is_some()
    }

    /// Microphone gain in whole dB, clamped to the model's range.
    fn mic_gain_db(&self) -> Option<i32> {
        let (min, max) = self.range(SettingId::MicGain)?;
        Some(i32::from(self.mic_gain?).clamp(min, max))
    }

    /// A one-byte setting's value, once read.
    fn byte_setting_value(&self, id: SettingId) -> Option<i32> {
        let i = byte_index(id)?;
        self.bytes[i].map(|byte| byte_value(id, byte))
    }

    /// Balance from both channel gains: `right - left` in whole dB, so a quieter left channel leans
    /// right, clamped to the model's range. `None` until both channels have been read.
    fn balance(&self) -> Option<i32> {
        let [Some(left), Some(right)] = self.channel_gain else { return None };
        let (min, max) = self.range(SettingId::Balance)?;
        Some((i32::from(right) - i32::from(left)).clamp(min, max))
    }
}

impl Driver for TtgkDriver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    fn init_requests(&self) -> Vec<Request> {
        let mut out = Vec::new();
        for query in self.profile.queries {
            match query {
                Query::Version => out.push(read(&[READ, CMD_VERSION], &[])),
                Query::Eq => {
                    for band in 0..self.eq_bands.len() as u8 {
                        out.push(read(&[READ, CMD_EQ, EQ_READ_LEN, 0x00, band], &[(4, band)]));
                    }
                    out.push(read(&[READ, CMD_DAC, 0x02, 0x00, 0x00], &[]));
                }
                Query::MicGain => out.push(read(&[READ, CMD_DIGITAL_ADC], &[])),
                Query::Balance => {
                    for channel in [LEFT, RIGHT] {
                        out.push(read(&[READ, CMD_CHANNEL_BALANCE, 0x02, channel], &[(3, channel)]));
                    }
                }
                Query::DigitalFilter => out.push(read(&[READ, CMD_FILTER], &[])),
                Query::Gain => out.push(read(&[READ, CMD_GAIN], &[])),
                Query::DacMode => out.push(read(&[READ, CMD_DAC_MODE], &[])),
                Query::Dre => out.push(read(&[READ, CMD_DRE], &[])),
            }
        }
        out
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        if report_id != REPORT_ID || r.len() < 4 || r[0] != READ {
            return Vec::new();
        }
        match r[1] {
            CMD_VERSION => {
                let version = parse_version(r);
                if version.is_empty() {
                    return Vec::new();
                }
                self.firmware = Some(version.clone());
                vec![Update::Firmware(version)]
            }
            // A Q of 0 is the official app's sign of a bad read ("EQ exception"): it reads the EQ again. The
            // band stays unknown here, so the EQ cannot be written until a read gives a usable band.
            CMD_EQ if r.len() >= EQ_REPLY_LEN && (r[4] as usize) < self.eq_bands.len() => {
                let band = StoredBand::from_reply(r);
                if band.q == 0 {
                    return Vec::new();
                }
                self.eq_bands[r[4] as usize] = Some(band);
                self.preset = Some(r[35]);
                self.eq_updates()
            }
            // Whole dB in byte 4, as the official app reads it. The device writes bytes 3 to 6 (dB × 256 as
            // a 32-bit value, seen on a real STARGATE II); the app and dacctl only write whole dB.
            CMD_DAC if self.eq_spec().is_some() && r.len() >= 5 => {
                self.preamp = Some(r[4] as i8);
                self.eq_updates()
            }
            // Whole dB in byte 4, as the official app reads it and writes it.
            CMD_DIGITAL_ADC if self.supports(SettingId::MicGain) && r.len() >= 5 => {
                self.mic_gain = Some(r[4] as i8);
                self.mic_gain_db().map(|value| Update::Setting { id: SettingId::MicGain, value }).into_iter().collect()
            }
            // Channel in byte 3. The gain is whole dB in byte 5: the official app writes dB × 256 little
            // endian in bytes 4..5 and reads bytes 5..6 as one big-endian number ÷ 256, which gives the
            // whole dB only if byte 5 holds them (byte 6 stays 00 from the zero-padded query). A WalkPlay
            // device (NiceHCK Octave) answers its balance query the same way, byte 5 only. Fractions are
            // never written (the app's balance moves in 1 dB steps for TTGK devices).
            CMD_CHANNEL_BALANCE if self.supports(SettingId::Balance) && r.len() >= 6 && r[3] <= RIGHT => {
                self.channel_gain[r[3] as usize] = Some(r[5] as i8);
                self.balance().map(|value| Update::Setting { id: SettingId::Balance, value }).into_iter().collect()
            }
            // A one-byte setting, in byte 3 as the official app reads it. A value the model does not
            // offer leaves the setting unknown (and unwritable).
            cmd => {
                let Some(i) = BYTE_SETTINGS.iter().position(|&(_, c)| c == cmd) else { return Vec::new() };
                let id = BYTE_SETTINGS[i].0;
                let value = byte_value(id, r[3]);
                if !self.profile.model.setting(id).is_some_and(|spec| spec.accepts(value)) {
                    return Vec::new();
                }
                self.bytes[i] = Some(r[3]);
                vec![Update::Setting { id, value }]
            }
        }
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = self.profile.model.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        match id {
            // As the official app's microphone screen writes it (`saveDigitalAdc`): the gain in whole dB,
            // then the save sequence, which writes the device's flash. Only once the gain has been read.
            SettingId::MicGain => {
                self.mic_gain.ok_or(Error::NotReady(id))?;
                let db = value as i8;
                self.mic_gain = Some(db);
                let mut requests = vec![write(&[WRITE, CMD_DIGITAL_ADC, 0x02, 0x00, db as u8], FRAME_LEN)];
                requests.extend(save_requests());
                Ok(requests)
            }
            // As the official app's balance slider writes it (`changeBalance`): both channels, dB × 256
            // little endian, the attenuated one negative; left then right, or right then left when
            // centring. No save frame. Only once both channels have been read.
            SettingId::Balance => {
                if self.channel_gain.contains(&None) {
                    return Err(Error::NotReady(id));
                }
                let gains = balance_gains(value);
                let order = if value == 0 { [RIGHT, LEFT] } else { [LEFT, RIGHT] };
                Ok(order
                    .into_iter()
                    .map(|channel| {
                        let db = gains[channel as usize];
                        self.channel_gain[channel as usize] = Some(db as i8);
                        let [lo, hi] = ((db * 256) as i16).to_le_bytes();
                        write(&[WRITE, CMD_CHANNEL_BALANCE, 0x04, channel, lo, hi], FRAME_LEN)
                    })
                    .collect())
            }
            // A one-byte setting, as the official app's device screen writes it: one frame, no save frame.
            // Only once the setting has been read.
            id => {
                let i = byte_index(id).ok_or(Error::Unsupported(id))?;
                self.bytes[i].ok_or(Error::NotReady(id))?;
                let byte = value_byte(id, value);
                self.bytes[i] = Some(byte);
                Ok(vec![byte_write(BYTE_SETTINGS[i].1, byte)])
            }
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        match id {
            SettingId::MicGain => self.mic_gain_db(),
            SettingId::Balance => self.balance(),
            id => self.byte_setting_value(id),
        }
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        self.eq_spec()?;
        let bands = self.eq_bands.iter().map(|b| b.map(StoredBand::band)).collect::<Option<Vec<_>>>()?;
        Some(Eq { preamp_db: f64::from(self.preamp?), bands, preset: self.preset })
    }

    /// Writes every band and the global gain, then saves, as the official app applies an EQ: each frame
    /// 400 ms after the previous one. This writes the device's flash every time. Only once the whole EQ has
    /// been read.
    ///
    /// The preset number written is `eq.preset` when given (the official app never reads it back; dacctl
    /// uses it to recognise its user presets). Without one, an EQ equal to an official preset gets that
    /// preset's number and anything else [`CUSTOM_EQ`], as from the official custom EQ editor.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.eq_spec().ok_or(Error::NoEq)?;
        spec.validate(eq).map_err(Error::InvalidEq)?;
        self.eq().ok_or(Error::EqNotReady)?;
        let preset = eq.preset.unwrap_or_else(|| spec.matching_preset(eq).map_or(CUSTOM_EQ, |p| p.device_index));
        let preamp = js_round(eq.preamp_db) as i8;

        let mut requests = Vec::new();
        let mut stored = Vec::new();
        for (i, band) in eq.bands.iter().enumerate() {
            // The device stores whole hertz; Q and gain keep their full value for the coefficients.
            let band = EqBand { freq_hz: js_round(band.freq_hz), ..*band };
            let (frame, raw) = band_frame(i as u8, &band, preset, spec.sample_rate_hz).map_err(Error::InvalidEq)?;
            requests.push(write(&frame, FRAME_LEN));
            stored.push(Some(raw));
        }
        requests.push(write(&[WRITE, CMD_DAC, 0x02, 0x00, preamp as u8], DAC_WRITE_LEN));
        requests.extend(save_requests());
        self.eq_bands = stored;
        self.preamp = Some(preamp);
        self.preset = Some(preset);
        Ok(requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::tanchjim::stargate_ii::STARGATE_II;

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// A 63-byte frame or input report: `head`, then zeros.
    fn frame(head: &[u8]) -> Vec<u8> {
        padded(head, FRAME_LEN)
    }

    // Expected frames below are what the official app (TANCHJIM 2.5.8) sends for the same input, worked
    // out from its frame strings and algorithms (docs/protocols/tanchjim/ttgk.md).

    #[test]
    fn init_queries_match_the_official_app() {
        let d = STARGATE_II.open();
        let mut expected = vec![frame(&[0x80, 0x0C])];
        expected.extend((0..8).map(|i| frame(&[0x80, 0x09, 0x1F, 0x00, i])));
        expected.push(frame(&[0x80, 0x03, 0x02, 0x00, 0x00]));
        expected.push(frame(&[0x80, 0x02]));
        let requests = d.init_requests();
        assert_eq!(data(&requests), expected);
        for r in &requests {
            assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
            assert_eq!(r.packet.data().len(), 63);
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (300, 1, 20));
        }
    }

    // Replies below are from a real STARGATE II, firmware 0.3 (devicePEQ capture
    // `walkplay_schemeno15_tanchjim_stargate_ii.json`, community, 2026-05-03). devicePEQ sent its own,
    // shorter queries, so byte 2 of the replies (the query's byte 2) and the bytes after the reply's fields
    // may differ from what the official app's queries would leave there.

    const REAL_VERSION: &str = "80 0C 00 30 2E 33 00 00";
    const REAL_BANDS: [&str; 8] = [
        "80 09 00 00 00 00 00 00 00 00 40 6C C9 49 82 0A E7 B6 3D 94 36 B6 7D F6 18 49 C2 64 00 2E 00 00 00 02 00 65",
        "80 09 00 00 01 00 00 70 3A BA 3F 40 C0 13 81 95 46 34 3F C0 3F EC 7E FB 7E 11 C1 B4 00 00 01 CD F9 02 00 65",
        "80 09 00 00 02 00 00 2A 96 FA 3F 74 6E 7E 80 B5 5D 8A 3F 8C 91 81 7F 21 0C 7B C0 DC 00 00 02 33 FF 02 00 65",
        "80 09 00 00 03 00 00 EC 4D C5 3F CF A8 E6 81 4D 54 65 3E 31 57 19 7E C7 5D D5 C1 F4 01 4D 01 80 FD 02 00 65",
        "80 09 00 00 04 00 00 98 F4 F1 42 37 F5 9B 83 8C CE C1 39 C9 0A 64 7C DC 3C 4C C3 38 04 CD 00 E6 08 02 00 65",
        "80 09 00 00 05 00 00 96 3B 14 3E FB 6A E0 87 24 0B 47 3B 05 95 1F 78 46 B9 A4 C6 84 08 00 02 80 F8 02 00 65",
        "80 09 00 00 06 00 00 00 00 00 40 01 95 6B 80 15 1E 95 3F FF 6A 94 7F EB E1 6A C0 64 00 00 01 00 00 02 00 65",
        "80 09 00 00 07 00 00 00 00 00 40 01 95 6B 80 15 1E 95 3F FF 6A 94 7F EB E1 6A C0 64 00 00 01 00 00 02 00 65",
    ];
    /// Global gain -8 dB. Bytes from 10 on are left over from the band 7 reply.
    const REAL_PREAMP: &str =
        "80 03 02 00 F8 FF FF 00 00 00 40 01 95 6B 80 15 1E 95 3F FF 6A 94 7F EB E1 6A C0 64 00 00 01 00 00 02 00 65";

    fn stargate_with_real_eq() -> Box<dyn Driver> {
        let mut d = STARGATE_II.open();
        for band in REAL_BANDS {
            d.handle_input(REPORT_ID, &frame(&hex(band)));
        }
        d.handle_input(REPORT_ID, &frame(&hex(REAL_PREAMP)));
        d
    }

    #[test]
    fn replies_match_their_own_query() {
        let requests = STARGATE_II.open().init_requests();
        let band3 = frame(&hex(REAL_BANDS[3]));
        let matching: Vec<_> = requests.iter().filter(|r| r.is_reply(REPORT_ID, &band3)).collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].packet.data()[..5], [0x80, 0x09, 0x1F, 0x00, 3]);

        let version = frame(&hex(REAL_VERSION));
        assert!(requests[0].is_reply(REPORT_ID, &version));
        assert!(!requests[0].is_reply(0x01, &version));
        assert!(requests[9].is_reply(REPORT_ID, &frame(&hex(REAL_PREAMP))));
        assert!(requests[10].is_reply(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0x00])));
        assert!(!requests[10].is_reply(REPORT_ID, &frame(&hex(REAL_PREAMP))));
    }

    #[test]
    fn firmware_version_from_real_reply() {
        let mut d = STARGATE_II.open();
        assert_eq!(d.handle_input(REPORT_ID, &frame(&hex(REAL_VERSION))), vec![Update::Firmware("0.3".into())]);
        assert_eq!(d.firmware(), Some("0.3"));
    }

    #[test]
    fn eq_from_real_replies() {
        let mut d = STARGATE_II.open();
        for band in REAL_BANDS {
            assert!(d.handle_input(REPORT_ID, &frame(&hex(band))).is_empty());
        }
        assert_eq!(d.eq(), None);
        assert_eq!(d.handle_input(REPORT_ID, &frame(&hex(REAL_PREAMP))), vec![Update::Eq]);
        let pk = EqBand::peaking;
        assert_eq!(
            d.eq(),
            Some(Eq {
                preamp_db: -8.0,
                bands: vec![
                    pk(100.0, 0.18, 0.0),
                    pk(180.0, 1.0, -6.2),
                    pk(220.0, 2.0, -0.8),
                    pk(500.0, 1.3, -2.5),
                    pk(1080.0, 0.8, 8.9),
                    pk(2180.0, 2.0, -7.5),
                    pk(100.0, 1.0, 0.0),
                    pk(100.0, 1.0, 0.0),
                ],
                preset: Some(0x65),
            })
        );
    }

    /// The device stored the coefficients of the bands' rounded values (-6.2 dB, not -1587/256), so
    /// writing the EQ back as read gives the same bytes.
    #[test]
    fn band_frames_reproduce_the_real_device_bytes() {
        let mut d = stargate_with_real_eq();
        let requests = d.set_eq(&d.eq().unwrap()).unwrap();
        for (i, band) in REAL_BANDS.iter().enumerate() {
            let frame = requests[i].packet.data();
            assert_eq!(frame.len(), 63);
            assert_eq!(&frame[..7], &[0x01, 0x09, 0x18, 0x00, i as u8, 0x00, 0x00]);
            // Coefficients, frequency, Q, gain, filter type, 00 and the preset number as the device stores them.
            assert_eq!(&frame[7..36], &hex(band)[7..36], "band {i}");
            assert!(frame[36..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn eq_apply_sequence_matches_the_official_app() {
        let mut d = stargate_with_real_eq();
        let mut eq = d.eq().unwrap();
        eq.preamp_db = -3.0;
        eq.bands[4].gain_db = 2.5;
        eq.preset = None;
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests.len(), 11);
        assert!(requests.iter().all(|r| r.reply.is_none() && r.settle_ms == 400));
        // Band 4: 1080 Hz, Q 0.8, +2.5 dB, peaking, the custom EQ's preset number 20.
        assert_eq!(requests[4].packet.data()[27..36], [0x38, 0x04, 0xCD, 0x00, 0x80, 0x02, 0x02, 0x00, 0x14]);
        // The global gain frame is 34 data bytes, as the official app sends it.
        let mut dac = vec![0x01, 0x03, 0x02, 0x00, 0xFD];
        dac.resize(34, 0);
        assert_eq!(
            data(&requests[8..]),
            vec![dac, frame(&[0x01, 0x0A, 0x04, 0x00, 0x00, 0xFF, 0xFF]), frame(&[0x01, 0x01])]
        );
        assert_eq!(d.eq().unwrap().preamp_db, -3.0);
        assert_eq!(d.eq().unwrap().bands[4].gain_db, 2.5);
        assert_eq!(d.eq().unwrap().preset, Some(CUSTOM_EQ));
    }

    #[test]
    fn eq_preset_number_is_written_as_given_or_custom() {
        let preset_byte = |d: &mut Box<dyn Driver>, eq: &Eq| d.set_eq(eq).unwrap()[0].packet.data()[35];
        let mut d = stargate_with_real_eq();
        let read = d.eq().unwrap();
        // The device's own number, kept when the EQ read is written back.
        assert_eq!(preset_byte(&mut d, &read), 0x65);
        // A dacctl user preset's number.
        assert_eq!(preset_byte(&mut d, &Eq { preset: Some(33), ..read.clone() }), 33);
        assert_eq!(d.eq().unwrap().preset, Some(33));
        // No number: the official custom EQ's.
        assert_eq!(preset_byte(&mut d, &read.clone_without_preset()), 20);
    }

    #[test]
    fn nothing_is_written_before_it_is_read() {
        let flat = STARGATE_II.eq.unwrap().default_eq();
        let mut d = STARGATE_II.open();
        assert_eq!(d.set_eq(&flat), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::MicGain, 3), Err(Error::NotReady(SettingId::MicGain)));
        // Every band but no global gain yet.
        for band in REAL_BANDS {
            d.handle_input(REPORT_ID, &frame(&hex(band)));
        }
        assert_eq!(d.set_eq(&flat), Err(Error::EqNotReady));
        // The global gain but one band missing.
        let mut d = STARGATE_II.open();
        for band in &REAL_BANDS[1..] {
            d.handle_input(REPORT_ID, &frame(&hex(band)));
        }
        d.handle_input(REPORT_ID, &frame(&hex(REAL_PREAMP)));
        assert_eq!(d.set_eq(&flat), Err(Error::EqNotReady));
        d.handle_input(REPORT_ID, &frame(&hex(REAL_BANDS[0])));
        assert!(d.set_eq(&flat).is_ok());
    }

    #[test]
    fn a_band_with_q_zero_stays_unknown() {
        let mut d = STARGATE_II.open();
        let mut bad = hex(REAL_BANDS[0]);
        bad[29] = 0;
        bad[30] = 0;
        assert!(d.handle_input(REPORT_ID, &frame(&bad)).is_empty());
        for band in &REAL_BANDS[1..] {
            d.handle_input(REPORT_ID, &frame(&hex(band)));
        }
        d.handle_input(REPORT_ID, &frame(&hex(REAL_PREAMP)));
        assert_eq!(d.eq(), None);
    }

    #[test]
    fn eq_writes_are_checked() {
        let flat = STARGATE_II.eq.unwrap().default_eq();
        let mut d = stargate_with_real_eq();
        let before = d.eq();
        let mut eq = flat.clone();
        eq.bands.pop();
        assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))));
        // The official app's limits: ±10 dB, Q 0.1 to 5, global gain -8 to +4 dB.
        let changes: [fn(&mut Eq); 5] = [
            |eq: &mut Eq| eq.bands[0].gain_db = 10.5,
            |eq: &mut Eq| eq.bands[0].q = 5.5,
            |eq: &mut Eq| eq.bands[0].q = 0.05,
            |eq: &mut Eq| eq.preamp_db = 5.0,
            |eq: &mut Eq| eq.preamp_db = -9.0,
        ];
        for change in changes {
            let mut eq = flat.clone();
            change(&mut eq);
            assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))), "{eq:?}");
        }
        // In range, but the coefficients would not fit in Q2.30.
        let mut eq = flat.clone();
        eq.bands[7] = EqBand::peaking(20_000.0, 0.1, 10.0);
        assert_eq!(
            d.set_eq(&eq),
            Err(Error::InvalidEq("band 8: filter is too strong for the device (lower the gain or raise the Q)".into()))
        );
        // A rejected write leaves the known state alone.
        assert_eq!(d.eq(), before);
    }

    /// The official app formats Q and gain as a fraction byte and a whole byte from 32-bit floats (negative
    /// gains as `256 - |gain|`). For every value its editor offers, that is `round(x × 256)` as 16 bits
    /// little endian, the encoding dacctl uses.
    #[test]
    fn q_and_gain_bytes_match_the_official_apps_formatting() {
        // Java `Math.round(float)`.
        let round = |x: f32| (x + 0.5).floor() as i32;
        let app_gain = |text: &str| -> [u8; 2] {
            if let Some(magnitude) = text.strip_prefix('-') {
                let f = 256.0f32 - magnitude.parse::<f32>().unwrap();
                let whole = f as i32;
                let fraction = f - whole as f32;
                let fraction = if fraction == 0.0 { 0 } else { round(fraction * 256.0) };
                [fraction as u8, whole as u8]
            } else {
                let f = text.parse::<f32>().unwrap();
                let whole = f as i32;
                [round((f - whole as f32) * 256.0) as u8, whole as u8]
            }
        };
        for tenths in -100..=100 {
            let gain = f64::from(tenths) / 10.0;
            let text = if tenths % 10 == 0 { format!("{}", tenths / 10) } else { format!("{gain:.1}") };
            let ours = (js_round(gain * 256.0) as i16).to_le_bytes();
            assert_eq!(app_gain(&text), ours, "gain {text}");
        }
        for hundredths in 10..=500 {
            let q = f64::from(hundredths) / 100.0;
            let f = format!("{q}").parse::<f32>().unwrap();
            let whole = f as i32;
            let app = [round((f - whole as f32) * 256.0) as u8, whole as u8];
            assert_eq!(app, (js_round(q * 256.0) as u16).to_le_bytes(), "Q {q}");
        }
    }

    #[test]
    fn mic_gain_read_and_write() {
        let mut d = STARGATE_II.open();
        assert_eq!(d.value(SettingId::MicGain), None);
        // Whole dB in byte 4. (Reply layout assumed like the global gain's; no real capture yet.)
        assert_eq!(
            d.handle_input(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0xFD, 0xFF, 0xFF])),
            vec![Update::Setting { id: SettingId::MicGain, value: -3 }]
        );
        let requests = d.set(SettingId::MicGain, 15).unwrap();
        assert_eq!(
            data(&requests),
            vec![
                frame(&[0x01, 0x02, 0x02, 0x00, 0x0F]),
                frame(&[0x01, 0x0A, 0x04, 0x00, 0x00, 0xFF, 0xFF]),
                frame(&[0x01, 0x01]),
            ]
        );
        assert!(requests.iter().all(|r| r.reply.is_none() && r.settle_ms == 400));
        assert_eq!(d.value(SettingId::MicGain), Some(15));
        assert_eq!(data(&d.set(SettingId::MicGain, -15).unwrap())[0], frame(&[0x01, 0x02, 0x02, 0x00, 0xF1]));
        // The official app's range is -15 to +15 dB.
        assert_eq!(d.set(SettingId::MicGain, 16), Err(Error::OutOfRange { id: SettingId::MicGain, value: 16 }));
        assert_eq!(d.set(SettingId::Volume, 10), Err(Error::Unsupported(SettingId::Volume)));
        // A value outside the range reads back clamped.
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0xE0]));
        assert_eq!(d.value(SettingId::MicGain), Some(-15));
    }

    #[test]
    fn other_reports_are_ignored() {
        let mut d = STARGATE_II.open();
        // A media key report and another vendor report.
        assert!(d.handle_input(0x03, &[0x01]).is_empty());
        assert!(d.handle_input(0x01, &frame(&hex(REAL_VERSION))).is_empty());
        // Write frames, short reports and unknown commands.
        assert!(d.handle_input(REPORT_ID, &frame(&[0x01, 0x02, 0x02, 0x00, 0x05])).is_empty());
        assert!(d.handle_input(REPORT_ID, &[0x80, 0x0C]).is_empty());
        assert!(d.handle_input(REPORT_ID, &frame(&[0x80, 0x0E, 0x00, 0x00, 0x80, 0x40])).is_empty());
        assert!(d.handle_input(REPORT_ID, &hex(REAL_BANDS[0])[..30]).is_empty());
        // A band index the model does not have.
        let mut band8 = hex(REAL_BANDS[0]);
        band8[4] = 8;
        assert!(d.handle_input(REPORT_ID, &frame(&band8)).is_empty());
        assert_eq!((d.firmware(), d.value(SettingId::MicGain), d.eq()), (None, None, None));
    }

    /// Only the commands the official app sends to a STARGATE II outside its firmware update screen. The
    /// chip id (`80 0E`), memory access (`80 0D`, `01 0D`) and bootloader (`01 FF`) commands are never built.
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
        let mut d = stargate_with_real_eq();
        d.handle_input(REPORT_ID, &frame(&[0x80, 0x02, 0x02, 0x00, 0x00]));
        let mut requests = d.init_requests();
        requests.extend(d.set_eq(&d.eq().unwrap()).unwrap());
        requests.extend(d.set(SettingId::MicGain, 1).unwrap());
        for r in &requests {
            assert_eq!(r.packet.report_id(), REPORT_ID);
            assert!(allowed.contains(&[r.packet.data()[0], r.packet.data()[1]]), "{:02X?}", r.packet.data());
        }
    }
}
