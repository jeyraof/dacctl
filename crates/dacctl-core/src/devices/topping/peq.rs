//! TOPPING PEQ configs: the numbered configs a device keeps, how they arrive ([`ConfigUpload`]), their
//! 78-word layout ([`PeqConfig`]), the preamp value table, and the per-value writes that store one
//! ([`runtime_writes`]).
//!
//! Spec: `docs/protocols/topping/hid.md` ("PEQ 설정"). Layouts and values follow the official TOPPING Home
//! WEB app (config parser and writer, module 24729; DX5 II writes, module 27215).
//!
//! A config has a name, a band count, and separate left and right channels, each with an on/off flag, a
//! preamp and 11 bands. Drivers that edit one channel show a config as an [`Eq`] only when both channels
//! are on and identical ([`PeqConfig::linked_eq`]) and write both channels the same. The official PEQ editor
//! edits the two channels apart and writes as the user edits ([`PeqConfig::stereo`], [`live_frames`],
//! [`config_writes`], [`PeqConfig::mask_after_save`]; docs/protocols/topping/hid.md "PEQ 편집기").

use crate::eq::{Eq, EqBand, EqChannel, EqEdit, FilterType, StereoEq};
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

// TOPPING PEQ
/// The official app's preamp values for 0.0, +0.1, … +12.1 dB, by tenths of a dB (module 24729 `n`,
/// `1h15zbw-4eofh.js:1982` of the `topping-base/pretty` copy). Like [`PREAMP_TABLE`] they are close to
/// `round(2^25 · 10^(dB/20))` but not equal, and three places are off: +2.5 dB is about +2.52 dB, +3.5 dB about
/// +3.47 dB, and the +7.7 dB value repeats at +7.8 dB, so that from +7.8 dB on each value is the formula's for
/// 0.1 dB less (+12.0 dB is about +11.9 dB). Kept as the official app has it so that dacctl sends the same bytes.
pub const PREAMP_TABLE_POSITIVE: [u32; 122] = [
    0x2000000, 0x205EDAE, 0x20BECED, 0x211FE21, 0x2182129, 0x21E5668, 0x2249E23, 0x22AF859, //
    0x2316590, 0x237E5A7, 0x23E7924, 0x2452007, 0x24BDAB5, 0x252A94F, 0x2598C19, 0x2608355, //
    0x2678F25, 0x26EAFEE, 0x275E5AF, 0x27D30F0, 0x28491F2, 0x28C0895, 0x293955F, 0x29B3892, //
    0x2A2F273, 0x2ABA12B, 0x2B2AB25, 0x2BAAA9F, 0x2C2C1B1, 0x2CAF0BF, 0x2D3380C, 0x2DB97DD, //
    0x2E41094, 0x2ECA276, 0x2F54DA4, 0x2FC1615, 0x306F177, 0x30FEAA2, 0x318FE69, 0x3222D2F, //
    0x32B7718, 0x334DC87, 0x33E5DE1, 0x347FB48, 0x351B541, 0x35B8C32, 0x365801B, 0x36F91A3, //
    0x379C0EB, 0x3840E7B, 0x38E7A95, 0x399057D, 0x3A3AFB7, 0x3AE79AA, 0x3B96377, 0x3C46DA4, //
    0x3CF9873, 0x3DAE46C, 0x3E651F3, 0x3F1E14B, 0x3FD92FB, 0x4096744, 0x4155E8D, 0x421797C, //
    0x42DB834, 0x43A1B3A, 0x446A2F4, 0x4534FC6, 0x4602235, 0x46D1AA8, 0x47A39A3, 0x4877F6B, //
    0x494EC84, 0x4A28177, 0x4B03EA7, 0x4BE249A, 0x4CC33B5, 0x4DA6CA0, 0x4DA6CA0, 0x4E8CF7C, //
    0x4F75D35, 0x50615EB, 0x514FA48, 0x5240AD0, 0x533480A, 0x542B25B, 0x5524A8C, 0x56210BE, //
    0x57205DD, 0x5822A2C, 0x5927E73, 0x5A302F7, 0x5B3B8A1, 0x5C49FB6, 0x5D5B8FD, 0x5E704DD, //
    0x5F883FD, 0x60A3704, 0x61C1E9A, 0x62E3B25, 0x6408D6D, 0x65315F8, 0x665D590, 0x678CC9A, //
    0x68BFBDF, 0x69F6427, 0x6B305D9, 0x6C6E1BD, 0x6DAF87A, 0x6EF4ADB, 0x703D966, 0x718A4E3, //
    0x72DAE1C, 0x742F598, 0x7587C41, 0x76E429E, 0x7844998, 0x79A91B8, 0x7B11C08, 0x7C7E931, //
    0x7DEF9DB, 0x7F64EF0,
];

