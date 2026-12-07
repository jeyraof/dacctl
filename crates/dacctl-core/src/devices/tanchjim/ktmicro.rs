//! TANCHJIM "DSP" earphones on KT Micro chips: the register protocol the official TANCHJIM app speaks to its
//! DSP devices (the app's `DSP_DEVICE_TYPES`, internally "FeiFan protocol"): ONE DSP, ZERO DSP, TANYA DSP,
//! ZERO ULTIMA, BUNNY, FISSION, FISSION Rational HiFi Edition, EA FORCE, FOLA, ORIGIN Lost Manor and DSP S.
//!
//! Spec: `docs/protocols/tanchjim/ktmicro.md`. The models are in [`super::dsp_earphones`].
//!
//! Frames are output reports `0x4B` of 10 data bytes, as the official app sends them:
//! `<register> 00 00 00 <op> 00 <d0> <d1> <d2> <d3>`, where `op` is `52` to read and `57` to write. A read
//! reply echoes the register in byte 0 and `52` in byte 4, with the value in bytes 6 to 9. Every write gets a
//! reply with `57` in byte 4, but some devices put a counter in byte 0 instead of the register (a real ONE
//! DSP), so write replies are matched on byte 4 alone. The commit (`00 00 00 00 53 …`, the app's
//! `CMD_SAVE_REG`) gets a reply with `53` in byte 4.
//!
//! **Only the registers the official app uses are ever addressed:** the EQ bands (`0x26` to `0x2F`) and the
//! microphone gain (`0x65`), plus the commit. Frames are built from [`Register`], which can name nothing
//! else, and the driver takes EQ and microphone values only, never register numbers. Nothing is written
//! before it has been read, and every computed value is range-checked before a frame is built.

use crate::driver::{Driver, Error, Update};
use crate::eq::{Eq, EqBand, EqSpec, FilterType, Limits};
use crate::model::{DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{HidFilter, Packet, ReplyMatch, Request};

use super::VENDOR_ID_KTMICRO;

pub const REPORT_ID: u8 = 0x4B;
/// Data bytes of every output report, without the report id. The official app sends 11-byte frames that
/// start with the report id.
pub const FRAME_LEN: usize = 10;

/// Operation byte (byte 4) of a read (`R`).
const OP_READ: u8 = 0x52;
/// Operation byte of a write (`W`).
const OP_WRITE: u8 = 0x57;
/// Operation byte of the commit (`S`): the app's `CMD_SAVE_REG`, `00 00 00 00 53 00 00 00 00 00`.
const OP_COMMIT: u8 = 0x53;

/// EQ bands. Band `n` keeps its gain and frequency in register `0x26 + 2n` and its Q and filter type in
/// `0x27 + 2n`.
pub const BANDS: usize = 5;
const EQ_FIRST_REGISTER: u8 = 0x26;
/// The microphone gain register (the app's "digital ADC").
const MIC_REGISTER: u8 = 0x65;

/// The official app's `UNIFIED_DELAY_TIME`, kept after every write and after the commit.
const WRITE_GAP_MS: u32 = 400;
/// After a read reply, before the next read. The official app waits 400 ms after every frame, but each read
/// here already waits for its reply, and devicePEQ read real ONE DSP, BUNNY and FISSION devices back to
/// back.
const READ_GAP_MS: u32 = 20;
/// How long to wait for a read or write reply. The official app blocks up to 5 s on every reply; devicePEQ
/// waits 1 s.
const REPLY_TIMEOUT_MS: u32 = 1000;
/// The commit may write flash: wait as long as the official app does, and never resend it.
const COMMIT_TIMEOUT_MS: u32 = 5000;

/// Picker and identification filters of the KT Micro models: the KT Micro PIDs seen on real TANCHJIM DSP
/// earphones (devicePEQ captures: ONE DSP `0x0111`, BUNNY `0x1112`, FISSION `0x1119`). The official app
/// tells the models apart by USB product string alone, and the same PID can belong to other brands' KT
/// Micro devices (Kiwi Ears' Allegro family also uses `0x0111`), so every model is identified by product
/// string under these filters and no model claims a PID. A vendor-wide filter would also cover FiiO's
/// firmware repair device (`31B2:FFF8`, `fiio::NEVER_OPEN`), which no picker filter may offer.
pub const NAME_FILTERS: &[HidFilter] = &[
    HidFilter::product(VENDOR_ID_KTMICRO, 0x0111),
    HidFilter::product(VENDOR_ID_KTMICRO, 0x1112),
    HidFilter::product(VENDOR_ID_KTMICRO, 0x1119),
];

/// Microphone gain as the official app's Microphone Gain screen offers it for these devices: whole dB,
/// −60 to +12 (`MicrophoneGainSetActivity`, non-TTGK range). Written when the slider is released, with the
/// commit.
pub const MIC_GAIN: SettingSpec = SettingSpec {
    id: SettingId::MicGain,
    label: "Microphone Gain",
    kind: SettingKind::Range { min: -60, max: 12, step: 1 },
    unit: Unit::DB,
};

/// Settings of the models whose official app page shows the Microphone Gain screen.
pub const WITH_MICROPHONE: &[SettingSpec] = &[MIC_GAIN];
/// Settings of the models the app lists in `DeviceInfoHelper.NO_MICROPHONE`.
pub const WITHOUT_MICROPHONE: &[SettingSpec] = &[];

const fn band(freq_hz: f64, q: f64) -> EqBand {
    EqBand::peaking(freq_hz, q, 0.0)
}

/// dacctl's flat setting: the frequencies and Qs of the official app's built-in default EQ for these devices
/// (`EQ_DEFAULT_SOUND_EFFECTS`, which the app itself never applies), with every gain at 0 dB and peaking
/// filters. Every frequency is even, so the models that store half the frequency keep it exactly.
const FLAT: &[EqBand] = &[band(30.0, 0.3), band(200.0, 0.5), band(1300.0, 2.0), band(1800.0, 0.7), band(7700.0, 0.5)];

/// The filter shapes the official app's EQ editor offers for these devices, all of which it writes:
/// peaking, low and high shelf, low and high pass (its `FEI_FAN` table, see [`filter_byte`]).
const FILTER_TYPES: &[FilterType] =
    &[FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf, FilterType::LowPass, FilterType::HighPass];

/// EQ limits of the official app's editor for these devices (`CustomizeEffectsActivity` defaults): 30 to
/// 20000 Hz in whole hertz, ±12 dB and Q 0.1 to 10 with one decimal. The devices have no global gain.
/// The device computes its own filters; the sample rate is only for drawing the response, the one the app
/// draws its filter curves with.
const fn eq_spec(freq_step_hz: f64) -> EqSpec {
    EqSpec {
        bands: BANDS,
        freq_hz: Limits { min: 30.0, max: 20_000.0, step: freq_step_hz },
        gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
        q: Limits { min: 0.1, max: 10.0, step: 0.1 },
        preamp_db: Limits { min: 0.0, max: 0.0, step: 1.0 },
        sample_rate_hz: 44_100.0,
        default_bands: FLAT,
        // Official, community and game EQs come from TANCHJIM's server.
        presets: &[],
        filter_types: FILTER_TYPES,
        device_presets: None,
    }
}

/// EQ of the models that store the frequency as it is.
pub static EQ: EqSpec = eq_spec(1.0);
/// EQ of the models that store half the frequency: they keep it to 2 Hz.
pub static EQ_HALF_FREQUENCY: EqSpec = eq_spec(2.0);

/// What differs between the KT Micro models. Settings and EQ limits come from the [`DeviceModel`].
#[derive(Debug)]
pub struct Profile {
    pub model: &'static DeviceModel,
    /// The device stores half the frequency: the app doubles what it reads and halves what it writes
    /// (integer division). The official app does this for the products its `DSPProductType` names: ZERO,
    /// ONE and TANYA.
    pub half_frequency: bool,
}

/// The registers dacctl may address, and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Register {
    /// Gain and frequency of EQ band `n` (0 to 4): register `0x26 + 2n`.
    GainFreq(u8),
    /// Q and filter type of EQ band `n` (0 to 4): register `0x27 + 2n`.
    QType(u8),
    /// Microphone gain: register `0x65`.
    MicGain,
}

