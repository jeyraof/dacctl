//! TOPPING D900.
//!
//! Spec: `docs/protocols/topping/d900.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app's D900 controller: read the capability block (the official app
//! controls nothing unless it matches), announce the PC session until the device answers that it is
//! ready, send `agreementConfig`, read the 51-word settings block, and, with the device on, read the PEQ
//! configs. The controller's frames go out as frame 0 of 1 (`01 00`); the PEQ paths the official app shares
//! with other models keep their own `01 01`. Setting writes are confirmed by the device's result frame. A
//! heartbeat goes out every 5 s from then on ([`Driver::keepalive`]).
//!
//! Supported: mute, input, output level, channel balance, polarity, home screen, screen brightness, theme,
//! language, the PEQ switch, choosing a PEQ config, and writing the selected config's 10 bands and preamp
//! (both channels alike) the way the official app saves a config. Volume, output selection, USB and UAC
//! modes, scenes, standby, crossfeed, triggers, memories, key and remote mapping, Bluetooth, I²S, DSD
//! options and the VU meter are left out (docs/protocols/topping/d900.md).

use std::collections::{BTreeMap, VecDeque};

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::{ReplyMatch, Request};

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Start, Words, cmd, query, send};
use super::peq::{self, ConfigUpload, PeqConfig, RawBand};

const LAYOUT: Layout = Layout::Shifted;

// D900 commands (official constant table, module 18773). The 0x71xx numbers are this model's own.
/// Power (standby) state, reported by the device. dacctl never writes it.
const CMD_POWER: u16 = 0x7101;
const CMD_MUTE: u16 = 0x7103;
const CMD_INPUT: u16 = 0x7104;
const CMD_SCREEN_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as 51 frames numbered from 0.
const CMD_GET_SETTINGS: u16 = 0x710C;
const CMD_HOME_PAGE: u16 = 0x7113;
const CMD_THEME: u16 = 0x7114;
const CMD_BALANCE: u16 = 0x7116;
/// Output level, 4 V or 5 V (the DX5 II's headphone gain has the same number).
const CMD_OUTPUT_LEVEL: u16 = 0x7117;
const CMD_LANGUAGE: u16 = 0x7119;
const CMD_POLARITY: u16 = 0x711D;
const CMD_PEQ_STATE: u16 = 0x7132;
const CMD_HEARTBEAT: u16 = 0x7134;
/// The capability block, 12 frames numbered from 0.
const CMD_CAPABILITIES: u16 = 0x7144;
/// The result of a write: three frames, the command, a status (0 for success) and the value.
const CMD_RESULT: u16 = 0x7145;
/// The selected PEQ config, as the device reports it.
const CMD_PEQ_INDEX: u16 = 0x7149;

const CAPABILITY_WORDS: u8 = 12;
const SETTINGS_WORDS: u8 = 51;
const RESULT_WORDS: u8 = 3;

/// Settings block words (official parser).
const W_POWERED: usize = 0;
const W_INPUT: usize = 11;
const W_BALANCE: usize = 17;
/// `0` auto (the device picks the input), `1` manual.
const W_INPUT_MODE: usize = 27;
/// Bit `n` set: input `n` can be chosen.
const W_INPUT_OPTIONS: usize = 28;
const W_OUTPUT_OPTIONS: usize = 29;
const W_PEQ_INDEX: usize = 48;
const W_MCU_VERSION: usize = 49;

/// The settings block word each command's value goes to (official table): the device reports changes
/// made on it with these commands, and a confirmed write lands there too.
const WORD_OF: &[(u16, usize)] = &[
    (CMD_POWER, W_POWERED),
    (0x7102, 9),
    (0x7103, 10),
    (0x7104, 11),
    (0x7105, 12),
    (0x7117, 13),
    (0x7113, 14),
    (0x7114, 15),
    (0x7115, 16),
    (0x7116, 17),
    (0x7127, 18),
    (0x7109, 19),
    (0x7106, 20),
    (0x7107, 21),
    (0x7108, 22),
    (0x7118, 23),
    (0x710A, 24),
    (0x7119, 25),
    (0x710F, 26),
    (0x711A, 27),
    (0x711B, 28),
    (0x711C, 29),
    (0x711E, 30),
    (0x711D, 31),
    (0x7121, 32),
    (0x7122, 33),
    (0x7129, 34),
    (0x7128, 35),
    (0x712A, 36),
    (0x713B, 37),
    (0x711F, 38),
    (0x7120, 39),
    (0x713A, 40),
    (0x7123, 41),
    (0x7124, 42),
    (0x712B, 43),
    (0x712C, 44),
    (0x712D, 45),
    (0x713C, 46),
    (0x7132, 47),
    (CMD_PEQ_INDEX, W_PEQ_INDEX),
];

/// The largest value of each settings block word the official parser accepts: a block with a larger one
/// is not a D900 settings block. Word 17 (balance) and words 28–29 have rules of their own.
const MAXIMA: &[(usize, u32)] = &[
    (0, 1),
    (9, 214),
    (10, 1),
    (11, 7),
    (12, 3),
    (13, 1),
    (14, 2),
    (15, 8),
    (16, 2),
    (18, 2),
    (19, 1),
    (20, 1),
    (21, 1),
    (22, 1),
    (23, 10),
    (24, 3),
    (25, 1),
    (26, 16),
    (27, 1),
    (28, 255),
    (29, 7),
    (30, 1),
    (31, 1),
    (32, 2),
    (33, 2),
    (34, 2),
    (35, 1),
    (36, 1),
    (37, 2),
    (38, 1),
    (39, 3),
    (40, 1),
    (41, 10),
    (42, 10),
    (43, 2),
    (44, 1),
    (45, 3),
    (46, 1),
    (47, 1),
    (48, 9),
];

/// The official heartbeat period.
const HEARTBEAT_MS: u32 = 5000;
/// The official app announces the session again 200 ms after the device answers "not yet".
const CONNECT_RETRY_MS: u32 = 200;
/// Announcements before giving up (the official app keeps trying; this is 5 s of "not yet").
const MAX_CONNECTS: u8 = 25;
/// Reads of a block that did not arrive in full, after the first.
const MAX_REREADS: u8 = 2;
/// How long the official app waits for a write's result frame.
const RESULT_TIMEOUT_MS: u32 = 5000;
/// How long the official app waits for the PEQ configs.
const UPLOAD_TIMEOUT_MS: u32 = 8000;
/// The official app's pause after selecting a config before it saves one.
const SAVE_SWITCH_MS: u32 = 60;
/// After selecting a config: the official app polls for the device's report for up to 2.5 s instead.
const SWITCH_SETTLE_MS: u32 = 100;

/// Highest band frequency and Q of the official D900 editor (other models: 20 kHz, Q 20).
const MAX_FREQ_HZ: u32 = 22_000;
const MAX_Q: f64 = 15.0;
/// Bands the official app shows and edits. A config keeps an 11th per channel, written back as read.
const BANDS: usize = 10;
/// Most configs a D900 keeps.
const MAX_CONFIGS: usize = 10;

/// A setting written with its own command and read from one word of the settings block.
struct Field {
    id: SettingId,
    cmd: u16,
    word: usize,
}

