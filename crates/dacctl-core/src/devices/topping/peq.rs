//! TOPPING PEQ configs: the numbered configs a device keeps, how they arrive ([`ConfigUpload`]), their
//! 78-word layout ([`PeqConfig`]), the preamp value table, and the per-value writes that store one
//! ([`runtime_writes`]).
//!
//! Spec: `docs/protocols/topping/hid.md` ("PEQ 설정"). Layouts and values follow the official TOPPING Home
//! WEB app (config parser and writer, module 24729; DX5 II writes, module 27215).
//!
//! A config has a name, a band count, and separate left and right channels, each with an on/off flag, a
//! preamp and 11 bands. dacctl's EQ is one channel, so a config shows as an [`Eq`] only when both channels
//! are on and identical ([`PeqConfig::linked_eq`]); dacctl writes both channels the same.

use crate::eq::{Eq, EqBand, FilterType};
use crate::transport::Request;

use super::hid::{self, Frame, Layout};

/// Band slots in a config.
pub const BANDS: usize = 11;
/// Words of one config as the official app writes it: 74 values and 4 zero words.
pub const CONFIG_WORDS: usize = 78;
/// Words the official parser needs.
const PARSED_WORDS: usize = 74;

/// Preamp, left channel (official name `d900PreampGain`; the DX5 II writer uses the same number).
pub const CMD_PREAMP_L: u16 = 0x9C01;
pub const CMD_ENABLE_L: u16 = 0x9C02;
pub const CMD_PREAMP_R: u16 = 0x9C03;
pub const CMD_ENABLE_R: u16 = 0x9C04;

/// Command for one value of one band: `0x9000 | band << 8 | param`, band 1–11, param 1–5 left (type,
/// frequency, gain, Q, on) and 6–10 right.
pub const fn band_cmd(band: u8, param: u8) -> u16 {
    0x9000 | (band as u16) << 8 | param as u16
}

/// Unity gain: preamp values are linear amplitudes with 25 fractional bits.
pub const PREAMP_UNITY: u32 = 0x0200_0000;

/// The official app's preamp values for 0.0, −0.1, … −12.1 dB, by tenths of a dB. They are close to
/// `round(2^25 · 10^(dB/20))` but not equal (by up to 34), the −4.8 dB value repeats at −4.9 dB and the
/// −10.3 dB value at −10.4 dB, so that from −10.5 dB on each value is the formula's for 0.1 dB less. Kept
/// as the official app has it so that dacctl sends the same bytes.
pub const PREAMP_TABLE: [u32; 122] = [
    0x2000000, 0x1FA239E, 0x1F45868, 0x1EE9E1B, 0x1E8F4B6, 0x1E35BD5, 0x1DDD377, 0x1D85B39, //
    0x1D2F2F9, 0x1CD9AB6, 0x1C851EB, 0x1C318B9, 0x1BDEEDC, 0x1B8D413, 0x1B3C85C, 0x1AECB53, //
    0x1A9DCD7, 0x1A4FCE7, 0x1A02B40, 0x19B67C2, 0x196B228, 0x1920A52, 0x18D703F, 0x188E38A, //
    0x1846434, 0x17FF21B, 0x17B8CFB, 0x17734B5, 0x172E924, 0x16EAA4B, 0x16A77C4, 0x166518F, //
    0x162378A, 0x15E2995, 0x15A276B, 0x156310D, 0x152465A, 0x14E670E, 0x14A9329, 0x146CA68, //
    0x1430CCB, 0x13F5A10, 0x13BB256, 0x138151A, 0x134829C, 0x130FA9C, 0x12D7CD4, 0x12A0967, //
    0x1269FF0, 0x1269FF0, 0x11FEB28, 0x11C9F72, 0x1195D4E, 0x11624DD, 0x112F5BA, 0x10FD007, //
    0x10CB380, 0x109A027, 0x10695B7, 0x1039431, 0x1009B95, 0x0FDAB9F, 0x0FAC42E, 0x0F7E564, //
    0x0F50EFD, 0x0F240D9, 0x0EF7AF6, 0x0ECBD33, 0x0EA0770, 0x0E75989, 0x0E4B3A2, 0x0E21576, //
    0x0DF7EE4, 0x0DCF00E, 0x0DA6890, 0x0D7E889, 0x0D56FDA, 0x0D2FE60, 0x0D0941C, 0x0CE30EC, //
    0x0CBD4AE, 0x0C97F62, 0x0C730E7, 0x0C4E91C, 0x0C2A821, 0x0C06DB5, 0x0BE39D5, 0x0BC0C62, //
    0x0B9E55C, 0x0B7C47E, 0x0B5AA0C, 0x0B395A2, 0x0B18761, 0x0AF7F27, 0x0AD7CF5, 0x0AB8088, //
    0x0A98A00, 0x0A7991B, 0x0A5ADFB, 0x0A3C87D, 0x0A1E881, 0x0A00E06, 0x09E390C, 0x09C6972, //
    0x09C6972, 0x09A9F16, 0x098D9F9, 0x09719F7, 0x0955F35, 0x093A98E, 0x091F8C2, 0x0904D12, //
    0x08EA63B, 0x08D041C, 0x08B66F9, 0x089CE6C, 0x0883A96, 0x086AB58, 0x08520AF, 0x0839A9D, //
    0x0821900, 0x0809BB6,
];