impl Register {
    /// The register number. Bands are below [`BANDS`] wherever a `Register` is made.
    fn number(self) -> u8 {
        let number = match self {
            Register::GainFreq(band) => EQ_FIRST_REGISTER + 2 * band,
            Register::QType(band) => EQ_FIRST_REGISTER + 2 * band + 1,
            Register::MicGain => MIC_REGISTER,
        };
        debug_assert_eq!(Register::from_number(number), Some(self));
        number
    }

    fn from_number(number: u8) -> Option<Register> {
        let eq = EQ_FIRST_REGISTER..EQ_FIRST_REGISTER + 2 * BANDS as u8;
        if eq.contains(&number) {
            let offset = number - EQ_FIRST_REGISTER;
            let band = offset / 2;
            return Some(if offset.is_multiple_of(2) { Register::GainFreq(band) } else { Register::QType(band) });
        }
        (number == MIC_REGISTER).then_some(Register::MicGain)
    }
}

/// The official app's read order (`eqCommandArray`): every Q and filter type register first, then every
/// gain and frequency register.
const EQ_READ_ORDER: [Register; 2 * BANDS] = [
    Register::QType(0),
    Register::QType(1),
    Register::QType(2),
    Register::QType(3),
    Register::QType(4),
    Register::GainFreq(0),
    Register::GainFreq(1),
    Register::GainFreq(2),
    Register::GainFreq(3),
    Register::GainFreq(4),
];

fn frame(register: Register, op: u8, value: [u8; 4]) -> Vec<u8> {
    let [d0, d1, d2, d3] = value;
    vec![register.number(), 0x00, 0x00, 0x00, op, 0x00, d0, d1, d2, d3]
}

/// A read of `register`. Its reply echoes the register and the read op.
fn read(register: Register) -> Request {
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data: frame(register, OP_READ, [0; 4]) },
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes: vec![(0, register.number()), (4, OP_READ)] }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries: 1,
        settle_ms: READ_GAP_MS,
    }
}

/// A write of `value` to `register`. Its reply has the write op in byte 4; byte 0 is the register on some
/// devices and a counter on others. Resent once without a reply: the same register write again.
fn write(register: Register, value: [u8; 4]) -> Request {
    Request {
        packet: Packet::HidOutput { report_id: REPORT_ID, data: frame(register, OP_WRITE, value) },
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes: vec![(4, OP_WRITE)] }),
        timeout_ms: REPLY_TIMEOUT_MS,
        retries: 1,
        settle_ms: WRITE_GAP_MS,
    }
}

/// The commit the official app sends after every EQ apply and microphone gain write (`saveReg`). Never
/// resent.
fn commit() -> Request {
    Request {
        packet: Packet::HidOutput {
            report_id: REPORT_ID,
            data: vec![0x00, 0x00, 0x00, 0x00, OP_COMMIT, 0x00, 0x00, 0x00, 0x00, 0x00],
        },
        reply: Some(ReplyMatch::Bytes { report_id: REPORT_ID, bytes: vec![(4, OP_COMMIT)] }),
        timeout_ms: COMMIT_TIMEOUT_MS,
        retries: 0,
        settle_ms: WRITE_GAP_MS,
    }
}

/// Java's `Math.round`, as the official app rounds: to the nearest integer, halves up.
fn java_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// A filter type byte as the official app reads and writes it for these devices (its `FEI_FAN` table):
/// `0` peaking, `1` low pass, `2` high pass, `3` low shelf, `4` high shelf. Anything else is unknown.
fn filter_type(byte: u8) -> Option<FilterType> {
    match byte {
        0 => Some(FilterType::Peaking),
        1 => Some(FilterType::LowPass),
        2 => Some(FilterType::HighPass),
        3 => Some(FilterType::LowShelf),
        4 => Some(FilterType::HighShelf),
        _ => None,
    }
}