/// The settings block words and commands of the settings dacctl exposes (official parser and writers).
const FIELDS: &[Field] = &[
    Field { id: SettingId::Mute, cmd: CMD_MUTE, word: 10 },
    Field { id: SettingId::Input, cmd: CMD_INPUT, word: W_INPUT },
    Field { id: SettingId::Gain, cmd: CMD_OUTPUT_LEVEL, word: 13 },
    Field { id: SettingId::HomeScreen, cmd: CMD_HOME_PAGE, word: 14 },
    Field { id: SettingId::ThemeColor, cmd: CMD_THEME, word: 15 },
    Field { id: SettingId::Balance, cmd: CMD_BALANCE, word: W_BALANCE },
    Field { id: SettingId::ScreenBrightness, cmd: CMD_SCREEN_BRIGHTNESS, word: 24 },
    Field { id: SettingId::DeviceLanguage, cmd: CMD_LANGUAGE, word: 25 },
    Field { id: SettingId::Polarity, cmd: CMD_POLARITY, word: 31 },
    Field { id: SettingId::EqEnabled, cmd: CMD_PEQ_STATE, word: 47 },
];

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's names (English).
const INPUTS: &[Choice] = &[
    choice(0, "usb", "USB"),
    choice(1, "optical_1", "Optical 1"),
    choice(2, "optical_2", "Optical 2"),
    choice(3, "coaxial_1", "Coaxial 1"),
    choice(4, "coaxial_2", "Coaxial 2"),
    choice(5, "aes", "AES"),
    choice(6, "iis", "IIS"),
    choice(7, "bluetooth", "Bluetooth"),
];

const OUTPUT_LEVELS: &[Choice] = &[choice(0, "4v", "4 V"), choice(1, "5v", "5 V")];

const POLARITIES: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "inverted", "Inverted")];

const HOME_SCREENS: &[Choice] =
    &[choice(0, "normal", "Normal"), choice(1, "vu", "VU Meter"), choice(2, "fft", "Spectrum")];

const BRIGHTNESS: &[Choice] =
    &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High"), choice(3, "auto", "Auto")];

const THEMES: &[Choice] = &[
    choice(0, "aurora", "Aurora"),
    choice(1, "orange", "Orange"),
    choice(2, "peru", "Peru"),
    choice(3, "pea_green", "Pea Green"),
    choice(4, "dark_khaki", "Dark Khaki"),
    choice(5, "rosy_brown", "Rosy Brown"),
    choice(6, "blue", "Blue"),
    choice(7, "purple_magic", "Purple Magic"),
    choice(8, "white", "White"),
];

const LANGUAGES: &[Choice] = &[choice(0, "english", "English"), choice(1, "chinese", "Chinese")];

/// PEQ config slots, as the official app's quick selector names them (EQ1…). A D900 has up to 10.
const CONFIGS: &[Choice] = &[
    choice(0, "eq1", "EQ1"),
    choice(1, "eq2", "EQ2"),
    choice(2, "eq3", "EQ3"),
    choice(3, "eq4", "EQ4"),
    choice(4, "eq5", "EQ5"),
    choice(5, "eq6", "EQ6"),
    choice(6, "eq7", "EQ7"),
    choice(7, "eq8", "EQ8"),
    choice(8, "eq9", "EQ9"),
    choice(9, "eq10", "EQ10"),
];

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const D900_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    spec(SettingId::Input, "Input", SettingKind::Choice(INPUTS)),
    // The D900 is a DAC: its one output level is its gain.
    spec(SettingId::Gain, "Output Level", SettingKind::Choice(OUTPUT_LEVELS)),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5dB" … "R 9.5dB").
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::Polarity, "Polarity", SettingKind::Choice(POLARITIES)),
    spec(SettingId::HomeScreen, "Home Screen", SettingKind::Choice(HOME_SCREENS)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Choice(BRIGHTNESS)),
    spec(SettingId::ThemeColor, "Theme", SettingKind::Choice(THEMES)),
    spec(SettingId::DeviceLanguage, "Language", SettingKind::Choice(LANGUAGES)),
];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official D900 editor clamps them, preamp included (±12 dB, which the D900's formula
/// encodes exactly). Users choose peaking bands only (filter types 2–5 are kept as read, see
/// [`peq::FILTER_CODES`]). The device computes its own coefficients; the sample rate is for drawing only.
static D900_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 22_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: MAX_Q, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; BANDS],
    presets: &[],
    filter_types: &peq::EDITABLE_FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] }),
};

fn open_d900() -> Box<dyn Driver> {
    Box::new(D900Driver::new())
}

/// TOPPING D900 (`docs/protocols/topping/d900.md`).
pub static D900: DeviceModel = DeviceModel {
    id: "topping.d900",
    vendor: "TOPPING",
    name: "D900",
    verified: false,
    hid_ids: &[],
    product_names: &["D900$"],
    name_filters: &[APP_FILTER],
    settings: D900_SETTINGS,
    eq: Some(&D900_EQ),
    open: open_d900,
};

/// The D900's preamp value: `round(2^25 · 10^(dB/20))` (its own formula, not the other models' table).
/// `None` outside ±12 dB.
pub fn preamp_value(db: f64) -> Option<u32> {
    if !db.is_finite() || !(-12.0..=12.0).contains(&db) {
        return None;
    }
    Some((10f64.powf(db / 20.0) * f64::from(peq::PREAMP_UNITY)).round() as u32)
}

/// A D900 preamp value in dB, to 0.1 dB and within ±12 dB, as the official app reads it (`0` reads as 0 dB).
pub fn preamp_db(value: u32) -> f64 {
    if value == 0 {
        return 0.0;
    }
    ((200.0 * (f64::from(value) / f64::from(peq::PREAMP_UNITY)).log10()).round() / 10.0).clamp(-12.0, 12.0)
}

/// A frame as the official D900 controller sends it: a write, frame 0 of 1.
fn d900_frame(cmd: u16, data: u32) -> Frame {
    Frame::write(cmd, data).at(1, 0)
}

/// The last frame of a `total`-frame value of `cmd`, so that the whole value has arrived when the runner
/// goes on.
fn last_frame(cmd: u16, total: u8) -> ReplyMatch {
    let [hi, lo] = cmd.to_be_bytes();
    ReplyMatch::Bytes { report_id: 0, bytes: vec![(0, 0x22), (1, 0x33), (3, total), (4, total - 1), (5, hi), (6, lo)] }
}

/// A read the controller sends as a write frame of value 0, waiting for the whole reply.
fn block_read(cmd: u16, total: u8, timeout_ms: u32) -> Request {
    Request {
        packet: d900_frame(cmd, 0).packet(LAYOUT),
        reply: Some(last_frame(cmd, total)),
        timeout_ms,
        retries: 1,
        settle_ms: 0,
    }
}

fn capabilities_read() -> Request {
    block_read(CMD_CAPABILITIES, CAPABILITY_WORDS, 1000)
}

fn settings_read() -> Request {
    block_read(CMD_GET_SETTINGS, SETTINGS_WORDS, 2000)
}

/// The PC session announcement. The wait after it is the official app's before announcing again.
fn connect_announcement() -> Request {
    query(d900_frame(cmd::CONNECT_STATE, 2), LAYOUT, cmd::CONNECT_STATE, 1000, 1, CONNECT_RETRY_MS)
}

/// The official app's PEQ read for the D900 (its shared path, so `01 01`). The device answers with the
/// L/R mask (`EQ_UI`), the config in use (`MCU_EQ_CURRENT_CONFIG`), then the upload.
fn upload_request() -> Request {
    query(Frame::write(cmd::UPLOAD, 0), LAYOUT, cmd::UPLOAD, UPLOAD_TIMEOUT_MS, 1, 0)
}