/// −3 dB by the formula, which the official parser also reads as −3 dB (devices store it in their
/// default configs, presumably).
const PREAMP_MINUS_3_DB: u32 = 0x016A_77E5;

/// The value the official app writes for a preamp of `db` (−12 to 0 dB; dacctl writes no positive
/// preamp). `None` outside that range.
pub fn preamp_value(db: f64) -> Option<u32> {
    if !db.is_finite() || !(-12.0..=0.0).contains(&db) {
        return None;
    }
    PREAMP_TABLE.get((-db * 10.0).round() as usize).copied()
}

/// A preamp value in dB, to 0.1 dB, as the official parser reads values up to unity gain: a table value
/// is its index, a value between two table values the one nearer 0 dB. Values above unity gain, or below
/// the table (which the official parser reads as 0 dB), are converted with `20 log10(value / 2^25)`.
pub fn preamp_db(value: u32) -> f64 {
    if value == PREAMP_MINUS_3_DB {
        return -3.0;
    }
    if value > 0 && value < PREAMP_UNITY && value >= PREAMP_TABLE[PREAMP_TABLE.len() - 1] {
        let tenths = PREAMP_TABLE
            .iter()
            .position(|&v| v == value)
            .or_else(|| PREAMP_TABLE.windows(2).position(|w| value < w[0] && value > w[1]))
            .unwrap_or(0);
        return if tenths == 0 { 0.0 } else { -(tenths as f64) / 10.0 };
    }
    if value == PREAMP_UNITY || value == 0 {
        return 0.0;
    }
    (200.0 * (f64::from(value) / f64::from(PREAMP_UNITY)).log10()).round() / 10.0
}

/// Filter types as devices number them, as the official app's conversions between device configs and its
/// curve and preset formats read them: 1 peaking, 2 low pass, 3 high pass, 4 low shelf, 5 high shelf. Its
/// headroom estimator reads 2–5 as low shelf, high shelf, low pass, high pass instead, so 2–5 are
/// unconfirmed (docs/protocols/topping/hid.md): dacctl shows them by this table, keeps them as read
/// ([`PeqConfig::with_eq`]) and sets only peaking bands.
pub const FILTER_CODES: [(u8, FilterType); 5] = [
    (1, FilterType::Peaking),
    (2, FilterType::LowPass),
    (3, FilterType::HighPass),
    (4, FilterType::LowShelf),
    (5, FilterType::HighShelf),
];

/// The filter types of [`FILTER_CODES`].
pub const FILTER_TYPES: [FilterType; 5] =
    [FilterType::Peaking, FilterType::LowShelf, FilterType::HighShelf, FilterType::LowPass, FilterType::HighPass];

/// The filter types dacctl lets users choose while 2–5 are unconfirmed: peaking only. Models put this in
/// their `EqSpec::filter_types`.
pub const EDITABLE_FILTER_TYPES: [FilterType; 1] = [FilterType::Peaking];

/// `eq` with every band peaking, to check its ranges against an `EqSpec` that offers peaking only, before
/// [`PeqConfig::with_eq`] checks the other types.
pub fn as_peaking(eq: &Eq) -> Eq {
    Eq { bands: eq.bands.iter().map(|b| EqBand { filter: FilterType::Peaking, ..*b }).collect(), ..eq.clone() }
}

fn filter_type(code: u8) -> Option<FilterType> {
    FILTER_CODES.iter().find(|(c, _)| *c == code).map(|&(_, t)| t)
}