/// JavaScript's `Math.round` (halves up), which the official app rounds every value with.
pub(crate) fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The value the official app writes for a preamp of `db`, −12 to +12 dB (module 24729 `r`,
/// `1h15zbw-4eofh.js:2000–2005`): the table entry `round(10 · |dB|)` of [`PREAMP_TABLE`] below 0 dB and of
/// [`PREAMP_TABLE_POSITIVE`] from 0 dB. `None` outside that range. Models whose official editor stops at 0 dB say
/// so in their `EqSpec`.
pub fn preamp_value(db: f64) -> Option<u32> {
    if !db.is_finite() || !(-12.0..=12.0).contains(&db) {
        return None;
    }
    let index = js_round(10.0 * db.abs()) as usize;
    let table = if db >= 0.0 { &PREAMP_TABLE_POSITIVE } else { &PREAMP_TABLE };
    table.get(index.min(table.len() - 1)).copied()
}

/// A preamp value in dB, to 0.1 dB, as the official parser reads it (module 24729 `i`,
/// `1h15zbw-4eofh.js:1984–1998`): a table value is its index, a value between two table values the one nearer
/// 0 dB. The repeated values read as the first of them (+7.8 dB as +7.7 dB). Values outside the tables, which the
/// official parser reads as 0 dB, are converted with `20 log10(value / 2^25)`.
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
    // TOPPING PEQ
    let top = PREAMP_TABLE_POSITIVE[PREAMP_TABLE_POSITIVE.len() - 1];
    if value > PREAMP_UNITY && value <= top {
        let tenths = PREAMP_TABLE_POSITIVE
            .iter()
            .position(|&v| v == value)
            .or_else(|| PREAMP_TABLE_POSITIVE.windows(2).position(|w| value > w[0] && value < w[1]))
            .unwrap_or(0);
        return tenths as f64 / 10.0;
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

// TOPPING PEQ: the official PEQ editor (the `/peq` and `/device/peq` pages, chunk `1wiyw18q651v2.js`, cited by the
// lines of the prettier copy `editor.js`) and the store calls it makes (module 79381, `3er7i7q7qs1tw.js` of the
// `topping/dx1/pretty` copy). docs/protocols/topping/hid.md "PEQ 편집기".

/// The highest Q the official PEQ editor sets and shows (`t1`, `t5`: `editor.js:3200–3241`). Its store writes up to
/// Q 20 (15 for the D900 and DX9 Discrete).
pub const EDITOR_MAX_Q: f64 = 15.0;

/// Bands the official PEQ editor edits (`tL`, `o1`: `editor.js:2952–2957`, `5955–5965`): at most 10. It keeps 10 in
/// a config it changed, so the store writes the 11th as the empty band.
pub const EDITOR_BANDS: usize = 10;

impl RawBand {
    /// The band's values whether it is on or off, as the official editor shows them (`t1`): 20 Hz to `max_freq_hz`,
    /// ±12 dB, Q 0.1 to `max_q`. `None` for a filter type outside [`FILTER_CODES`] (the editor would show it as
    /// peaking; dacctl does not show such a config).
    pub fn values_within(&self, max_freq_hz: u32, max_q: f64) -> Option<EqBand> {
        Some(EqBand {
            freq_hz: f64::from(self.freq_hz.clamp(20, max_freq_hz)),
            q: f64::from(self.q.clamp(1000, (max_q * 10_000.0).round() as u32)) / 10_000.0,
            gain_db: f64::from(self.gain.clamp(-120, 120)) / 10.0,
            filter: filter_type(self.filter)?,
        })
    }

    /// A band from its values and its switch, encoded as the official store encodes them (`setDevicePeq*`, `iH`):
    /// frequency rounded into 20–20000 Hz, gain `round(10 × dB)` within ±12 dB, Q `round(10000 × Q)` within 0.1–20.
    /// `None` for a filter type the devices do not have.
    pub fn from_values(band: &EqBand, on: bool) -> Option<RawBand> {
        Some(RawBand {
            enabled: on,
            filter: filter_code(band.filter)?,
            gain: js_round(10.0 * band.gain_db.clamp(-12.0, 12.0)) as i8,
            freq_hz: js_round(band.freq_hz).clamp(20.0, f64::from(MAX_FREQ_HZ)) as u32,
            q: js_round(10_000.0 * band.q.clamp(0.1, MAX_Q)) as u32,
        })
    }
}

impl PeqConfig {
    /// The config as the official editor shows it: both channels as a [`StereoEq`] of the first `bands` bands, with
    /// their switches, and `preset` its index. `separate` is the config's bit of the L/R mask (`0x1112`) when the device
    /// reported one; without it, whether the channels differ (`editor.js:4960–4975`). `None` when a band has a filter
    /// type outside [`FILTER_CODES`] or a preamp is outside ±12 dB.
    pub fn stereo(&self, bands: usize, preset: u8, separate: Option<bool>, max_q: f64) -> Option<StereoEq> {
        let channel = |preamp: u32, raw: &[RawBand; BANDS]| -> Option<(Eq, Vec<bool>)> {
            let preamp_db = preamp_db(preamp);
            if !(-12.0..=12.0).contains(&preamp_db) {
                return None;
            }
            let shown = &raw[..bands.min(BANDS)];
            let values = shown.iter().map(|b| b.values_within(MAX_FREQ_HZ, max_q)).collect::<Option<Vec<_>>>()?;
            Some((Eq { preamp_db, bands: values, preset: Some(preset) }, shown.iter().map(|b| b.enabled).collect()))
        };
        let (left, left_on) = channel(self.preamp_l, &self.bands_l)?;
        let (right, right_on) = channel(self.preamp_r, &self.bands_r)?;
        let mut eq = StereoEq { left, right, left_on, right_on, separate: false };
        eq.separate = separate.unwrap_or_else(|| eq.channels_differ());
        Some(eq)
    }

    /// This config holding `eq` (both channels, their switches), as the official editor leaves its store after an edit
    /// (`o1`, `cw`): the first bands from `eq`, the rest the official empty band (the editor keeps 10 bands, and the
    /// store writes a missing one as the empty band, `iH`). The preamps go through the official table; the name, band
    /// count and channel switches stay. Errors are messages for the user; check the ranges first.
    pub fn with_stereo(&self, eq: &StereoEq) -> Result<PeqConfig, String> {
        let channel = |ch: &Eq, on: &[bool]| -> Result<(u32, [RawBand; BANDS]), String> {
            if ch.bands.len() > BANDS || on.len() != ch.bands.len() {
                return Err(format!("expected at most {BANDS} bands and a switch for each"));
            }
            let preamp =
                preamp_value((ch.preamp_db * 10.0).round() / 10.0).ok_or("the preamp must be −12 to +12 dB")?;
            let mut bands = [RawBand::OFF; BANDS];
            for (i, (slot, band)) in bands.iter_mut().zip(&ch.bands).enumerate() {
                *slot =
                    RawBand::from_values(band, on[i]).ok_or_else(|| format!("band {}: unknown filter type", i + 1))?;
            }
            Ok((preamp, bands))
        };
        let (preamp_l, bands_l) = channel(&eq.left, &eq.left_on)?;
        let (preamp_r, bands_r) = channel(&eq.right, &eq.right_on)?;
        Ok(PeqConfig { preamp_l, preamp_r, bands_l, bands_r, ..self.clone() })
    }

    /// Whether the channels differ, as the official save decides the L/R mask (`av`, `3er7i7q7qs1tw.js:3195–3204`):
    /// the channel switches, the preamps, or any of the first `filter_num` bands (switch, type, frequency, gain, Q).
    pub fn channels_differ(&self) -> bool {
        let n = usize::from(self.filter_num).clamp(1, BANDS);
        let band = |b: &RawBand| (b.enabled, b.filter.clamp(1, 5), b.freq_hz, b.gain, b.q);
        self.enabled_l != self.enabled_r
            || preamp_db(self.preamp_l) != preamp_db(self.preamp_r)
            || self.bands_l[..n].iter().zip(&self.bands_r[..n]).any(|(l, r)| band(l) != band(r))
    }

    /// The L/R mask (`0x1112`) once this config is stored into `slot`, when it changes (official `X2`,
    /// `3er7i7q7qs1tw.js:5534–5546`): the slot's bit set when the channels differ and cleared when they are alike, on
    /// the mask the device reported or on 0 when it reported none. `None` when the mask stays.
    pub fn mask_after_save(&self, mask: Option<u32>, slot: u8) -> Option<u32> {
        let bit = 1u32 << slot;
        let base = mask.unwrap_or(0);
        let next = if self.channels_differ() { base | bit } else { base & !bit };
        (mask != Some(next)).then_some(next)
    }
}

/// The frames the official store sends for one edit of the selected config (`setDevicePeqFilterType`,
/// `…Frequency`, `…Gain`, `…Q`, `…BandEnabled`, `setDevicePreampGain`: `3er7i7q7qs1tw.js:5244–5346`, with `iB`,
/// `2817–2836`), `config` being the config after the edit. For each value the edit changes, in the order type,
/// frequency, gain, Q (`t4`, `editor.js:3247–3259`): the left channel's value and its band's switch as the config
/// has it, then the right's, for the channels the edit covers. A switch: the switch frames. A preamp: the value and
/// the channel's on flag 1. Values are encoded as the store encodes them (frequency rounded into 20–20000 Hz, gain
/// `round(10 × dB)` within ±12 dB as 32-bit two's complement, Q `round(10000 × Q)` within 0.1–20, preamp by the
/// official table); check their ranges first. `switches` is false for a model whose store sends values without the
/// band's switch (the DX9 Discrete, `iB`'s last branch). Pairs of command and value; every frame is a writeNack,
/// `01 01`, sent without waiting.
pub fn live_frames(config: &PeqConfig, edit: &EqEdit, switches: bool) -> Vec<(u16, u32)> {
    let sides = |channel: EqChannel| {
        [(channel.covers_left(), false), (channel.covers_right(), true)]
            .into_iter()
            .filter(|&(on, _)| on)
            .map(|(_, r)| r)
    };
    let mut out = Vec::new();
    match *edit {
        EqEdit::Preamp { channel, db } => {
            let value = preamp_value(db.clamp(-12.0, 12.0)).unwrap_or(PREAMP_UNITY);
            for right in sides(channel) {
                let (preamp, on) = if right { (CMD_PREAMP_R, CMD_ENABLE_R) } else { (CMD_PREAMP_L, CMD_ENABLE_L) };
                out.extend([(preamp, value), (on, 1)]);
            }
        }
        EqEdit::Band { channel, band, change } => {
            if band >= BANDS {
                return out;
            }
            let number = band as u8 + 1;
            let values = [
                change.filter.and_then(filter_code).map(|c| (1, u32::from(c))),
                change.freq_hz.map(|f| (2, js_round(f).clamp(20.0, f64::from(MAX_FREQ_HZ)) as u32)),
                change.gain_db.map(|g| (3, js_round(10.0 * g.clamp(-12.0, 12.0)) as i32 as u32)),
                change.q.map(|q| (4, js_round(10_000.0 * q.clamp(0.1, MAX_Q)) as u32)),
            ];
            for (param, value) in values.into_iter().flatten() {
                for right in sides(channel) {
                    let (offset, bands) = if right { (5, &config.bands_r) } else { (0, &config.bands_l) };
                    out.push((band_cmd(number, param + offset), value));
                    if switches {
                        out.push((band_cmd(number, 5 + offset), u32::from(bands[band].enabled)));
                    }
                }
            }
            if let Some(on) = change.on {
                for right in sides(channel) {
                    out.push((band_cmd(number, if right { 10 } else { 5 }), u32::from(on)));
                }
            }
        }
    }
    out
}

/// How the official store writes a whole config with one frame per value (`iH`, `3er7i7q7qs1tw.js:2837–2863`, used by
/// its save for the models that edit with these frames): the slot selected first (`0x110E`, 60 ms) unless `slot` is
/// `None`; the left preamp, the left channel's switch, the right preamp, the right switch; then each of the 11 bands'
/// ten values (left type, frequency, gain, Q, switch, then the right's), 10 ms after every second band and 20 ms after
/// the last. The values are clamped as the store clamps them (type 1–5, 20–20000 Hz, ±12 dB, Q 0.1 to `max_q`), and
/// the preamps go through the official table from their value in dB, as the store keeps them (so a stored −3 dB of
/// `0x016A77E5` is written as the table's `0x016A77C4`). All writeNack, `01 01`, none acknowledged.
pub fn config_writes(layout: Layout, slot: Option<u8>, config: &PeqConfig, max_q: f64) -> Vec<Request> {
    let write = |cmd, data, settle| hid::send(Frame::write(cmd, data), layout, settle);
    let preamp = |value: u32| preamp_value(preamp_db(value)).unwrap_or(PREAMP_UNITY);
    let mut out = Vec::with_capacity(5 + 10 * BANDS);
    if let Some(slot) = slot {
        out.push(write(hid::cmd::SWITCH_MCU_CONFIG, u32::from(slot), 60));
    }
    out.push(write(CMD_PREAMP_L, preamp(config.preamp_l), 0));
    out.push(write(CMD_ENABLE_L, u32::from(config.enabled_l), 0));
    out.push(write(CMD_PREAMP_R, preamp(config.preamp_r), 0));
    out.push(write(CMD_ENABLE_R, u32::from(config.enabled_r), 0));
    let max_q = (max_q * 10_000.0).round() as u32;
    let values = |b: &RawBand| {
        [
            u32::from(b.filter.clamp(1, 5)),
            b.freq_hz.clamp(20, MAX_FREQ_HZ),
            i32::from(b.gain.clamp(-120, 120)) as u32,
            b.q.clamp(1000, max_q),
            u32::from(b.enabled),
        ]
    };
    for (i, (left, right)) in config.bands_l.iter().zip(&config.bands_r).enumerate() {
        let band = i as u8 + 1;
        for (p, data) in values(left).into_iter().chain(values(right)).enumerate() {
            let settle = match p {
                9 if i == BANDS - 1 => 20,
                9 if i % 2 == 1 => 10,
                _ => 0,
            };
            out.push(write(band_cmd(band, p as u8 + 1), data, settle));
        }
    }
    out
}

// TOPPING PEQ: config names as the official app cleans, deduplicates and writes them (`3er7i7q7qs1tw.js` of the
// `topping/dx1/pretty` copy; the same code for every model).

/// The longest config name the official app writes (module 41719 `l`, `3er7i7q7qs1tw.js:2194`): 14 bytes.
pub const NAME_MAX: usize = 14;

/// A config name as the official app cleans one up (`nt`, `3er7i7q7qs1tw.js:1974–1982`): trimmed, without control
/// characters and anything outside printable ASCII, cut to `max` bytes.
pub fn clean_name(name: &str, max: usize) -> String {
    name.trim().chars().filter(|c| (' '..='~').contains(c)).take(max).collect()
}

/// A name no other config has, as the official app makes one (`eE`, `3er7i7q7qs1tw.js:2345–2354`, with `eC`, `eq`,
/// `eM` `2317–2334`): the cleaned name, or the cleaned `fallback` when it is empty ("Config" when that is empty too).
/// Taken are the names in `names` (letter case and spaces around aside) but `exclude`, the config's own name when it is
/// renamed. On a clash: the name without a trailing "(n)" (or the fallback), cut to fit, with "(1)", "(2)" … The
/// official callers' fallbacks: its PEQ editor's rename "Config {n}" (`editor.js:5226–5238`), the store's rename
/// `devconfig{n}` (`3er7i7q7qs1tw.js:4501`), a new config "devconfig" (`4368`), all with `n` the slot from 1.
pub fn unique_name(name: &str, names: &[&str], exclude: Option<&str>, fallback: &str) -> String {
    let key = |n: &str| n.trim().to_lowercase();
    let excluded = exclude.map(key);
    let taken =
        |n: &str| names.iter().map(|o| key(o)).any(|k| !k.is_empty() && Some(&k) != excluded.as_ref() && k == key(n));
    let fallback = Some(clean_name(fallback, NAME_MAX)).filter(|f| !f.is_empty()).unwrap_or_else(|| "Config".into());
    let name = Some(clean_name(name, NAME_MAX)).filter(|n| !n.is_empty()).unwrap_or_else(|| fallback.clone());
    if !taken(&name) {
        return name;
    }
    // `eM`: `^(.*?)(?:\((\d+)\))?$`, the part before a trailing "(digits)".
    let stripped = match name.rfind('(') {
        Some(at)
            if name.ends_with(')')
                && name.len() > at + 2
                && name[at + 1..name.len() - 1].chars().all(|c| c.is_ascii_digit()) =>
        {
            name[..at].trim().to_owned()
        }
        _ => name.clone(),
    };
    let base = if stripped.is_empty() { fallback.clone() } else { stripped };
    for n in 1..10_000 {
        let suffix = format!("({n})");
        let room = NAME_MAX.saturating_sub(suffix.len()).max(1);
        let cut = Some(clean_name(&base, room))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| fallback[..room.min(fallback.len())].to_owned());
        let candidate = format!("{cut}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    name
}

/// A name in the 4 words of `0x110D` (official `nn`, `3er7i7q7qs1tw.js:1983–1988`): bytes least significant first in
/// each word, zeros after, at most [`NAME_MAX`] bytes.
pub fn name_words(name: &str) -> [u32; 4] {
    let mut bytes = [0u8; 16];
    for (slot, b) in bytes.iter_mut().zip(name.bytes().take(NAME_MAX)) {
        *slot = b;
    }
    std::array::from_fn(|i| u32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]))
}

/// The official rename frames (`tz2`, `3er7i7q7qs1tw.js:3405–3419`, every model but the DX5 II): the slot
/// (`0x110C`), 50 ms, the name in 4 frames (`0x110D`, `total 4`, `cur` 0–3), 80 ms. Nothing waits for an answer.
/// Clean the name first ([`unique_name`]).
pub fn rename_requests(layout: Layout, slot: u8, name: &str) -> Vec<Request> {
    let mut out = vec![hid::send(Frame::write(hid::cmd::RENAME_CONFIG_INDEX, u32::from(slot)), layout, 50)];
    let words = name_words(name);
    out.extend(words.iter().enumerate().map(|(i, &w)| {
        let settle = if i + 1 == words.len() { 80 } else { 0 };
        hid::send(Frame::write(hid::cmd::RENAME_CONFIG_NAME, w).at(4, i as u8), layout, settle)
    }));
    out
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
        // TOPPING PEQ: up to +12 dB, by the official positive table.
        assert_eq!(preamp_value(0.1), Some(0x205EDAE));
        assert_eq!(preamp_value(-12.1), None);
        assert_eq!(preamp_value(12.1), None);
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
        // Above unity gain, between two values of the official table: +6.0 dB (the formula's value).
        assert_eq!(preamp_db(0x03FD_9306), 6.0);
    }

    // TOPPING PEQ

    /// The official encoder's positive values (module 24729 `r` and table `n`), its three odd places included, and the
    /// official parser reading them back (`i`).
    #[test]
    fn positive_preamps_follow_the_official_table() {
        assert_eq!(preamp_value(1.0), Some(0x023E7924));
        assert_eq!(preamp_value(3.0), Some(0x02D3380C));
        assert_eq!(preamp_value(6.0), Some(0x03FD92FB));
        // +2.5 and +3.5 dB are not the formula's (about +2.52 and +3.47 dB).
        assert_eq!(preamp_value(2.5), Some(0x02ABA12B));
        assert_eq!(preamp_value(3.5), Some(0x02FC1615));
        // +7.7 and +7.8 dB are the same value, so +12.0 dB is the formula's +11.9 dB.
        assert_eq!(preamp_value(7.7), preamp_value(7.8));
        assert_eq!(preamp_value(12.0), Some(0x07DEF9DB));
        for tenths in 0..=120 {
            let db = f64::from(tenths) / 10.0;
            let decoded = preamp_db(preamp_value(db).unwrap());
            let expected = if tenths == 78 { 7.7 } else { db };
            assert!((decoded - expected).abs() < 1e-9, "{db}: {decoded}");
        }
        // Between two values: the one nearer 0 dB; above the table, the formula.
        assert_eq!(preamp_db(0x02D3380C + 5), 3.0);
        assert_eq!(preamp_db(0x0800_0000), 12.0);
    }

    fn change(f: impl FnOnce(&mut crate::eq::BandChange)) -> crate::eq::BandChange {
        let mut c = crate::eq::BandChange::default();
        f(&mut c);
        c
    }

    /// The official store's frames for one edit (`setDevicePeq*` with `iB`), as the official editor sends them.
    #[test]
    fn live_frames_follow_the_official_store() {
        let config = sample();
        // A gain of band 2 on both channels: L value, L switch, R value, R switch.
        let both = EqEdit::Band { channel: EqChannel::Both, band: 1, change: change(|c| c.gain_db = Some(-3.0)) };
        assert_eq!(
            live_frames(&config, &both, true),
            [(0x9203, 0xFFFF_FFE2), (0x9205, 1), (0x9208, 0xFFFF_FFE2), (0x920A, 1)]
        );
        // A frequency and a Q of the right channel only, in the official order (frequency before Q).
        let right = EqEdit::Band {
            channel: EqChannel::Right,
            band: 0,
            change: change(|c| {
                c.q = Some(0.707);
                c.freq_hz = Some(1000.4);
            }),
        };
        assert_eq!(live_frames(&config, &right, true), [(0x9107, 1000), (0x910A, 1), (0x9109, 7070), (0x910A, 1)]);
        // A type of the left channel: the device's number (4 low shelf). The switch is the band's as the config has it.
        let mut off = config.clone();
        off.bands_l[2].enabled = false;
        let shelf = EqEdit::Band {
            channel: EqChannel::Left,
            band: 2,
            change: change(|c| c.filter = Some(FilterType::LowShelf)),
        };
        assert_eq!(live_frames(&off, &shelf, true), [(0x9301, 4), (0x9305, 0)]);
        // Values with the switch after them, as the editor's queued change has it; a switch alone.
        let flush = EqEdit::Band {
            channel: EqChannel::Both,
            band: 9,
            change: change(|c| {
                c.gain_db = Some(2.5);
                c.on = Some(true);
            }),
        };
        assert_eq!(
            live_frames(&config, &flush, true),
            [(0x9A03, 25), (0x9A05, 0), (0x9A08, 25), (0x9A0A, 0), (0x9A05, 1), (0x9A0A, 1)]
        );
        let switch = EqEdit::Band { channel: EqChannel::Left, band: 0, change: change(|c| c.on = Some(false)) };
        assert_eq!(live_frames(&config, &switch, true), [(0x9105, 0)]);
        // Without the band's switch (a model whose store sends values alone).
        assert_eq!(live_frames(&config, &both, false), [(0x9203, 0xFFFF_FFE2), (0x9208, 0xFFFF_FFE2)]);
        // Preamps: the value and the channel's on flag 1.
        let preamp = EqEdit::Preamp { channel: EqChannel::Both, db: 6.0 };
        assert_eq!(
            live_frames(&config, &preamp, true),
            [(0x9C01, 0x03FD92FB), (0x9C02, 1), (0x9C03, 0x03FD92FB), (0x9C04, 1)]
        );
        let left = EqEdit::Preamp { channel: EqChannel::Left, db: -3.0 };
        assert_eq!(live_frames(&config, &left, true), [(0x9C01, 0x016A77C4), (0x9C02, 1)]);
        // JavaScript rounding of a gain halfway between two tenths (`Math.round` rounds −2.5 up to −2).
        let half = EqEdit::Band { channel: EqChannel::Left, band: 0, change: change(|c| c.gain_db = Some(-0.25)) };
        assert_eq!(live_frames(&config, &half, false), [(0x9103, 0xFFFF_FFFE)]);
        // Out of the bands: nothing.
        let eleventh = EqEdit::Band { channel: EqChannel::Left, band: 11, change: change(|c| c.gain_db = Some(1.0)) };
        assert!(live_frames(&config, &eleventh, true).is_empty());
    }

    /// The official store's writer (`iH`): the slot first when asked (60 ms), the preamps re-encoded from dB, 10 values
    /// per band, 10 ms after every second band and 20 ms at the end.
    #[test]
    fn config_writes_follow_the_official_writer() {
        let mut config = sample();
        config.preamp_l = 0x016A_77E5;
        config.bands_l[3].q = 180_000;
        let requests = config_writes(Layout::Shifted, Some(2), &config, MAX_Q);
        let frames: Vec<(u16, u32)> =
            requests.iter().map(|r| hid::parse(r.packet.data()).unwrap()).map(|f| (f.cmd, f.data)).collect();
        assert_eq!(frames.len(), 1 + 4 + 10 * BANDS);
        assert_eq!(frames[..5], [(0x110E, 2), (0x9C01, 0x016A77C4), (0x9C02, 1), (0x9C03, 0x0156310D), (0x9C04, 1)]);
        assert_eq!(frames[5..10], [(0x9101, 1), (0x9102, 1000), (0x9103, 30), (0x9104, 14100), (0x9105, 1)]);
        assert_eq!(frames[5 + 30 + 3], (0x9404, 180_000));
        let capped = hid::parse(config_writes(Layout::Shifted, None, &config, 15.0)[4 + 30 + 3].packet.data()).unwrap();
        assert_eq!((capped.cmd, capped.data), (0x9404, 150_000));
        let settles: Vec<u32> = requests.iter().map(|r| r.settle_ms).filter(|&s| s > 0).collect();
        assert_eq!(settles, [vec![60], vec![10; 5], vec![20]].concat());
        assert!(requests.iter().all(|r| r.reply.is_none()));
    }

    #[test]
    fn a_config_shows_as_two_channels_with_their_switches() {
        let mut config = sample();
        config.bands_r[0].gain = 20;
        config.bands_l[4] = RawBand { enabled: false, filter: 5, gain: 30, freq_hz: 4000, q: 5000 };
        config.preamp_r = preamp_value(2.0).unwrap();
        let eq = config.stereo(10, 1, None, EDITOR_MAX_Q).unwrap();
        assert_eq!((eq.left.preset, eq.left.preamp_db, eq.right.preamp_db), (Some(1), -3.5, 2.0));
        assert_eq!((eq.left.bands.len(), eq.left_on[..3].to_vec()), (10, vec![true, true, false]));
        // A band that is off keeps its values (the editor shows them).
        assert_eq!(eq.left.bands[4], EqBand { freq_hz: 4000.0, q: 0.5, gain_db: 3.0, filter: FilterType::HighShelf });
        assert!(!eq.left_on[4]);
        assert_eq!(eq.right.bands[0].gain_db, 2.0);
        // Without a mask: separate when the channels differ; the mask's bit otherwise.
        assert!(eq.separate);
        assert!(!config.stereo(10, 1, Some(false), EDITOR_MAX_Q).unwrap().separate);
        // Back: the bands from the EQ, the 11th the empty band, the preamps by the table.
        let mut eleventh = config.clone();
        eleventh.bands_l[10] = RawBand { freq_hz: 16000, ..RawBand::OFF };
        let back = eleventh.with_stereo(&eq).unwrap();
        assert_eq!(back.bands_l[..10], config.bands_l[..10]);
        assert_eq!((back.bands_l[10], back.preamp_r, back.name.as_str()), (RawBand::OFF, 0x028491F2, "devconfig1"));
        // Unknown types and preamps outside ±12 dB do not show.
        let mut unknown = sample();
        unknown.bands_r[2].filter = 9;
        assert!(unknown.stereo(10, 0, None, EDITOR_MAX_Q).is_none());
        let mut loud = sample();
        loud.preamp_l = 0x0900_0000;
        assert!(loud.stereo(10, 0, None, EDITOR_MAX_Q).is_none());
    }

    /// The official save's L/R mask (`X2` with `av`).
    #[test]
    fn the_mask_follows_whether_the_channels_differ() {
        let mut config = sample();
        assert!(!config.channels_differ());
        assert_eq!(config.mask_after_save(Some(0), 1), None);
        assert_eq!(config.mask_after_save(Some(0b111), 1), Some(0b101));
        // Unknown: on 0, sent either way.
        assert_eq!(config.mask_after_save(None, 2), Some(0));
        config.bands_r[10].gain = 5;
        assert!(config.channels_differ(), "band count 11: the 11th band counts");
        config.filter_num = 10;
        assert!(!config.channels_differ());
        config.enabled_r = false;
        assert_eq!(config.mask_after_save(Some(1), 2), Some(0b101));
        let mut preamp = sample();
        preamp.preamp_r = 0x016A_77C4;
        preamp.preamp_l = 0x016A_77E5;
        assert!(!preamp.channels_differ(), "both read as −3 dB");
    }

    /// Config names as the official app cleans (`nt`), deduplicates (`eE` with `eC`, `eM`) and writes (`nn`, `tz2`) them.
    #[test]
    fn names_follow_the_official_rules() {
        assert_eq!(clean_name("  Bass\u{1}  ünd Höhen 12345678 ", NAME_MAX), "Bass  nd Hhen ");
        assert_eq!(unique_name("bass 1", &["Bass 1", "Airy"], None, "Config 3"), "bass 1(1)");
        assert_eq!(unique_name("Airy(1)", &["Airy(1)", "Airy(2)"], None, "Config 1"), "Airy(3)");
        assert_eq!(unique_name("ABCDEFGHIJKLMN", &["ABCDEFGHIJKLMN"], None, "Config 1"), "ABCDEFGHIJK(1)");
        // Empty: the caller's fallback (the editor's "Config n", the store's "devconfig n"), then "Config".
        assert_eq!(unique_name("", &["Bass 1"], None, "Config 2"), "Config 2");
        assert_eq!(unique_name(" \u{7} ", &["Bass 1"], None, "devconfig2"), "devconfig2");
        assert_eq!(unique_name("", &[], None, "\u{1}"), "Config");
        // The config's own name (and any config of the same name) is not a clash.
        assert_eq!(unique_name("AIRY", &["Bass 1", "Airy"], Some("airy "), "Config 2"), "AIRY");
        assert_eq!(unique_name("Bass 1", &["Bass 1", "Airy"], Some("Airy"), "Config 2"), "Bass 1(1)");
        // "()" is not a number to strip; "(7)" is.
        assert_eq!(unique_name("x()", &["x()"], None, "c"), "x()(1)");
        assert_eq!(unique_name("x (7)", &["x (7)", "x(1)"], None, "c"), "x(2)");
        assert_eq!(unique_name("devconfig3", &["devconfig3"], None, "devconfig"), "devconfig3(1)");
        assert_eq!(name_words("EQ1"), [0x0031_5145, 0, 0, 0]);
        let frames: Vec<(u16, u8, u8, u32)> = rename_requests(Layout::Shifted, 2, "Live 1")
            .iter()
            .map(|r| hid::parse(r.packet.data()).unwrap())
            .map(|f| (f.cmd, f.total, f.cur, f.data))
            .collect();
        assert_eq!(
            frames,
            [
                (0x110C, 1, 1, 2),
                (0x110D, 4, 0, 0x6576_694C),
                (0x110D, 4, 1, 0x0000_3120),
                (0x110D, 4, 2, 0),
                (0x110D, 4, 3, 0)
            ]
        );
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