/// A setting write, done when the device's result frame has arrived.
fn confirmed_write(cmd: u16, data: u32) -> Request {
    Request {
        packet: d900_frame(cmd, data).packet(LAYOUT),
        reply: Some(last_frame(CMD_RESULT, RESULT_WORDS)),
        timeout_ms: RESULT_TIMEOUT_MS,
        retries: 0,
        settle_ms: 0,
    }
}

/// Whether a capability block is one the official app controls (its "D900 V2 control protocol").
fn capabilities_supported(words: &[u32]) -> bool {
    // Word 6 holds feature bits, of which 4–8 must be set; word 7 is not looked at.
    const EXPECTED: [(usize, u32); 10] =
        [(0, 2), (1, 255), (2, 7), (3, 10), (4, 10), (5, 30), (8, 74), (9, 78), (10, 74), (11, 10)];
    words.len() == usize::from(CAPABILITY_WORDS)
        && EXPECTED.iter().all(|&(i, v)| words[i] == v)
        && words[6] & 0x1F0 == 0x1F0
}

/// Whether a settings block is one the official parser accepts.
fn settings_valid(words: &[u32]) -> bool {
    let balance = words.get(W_BALANCE).map_or(i32::MAX, |&w| w as i32);
    words.len() == usize::from(SETTINGS_WORDS)
        && MAXIMA.iter().all(|&(i, max)| words[i] <= max)
        && balance.abs() <= 95
        && balance % 5 == 0
        && words[W_INPUT_OPTIONS] != 0
        && words[W_OUTPUT_OPTIONS] != 0
}

/// A firmware version as the official app shows it: the hexadecimal digits read as a decimal number of
/// hundredths (`0x152` is V1.52). `None` for 0 or a value with digits a–f.
fn version_text(word: u32) -> Option<String> {
    let digits = format!("{word:x}");
    if word == 0 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u32 = digits.parse().ok()?;
    Some(format!("{}.{:02}", n / 100, n % 100))
}

/// The config as one EQ of 10 bands, when dacctl can show and edit it: both channels on and identical in
/// the bands the official app shows (the hidden 11th band may differ), with known filter types.
fn shown_eq(config: &PeqConfig, preset: u8) -> Option<Eq> {
    let linked = config.enabled_l
        && config.enabled_r
        && config.preamp_l == config.preamp_r
        && config.bands_l[..BANDS] == config.bands_r[..BANDS];
    if !linked {
        return None;
    }
    let bands =
        config.bands_l[..BANDS].iter().map(|b| b.eq_band_within(MAX_FREQ_HZ, MAX_Q)).collect::<Option<Vec<_>>>()?;
    Some(Eq { preamp_db: preamp_db(config.preamp_l), bands, preset: Some(preset) })
}

/// `config` holding `eq` (10 bands, ranges checked) on both channels, by dacctl's rules for bands read from
/// the device ([`peq::keep_read_band`]). The name, band count, channel flags and the hidden 11th band of
/// each channel stay as read.
fn with_eq(config: &PeqConfig, eq: &Eq) -> Result<PeqConfig, String> {
    let preamp = preamp_value(eq.preamp_db).ok_or("the preamp must be −12 to +12 dB")?;
    let mut out = config.clone();
    out.preamp_l = preamp;
    out.preamp_r = preamp;
    for (i, band) in eq.bands.iter().enumerate().take(BANDS) {
        let new =
            RawBand::from_eq_band_within(band, MAX_FREQ_HZ, MAX_Q).ok_or("the D900 cannot store this filter type")?;
        let kept = peq::keep_read_band(i, &config.bands_l[i], new, band.filter)?;
        out.bands_l[i] = kept;
        out.bands_r[i] = kept;
    }
    Ok(out)
}

/// The five values the official D900 writer sends for one band, clamped as it clamps them.
fn band_values(b: &RawBand) -> [u32; 5] {
    [
        u32::from(b.filter.clamp(1, 5)),
        b.freq_hz.clamp(20, MAX_FREQ_HZ),
        i32::from(b.gain.clamp(-120, 120)) as u32,
        b.q.clamp(1000, (MAX_Q * 10_000.0) as u32),
        u32::from(b.enabled),
    ]
}

/// How the official app saves a config on the D900: select it first when the device uses another one
/// (`SWITCH_MCU_CONFIG`, its shared path, `01 01`, then 60 ms), then 114 frames of `01 00` — the preamps and
/// channel flags, every left band (type, frequency, gain, Q, on), every right band — with 10 ms after each
/// tenth frame and 20 ms after the last. No frame is acknowledged.
fn save_writes(switch: Option<u8>, config: &PeqConfig) -> Vec<Request> {
    let mut frames = vec![
        (peq::CMD_PREAMP_L, config.preamp_l),
        (peq::CMD_ENABLE_L, u32::from(config.enabled_l)),
        (peq::CMD_PREAMP_R, config.preamp_r),
        (peq::CMD_ENABLE_R, u32::from(config.enabled_r)),
    ];
    for (bands, first_param) in [(&config.bands_l, 1u8), (&config.bands_r, 6u8)] {
        for (i, band) in bands.iter().enumerate() {
            for (k, value) in band_values(band).into_iter().enumerate() {
                frames.push((peq::band_cmd(i as u8 + 1, first_param + k as u8), value));
            }
        }
    }
    let last = frames.len() - 1;
    let mut out = Vec::with_capacity(frames.len() + 1);
    if let Some(slot) = switch {
        out.push(send(Frame::write(cmd::SWITCH_MCU_CONFIG, u32::from(slot)), LAYOUT, SAVE_SWITCH_MS));
    }
    for (i, (command, value)) in frames.into_iter().enumerate() {
        let settle = if i == last {
            20
        } else if i % 10 == 9 {
            10
        } else {
            0
        };
        out.push(send(d900_frame(command, value), LAYOUT, settle));
    }
    out
}

/// Where the connection stands.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Reading the capability block.
    #[default]
    Capabilities,
    /// Announcing the PC session until the device answers that it is ready.
    Connect,
    /// Reading the settings block.
    Settings,
    /// Connected: the settings are known.
    Ready,
    /// The capability block is not one the official app controls. Nothing is written.
    Locked,
    /// The device never answered as expected. Nothing is written.
    Stopped,
}

/// The frames that come before a PEQ upload on the D900 (official app): the L/R mask, then the config in
/// use. Upload frames count only after both.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Prefix {
    #[default]
    None,
    EqUi,
    Current(u32),
}

/// Driver for the D900.
#[derive(Debug, Default)]
pub struct D900Driver {
    phase: Phase,
    /// Requests of the current phase sent again after the first.
    resent: u8,
    capability_words: Words,
    settings_words: Words,
    result_words: Words,
    /// The settings block as the device last reported it, with the changes it reported since.
    block: Option<Vec<u32>>,
    values: BTreeMap<SettingId, i32>,
    firmware: Option<String>,
    /// Whether to read the PEQ configs once a settings block shows the device on.
    want_configs: bool,
    prefix: Prefix,
    upload: ConfigUpload,
    configs: Option<Vec<Option<PeqConfig>>>,
    /// The config dacctl shows (the device's, or the one just selected).
    current: Option<u8>,
    /// The config the device last reported as in use.
    device_current: Option<u8>,
    /// The config last reported as one dacctl cannot show, so that the warning comes once.
    warned_config: Option<u8>,
    warned_settings: bool,
    steps: VecDeque<Request>,
}

impl D900Driver {
    pub fn new() -> D900Driver {
        D900Driver {
            capability_words: Words::new(Start::Zero, Some(CAPABILITY_WORDS)),
            settings_words: Words::new(Start::Zero, Some(SETTINGS_WORDS)),
            result_words: Words::new(Start::Zero, Some(RESULT_WORDS)),
            want_configs: true,
            ..D900Driver::default()
        }
    }