fn filter_code(filter: FilterType) -> Option<u8> {
    FILTER_CODES.iter().find(|(_, t)| *t == filter).map(|&(c, _)| c)
}

/// One band of one channel as a device stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawBand {
    pub enabled: bool,
    /// [`FILTER_CODES`].
    pub filter: u8,
    /// Tenths of a dB, −120 to 120.
    pub gain: i8,
    pub freq_hz: u32,
    /// Q × 10000.
    pub q: u32,
}

impl RawBand {
    /// The official app's empty band: off, peaking, 0 dB, 632 Hz, Q 0.707.
    pub const OFF: RawBand = RawBand { enabled: false, filter: 1, gain: 0, freq_hz: 632, q: 7070 };

    /// From the three words a config keeps per band: `[on, type, gain]` packed little-endian, frequency, Q.
    pub fn from_words(packed: u32, freq_hz: u32, q: u32) -> RawBand {
        let [on, filter, gain, _] = packed.to_le_bytes();
        RawBand { enabled: on == 1, filter, gain: gain as i8, freq_hz, q }
    }

    pub fn words(&self) -> [u32; 3] {
        let packed = u32::from_le_bytes([u8::from(self.enabled), self.filter, self.gain as u8, 0]);
        [packed, self.freq_hz, self.q]
    }

    /// The band in dacctl's terms. An off band is a peaking band of 0 dB at its frequency and Q, which
    /// sounds the same. Values are clamped to what the official editor shows (±12 dB, 20 Hz–20 kHz,
    /// Q 0.1–20). `None` for a filter type outside [`FILTER_CODES`].
    pub fn eq_band(&self) -> Option<EqBand> {
        self.eq_band_within(MAX_FREQ_HZ, MAX_Q)
    }

    /// [`RawBand::eq_band`] for a model whose official editor goes up to `max_freq_hz` and `max_q` (the
    /// D900: 22 kHz, Q 15).
    pub fn eq_band_within(&self, max_freq_hz: u32, max_q: f64) -> Option<EqBand> {
        let filter = if self.enabled { filter_type(self.filter)? } else { FilterType::Peaking };
        let gain_db = if self.enabled { f64::from(self.gain.clamp(-120, 120)) / 10.0 } else { 0.0 };
        Some(EqBand {
            freq_hz: f64::from(self.freq_hz.clamp(20, max_freq_hz)),
            q: f64::from(self.q.clamp(1000, (max_q * 10_000.0).round() as u32)) / 10_000.0,
            gain_db,
            filter,
        })
    }

    /// A band from dacctl's terms, at the device's resolution. A peaking band of 0 dB is stored off, as the
    /// official app's empty bands are. `None` for a filter type the device does not have.
    pub fn from_eq_band(band: &EqBand) -> Option<RawBand> {
        RawBand::from_eq_band_within(band, MAX_FREQ_HZ, MAX_Q)
    }

    /// [`RawBand::from_eq_band`] for a model whose official editor goes up to `max_freq_hz` and `max_q`.
    pub fn from_eq_band_within(band: &EqBand, max_freq_hz: u32, max_q: f64) -> Option<RawBand> {
        let filter = filter_code(band.filter)?;
        let gain = (band.gain_db.clamp(-12.0, 12.0) * 10.0).round() as i8;
        Some(RawBand {
            enabled: !(band.filter == FilterType::Peaking && gain == 0),
            filter,
            gain,
            freq_hz: band.freq_hz.round().clamp(20.0, f64::from(max_freq_hz)) as u32,
            q: (band.q.clamp(0.1, max_q) * 10_000.0).round() as u32,
        })
    }
}

/// Highest band frequency and Q of the official editor for most models (the D900's goes to 22 kHz, Q 15).
pub const MAX_FREQ_HZ: u32 = 20_000;
pub const MAX_Q: f64 = 20.0;

/// The band dacctl stores at `index` (from 0) when the user's EQ asks for `new`, of type `filter`, where the
/// device had `old`. A band that is not peaking must be the band read from the device at that place, of the
/// same type: dacctl changes the gain, frequency and Q of such a band but never sets types 2–5 itself
/// ([`FILTER_CODES`]). A peaking band of 0 dB with the frequency and Q of an off band read from the device
/// keeps that band exactly, type included. Errors are messages for the user.
pub fn keep_read_band(index: usize, old: &RawBand, new: RawBand, filter: FilterType) -> Result<RawBand, String> {
    if filter != FilterType::Peaking && !(old.enabled && old.filter == new.filter) {
        return Err(format!(
            "band {}: dacctl sets only peaking bands on TOPPING devices for now; their other filter types are unconfirmed",
            index + 1
        ));
    }
    if !new.enabled && !old.enabled && (old.freq_hz, old.q) == (new.freq_hz, new.q) {
        return Ok(*old);
    }
    Ok(new)
}