/// The byte the official app writes for a filter type, or `None` for one it never writes.
fn filter_byte(filter: FilterType) -> Option<u8> {
    match filter {
        FilterType::Peaking => Some(0),
        FilterType::LowPass => Some(1),
        FilterType::HighPass => Some(2),
        FilterType::LowShelf => Some(3),
        FilterType::HighShelf => Some(4),
        FilterType::BandPass | FilterType::AllPass => None,
    }
}

/// A gain and frequency register as the device stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GainFreq {
    /// dB × 10, signed.
    gain: i16,
    /// The stored frequency: hertz, or half of it on [`Profile::half_frequency`] models. The app reads it as
    /// a signed 16-bit value.
    freq: i16,
}

/// A Q and filter type register as the device stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QType {
    /// Q × 1000. The app reads it as a signed 16-bit value.
    q: i16,
    /// Filter type byte (`d2`), see [`filter_type`].
    filter: u8,
}

/// The register values that write one band, as the official app computes them (`getTypeCQGain`) for a
/// band from its editor: gain and Q with one decimal and the frequency in whole hertz, rounded here to
/// those steps first (for every value on them, the app's float truncation gives the same bytes). Fails
/// when a value is outside what the app writes.
fn band_registers(n: usize, band: &EqBand, half_frequency: bool) -> Result<(GainFreq, QType), String> {
    let out_of_range = |what: &str| format!("band {}: {what} is outside what the device takes", n + 1);
    let gain = java_round(band.gain_db * 10.0);
    if !(-120.0..=120.0).contains(&gain) {
        return Err(out_of_range("gain"));
    }
    let hz = java_round(band.freq_hz);
    if !(30.0..=20_000.0).contains(&hz) {
        return Err(out_of_range("frequency"));
    }
    let hz = hz as i16;
    let freq = if half_frequency { hz / 2 } else { hz };
    let q = java_round(band.q * 10.0) * 100.0;
    if !(100.0..=10_000.0).contains(&q) {
        return Err(out_of_range("Q"));
    }
    let filter = filter_byte(band.filter).ok_or_else(|| out_of_range("filter type"))?;
    Ok((GainFreq { gain: gain as i16, freq }, QType { q: q as i16, filter }))
}

fn gain_freq_value(r: GainFreq) -> [u8; 4] {
    let [g0, g1] = r.gain.to_le_bytes();
    let [f0, f1] = r.freq.to_le_bytes();
    [g0, g1, f0, f1]
}

fn q_type_value(r: QType) -> [u8; 4] {
    let [q0, q1] = r.q.to_le_bytes();
    [q0, q1, r.filter, 0x00]
}

/// Microphone gain in whole dB from the register's byte `d0`, as the official app reads it
/// (`decodeDigitalAdc`): the byte is twice the gain, signed, but the app reads `0x80` as +128, and halves
/// toward zero.
fn mic_gain_db(byte: u8) -> i32 {
    let byte = i32::from(byte);
    if byte > 128 { (byte - 256) / 2 } else { byte / 2 }
}

/// Driver for the KT Micro DSP earphones.
#[derive(Debug)]
pub struct KtMicroDriver {
    profile: &'static Profile,
    gain_freq: [Option<GainFreq>; BANDS],
    q_type: [Option<QType>; BANDS],
    /// Microphone gain byte (`d0` of register `0x65`), twice the gain.
    mic: Option<u8>,
}

impl KtMicroDriver {
    pub fn new(profile: &'static Profile) -> Self {
        KtMicroDriver { profile, gain_freq: [None; BANDS], q_type: [None; BANDS], mic: None }
    }

    fn eq_spec(&self) -> Option<&'static EqSpec> {
        self.profile.model.eq
    }

    fn has_mic(&self) -> bool {
        self.profile.model.setting(SettingId::MicGain).is_some()
    }

    /// Microphone gain in whole dB, clamped to the model's range.
    fn mic_value(&self) -> Option<i32> {
        let SettingKind::Range { min, max, .. } = self.profile.model.setting(SettingId::MicGain)?.kind else {
            return None;
        };
        Some(mic_gain_db(self.mic?).clamp(min, max))
    }

    /// Every band register, once all ten have been read.
    fn stored(&self) -> Option<[(GainFreq, QType); BANDS]> {
        let mut out = [(GainFreq { gain: 0, freq: 0 }, QType { q: 0, filter: 0 }); BANDS];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = (self.gain_freq[i]?, self.q_type[i]?);
        }
        Some(out)
    }

    /// The band as the official app reads it (`decodeEQCommand`): gain ÷ 10, frequency doubled on
    /// [`Profile::half_frequency`] models, Q ÷ 1000 rounded to one decimal.
    fn band(&self, gain_freq: GainFreq, q_type: QType) -> Option<EqBand> {
        let freq = i32::from(gain_freq.freq) * if self.profile.half_frequency { 2 } else { 1 };
        Some(EqBand {
            freq_hz: f64::from(freq),
            q: java_round(f64::from(q_type.q) / 1000.0 * 10.0) / 10.0,
            gain_db: f64::from(gain_freq.gain) / 10.0,
            filter: filter_type(q_type.filter)?,
        })
    }

    /// The first band whose filter type the device reports and dacctl does not know, with the byte.
    fn unknown_filter(&self) -> Option<(usize, u8)> {
        self.q_type
            .iter()
            .enumerate()
            .find_map(|(i, r)| r.filter(|r| filter_type(r.filter).is_none()).map(|r| (i, r.filter)))
    }
}