    fn word(&self, index: usize) -> Option<u32> {
        self.block.as_ref().and_then(|b| b.get(index).copied())
    }

    fn powered(&self) -> Option<bool> {
        self.word(W_POWERED).map(|w| w == 1)
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        match self.phase {
            Phase::Locked => {
                return Err(Error::NotAllowed {
                    id,
                    reason: "the D900's firmware does not support web control; update it to V1.52 or later first",
                });
            }
            Phase::Ready => {}
            _ => return Err(Error::NotReady(id)),
        }
        if self.powered() == Some(false) {
            return Err(Error::NotAllowed { id, reason: "the D900 is in standby; turn it on first" });
        }
        Ok(())
    }

    fn set_value(&mut self, id: SettingId, value: i32, updates: &mut Vec<Update>) {
        if self.values.insert(id, value) != Some(value) {
            updates.push(Update::Setting { id, value });
        }
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.resent = 0;
    }

    fn capabilities(&mut self, words: &[u32]) -> Vec<Update> {
        if capabilities_supported(words) {
            self.enter(Phase::Connect);
            self.steps.push_back(connect_announcement());
            return Vec::new();
        }
        self.enter(Phase::Locked);
        vec![Update::Warning(
            "This D900's firmware does not support the control protocol its official app needs (V1.52 or later), so dacctl leaves it alone. Update the firmware first."
                .into(),
        )]
    }

    fn connect_state(&mut self, frame: &Frame) {
        if self.phase == Phase::Connect && (frame.total, frame.cur) == (1, 0) && frame.data == 1 {
            self.enter(Phase::Settings);
            self.steps.push_back(send(d900_frame(cmd::AGREEMENT_CONFIG, 1), LAYOUT, 0));
            self.steps.push_back(settings_read());
        }
        // `0` means "not yet": the next announcement goes out from `take_requests`.
    }

    fn settings_block(&mut self, words: Vec<u32>) -> Vec<Update> {
        let mut updates = Vec::new();
        if !settings_valid(&words) {
            if !self.warned_settings {
                self.warned_settings = true;
                updates.push(Update::Warning(
                    "The D900 sent a settings block dacctl does not understand, so it changes nothing. Re-read to try again."
                        .into(),
                ));
            }
            return updates;
        }
        self.warned_settings = false;
        if let Some(text) = version_text(words[W_MCU_VERSION])
            && self.firmware.as_deref() != Some(&text)
        {
            self.firmware = Some(text.clone());
            updates.push(Update::Firmware(text));
        }
        self.block = Some(words);
        if self.phase == Phase::Settings {
            self.enter(Phase::Ready);
        }
        for field in FIELDS {
            self.apply_word(field.word, &mut updates);
        }
        self.apply_word(W_PEQ_INDEX, &mut updates);
        if self.want_configs && self.powered() == Some(true) {
            self.want_configs = false;
            self.prefix = Prefix::None;
            self.steps.push_back(upload_request());
        }
        updates
    }

    /// Updates the settings that word `index` of the settings block holds.
    fn apply_word(&mut self, index: usize, updates: &mut Vec<Update>) {
        let Some(word) = self.word(index) else { return };
        if index == W_PEQ_INDEX {
            let index = word as u8;
            self.device_current = Some(index);
            if self.current != Some(index) {
                self.current = Some(index);
                self.eq_changed(updates);
            } else {
                self.set_value(SettingId::EqPreset, i32::from(index), updates);
            }
            return;
        }
        // Balance is signed; the others are small numbers (the parser checked both).
        for field in FIELDS.iter().filter(|f| f.word == index) {
            self.set_value(field.id, word as i32, updates);
        }
    }

    /// A value the device reported for one settings block word (a change made on the device, or a
    /// confirmed write), kept only if the block stays one the official parser accepts.
    fn report(&mut self, index: usize, data: u32) -> Vec<Update> {
        let mut updates = Vec::new();
        let Some(block) = &self.block else { return updates };
        let mut changed = block.clone();
        changed[index] = data;
        if !settings_valid(&changed) {
            return updates;
        }
        let woke = index == W_POWERED && block[W_POWERED] == 0 && data == 1;
        self.block = Some(changed);
        if woke {
            // The official app reads the settings again, then the PEQ configs.
            self.want_configs = true;
            self.steps.push_back(settings_read());
        }
        self.apply_word(index, &mut updates);
        updates
    }

    fn result(&mut self, words: &[u32]) -> Vec<Update> {
        let [command, status, value] = [words[0], words[1], words[2]];
        let known = command == u32::from(cmd::UPLOAD) || (0x7101..=0x7149).contains(&command);
        if !known || status > 4 {
            return Vec::new();
        }
        let command = command as u16;
        let index = WORD_OF.iter().find(|&&(c, _)| c == command).map(|&(_, i)| i);
        if status == 0 {
            return index.map(|i| self.report(i, value)).unwrap_or_default();
        }
        let mut updates = Vec::new();
        if command == cmd::UPLOAD {
            updates.push(Update::Warning(format!(
                "The D900 could not send its PEQ configs (status {status}). Re-read to try again."
            )));
            return updates;
        }
        updates.push(Update::Warning(format!(
            "The D900 refused a change (command 0x{command:04X}, status {status}) and keeps its current value."
        )));
        // Back to what the device holds.
        if let Some(i) = index {
            self.apply_word(i, &mut updates);
        }
        updates
    }