/// One PEQ config as a device keeps it (official app, 78 words: 4 of name and band count, the left and
/// right on/off flags and preamps, 11 bands per channel, 4 zero words).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeqConfig {
    /// Up to 15 bytes of UTF-8.
    pub name: String,
    /// Bands in use, 1–11 (a stored 0 reads as 11, as in the official app).
    pub filter_num: u8,
    pub enabled_l: bool,
    pub enabled_r: bool,
    /// [`preamp_value`] encoding.
    pub preamp_l: u32,
    pub preamp_r: u32,
    pub bands_l: [RawBand; BANDS],
    pub bands_r: [RawBand; BANDS],
}

impl PeqConfig {
    /// Parses the words of one config. `None` with fewer than 74.
    pub fn parse(words: &[u32]) -> Option<PeqConfig> {
        if words.len() < PARSED_WORDS {
            return None;
        }
        let head: Vec<u8> = words[..4].iter().flat_map(|&w| hid::word_bytes_le(w)).collect();
        let name_bytes: Vec<u8> = head[..15].iter().take_while(|&&b| b != 0).copied().collect();
        let name = String::from_utf8_lossy(&name_bytes).trim().to_owned();
        let band = |at: usize| RawBand::from_words(words[at], words[at + 1], words[at + 2]);
        Some(PeqConfig {
            name: if name.is_empty() { "Config".to_owned() } else { name },
            filter_num: if head[15] == 0 { BANDS as u8 } else { head[15] },
            enabled_l: words[4] & 0xFF == 1,
            preamp_l: words[5],
            enabled_r: words[6] & 0xFF == 1,
            preamp_r: words[7],
            bands_l: std::array::from_fn(|i| band(8 + 3 * i)),
            bands_r: std::array::from_fn(|i| band(41 + 3 * i)),
        })
    }

    /// The 78 words the official app writes for this config.
    pub fn words(&self) -> Vec<u32> {
        let mut head = [0u8; 16];
        let name = self.name.as_bytes();
        let len = name.len().min(15);
        head[..len].copy_from_slice(&name[..len]);
        head[15] = self.filter_num;
        let mut out: Vec<u32> = head.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        out.extend([u32::from(self.enabled_l), self.preamp_l, u32::from(self.enabled_r), self.preamp_r]);
        out.extend(self.bands_l.iter().flat_map(RawBand::words));
        out.extend(self.bands_r.iter().flat_map(RawBand::words));
        out.extend([0; 4]);
        out
    }

    /// The config as one EQ of `bands` bands, when dacctl can show and edit it: both channels on,
    /// identical, using exactly `bands` bands, with known filter types. `preset` is the config's index.
    pub fn linked_eq(&self, bands: usize, preset: u8) -> Option<Eq> {
        let linked = self.enabled_l
            && self.enabled_r
            && self.preamp_l == self.preamp_r
            && self.bands_l == self.bands_r
            && usize::from(self.filter_num) == bands;
        if !linked {
            return None;
        }
        let bands = self.bands_l[..bands].iter().map(RawBand::eq_band).collect::<Option<Vec<_>>>()?;
        Some(Eq { preamp_db: preamp_db(self.preamp_l), bands, preset: Some(preset) })
    }

    /// A config named `name` holding `eq` on both channels, both on. `None` when the EQ has more than
    /// [`BANDS`] bands, a filter type the device lacks, or a preamp outside −12–0 dB. Check the EQ against
    /// the model's `EqSpec` first.
    pub fn from_eq(name: &str, eq: &Eq) -> Option<PeqConfig> {
        if eq.bands.len() > BANDS {
            return None;
        }
        let preamp = preamp_value((eq.preamp_db * 10.0).round() / 10.0)?;
        let mut bands = [RawBand::OFF; BANDS];
        for (slot, band) in bands.iter_mut().zip(&eq.bands) {
            *slot = RawBand::from_eq_band(band)?;
        }
        Some(PeqConfig {
            name: name.to_owned(),
            filter_num: eq.bands.len() as u8,
            enabled_l: true,
            enabled_r: true,
            preamp_l: preamp,
            preamp_r: preamp,
            bands_l: bands,
            bands_r: bands,
        })
    }
}