impl Driver for KtMicroDriver {
    fn model(&self) -> &'static DeviceModel {
        self.profile.model
    }

    /// The official app's EQ read (`getDSPEQData`), then the microphone gain on the models that have it
    /// (the app reads it when its microphone screen opens). The app reads no version from these devices.
    fn init_requests(&self) -> Vec<Request> {
        let mut out = Vec::new();
        if self.eq_spec().is_some() {
            out.extend(EQ_READ_ORDER.iter().map(|&r| read(r)));
        }
        if self.has_mic() {
            out.push(read(Register::MicGain));
        }
        out
    }

    fn handle_input(&mut self, report_id: u8, r: &[u8]) -> Vec<Update> {
        // Only read replies carry values. Write and commit replies (op 57, 53) are acknowledgements.
        if report_id != REPORT_ID || r.len() < FRAME_LEN || r[4] != OP_READ {
            return Vec::new();
        }
        let had_eq = self.eq().is_some();
        let mut updates = Vec::new();
        match Register::from_number(r[0]) {
            Some(Register::GainFreq(band)) if self.eq_spec().is_some() => {
                let gain = i16::from_le_bytes([r[6], r[7]]);
                let freq = i16::from_le_bytes([r[8], r[9]]);
                self.gain_freq[usize::from(band)] = Some(GainFreq { gain, freq });
            }
            Some(Register::QType(band)) if self.eq_spec().is_some() => {
                // The app takes the filter type from `d2` (the second-to-last byte of its 11-byte read) and
                // ignores `d3`.
                let q_type = QType { q: i16::from_le_bytes([r[6], r[7]]), filter: r[8] };
                self.q_type[usize::from(band)] = Some(q_type);
                if filter_type(q_type.filter).is_none() {
                    updates.push(Update::Warning(format!(
                        "The device reports filter type {} on EQ band {}, which dacctl does not know, so it \
                         leaves the EQ alone. Please report this.",
                        q_type.filter,
                        band + 1
                    )));
                }
            }
            Some(Register::MicGain) if self.has_mic() => {
                self.mic = Some(r[6]);
                return self
                    .mic_value()
                    .map(|value| Update::Setting { id: SettingId::MicGain, value })
                    .into_iter()
                    .collect();
            }
            _ => return Vec::new(),
        }
        if had_eq || self.eq().is_some() {
            updates.push(Update::Eq);
        }
        updates
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = self.profile.model.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        match id {
            // As the official app's microphone screen writes it (`saveADCCommand`, then `saveReg`): twice the
            // gain as a signed byte in `d0`, `00` in the rest, then the commit. Only once the gain has been
            // read.
            SettingId::MicGain => {
                self.mic.ok_or(Error::NotReady(id))?;
                let doubled = value * 2;
                if !(-120..=24).contains(&doubled) {
                    return Err(Error::OutOfRange { id, value });
                }
                let byte = doubled as i8 as u8;
                self.mic = Some(byte);
                Ok(vec![write(Register::MicGain, [byte, 0x00, 0x00, 0x00]), commit()])
            }
            _ => Err(Error::Unsupported(id)),
        }
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        match id {
            SettingId::MicGain => self.mic_value(),
            _ => None,
        }
    }

    fn firmware(&self) -> Option<&str> {
        None
    }

    fn eq(&self) -> Option<Eq> {
        self.eq_spec()?;
        let stored = self.stored()?;
        let bands = stored.iter().map(|&(g, q)| self.band(g, q)).collect::<Option<Vec<_>>>()?;
        Some(Eq { preamp_db: 0.0, bands, preset: None })
    }

    /// Writes every band register in register order (`26`, `27`, `28` … `2F`), then the commit, as the official
    /// app applies an EQ: each frame waits for its reply and 400 ms. The commit likely writes the device's
    /// flash. Only once every band register has been read and every filter type the device reported is
    /// known.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        let spec = self.eq_spec().ok_or(Error::NoEq)?;
        spec.validate(eq).map_err(Error::InvalidEq)?;
        self.stored().ok_or(Error::EqNotReady)?;
        if let Some((band, byte)) = self.unknown_filter() {
            return Err(Error::InvalidEq(format!(
                "band {}: the device uses filter type {byte}, which dacctl does not know, so it leaves the EQ alone",
                band + 1
            )));
        }
        let registers = eq
            .bands
            .iter()
            .enumerate()
            .map(|(i, band)| band_registers(i, band, self.profile.half_frequency))
            .collect::<Result<Vec<_>, _>>()
            .map_err(Error::InvalidEq)?;
        let mut requests = Vec::new();
        for (i, &(gain_freq, q_type)) in registers.iter().enumerate() {
            let band = i as u8;
            requests.push(write(Register::GainFreq(band), gain_freq_value(gain_freq)));
            requests.push(write(Register::QType(band), q_type_value(q_type)));
            self.gain_freq[i] = Some(gain_freq);
            self.q_type[i] = Some(q_type);
        }
        requests.push(commit());
        Ok(requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::tanchjim::dsp_earphones::{BUNNY, FISSION, ONE_DSP};

    fn data(requests: &[Request]) -> Vec<Vec<u8>> {
        requests.iter().map(|r| r.packet.data().to_vec()).collect()
    }

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// A fresh driver for `model` that got `replies`.
    fn driver_with(model: &'static DeviceModel, replies: &[&str]) -> Box<dyn Driver> {
        let mut d = model.open();
        for reply in replies {
            d.handle_input(REPORT_ID, &hex(reply));
        }
        d
    }

    // Replies below are from real devices (devicePEQ captures, community, 2026-05-03 and 2026-05-08). devicePEQ
    // sent its own requests (it also reads `0x24` and `0x66`, which the official app never does), so only the
    // replies are used here. Expected request frames are what the official app (TANCHJIM 2.5.8) sends for the
    // same values, worked out from its frame strings and algorithms (docs/protocols/tanchjim/ktmicro.md).

    /// `ktmicro_tanchjim_one_dsp.json`: TANCHJIM-ONE DSP, `31B2:0111`. Band 0 is a low shelf.
    const ONE_DSP_READS: [&str; 10] = [
        "26 00 00 00 52 00 D8 FF 1E 00",
        "27 00 00 00 52 00 B8 0B 03 00",
        "28 00 00 00 52 00 E2 FF C8 00",
        "29 00 00 00 52 00 40 1F 00 00",
        "2A 00 00 00 52 00 FD FF 20 03",
        "2B 00 00 00 52 00 F4 01 00 00",
        "2C 00 00 00 52 00 D8 FF A4 06",
        "2D 00 00 00 52 00 58 02 00 00",
        "2E 00 00 00 52 00 CE FF 94 11",
        "2F 00 00 00 52 00 70 17 00 00",
    ];
    /// The ONE DSP's replies to writes of `0x26` and `0x27`: a counter in byte 0, not the register.
    const ONE_DSP_WRITE_REPLIES: [&str; 2] = ["02 00 00 00 57 00 03 00 00 00", "03 00 00 00 57 00 03 00 00 00"];
    /// Every capture's reply to the commit.
    const COMMIT_REPLY: &str = "00 00 00 00 53 00 03 00 00 00";

    /// `ktmicro_tanchjim_bunny_dsp.json`: TANCHJIM BUNNY DSP, `31B2:1112`.
    const BUNNY_READS: [&str; 10] = [
        "26 00 00 00 52 00 D8 FF 32 00",
        "27 00 00 00 52 00 70 17 00 00",
        "28 00 00 00 52 00 3C 00 C8 00",
        "29 00 00 00 52 00 F4 01 00 00",
        "2A 00 00 00 52 00 FD FF 20 03",
        "2B 00 00 00 52 00 F4 01 00 00",
        "2C 00 00 00 52 00 E2 FF A4 06",
        "2D 00 00 00 52 00 94 11 00 00",
        "2E 00 00 00 52 00 C4 FF 4C 1D",
        "2F 00 00 00 52 00 58 1B 00 00",
    ];
    /// The BUNNY's reply to a write of `0x26`: the register echoed, then `57`.
    const BUNNY_WRITE_REPLY: &str = "26 00 00 00 57 00 03 00 00 00";

    /// `ktmicro_tanchjim_fission_dsp.json` (2026-05-08): TANCHJIM-FISSION  DSP, `31B2:1119`.
    const FISSION_READS: [&str; 10] = [
        "26 00 00 00 52 00 64 00 1E 00",
        "27 00 00 00 52 00 2C 01 00 00",
        "28 00 00 00 52 00 BF FF C8 00",
        "29 00 00 00 52 00 90 01 00 00",
        "2A 00 00 00 52 00 F4 FF 14 05",
        "2B 00 00 00 52 00 84 03 00 00",
        "2C 00 00 00 52 00 D0 FF B8 0B",
        "2D 00 00 00 52 00 90 01 00 00",
        "2E 00 00 00 52 00 A1 FF 28 23",
        "2F 00 00 00 52 00 A0 0F 00 00",
    ];

    /// A microphone gain read reply laid out as the official app parses it (no real capture): twice the gain
    /// in `d0`.
    fn mic_reply(byte: u8) -> Vec<u8> {
        vec![0x65, 0x00, 0x00, 0x00, 0x52, 0x00, byte, 0x00, 0x00, 0x00]
    }

    #[test]
    fn init_reads_match_the_official_app() {
        let requests = ONE_DSP.open().init_requests();
        let mut expected: Vec<Vec<u8>> = [0x27, 0x29, 0x2B, 0x2D, 0x2F, 0x26, 0x28, 0x2A, 0x2C, 0x2E, 0x65]
            .into_iter()
            .map(|reg| vec![reg, 0x00, 0x00, 0x00, 0x52, 0x00, 0x00, 0x00, 0x00, 0x00])
            .collect();
        assert_eq!(data(&requests), expected);
        for r in &requests {
            assert!(matches!(r.packet, Packet::HidOutput { report_id: REPORT_ID, .. }));
            assert_eq!((r.timeout_ms, r.retries, r.settle_ms), (1000, 1, 20));
        }
        // Models the app shows no microphone gain for do not read it.
        expected.pop();
        assert_eq!(data(&FISSION.open().init_requests()), expected);
    }

    #[test]
    fn read_replies_match_their_own_register_only() {
        let requests = ONE_DSP.open().init_requests();
        for reply in ONE_DSP_READS {
            let reply = hex(reply);
            let matching: Vec<_> = requests.iter().filter(|r| r.is_reply(REPORT_ID, &reply)).collect();
            assert_eq!(matching.len(), 1);
            assert_eq!(matching[0].packet.data()[0], reply[0]);
            assert!(!matching[0].is_reply(0x01, &reply));
        }
        // Write and commit replies answer no read, even when they echo the register (BUNNY).
        for reply in [BUNNY_WRITE_REPLY, ONE_DSP_WRITE_REPLIES[0], COMMIT_REPLY] {
            assert!(!requests.iter().any(|r| r.is_reply(REPORT_ID, &hex(reply))), "{reply}");
        }
        assert!(requests[10].is_reply(REPORT_ID, &mic_reply(0)));
    }

    #[test]
    fn write_replies_match_on_the_op_byte() {
        let mut d = driver_with(&ONE_DSP, &ONE_DSP_READS);
        let requests = d.set_eq(&d.eq().unwrap()).unwrap();
        let (writes, commit) = requests.split_at(10);
        // The ONE DSP's counter replies and the BUNNY's echoes both answer a write.
        for reply in [ONE_DSP_WRITE_REPLIES[0], ONE_DSP_WRITE_REPLIES[1], BUNNY_WRITE_REPLY] {
            assert!(writes.iter().all(|r| r.is_reply(REPORT_ID, &hex(reply))), "{reply}");
            assert!(!commit[0].is_reply(REPORT_ID, &hex(reply)));
        }
        assert!(commit[0].is_reply(REPORT_ID, &hex(COMMIT_REPLY)));
        let other = [hex(COMMIT_REPLY), hex(ONE_DSP_READS[0])];
        assert!(!writes.iter().any(|r| other.iter().any(|reply| r.is_reply(REPORT_ID, reply))));
    }

    #[test]
    fn eq_from_real_replies() {
        let pk = EqBand::peaking;
        let mut d = ONE_DSP.open();
        for (i, reply) in ONE_DSP_READS.iter().enumerate() {
            let updates = d.handle_input(REPORT_ID, &hex(reply));
            assert_eq!(updates, if i == 9 { vec![Update::Eq] } else { vec![] }, "reply {i}");
        }
        // The ONE DSP stores half the frequency (the official app doubles it).
        let shelf = EqBand { filter: FilterType::LowShelf, ..pk(60.0, 3.0, -4.0) };
        let bands =
            vec![shelf, pk(400.0, 8.0, -3.0), pk(1600.0, 0.5, -0.3), pk(3400.0, 0.6, -4.0), pk(9000.0, 6.0, -5.0)];
        assert_eq!(d.eq(), Some(Eq { preamp_db: 0.0, bands, preset: None }));

        let d = driver_with(&BUNNY, &BUNNY_READS);
        let bands = vec![
            pk(50.0, 6.0, -4.0),
            pk(200.0, 0.5, 6.0),
            pk(800.0, 0.5, -0.3),
            pk(1700.0, 4.5, -3.0),
            pk(7500.0, 7.0, -6.0),
        ];
        assert_eq!(d.eq().unwrap().bands, bands);

        let d = driver_with(&FISSION, &FISSION_READS);
        let bands = vec![
            pk(30.0, 0.3, 10.0),
            pk(200.0, 0.4, -6.5),
            pk(1300.0, 0.9, -1.2),
            pk(3000.0, 0.4, -4.8),
            pk(9000.0, 4.0, -9.5),
        ];
        assert_eq!(d.eq().unwrap().bands, bands);
    }

    /// Writing back the EQ as read gives the registers' own bytes, in register order, then the commit. For the
    /// ONE DSP the frequency is halved back, and band 0 stays a low shelf.
    #[test]
    fn writing_back_the_read_eq_gives_the_device_bytes() {
        for (model, reads) in [(&ONE_DSP, ONE_DSP_READS), (&BUNNY, BUNNY_READS), (&FISSION, FISSION_READS)] {
            let mut d = driver_with(model, &reads);
            let requests = d.set_eq(&d.eq().unwrap()).unwrap();
            let mut expected: Vec<Vec<u8>> = reads
                .iter()
                .map(|reply| {
                    let mut frame = hex(reply);
                    frame[4] = 0x57;
                    frame
                })
                .collect();
            expected.push(vec![0x00, 0x00, 0x00, 0x00, 0x53, 0x00, 0x00, 0x00, 0x00, 0x00]);
            assert_eq!(data(&requests), expected, "{}", model.id);
            assert!(requests[..10].iter().all(|r| (r.timeout_ms, r.retries, r.settle_ms) == (1000, 1, 400)));
            assert_eq!((requests[10].timeout_ms, requests[10].retries, requests[10].settle_ms), (5000, 0, 400));
        }
    }

    #[test]
    fn eq_apply_writes_the_official_apps_frames() {
        let mut d = driver_with(&FISSION, &FISSION_READS);
        let mut eq = d.eq().unwrap();
        eq.bands[1] = EqBand { filter: FilterType::HighShelf, ..EqBand::peaking(8000.0, 0.7, -3.2) };
        eq.bands[4].filter = FilterType::LowPass;
        let requests = d.set_eq(&eq).unwrap();
        // -3.2 dB is -32 (E0 FF), 8000 Hz is 40 1F, Q 0.7 is 700 (BC 02), high shelf is 4.
        assert_eq!(requests[2].packet.data(), hex("28 00 00 00 57 00 E0 FF 40 1F"));
        assert_eq!(requests[3].packet.data(), hex("29 00 00 00 57 00 BC 02 04 00"));
        // Low pass is 1; its gain is written as it is.
        assert_eq!(requests[8].packet.data(), hex("2E 00 00 00 57 00 A1 FF 28 23"));
        assert_eq!(requests[9].packet.data(), hex("2F 00 00 00 57 00 A0 0F 01 00"));
        assert_eq!(d.eq().unwrap(), eq);
    }

    /// The ONE DSP stores half the frequency, divided as integers like the official app: 1001 Hz becomes 500.
    #[test]
    fn half_frequency_models_write_half_the_frequency() {
        let mut d = driver_with(&ONE_DSP, &ONE_DSP_READS);
        let mut eq = d.eq().unwrap();
        eq.bands[2].freq_hz = 1001.0;
        eq.bands[3].freq_hz = 20_000.0;
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests[4].packet.data()[8..], [0xF4, 0x01]);
        assert_eq!(requests[6].packet.data()[8..], [0x10, 0x27]);
        assert_eq!(d.eq().unwrap().bands[2].freq_hz, 1000.0);
        assert_eq!(d.eq().unwrap().bands[3].freq_hz, 20_000.0);
        // The others store it as it is.
        let mut d = driver_with(&BUNNY, &BUNNY_READS);
        let mut eq = d.eq().unwrap();
        eq.bands[2].freq_hz = 1001.0;
        assert_eq!(d.set_eq(&eq).unwrap()[4].packet.data()[8..], [0xE9, 0x03]);
    }

    /// Values between the official editor's steps are rounded to them, halves up as the app rounds.
    #[test]
    fn eq_values_round_to_the_official_editors_steps() {
        let mut d = driver_with(&BUNNY, &BUNNY_READS);
        let mut eq = d.eq().unwrap();
        eq.bands[0] = EqBand::peaking(99.6, 0.75, 2.25);
        eq.bands[1] = EqBand::peaking(200.0, 0.74, -2.25);
        let requests = d.set_eq(&eq).unwrap();
        // 100 Hz, +2.3 dB, Q 0.8; then -2.2 dB, Q 0.7.
        assert_eq!(requests[0].packet.data()[6..], [0x17, 0x00, 0x64, 0x00]);
        assert_eq!(requests[1].packet.data()[6..], [0x20, 0x03, 0x00, 0x00]);
        assert_eq!(requests[2].packet.data()[6..], [0xEA, 0xFF, 0xC8, 0x00]);
        assert_eq!(requests[3].packet.data()[6..], [0xBC, 0x02, 0x00, 0x00]);
        let bands = d.eq().unwrap().bands;
        assert_eq!((bands[0].freq_hz, bands[0].gain_db, bands[0].q), (100.0, 2.3, 0.8));
        assert_eq!((bands[1].gain_db, bands[1].q), (-2.2, 0.7));
    }

    /// The official app writes gain and Q from the text of its editor's values: `(int)` of the 32-bit float
    /// times 10 or 1000, a negative gain as `65536 - |gain| × 10`. For every value its editor offers (gain -12
    /// to 12 dB and Q 0.1 to 10, in tenths) that is exactly what dacctl writes.
    #[test]
    fn gain_and_q_bytes_match_the_official_apps_truncation() {
        // The app's text: an integer when whole, else Java's `Double.toString`.
        let text = |tenths: i32| {
            if tenths % 10 == 0 { format!("{}", tenths / 10) } else { format!("{}", f64::from(tenths) / 10.0) }
        };
        let app_gain = |text: &str| -> [u8; 2] {
            let raw = match text.strip_prefix('-') {
                Some(magnitude) => (65536.0f32 - magnitude.parse::<f32>().unwrap() * 10.0) as i32,
                None => (text.parse::<f32>().unwrap() * 10.0) as i32,
            };
            let [lo, hi, ..] = raw.to_le_bytes();
            [lo, hi]
        };
        let pk = |q: f64, gain: f64| EqBand::peaking(1000.0, q, gain);
        for tenths in -120..=120 {
            let (gain_freq, _) = band_registers(0, &pk(1.0, f64::from(tenths) / 10.0), false).unwrap();
            assert_eq!(gain_freq.gain.to_le_bytes(), app_gain(&text(tenths)), "gain {}", text(tenths));
        }
        for tenths in 1..=100 {
            let (_, q_type) = band_registers(0, &pk(f64::from(tenths) / 10.0, 0.0), false).unwrap();
            let app = (text(tenths).parse::<f32>().unwrap() * 1000.0) as i32;
            assert_eq!(i32::from(q_type.q), app, "Q {}", text(tenths));
        }
    }

    #[test]
    fn nothing_is_written_before_it_is_read() {
        let flat = ONE_DSP.eq.unwrap().default_eq();
        let mut d = ONE_DSP.open();
        assert_eq!(d.set_eq(&flat), Err(Error::EqNotReady));
        assert_eq!(d.set(SettingId::MicGain, 0), Err(Error::NotReady(SettingId::MicGain)));
        // Every register but one.
        for reply in &ONE_DSP_READS[1..] {
            d.handle_input(REPORT_ID, &hex(reply));
        }
        assert_eq!(d.eq(), None);
        assert_eq!(d.set_eq(&flat), Err(Error::EqNotReady));
        d.handle_input(REPORT_ID, &hex(ONE_DSP_READS[0]));
        assert!(d.set_eq(&flat).is_ok());
        assert_eq!(d.set(SettingId::MicGain, 0), Err(Error::NotReady(SettingId::MicGain)));
    }

    /// A filter type the official app never writes: the EQ is not shown and never written.
    #[test]
    fn an_unknown_filter_type_leaves_the_eq_alone() {
        let mut d = driver_with(&BUNNY, &BUNNY_READS[..9]);
        let updates = d.handle_input(REPORT_ID, &hex("2F 00 00 00 52 00 58 1B 05 00"));
        let warning = "The device reports filter type 5 on EQ band 5, which dacctl does not know, so it leaves the EQ \
                       alone. Please report this.";
        assert_eq!(updates, vec![Update::Warning(warning.into())]);
        assert_eq!(d.eq(), None);
        let flat = BUNNY.eq.unwrap().default_eq();
        let error = "band 5: the device uses filter type 5, which dacctl does not know, so it leaves the EQ alone";
        assert_eq!(d.set_eq(&flat), Err(Error::InvalidEq(error.into())));
        // A known EQ that a later read makes unknown says so.
        let mut d = driver_with(&BUNNY, &BUNNY_READS);
        let updates = d.handle_input(REPORT_ID, &hex("27 00 00 00 52 00 70 17 13 00"));
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[1], Update::Eq);
        assert_eq!(d.eq(), None);
    }

    #[test]
    fn eq_writes_are_checked() {
        let mut d = driver_with(&FISSION, &FISSION_READS);
        let read = d.eq().unwrap();
        let changes: [fn(&mut Eq); 8] = [
            |eq| eq.bands[0].gain_db = 12.5,
            |eq| eq.bands[0].q = 10.5,
            |eq| eq.bands[0].q = 0.05,
            |eq| eq.bands[0].freq_hz = 25.0,
            |eq| eq.bands[0].freq_hz = 20_001.0,
            |eq| eq.preamp_db = 1.0,
            |eq| eq.bands[0].filter = FilterType::BandPass,
            |eq| {
                eq.bands.pop();
            },
        ];
        for change in changes {
            let mut eq = read.clone();
            change(&mut eq);
            assert!(matches!(d.set_eq(&eq), Err(Error::InvalidEq(_))), "{eq:?}");
        }
        // A rejected write leaves the known state alone.
        assert_eq!(d.eq(), Some(read));
        // Values inside the limits that round outside them are refused too.
        let pk = EqBand::peaking;
        assert!(band_registers(0, &pk(20_000.4, 1.0, 0.0), false).is_ok());
        assert!(band_registers(0, &pk(20_000.6, 1.0, 0.0), false).is_err());
        assert!(band_registers(0, &pk(1000.0, 1.0, 12.04), false).is_ok());
        assert!(band_registers(0, &pk(1000.0, 1.0, 12.05), false).is_err());
        assert!(band_registers(0, &pk(1000.0, 0.04, 0.0), false).is_err());
        assert!(band_registers(0, &EqBand { filter: FilterType::AllPass, ..pk(1000.0, 1.0, 0.0) }, false).is_err());
    }

    #[test]
    fn mic_gain_read_and_write() {
        let mut d = ONE_DSP.open();
        assert_eq!(d.value(SettingId::MicGain), None);
        // -6 dB is F4: twice the gain, signed.
        assert_eq!(
            d.handle_input(REPORT_ID, &mic_reply(0xF4)),
            vec![Update::Setting { id: SettingId::MicGain, value: -6 }]
        );
        let requests = d.set(SettingId::MicGain, 12).unwrap();
        assert_eq!(data(&requests), vec![hex("65 00 00 00 57 00 18 00 00 00"), hex("00 00 00 00 53 00 00 00 00 00")]);
        assert!(requests[0].is_reply(REPORT_ID, &hex("04 00 00 00 57 00 03 00 00 00")));
        assert!(requests[1].is_reply(REPORT_ID, &hex(COMMIT_REPLY)));
        assert_eq!(d.value(SettingId::MicGain), Some(12));
        assert_eq!(data(&d.set(SettingId::MicGain, -60).unwrap())[0], hex("65 00 00 00 57 00 88 00 00 00"));
        assert_eq!(d.value(SettingId::MicGain), Some(-60));
        // The official app's range: -60 to +12 dB, whole dB.
        assert_eq!(d.set(SettingId::MicGain, 13), Err(Error::OutOfRange { id: SettingId::MicGain, value: 13 }));
        assert_eq!(d.set(SettingId::MicGain, -61), Err(Error::OutOfRange { id: SettingId::MicGain, value: -61 }));
        assert_eq!(d.set(SettingId::Volume, 1), Err(Error::Unsupported(SettingId::Volume)));
        // Read as the app reads it: halved toward zero, 0x80 as +128, then shown within the range.
        for (byte, db) in [(0x00, 0), (0x17, 11), (0xFF, 0), (0xF3, -6), (0x89, -59), (0x80, 12), (0x82, -60)] {
            d.handle_input(REPORT_ID, &mic_reply(byte));
            assert_eq!(d.value(SettingId::MicGain), Some(db), "{byte:02X}");
        }
        assert_eq!(mic_gain_db(0x80), 64);
    }

    /// The app shows no microphone gain for the FISSION: dacctl neither reads nor writes `0x65` there.
    #[test]
    fn models_without_a_microphone_never_touch_its_register() {
        let mut d = FISSION.open();
        assert!(d.handle_input(REPORT_ID, &mic_reply(0x10)).is_empty());
        assert_eq!(d.value(SettingId::MicGain), None);
        assert_eq!(d.set(SettingId::MicGain, 0), Err(Error::Unsupported(SettingId::MicGain)));
    }

    #[test]
    fn other_reports_are_ignored() {
        let mut d = ONE_DSP.open();
        // A media key report, another report id, a short report.
        assert!(d.handle_input(0x03, &[0x01]).is_empty());
        assert!(d.handle_input(0x01, &hex(ONE_DSP_READS[0])).is_empty());
        assert!(d.handle_input(REPORT_ID, &hex(ONE_DSP_READS[0])[..9]).is_empty());
        // Write and commit replies carry no value, even the BUNNY's that echo the register.
        for reply in [BUNNY_WRITE_REPLY, ONE_DSP_WRITE_REPLIES[1], COMMIT_REPLY, "65 00 00 00 57 00 03 00 00 00"] {
            assert!(d.handle_input(REPORT_ID, &hex(reply)).is_empty(), "{reply}");
        }
        // Registers dacctl does not use (devicePEQ's slot and pregain reads).
        for reply in ["24 00 00 00 52 00 03 00 00 00", "66 00 00 00 52 00 FA 00 00 00", "30 00 00 00 52 00 00 00 00 00"]
        {
            assert!(d.handle_input(REPORT_ID, &hex(reply)).is_empty(), "{reply}");
        }
        assert_eq!((d.firmware(), d.value(SettingId::MicGain), d.eq()), (None, None, None));
    }

    /// Only the EQ band registers, the microphone gain register and the commit, with their op bytes, are ever
    /// sent, whatever the driver is asked to do.
    #[test]
    fn only_the_allowed_registers_are_sent() {
        let mut d = driver_with(&ONE_DSP, &ONE_DSP_READS);
        d.handle_input(REPORT_ID, &mic_reply(0));
        let mut requests = d.init_requests();
        requests.extend(d.set_eq(&d.eq().unwrap()).unwrap());
        requests.extend(d.set_eq(&ONE_DSP.eq.unwrap().default_eq()).unwrap());
        requests.extend(d.set(SettingId::MicGain, -60).unwrap());
        requests.extend(d.set(SettingId::MicGain, 12).unwrap());
        for r in &requests {
            let f = r.packet.data();
            assert_eq!((r.packet.report_id(), f.len()), (REPORT_ID, FRAME_LEN));
            assert_eq!([f[1], f[2], f[3], f[5]], [0; 4], "{f:02X?}");
            let allowed = match f[4] {
                OP_READ => ((0x26..=0x2F).contains(&f[0]) || f[0] == 0x65) && f[6..] == [0; 4],
                OP_WRITE => (0x26..=0x2F).contains(&f[0]) || f[0] == 0x65,
                OP_COMMIT => f == [0x00, 0x00, 0x00, 0x00, 0x53, 0x00, 0x00, 0x00, 0x00, 0x00],
                _ => false,
            };
            assert!(allowed, "{f:02X?}");
        }
        for number in [0x00, 0x24, 0x25, 0x30, 0x64, 0x66] {
            assert_eq!(Register::from_number(number), None, "{number:02X}");
        }
    }

    /// The flat setting and every EQ the official app could have written are within the limits.
    #[test]
    fn flat_setting_fits_every_model() {
        for spec in [&EQ, &EQ_HALF_FREQUENCY] {
            let flat = spec.default_eq();
            assert!(spec.validate(&flat).is_ok());
            assert!(flat.bands.iter().all(|b| b.freq_hz % 2.0 == 0.0));
        }
    }
}