    fn upload_frame(&mut self, frame: &Frame) -> Vec<Update> {
        match frame.cmd {
            cmd::EQ_UI if (frame.total, frame.cur) == (1, 1) && frame.data <= 1023 => {
                self.prefix = Prefix::EqUi;
                self.upload = ConfigUpload::default();
            }
            cmd::MCU_EQ_CURRENT_CONFIG
                if (frame.total, frame.cur) == (1, 1) && self.prefix == Prefix::EqUi && frame.data < 10 =>
            {
                self.prefix = Prefix::Current(frame.data);
            }
            cmd::UPLOAD => {
                if let Prefix::Current(current) = self.prefix
                    && let Some(upload) = self.upload.push(frame)
                {
                    self.prefix = Prefix::None;
                    return self.uploaded(upload.configs, current);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn uploaded(&mut self, configs: Vec<Option<PeqConfig>>, current: u32) -> Vec<Update> {
        let count = configs.len();
        if count > MAX_CONFIGS || (count > 0 && current as usize >= count) {
            return vec![Update::Warning(
                "The D900's PEQ configs did not arrive consistently. Re-read to try again.".into(),
            )];
        }
        self.configs = Some(configs);
        let current = (count > 0).then_some(current as u8);
        self.current = current;
        self.device_current = current;
        let mut updates = Vec::new();
        self.eq_changed(&mut updates);
        updates
    }

    fn config_count(&self) -> Option<usize> {
        self.configs.as_ref().map(Vec::len)
    }

    /// The EQ updates after the configs or the selected config changed, with a warning when the selected
    /// config is one dacctl cannot show.
    fn eq_changed(&mut self, updates: &mut Vec<Update>) {
        if let Some(current) = self.current {
            self.set_value(SettingId::EqPreset, i32::from(current), updates);
        }
        updates.push(Update::Eq);
        let (Some(configs), Some(current)) = (&self.configs, self.current) else { return };
        let Some(config) = configs.get(usize::from(current)) else {
            self.warned_config = None;
            return;
        };
        if config.as_ref().and_then(|c| shown_eq(c, current)).is_some() {
            self.warned_config = None;
            return;
        }
        if self.warned_config != Some(current) {
            self.warned_config = Some(current);
            let n = current + 1;
            let text = match config {
                None => format!("The D900's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                Some(_) => format!(
                    "The D900's PEQ config EQ{n} has separate left and right channels, so dacctl only shows its name. Edit it in the official app."
                ),
            };
            updates.push(Update::Warning(text));
        }
    }
}

impl Driver for D900Driver {
    fn model(&self) -> &'static DeviceModel {
        &D900
    }

    /// The official controller's first read: the capability block (the serial number read before it is left
    /// out; the official app goes on without it).
    fn init_requests(&self) -> Vec<Request> {
        vec![capabilities_read()]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        let Some(frame) = hid::parse(report) else { return Vec::new() };
        match frame.cmd {
            CMD_CAPABILITIES if self.phase == Phase::Capabilities => {
                if let Some(words) = self.capability_words.push(&frame) {
                    return self.capabilities(&words);
                }
            }
            cmd::CONNECT_STATE => self.connect_state(&frame),
            CMD_GET_SETTINGS if matches!(self.phase, Phase::Settings | Phase::Ready) => {
                if let Some(words) = self.settings_words.push(&frame) {
                    return self.settings_block(words);
                }
            }
            // As in the official app, nothing else counts before the settings are known.
            _ if self.phase != Phase::Ready => {}
            CMD_RESULT => {
                if let Some(words) = self.result_words.push(&frame) {
                    return self.result(&words);
                }
            }
            cmd::EQ_UI | cmd::MCU_EQ_CURRENT_CONFIG | cmd::UPLOAD => return self.upload_frame(&frame),
            other if (frame.total, frame.cur) == (1, 0) => {
                if let Some(&(_, index)) = WORD_OF.iter().find(|&&(c, _)| c == other) {
                    return self.report(index, frame.data);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn take_requests(&mut self) -> Vec<Request> {
        if let Some(request) = self.steps.pop_front() {
            return vec![request];
        }
        // Nothing queued while a connect step is still due: its reply did not come, or did not come in full.
        let (limit, request): (u8, fn() -> Request) = match self.phase {
            Phase::Capabilities => (MAX_REREADS, capabilities_read),
            Phase::Connect => (MAX_CONNECTS, connect_announcement),
            Phase::Settings => (MAX_REREADS, settings_read),
            _ => return Vec::new(),
        };
        if self.resent < limit {
            self.resent += 1;
            return vec![request()];
        }
        self.enter(Phase::Stopped);
        Vec::new()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = D900.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        let request = match id {
            SettingId::EqPreset => {
                let count = self.config_count().ok_or(Error::NotReady(id))?;
                if value as usize >= count {
                    return Err(Error::NotAllowed { id, reason: "the D900 has no PEQ config in that slot" });
                }
                self.current = Some(value as u8);
                send(d900_frame(cmd::SWITCH_MCU_CONFIG, value as u32), LAYOUT, SWITCH_SETTLE_MS)
            }
            SettingId::Input => {
                if self.word(W_INPUT_MODE) == Some(0) {
                    return Err(Error::NotAllowed {
                        id,
                        reason: "the D900 picks its input by itself (input switching is set to auto); set it to manual on the device first",
                    });
                }
                if self.word(W_INPUT_OPTIONS).is_some_and(|mask| mask & (1 << value) == 0) {
                    return Err(Error::NotAllowed {
                        id,
                        reason: "this input is turned off in the D900's input options",
                    });
                }
                confirmed_write(CMD_INPUT, value as u32)
            }
            _ => {
                let field = FIELDS.iter().find(|f| f.id == id).ok_or(Error::Unsupported(id))?;
                confirmed_write(field.cmd, value as u32)
            }
        };
        self.values.insert(id, value);
        Ok(vec![request])
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.values.get(&id).copied()
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        let current = self.current?;
        shown_eq(self.configs.as_ref()?.get(usize::from(current))?.as_ref()?, current)
    }

    /// Writes the selected config the way the official app saves one on the D900: every value with its own
    /// frame, both channels alike, the hidden 11th bands as read. No frame is acknowledged.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        D900_EQ.validate(&peq::as_peaking(eq)).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        let current = self.current.ok_or(Error::EqNotReady)?;
        let switch = (self.device_current != Some(current)).then_some(current);
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let slot = configs.get_mut(usize::from(current)).ok_or(Error::EqNotReady)?;
        let old = slot.as_ref().ok_or(Error::EqNotReady)?;
        if shown_eq(old, current).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels; edit it in the official app".into(),
            ));
        }
        let config = with_eq(old, &D900_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        let requests = save_writes(switch, &config);
        *slot = Some(config);
        self.device_current = Some(current);
        Ok(requests)
    }

    fn keepalive(&self) -> Option<Keepalive> {
        (self.phase == Phase::Ready).then(|| Keepalive {
            interval_ms: HEARTBEAT_MS,
            requests: vec![send(d900_frame(CMD_HEARTBEAT, 1), LAYOUT, 0)],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::topping::testing::{Exchange, device_frame, device_words, hex, run, run_init, sent};
    use crate::eq::FilterType;

    /// A simulated D900 for flow tests. Its state is invented; replies follow the official parser's layouts
    /// (docs/protocols/topping/d900.md). That the device reports a selected config with `0x7149` is assumed
    /// (the official app waits for that report).
    struct Sim {
        capabilities: Vec<u32>,
        words: Vec<u32>,
        configs: Vec<PeqConfig>,
        current: u32,
        /// "Not yet" answers to the session announcement before "ready".
        busy: u8,
        /// Status of the result frames for writes (0: accepted).
        status: u32,
        /// Leaves out frame 5 of the next capability block.
        drop_capability_frame: bool,
    }

    fn band(enabled: bool, filter: u8, gain: i8, freq_hz: u32, q: u32) -> RawBand {
        RawBand { enabled, filter, gain, freq_hz, q }
    }

    fn config(name: &str, preamp_db: f64, first: RawBand) -> PeqConfig {
        let mut bands = [RawBand::OFF; peq::BANDS];
        bands[0] = first;
        let mut config = PeqConfig {
            name: name.into(),
            filter_num: 10,
            enabled_l: true,
            enabled_r: true,
            preamp_l: preamp_value(preamp_db).unwrap(),
            preamp_r: preamp_value(preamp_db).unwrap(),
            bands_l: bands,
            bands_r: bands,
        };
        // The hidden 11th bands, different on each side.
        config.bands_l[10] = band(true, 1, -20, 16_000, 7070);
        config.bands_r[10] = band(true, 5, 15, 21_000, 5000);
        config
    }

    impl Sim {
        fn new() -> Sim {
            let mut words = vec![0u32; 51];
            words[0] = 1; // on
            words[9] = 138; // volume −30 dB (not exposed)
            words[11] = 0; // USB
            words[12] = 2; // output: all (not exposed)
            words[13] = 1; // 5 V
            words[14] = 2; // home screen: FFT
            words[15] = 2; // theme: Peru
            words[17] = (-15i32) as u32; // balance L 1.5 dB
            words[18] = 2; // USB select: auto
            words[19] = 1; // UAC 2.0
            words[22] = 1; // remote on
            words[24] = 1; // medium brightness
            words[26] = 2; // 48 kHz
            words[27] = 1; // input switching: manual
            words[28] = 0b0111_1111; // every input but Bluetooth
            words[29] = 7;
            words[31] = 1; // inverted
            words[37] = 2;
            words[43] = 2; // crossfeed off
            words[47] = 1; // PEQ on
            words[48] = 1; // EQ2
            words[49] = 0x152; // MCU V1.52
            words[50] = 0x130;
            Sim {
                capabilities: vec![2, 255, 7, 10, 10, 30, 0x0004_03F0, 0, 74, 78, 74, 10],
                words,
                configs: vec![
                    config("devconfig1", 0.0, band(true, 1, 30, 1000, 14100)),
                    config("Bass", -4.0, band(true, 4, 40, 105, 7070)),
                ],
                current: 1,
                busy: 0,
                status: 0,
                drop_capability_frame: false,
            }
        }

        fn upload(&self) -> Vec<Vec<u8>> {
            let mut out = vec![
                device_frame(cmd::EQ_UI, 1, 1, 0),
                device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 1, self.current),
                device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32),
                device_frame(cmd::UPLOAD, 2, 1, 0),
            ];
            for c in &self.configs {
                out.extend(device_words(cmd::UPLOAD, &c.words(), 0));
            }
            out
        }

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            match f.cmd {
                CMD_CAPABILITIES => {
                    let mut out = device_words(CMD_CAPABILITIES, &self.capabilities, 0);
                    if std::mem::take(&mut self.drop_capability_frame) {
                        out.remove(5);
                    }
                    out
                }
                cmd::CONNECT_STATE if f.data == 2 => {
                    let ready = if self.busy > 0 {
                        self.busy -= 1;
                        0
                    } else {
                        1
                    };
                    vec![device_frame(cmd::CONNECT_STATE, 1, 0, ready)]
                }
                CMD_GET_SETTINGS => device_words(CMD_GET_SETTINGS, &self.words, 0),
                cmd::UPLOAD => self.upload(),
                cmd::SWITCH_MCU_CONFIG => {
                    self.current = f.data;
                    self.words[W_PEQ_INDEX] = f.data;
                    vec![device_frame(CMD_PEQ_INDEX, 1, 0, f.data)]
                }
                CMD_HEARTBEAT => vec![device_frame(CMD_HEARTBEAT, 1, 0, 1)],
                c @ 0x9101..=0x9B0A => {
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
                peq::CMD_PREAMP_L => {
                    self.configs[self.current as usize].preamp_l = f.data;
                    Vec::new()
                }
                peq::CMD_PREAMP_R => {
                    self.configs[self.current as usize].preamp_r = f.data;
                    Vec::new()
                }
                c => {
                    let Some(&(_, index)) = WORD_OF.iter().find(|&&(w, _)| w == c) else { return Vec::new() };
                    if self.status == 0 {
                        self.words[index] = f.data;
                    }
                    device_words(CMD_RESULT, &[u32::from(c), self.status, self.words[index]], 0)
                }
            }
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = D900.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    fn warned(ex: &Exchange, text: &str) -> bool {
        ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains(text)))
    }

    #[test]
    fn connects_in_the_official_order() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), [(0x7144, 0), (0x1101, 2), (0x1120, 1), (0x710C, 0), (0x1106, 0)]);
        // The controller's frames go out as frame 0 of 1; the PEQ read keeps the shared path's `01 01`.
        assert_eq!(ex.sent[0].packet.data(), hex("22 33 20 01 00 71 44 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 20 01 00 11 01 00 00 00 02 00 00 66 77 00"));
        assert_eq!(ex.sent[2].packet.data(), hex("22 33 20 01 00 11 20 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[3].packet.data(), hex("22 33 20 01 00 71 0C 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[4].packet.data(), hex("22 33 20 01 01 11 06 00 00 00 00 00 00 66 77 00"));
        // The capability and settings reads wait for their last frame.
        assert!(ex.sent[0].is_reply(0, &device_frame(CMD_CAPABILITIES, 12, 11, 10)));
        assert!(!ex.sent[0].is_reply(0, &device_frame(CMD_CAPABILITIES, 12, 0, 2)));
        assert!(ex.sent[3].is_reply(0, &device_frame(CMD_GET_SETTINGS, 51, 50, 0)));
        assert_eq!(ex.sent[1].settle_ms, 200);
        assert!(ex.updates.contains(&Update::Firmware("1.52".into())));
        assert_eq!(d.firmware(), Some("1.52"));
        let values: Vec<_> = D900.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::Input, Some(0)),
                (SettingId::Gain, Some(1)),
                (SettingId::Balance, Some(-15)),
                (SettingId::Polarity, Some(1)),
                (SettingId::HomeScreen, Some(2)),
                (SettingId::ScreenBrightness, Some(1)),
                (SettingId::ThemeColor, Some(2)),
                (SettingId::DeviceLanguage, Some(0)),
            ]
        );
        let eq = d.eq().unwrap();
        assert_eq!(eq.bands.len(), 10);
        assert_eq!((eq.preset, eq.preamp_db), (Some(1), -4.0));
        assert_eq!(eq.bands[0], EqBand { freq_hz: 105.0, q: 0.707, gain_db: 4.0, filter: FilterType::LowShelf });
        assert!(ex.updates.contains(&Update::Eq));
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
    }