impl PeqConfig {
    /// This config holding `eq` on both channels, both on, with its name kept. A band that is not peaking
    /// must be the band read from the device at that place, of the same type: dacctl changes the gain,
    /// frequency and Q of such a band but never sets types 2–5 itself ([`FILTER_CODES`]). A peaking band
    /// of 0 dB with the frequency and Q of an off band read from the device keeps that band exactly, type
    /// included. Errors are messages for the user; check the EQ's ranges first.
    pub fn with_eq(&self, eq: &Eq) -> Result<PeqConfig, String> {
        self.with_eq_filters(eq, false)
    }

    /// [`PeqConfig::with_eq`] for a model whose filter types are confirmed (`any_filter`): every type of
    /// [`FILTER_CODES`] may be set. Off bands left alone keep their stored values either way.
    pub fn with_eq_filters(&self, eq: &Eq, any_filter: bool) -> Result<PeqConfig, String> {
        if any_filter {
            let mut config = PeqConfig::from_eq(&self.name, eq).ok_or("the device cannot store this EQ")?;
            for (i, slot) in config.bands_l.iter_mut().enumerate().take(eq.bands.len()) {
                let old = &self.bands_l[i];
                if !slot.enabled && !old.enabled && (old.freq_hz, old.q) == (slot.freq_hz, slot.q) {
                    *slot = *old;
                }
            }
            config.bands_r = config.bands_l;
            return Ok(config);
        }
        let mut config = PeqConfig::from_eq(&self.name, eq).ok_or("the device cannot store this EQ")?;
        for (i, slot) in config.bands_l.iter_mut().enumerate().take(eq.bands.len()) {
            *slot = keep_read_band(i, &self.bands_l[i], *slot, eq.bands[i].filter)?;
        }
        config.bands_r = config.bands_l;
        Ok(config)
    }
}

/// How the official app stores a config into a slot on the DX5 II: select the slot (`SWITCH_MCU_CONFIG`,
/// 120 ms), write the preamps and on/off flags (10 ms), then each band's ten values, left then right
/// (10 ms after each band, 20 ms more after the last). The values are clamped as the official app clamps
/// them. No frame is acknowledged. `slot` `None` leaves out the selection.
pub fn runtime_writes(layout: Layout, slot: Option<u8>, config: &PeqConfig) -> Vec<Request> {
    let write = |cmd, data, settle| hid::send(Frame::write(cmd, data), layout, settle);
    let mut out = Vec::with_capacity(5 + 10 * BANDS);
    if let Some(slot) = slot {
        out.push(write(hid::cmd::SWITCH_MCU_CONFIG, u32::from(slot), 120));
    }
    out.push(write(CMD_PREAMP_L, config.preamp_l, 0));
    out.push(write(CMD_ENABLE_L, u32::from(config.enabled_l), 0));
    out.push(write(CMD_PREAMP_R, config.preamp_r, 0));
    out.push(write(CMD_ENABLE_R, u32::from(config.enabled_r), 10));
    let values = |b: &RawBand| {
        [
            u32::from(b.filter.clamp(1, 5)),
            b.freq_hz.clamp(20, 20_000),
            i32::from(b.gain.clamp(-120, 120)) as u32,
            b.q.clamp(1000, 200_000),
            u32::from(b.enabled),
        ]
    };
    for (i, (left, right)) in config.bands_l.iter().zip(&config.bands_r).enumerate() {
        let band = i as u8 + 1;
        let last = i == BANDS - 1;
        let params = values(left).into_iter().chain(values(right)).enumerate();
        for (p, data) in params {
            let settle = match (p, last) {
                (9, false) => 10,
                (9, true) => 30,
                _ => 0,
            };
            out.push(write(band_cmd(band, p as u8 + 1), data, settle));
        }
    }
    out
}

/// What an upload brought: the configs (in device order, `None` for one whose frames did not all arrive)
/// and the index the header reported as in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub configs: Vec<Option<PeqConfig>>,
    pub current: Option<u32>,
}