    #[test]
    fn announces_again_while_the_device_says_not_yet() {
        let mut sim = Sim { busy: 2, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7144, 0x1101, 0x1101, 0x1101, 0x1120, 0x710C, 0x1106]);
        assert!(d.keepalive().is_some());
    }

    #[test]
    fn gives_up_when_the_device_never_gets_ready() {
        let mut sim = Sim { busy: u8::MAX, ..Sim::new() };
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands().iter().filter(|&&c| c == 0x1101).count(), 1 + usize::from(MAX_CONNECTS));
        assert!(!ex.commands().contains(&0x710C));
        assert_eq!(d.keepalive(), None);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
    }

    #[test]
    fn reads_the_capabilities_again_when_a_frame_is_missing() {
        let mut sim = Sim { drop_capability_frame: true, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7144, 0x7144, 0x1101, 0x1120, 0x710C, 0x1106]);
        assert!(d.eq().is_some());
    }

    /// The official app locks control when the capability block is not the one it expects.
    #[test]
    fn locks_control_on_unknown_capabilities() {
        let mut sim = Sim::new();
        sim.capabilities[0] = 1;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7144]);
        assert!(warned(&ex, "V1.52"));
        assert!(matches!(d.set(SettingId::Mute, 1), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.set_eq(&D900_EQ.default_eq()), Err(Error::NotAllowed { .. })));
        assert_eq!(d.keepalive(), None);
        // Nothing but the capability block counts.
        assert_eq!(d.handle_input(0, &device_frame(CMD_MUTE, 1, 0, 1)), vec![]);
        let mut sim = Sim::new();
        sim.capabilities[6] = 0x0F0;
        let (_, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7144]);
    }

    #[test]
    fn refuses_a_settings_block_the_official_parser_rejects() {
        let mut sim = Sim::new();
        sim.words[17] = 7; // balance not in 0.5 dB steps
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x7144, 0x1101, 0x1120, 0x710C, 0x710C, 0x710C]);
        assert_eq!(ex.updates.iter().filter(|u| matches!(u, Update::Warning(_))).count(), 1);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert_eq!(d.value(SettingId::Mute), None);
    }

    #[test]
    fn keeps_a_heartbeat_once_connected() {
        assert_eq!(D900.open().keepalive(), None);
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 5000);
        assert_eq!(keepalive.requests.len(), 1);
        assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 00 71 34 00 00 00 01 00 00 66 77 00"));
        assert!(keepalive.requests[0].reply.is_none());
        // The device's answer changes nothing.
        assert_eq!(d.handle_input(0, &device_frame(CMD_HEARTBEAT, 1, 0, 1)), vec![]);
    }

    /// Writes as the official controller sends them (frame 0 of 1), each done when its result has arrived.
    #[test]
    fn writes_settings_and_waits_for_their_results() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let mut write = |d: &mut Box<dyn Driver>, id, value| {
            let requests = d.set(id, value).unwrap();
            assert_eq!(requests.len(), 1);
            let data = requests[0].packet.data().to_vec();
            if id != SettingId::EqPreset {
                assert!(requests[0].is_reply(0, &device_frame(CMD_RESULT, 3, 2, 0)));
                assert!(!requests[0].is_reply(0, &device_frame(CMD_RESULT, 3, 0, 0)));
                assert_eq!(requests[0].timeout_ms, 5000);
            }
            let ex = run(d.as_mut(), requests, |data| sim.answer(data));
            assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
            data
        };
        assert_eq!(write(&mut d, SettingId::Mute, 1), hex("22 33 20 01 00 71 03 00 00 00 01 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::Input, 5), hex("22 33 20 01 00 71 04 00 00 00 05 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::Gain, 0), hex("22 33 20 01 00 71 17 00 00 00 00 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::Balance, -95), hex("22 33 20 01 00 71 16 FF FF FF A1 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::Polarity, 0), hex("22 33 20 01 00 71 1D 00 00 00 00 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::HomeScreen, 1), hex("22 33 20 01 00 71 13 00 00 00 01 00 00 66 77 00"));
        assert_eq!(
            write(&mut d, SettingId::ScreenBrightness, 3),
            hex("22 33 20 01 00 71 0A 00 00 00 03 00 00 66 77 00")
        );
        assert_eq!(write(&mut d, SettingId::ThemeColor, 8), hex("22 33 20 01 00 71 14 00 00 00 08 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::DeviceLanguage, 1), hex("22 33 20 01 00 71 19 00 00 00 01 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::EqEnabled, 0), hex("22 33 20 01 00 71 32 00 00 00 00 00 00 66 77 00"));
        assert_eq!(write(&mut d, SettingId::EqPreset, 0), hex("22 33 20 01 00 11 0E 00 00 00 00 00 00 66 77 00"));
        assert_eq!(sim.words[11], 5);
        assert_eq!(sim.words[17] as i32, -95);
        assert_eq!(d.value(SettingId::Balance), Some(-95));
        assert_eq!((d.value(SettingId::EqPreset), d.eq().unwrap().preset), (Some(0), Some(0)));
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(d.set(SettingId::Volume, 0), Err(Error::Unsupported(SettingId::Volume)));
        assert_eq!(d.set(SettingId::Output, 0), Err(Error::Unsupported(SettingId::Output)));
        assert!(matches!(d.set(SettingId::EqPreset, 2), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn a_refused_write_keeps_the_device_value() {
        let mut sim = Sim { status: 2, ..Sim::new() };
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::HomeScreen, 0).unwrap();
        assert_eq!(d.value(SettingId::HomeScreen), Some(0));
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert!(warned(&ex, "0x7113") && warned(&ex, "status 2"));
        assert!(ex.updates.contains(&Update::Setting { id: SettingId::HomeScreen, value: 2 }));
        assert_eq!(d.value(SettingId::HomeScreen), Some(2));
    }

    #[test]
    fn blocks_inputs_the_official_app_blocks() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        // Bluetooth is turned off in the input options.
        assert!(
            matches!(d.set(SettingId::Input, 7), Err(Error::NotAllowed { reason, .. }) if reason.contains("options"))
        );
        // Input switching set to auto on the device.
        d.handle_input(0, &device_frame(0x711A, 1, 0, 0));
        assert!(matches!(d.set(SettingId::Input, 1), Err(Error::NotAllowed { reason, .. }) if reason.contains("auto")));
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let updates = d.handle_input(0, &device_frame(CMD_INPUT, 1, 0, 3));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Input, value: 3 }]);
        let updates = d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, 40));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Balance, value: 40 }]);
        // A value the official parser rejects (balance not in 0.5 dB steps, input 9) is dropped.
        assert_eq!(d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, 42)), vec![]);
        assert_eq!(d.handle_input(0, &device_frame(CMD_INPUT, 1, 0, 9)), vec![]);
        assert_eq!(d.value(SettingId::Balance), Some(40));
        let updates = d.handle_input(0, &device_frame(CMD_PEQ_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(CMD_PEQ_INDEX, 1, 0, 0));
        assert_eq!(updates[..2], [Update::Setting { id: SettingId::EqPreset, value: 0 }, Update::Eq]);
        assert_eq!(d.eq().unwrap().bands[0], EqBand::peaking(1000.0, 1.41, 3.0));
        // Not a single frame, another report id, or not a frame.
        assert_eq!(d.handle_input(0, &device_frame(CMD_INPUT, 1, 1, 2)), vec![]);
        assert_eq!(d.handle_input(1, &device_frame(CMD_INPUT, 1, 0, 2)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
    }

    #[test]
    fn standby_blocks_writes_and_waking_reads_again() {
        let mut sim = Sim::new();
        sim.words[0] = 0;
        let (mut d, ex) = connect(&mut sim);
        // No PEQ configs are read in standby.
        assert!(!ex.commands().contains(&cmd::UPLOAD));
        assert!(matches!(d.set(SettingId::Mute, 1), Err(Error::NotAllowed { .. })));
        sim.words[0] = 1;
        d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 1));
        // The reads go out after the next request, such as a heartbeat.
        let heartbeat = d.keepalive().unwrap().requests;
        let ex = run(d.as_mut(), heartbeat, |data| sim.answer(data));
        assert_eq!(ex.commands(), [0x7134, 0x710C, 0x1106]);
        assert!(d.set(SettingId::Mute, 1).is_ok());
        assert!(d.eq().is_some());
    }

    /// Values from the official formula (module 89988, `U`), as in docs/protocols/topping/d900.md.
    #[test]
    fn preamps_follow_the_d900_formula() {
        assert_eq!(preamp_value(12.0), Some(0x07F6_4F08));
        assert_eq!(preamp_value(6.0), Some(0x03FD_9306));
        assert_eq!(preamp_value(0.0), Some(0x0200_0000));
        assert_eq!(preamp_value(-0.1), Some(0x01FA_23A2));
        assert_eq!(preamp_value(-6.0), Some(0x0100_9B9D));
        assert_eq!(preamp_value(-12.0), Some(0x0080_9BCC));
        assert_eq!(preamp_value(12.1), None);
        assert_eq!(preamp_value(f64::NAN), None);
        for tenths in -120..=120 {
            let db = f64::from(tenths) / 10.0;
            assert_eq!(preamp_db(preamp_value(db).unwrap()), db, "{db}");
        }
        // The other models' table value for −6 dB reads as −6 dB too; 0 reads as 0 dB.
        assert_eq!(preamp_db(0x0100_9B95), -6.0);
        assert_eq!(preamp_db(0), 0.0);
        assert_eq!(preamp_db(u32::MAX), 12.0);
    }

    #[test]
    fn applies_an_eq_to_the_selected_config_as_the_official_app_saves_it() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let mut eq = d.eq().unwrap();
        eq.preamp_db = 6.5;
        eq.bands[0].gain_db = -2.5; // the low shelf read from the device
        eq.bands[1] = EqBand::peaking(21_500.0, 12.5, -3.5);
        let requests = d.set_eq(&eq).unwrap();
        // The selected config is the device's: no switch first.
        assert_eq!(requests.len(), 114);
        assert!(requests.iter().all(|r| r.reply.is_none()));
        let frames: Vec<Frame> = requests.iter().map(sent).collect();
        assert!(frames.iter().all(|f| (f.protocol_type, f.total, f.cur) == (hid::WRITE_NACK, 1, 0)));
        let values: Vec<(u16, u32)> = frames.iter().map(|f| (f.cmd, f.data)).collect();
        let preamp = preamp_value(6.5).unwrap();
        assert_eq!(values[..4], [(0x9C01, preamp), (0x9C02, 1), (0x9C03, preamp), (0x9C04, 1)]);
        assert_eq!(values[4..9], [(0x9101, 4), (0x9102, 105), (0x9103, (-25i32) as u32), (0x9104, 7070), (0x9105, 1)]);
        assert_eq!(
            values[9..14],
            [(0x9201, 1), (0x9202, 21_500), (0x9203, (-35i32) as u32), (0x9204, 125_000), (0x9205, 1)]
        );
        // Every left band, then every right band; the hidden 11th band of each side as read.
        assert_eq!(
            values[54..59],
            [(0x9B01, 1), (0x9B02, 16_000), (0x9B03, (-20i32) as u32), (0x9B04, 7070), (0x9B05, 1)]
        );
        assert_eq!(values[59], (0x9106, 4));
        assert_eq!(values[109..114], [(0x9B06, 5), (0x9B07, 21_000), (0x9B08, 15), (0x9B09, 5000), (0x9B0A, 1)]);
        assert_eq!(requests[1].packet.data(), hex("22 33 20 01 00 9C 02 00 00 00 01 00 00 66 77 00"));
        assert_eq!(requests[6].packet.data(), hex("22 33 20 01 00 91 03 FF FF FF E7 00 00 66 77 00"));
        // 10 ms after each tenth frame, 20 ms after the last.
        let settles: Vec<(usize, u32)> =
            requests.iter().map(|r| r.settle_ms).enumerate().filter(|&(_, s)| s > 0).collect();
        let mut expected: Vec<(usize, u32)> = (0..11).map(|n| (n * 10 + 9, 10)).collect();
        expected.push((113, 20));
        assert_eq!(settles, expected);
        run(d.as_mut(), requests, |data| sim.answer(data));
        let stored = &sim.configs[1];
        let read = &Sim::new().configs[1];
        assert_eq!(stored.preamp_l, preamp);
        assert_eq!(stored.bands_l[0], band(true, 4, -25, 105, 7070));
        assert_eq!(stored.bands_r[1], band(true, 1, -35, 21_500, 125_000));
        assert_eq!(stored.bands_r[2], RawBand::OFF);
        assert_eq!((stored.bands_l[10], stored.bands_r[10]), (read.bands_l[10], read.bands_r[10]));
        let shown = d.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db), (Some(1), 6.5));
        assert_eq!(shown.bands[1], EqBand::peaking(21_500.0, 12.5, -3.5));
    }

    #[test]
    fn selects_the_config_before_saving_when_the_device_uses_another() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        d.set(SettingId::EqPreset, 0).unwrap(); // not sent: the device still uses EQ2
        let eq = d.eq().unwrap();
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(requests.len(), 115);
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 11 0E 00 00 00 00 00 00 66 77 00"));
        assert_eq!(requests[0].settle_ms, 60);
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!(sim.current, 0);
        assert_eq!(sim.configs[0], Sim::new().configs[0]);
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let eq = d.eq().unwrap();
        let mut loud = eq.clone();
        loud.preamp_db = 12.5;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        let mut wide = eq.clone();
        wide.bands[3].q = 16.0;
        assert!(matches!(d.set_eq(&wide), Err(Error::InvalidEq(_))));
        let mut high = eq.clone();
        high.bands[3].freq_hz = 22_001.0;
        assert!(matches!(d.set_eq(&high), Err(Error::InvalidEq(_))));
        let mut eleven = eq.clone();
        eleven.bands.push(EMPTY);
        assert!(matches!(d.set_eq(&eleven), Err(Error::InvalidEq(_))));
        // Filter types 2–5 are not set by dacctl.
        let mut shelf = eq.clone();
        shelf.bands[3].filter = FilterType::HighShelf;
        assert!(matches!(d.set_eq(&shelf), Err(Error::InvalidEq(m)) if m.contains("peaking")));
        let mut band_pass = eq;
        band_pass.bands[3].filter = FilterType::BandPass;
        assert!(matches!(d.set_eq(&band_pass), Err(Error::InvalidEq(_))));
    }

    #[test]
    fn shows_a_config_with_separate_channels_read_only() {
        let mut sim = Sim::new();
        sim.configs[1].bands_r[0].gain = 10;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert!(warned(&ex, "EQ2"));
        assert!(matches!(d.set_eq(&D900_EQ.default_eq()), Err(Error::InvalidEq(_))));
        d.set(SettingId::EqPreset, 0).unwrap();
        assert!(d.eq().is_some());
    }

    #[test]
    fn uploads_count_only_after_their_lead_frames() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        sim.configs[1].bands_l[0].gain = 50;
        sim.configs[1].bands_r[0].gain = 50;
        // Without the mask and the config in use first, the frames are ignored.
        let late = sim.upload().split_off(2);
        for frame in &late {
            assert!(!d.handle_input(0, frame).contains(&Update::Eq));
        }
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 4.0);
        // A config in use beyond the configs sent: the upload is dropped.
        let mut frames = sim.upload();
        frames[1] = device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 1, 5);
        let updates: Vec<Update> = frames.iter().flat_map(|f| d.handle_input(0, f)).collect();
        assert!(updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("consistently"))));
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 4.0);
        // With them, the new values count.
        for frame in sim.upload() {
            d.handle_input(0, &frame);
        }
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 5.0);
    }

    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let mut d = D900.open();
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert_eq!(d.set_eq(&D900_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.eq(), None);
        assert_eq!(d.init_requests().len(), 1);
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut sim = Sim::new();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in D900.settings {
            let values: Vec<i32> = match spec.kind {
                SettingKind::Choice(c) => c.iter().map(|c| c.value).collect(),
                SettingKind::Mask { .. } | SettingKind::Status(_) => unreachable!("no mask or status settings"),
                SettingKind::Toggle => vec![0, 1],
                SettingKind::Range { min, max, step } => (min..=max).step_by(step as usize).collect(),
            };
            for v in values {
                if let Ok(r) = d.set(spec.id, v) {
                    ex.sent.extend(r);
                }
            }
        }
        d.set(SettingId::EqPreset, 1).unwrap();
        ex.sent.extend(d.set_eq(&D900_EQ.default_eq()).unwrap());
        ex.sent.extend(d.keepalive().unwrap().requests);
        // Firmware update, factory reset, UAC mode, USB select, scenes, power, key emulation, cloud preview,
        // version reads, shutdown state, volume, output, PEQ config management and the L/R mask.
        let forbidden = [
            0x712E, 0x710B, 0x7109, 0x7127, 0x7111, 0x7112, 0x7135, 0x7136, 0x7101, 0x7125, 0x7126, 0x7142, 0x7137,
            0x9E01, 0x1201, 0x1202, 0x1203, 0x1204, 0x1111, 0x7102, 0x7105, 0x110A, 0x110B, 0x110C, 0x110D, 0x1112,
        ];
        for (cmd, _) in ex.frames() {
            assert!(!forbidden.contains(&cmd), "sent {cmd:04X}");
        }
    }
}