/// Collects a PEQ config upload ([`hid::cmd::UPLOAD`] frames), as the official app's collector does for
/// the DX5 II: a header of two frames (`total` 2: the config count, then the index in use), then each
/// config as `total` (78) frames numbered from 0. Frames before the first one numbered 0 are ignored.
#[derive(Debug, Default, Clone)]
pub struct ConfigUpload {
    started: bool,
    expected: Option<usize>,
    current: Option<u32>,
    frame_len: Option<usize>,
    done_configs: usize,
    words: Vec<Option<u32>>,
}

impl ConfigUpload {
    /// Whether an upload has begun and not finished.
    pub fn in_progress(&self) -> bool {
        self.started
    }

    /// Takes one `UPLOAD` frame. Returns the upload once the header's count of configs has arrived.
    pub fn push(&mut self, frame: &Frame) -> Option<Upload> {
        if !self.started {
            if frame.cur != 0 {
                return None;
            }
            *self = ConfigUpload { started: true, ..ConfigUpload::default() };
        }
        let total = usize::from(frame.total);
        if total == 2 {
            match frame.cur {
                0 => {
                    *self = ConfigUpload { started: true, ..ConfigUpload::default() };
                    self.expected = Some(frame.data as usize).filter(|&n| n < 100);
                }
                1 => {
                    self.current = Some(frame.data);
                    if self.expected == Some(0) {
                        return Some(self.finish());
                    }
                }
                _ => {}
            }
            return None;
        }
        if total < 70 {
            return None;
        }
        let len = *self.frame_len.get_or_insert(total);
        let cur = usize::from(frame.cur);
        if cur >= len {
            return None;
        }
        let at = self.done_configs * len + cur;
        if self.words.len() <= at {
            self.words.resize(at + 1, None);
        }
        self.words[at] = Some(frame.data);
        if cur == len - 1 {
            self.done_configs += 1;
            if self.done_configs >= self.expected.unwrap_or(3) {
                return Some(self.finish());
            }
        }
        None
    }

    fn finish(&mut self) -> Upload {
        let len = self.frame_len.unwrap_or(CONFIG_WORDS);
        let count = self.expected.unwrap_or(self.done_configs);
        let configs = (0..count)
            .map(|n| {
                let words: Option<Vec<u32>> =
                    (0..len).map(|i| self.words.get(n * len + i).copied().flatten()).collect();
                words.and_then(|w| PeqConfig::parse(&w))
            })
            .collect();
        let upload = Upload { configs, current: self.current };
        *self = ConfigUpload::default();
        upload
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The official writer (module 24729, `w`) on a config named "devconfig1": 11 bands, both channels on,
    /// preamp −3.5 dB, band 1 peaking 1000 Hz +3 dB Q 1.41, band 2 low shelf (code 4) 105 Hz −2.5 dB
    /// Q 0.707, the rest the official empty band.
    const OFFICIAL_WORDS: [u32; 78] = {
        let mut w = [0u32; 78];
        let head = [0x63766564, 0x69666E6F, 0x00003167, 0x0B000000, 0x00000001, 0x0156310D, 0x00000001, 0x0156310D];
        let mut i = 0;
        while i < 8 {
            w[i] = head[i];
            i += 1;
        }
        let bands = [0x001E0101, 0x000003E8, 0x00003714, 0x00E70401, 0x00000069, 0x00001B9E];
        let mut ch = 0;
        while ch < 2 {
            let base = 8 + 33 * ch;
            let mut j = 0;
            while j < 6 {
                w[base + j] = bands[j];
                j += 1;
            }
            let mut k = 2;
            while k < 11 {
                w[base + 3 * k] = 0x00000100;
                w[base + 3 * k + 1] = 0x00000278;
                w[base + 3 * k + 2] = 0x00001B9E;
                k += 1;
            }
            ch += 1;
        }
        w
    };

    fn sample() -> PeqConfig {
        let mut bands = [RawBand::OFF; BANDS];
        bands[0] = RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 };
        bands[1] = RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 };
        PeqConfig {
            name: "devconfig1".into(),
            filter_num: 11,
            enabled_l: true,
            enabled_r: true,
            preamp_l: 0x0156310D,
            preamp_r: 0x0156310D,
            bands_l: bands,
            bands_r: bands,
        }
    }

    #[test]
    fn configs_round_trip_through_the_official_layout() {
        assert_eq!(sample().words(), OFFICIAL_WORDS.to_vec());
        assert_eq!(PeqConfig::parse(&OFFICIAL_WORDS), Some(sample()));
        assert_eq!(PeqConfig::parse(&OFFICIAL_WORDS[..74]), Some(sample()));
        assert_eq!(PeqConfig::parse(&OFFICIAL_WORDS[..73]), None);
        // A stored band count of 0 reads as 11; an empty name as "Config".
        let mut words = OFFICIAL_WORDS;
        words[..4].copy_from_slice(&[0, 0, 0, 0]);
        let parsed = PeqConfig::parse(&words).unwrap();
        assert_eq!((parsed.name.as_str(), parsed.filter_num), ("Config", 11));
    }

    /// Values from the official encoder (module 24729, `r`).
    #[test]
    fn preamp_values_follow_the_official_table() {
        assert_eq!(preamp_value(-3.5), Some(0x0156310D));
        assert_eq!(preamp_value(-12.0), Some(0x0821900));
        assert_eq!(preamp_value(0.0), Some(PREAMP_UNITY));
        assert_eq!(preamp_value(-4.9), Some(0x1269FF0));
        assert_eq!(preamp_value(-3.0), Some(0x16A77C4));
        assert_eq!(preamp_value(0.1), None);
        assert_eq!(preamp_value(-12.1), None);
        assert_eq!(preamp_value(f64::NAN), None);
        for tenths in 0..=120 {
            let db = -f64::from(tenths) / 10.0;
            let decoded = preamp_db(preamp_value(db).unwrap());
            // −4.9 and −10.4 dB share the value of −4.8 and −10.3 dB in the official table.
            let expected = match tenths {
                49 => -4.8,
                104 => -10.3,
                _ => db,
            };
            assert!((decoded - expected).abs() < 1e-9, "{db}: {decoded}");
        }
        assert_eq!(preamp_db(0x016A_77E5), -3.0);
        // Between two table values: the one nearer 0 dB, as the official parser reads it.
        assert_eq!(preamp_db(0x0156310D + 5), -3.4);
        // Above unity gain, by the formula: +6.0 dB.
        assert_eq!(preamp_db(0x03FD_9306), 6.0);
    }

    #[test]
    fn a_linked_config_is_one_eq() {
        let eq = sample().linked_eq(11, 2).unwrap();
        assert_eq!(eq.preset, Some(2));
        assert_eq!(eq.preamp_db, -3.5);
        assert_eq!(eq.bands[0], EqBand::peaking(1000.0, 1.41, 3.0));
        assert_eq!(eq.bands[1], EqBand { freq_hz: 105.0, q: 0.707, gain_db: -2.5, filter: FilterType::LowShelf });
        assert_eq!(eq.bands[2], EqBand::peaking(632.0, 0.707, 0.0));
        assert_eq!(PeqConfig::from_eq("devconfig1", &eq), Some(sample()));
        assert_eq!(sample().linked_eq(10, 2), None);
    }

    #[test]
    fn with_eq_keeps_types_and_off_bands_as_read() {
        let mut old = sample();
        // An off band of another type, as read from the device.
        old.bands_l[5] = RawBand { enabled: false, filter: 3, gain: 12, freq_hz: 80, q: 5000 };
        old.bands_r[5] = old.bands_l[5];
        let eq = old.linked_eq(11, 0).unwrap();
        assert_eq!(eq.bands[5], EqBand::peaking(80.0, 0.5, 0.0));
        assert_eq!(old.with_eq(&eq), Ok(old.clone()));
        // The shelf read from the device can be changed, but not become another type.
        let mut louder = eq.clone();
        louder.bands[1].gain_db = -4.0;
        assert_eq!(old.with_eq(&louder).unwrap().bands_r[1].gain, -40);
        let mut other = eq.clone();
        other.bands[1].filter = FilterType::HighShelf;
        assert!(old.with_eq(&other).unwrap_err().contains("band 2"));
        let mut new_shelf = eq.clone();
        new_shelf.bands[3].filter = FilterType::LowShelf;
        assert!(old.with_eq(&new_shelf).is_err());
        // An off band moved is stored as the official app's empty band would be: off and peaking.
        let mut moved = eq;
        moved.bands[5].freq_hz = 90.0;
        assert_eq!(
            old.with_eq(&moved).unwrap().bands_l[5],
            RawBand { freq_hz: 90, ..RawBand { q: 5000, ..RawBand::OFF } }
        );
        assert_eq!(as_peaking(&louder).bands[1].filter, FilterType::Peaking);
    }

    #[test]
    fn configs_dacctl_cannot_show_as_one_eq() {
        let mut split = sample();
        split.bands_r[0].gain = 20;
        assert_eq!(split.linked_eq(11, 0), None);
        let mut off = sample();
        off.enabled_r = false;
        assert_eq!(off.linked_eq(11, 0), None);
        let mut unknown = sample();
        unknown.bands_l[3] = RawBand { enabled: true, filter: 7, ..RawBand::OFF };
        unknown.bands_r[3] = unknown.bands_l[3];
        assert_eq!(unknown.linked_eq(11, 0), None);
    }

    /// The official DX5 II writer (module 27215, `w`) on the sample config, slot 2: values per command.
    #[test]
    fn runtime_writes_follow_the_official_order() {
        let requests = runtime_writes(Layout::Shifted, Some(2), &sample());
        assert_eq!(requests.len(), 1 + 4 + 10 * BANDS);
        let frames: Vec<(u16, u32)> = requests
            .iter()
            .map(|r| {
                let f = hid::parse(r.packet.data()).unwrap();
                assert_eq!((f.protocol_type, f.total, f.cur), (hid::WRITE_NACK, 1, 1));
                (f.cmd, f.data)
            })
            .collect();
        assert_eq!(
            frames[..15],
            [
                (0x110E, 2),
                (0x9C01, 0x0156310D),
                (0x9C02, 1),
                (0x9C03, 0x0156310D),
                (0x9C04, 1),
                (0x9101, 1),
                (0x9102, 0x3E8),
                (0x9103, 0x1E),
                (0x9104, 0x3714),
                (0x9105, 1),
                (0x9106, 1),
                (0x9107, 0x3E8),
                (0x9108, 0x1E),
                (0x9109, 0x3714),
                (0x910A, 1),
            ]
        );
        assert_eq!(frames[15..20], [(0x9201, 4), (0x9202, 0x69), (0x9203, 0xFFFF_FFE7), (0x9204, 0x1B9E), (0x9205, 1)]);
        assert_eq!(frames.last(), Some(&(0x9B0A, 0)));
        let settles: Vec<u32> = requests.iter().map(|r| r.settle_ms).filter(|&s| s > 0).collect();
        assert_eq!(settles, [vec![120, 10], vec![10; 10], vec![30]].concat());
        assert!(requests.iter().all(|r| r.reply.is_none()));
        assert_eq!(runtime_writes(Layout::Shifted, None, &sample()).len(), 4 + 10 * BANDS);
    }

    fn upload_frames(configs: &[PeqConfig], current: u32) -> Vec<Frame> {
        let frame = |total, cur, data| Frame { protocol_type: hid::READ_ACK, total, cur, cmd: hid::cmd::UPLOAD, data };
        let mut out = vec![frame(2, 0, configs.len() as u32), frame(2, 1, current)];
        for config in configs {
            out.extend(config.words().into_iter().enumerate().map(|(i, w)| frame(78, i as u8, w)));
        }
        out
    }

    #[test]
    fn uploads_collect_every_config() {
        let mut second = sample();
        second.name = "Bass".into();
        let frames = upload_frames(&[sample(), second.clone()], 1);
        let mut upload = ConfigUpload::default();
        let (last, rest) = frames.split_last().unwrap();
        for f in rest {
            assert_eq!(upload.push(f), None);
            assert!(upload.in_progress());
        }
        assert_eq!(upload.push(last), Some(Upload { configs: vec![Some(sample()), Some(second)], current: Some(1) }));
        assert!(!upload.in_progress());
    }

    #[test]
    fn uploads_mark_configs_with_missing_frames_and_skip_a_late_start() {
        let mut frames = upload_frames(&[sample(), sample()], 0);
        frames.remove(2 + 10);
        let mut upload = ConfigUpload::default();
        // A frame that is not numbered 0 before the start is ignored.
        assert_eq!(upload.push(&frames[3]), None);
        assert!(!upload.in_progress());
        let result = frames.iter().find_map(|f| upload.push(f)).unwrap();
        assert_eq!(result.configs, vec![None, Some(sample())]);
    }

    #[test]
    fn an_empty_upload_ends_with_its_header() {
        let mut upload = ConfigUpload::default();
        let frames = upload_frames(&[], 0);
        assert_eq!(upload.push(&frames[0]), None);
        assert_eq!(upload.push(&frames[1]), Some(Upload { configs: vec![], current: Some(0) }));
    }
}
