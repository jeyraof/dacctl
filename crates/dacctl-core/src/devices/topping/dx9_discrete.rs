//! TOPPING DX9 Discrete.
//!
//! Spec: `docs/protocols/topping/dx9-discrete.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app's `dx9d` profile: announce the PC session (value 2), send
//! `agreementConfig` (which also makes the device send its PEQ configs), read the 56-word settings block and
//! the sample rate, and ask for the PEQ configs again if none arrived by themselves. A heartbeat goes out
//! every 5 s from then on ([`Driver::keepalive`]). Nothing is written before a settings block the official
//! parser would accept has arrived (the official app locks its controls until then).
//!
//! Supported: headphone gain, channel balance, polarity, input, crossfeed, home screen, screen brightness,
//! ambient light, theme, language, the PEQ switch, choosing a PEQ config, and writing the selected
//! config's bands and preamp (both channels alike) the way the official app saves one. Volume, outputs,
//! conversion mode (preamp/DAC), DSD bypass, UAC mode, Bluetooth, I²S options, VU details, trigger,
//! memories, input/output option masks, remote and knob mapping, scenes, power and factory reset are left
//! out (docs/protocols/topping/dx9-discrete.md).

use std::collections::{BTreeMap, VecDeque};

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, cmd, query, send};
use super::peq::{self, ConfigUpload, PeqConfig};

const LAYOUT: Layout = Layout::Shifted;

// DX9 Discrete commands (official constant table, module 11010). The 0x71xx numbers are this model's own:
// the DX5 II and the D900 use several of them for other things.
/// Power (standby) state, reported by the device. dacctl never writes it.
const CMD_POWER: u16 = 0x7101;
const CMD_INPUT: u16 = 0x7104;
const CMD_SCREEN_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as 56 frames.
const CMD_GET_SETTINGS: u16 = 0x710C;
/// The sample rate; the official app sends this read as a write frame.
const CMD_GET_SAMPLING: u16 = 0x710F;
const CMD_HOME_PAGE: u16 = 0x7113;
const CMD_THEME: u16 = 0x7114;
const CMD_BALANCE: u16 = 0x7116;
const CMD_HEADPHONE_GAIN: u16 = 0x7117;
const CMD_LANGUAGE: u16 = 0x7119;
/// Bit mask of the inputs the device switches between (official "Input options"). Read only.
const CMD_INPUT_OPTION: u16 = 0x711B;
const CMD_POLARITY: u16 = 0x711D;
/// The ambient light under the glass top (official `ledBrightness`; "LED" on the device's screen).
const CMD_LED_BRIGHTNESS: u16 = 0x7127;
/// Crossfeed kind: 0 convolution, 1 simple, 2 off.
const CMD_CROSSFEED_TYPE: u16 = 0x712B;
/// Convolution crossfeed: 0 small room (C1), 1 studio room (C2).
const CMD_CROSSFEED_CONVOLUTION: u16 = 0x712C;
/// Simple crossfeed: 0 Improved (S1), 1 Default (S2), 2 ChuMoy (S3), 3 JanMeier (S4).
const CMD_CROSSFEED_SIMPLE: u16 = 0x712D;
const CMD_PEQ_STATE: u16 = 0x7132;
const CMD_HEARTBEAT: u16 = 0x7134;

/// Words of the settings block (official parser).
const SETTINGS_WORDS: u8 = 56;
const W_POWERED: usize = 0;
const W_INPUT_OPTIONS: usize = 30;
const W_CROSSFEED: [usize; 3] = [42, 43, 44];
const W_MCU_VERSION: usize = 46;
const W_PEQ_ON: usize = 54;
const W_PEQ_SLOT: usize = 55;
/// The official heartbeat period.
const HEARTBEAT_MS: u32 = 5000;
/// Waits of the official connect sequence.
const CONNECT_SETTLE_MS: u32 = 100;
/// The official app reads the config in use and the PEQ switch 240 ms after selecting a config, and
/// waits 120 ms after that.
const SELECT_SETTLE_MS: u32 = 240;
/// The official app checks the PEQ switch with a settings read 250 ms after writing it.
const PEQ_STATE_CHECK_MS: u32 = 250;

/// A setting written with its own command and read from one word of the settings block.
struct Field {
    id: SettingId,
    cmd: u16,
    word: usize,
}

/// The settings block words and commands of the plain settings dacctl exposes (official parser and
/// writers). Crossfeed, the PEQ switch and the PEQ config are handled apart.
const FIELDS: &[Field] = &[
    Field { id: SettingId::Input, cmd: CMD_INPUT, word: 11 },
    Field { id: SettingId::Gain, cmd: CMD_HEADPHONE_GAIN, word: 13 },
    Field { id: SettingId::HomeScreen, cmd: CMD_HOME_PAGE, word: 14 },
    Field { id: SettingId::ThemeColor, cmd: CMD_THEME, word: 15 },
    Field { id: SettingId::Balance, cmd: CMD_BALANCE, word: 17 },
    Field { id: SettingId::ScreenBrightness, cmd: CMD_SCREEN_BRIGHTNESS, word: 25 },
    Field { id: SettingId::DeviceLanguage, cmd: CMD_LANGUAGE, word: 26 },
    Field { id: SettingId::Polarity, cmd: CMD_POLARITY, word: 33 },
    Field { id: SettingId::AmbientLight, cmd: CMD_LED_BRIGHTNESS, word: 51 },
];

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The inputs as the official app names them (English; the same keys as the D900's, which has the same
/// inputs). The bit of an input in the input options mask is its value.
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

const GAINS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

const POLARITIES: &[Choice] = &[choice(0, "normal", "Standard"), choice(1, "inverted", "Inverted")];

/// dacctl's single crossfeed choice for the official list, which writes two commands (see [`crossfeed`]).
const CROSSFEEDS: &[Choice] = &[
    choice(0, "off", "Off"),
    choice(1, "c1", "C1 · Small Room"),
    choice(2, "c2", "C2 · Studio Room"),
    choice(3, "s1", "S1 · Improved"),
    choice(4, "s2", "S2 · Default"),
    choice(5, "s3", "S3 · ChuMoy"),
    choice(6, "s4", "S4 · JanMeier"),
];

/// "Spectrum" for the FFT view, short enough for the segmented control (shared by the TOPPING models).
const HOME_SCREENS: &[Choice] =
    &[choice(0, "normal", "Normal"), choice(1, "vu", "VU Meter"), choice(2, "fft", "Spectrum")];

const BRIGHTNESS: &[Choice] =
    &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High"), choice(3, "auto", "Auto")];

const AMBIENT_LIGHT: &[Choice] =
    &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High"), choice(3, "off", "Off")];

/// The official app's names for the DX9 Discrete's themes.
const THEMES: &[Choice] = &[
    choice(0, "aurora", "Aurora"),
    choice(1, "orange", "Orange"),
    choice(2, "peru", "Peru"),
    choice(3, "bean_green", "Bean Green"),
    choice(4, "dark_khaki", "Dark Khaki"),
    choice(5, "rose_brown", "Rose Brown"),
    choice(6, "blue", "Blue"),
    choice(7, "fantasy_purple", "Fantasy Purple"),
    choice(8, "white", "White"),
];

const LANGUAGES: &[Choice] = &[choice(0, "english", "English"), choice(1, "chinese", "Chinese")];

/// PEQ config slots, as the official app's quick selector names them (EQ1…). A device has up to 10.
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

const DX9_DISCRETE_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    spec(SettingId::Input, "Input", SettingKind::Choice(INPUTS)),
    spec(SettingId::Gain, "Headphone Gain", SettingKind::Choice(GAINS)),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5dB" … "R 9.5dB").
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::Polarity, "Polarity", SettingKind::Choice(POLARITIES)),
    spec(SettingId::Crossfeed, "Crossfeed", SettingKind::Choice(CROSSFEEDS)),
    spec(SettingId::HomeScreen, "Home Screen", SettingKind::Choice(HOME_SCREENS)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Choice(BRIGHTNESS)),
    spec(SettingId::AmbientLight, "Ambient Light", SettingKind::Choice(AMBIENT_LIGHT)),
    spec(SettingId::ThemeColor, "Theme", SettingKind::Choice(THEMES)),
    spec(SettingId::DeviceLanguage, "Language", SettingKind::Choice(LANGUAGES)),
];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official DX9 Discrete writer clamps them (Q up to 15). Like the DX5 II's: 11 band slots,
/// no positive preamp, peaking bands only (filter types 2–5 are kept as read, see [`peq::FILTER_CODES`]). The
/// device computes its own coefficients; the sample rate is for drawing only.
static DX9_DISCRETE_EQ: EqSpec = EqSpec {
    bands: peq::BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 15.0, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; peq::BANDS],
    presets: &[],
    filter_types: &peq::EDITABLE_FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] }),
};

fn open_dx9_discrete() -> Box<dyn Driver> {
    Box::new(Dx9DiscreteDriver::new())
}

/// TOPPING DX9 Discrete (`docs/protocols/topping/dx9-discrete.md`).
pub static DX9_DISCRETE: DeviceModel = DeviceModel {
    id: "topping.dx9-discrete",
    vendor: "TOPPING",
    name: "DX9 Discrete",
    verified: false,
    hid_ids: &[],
    product_names: &["DX9D", "DX9DISCRETE"],
    name_filters: &[APP_FILTER],
    settings: DX9_DISCRETE_SETTINGS,
    eq: Some(&DX9_DISCRETE_EQ),
    open: open_dx9_discrete,
};

/// The crossfeed choice of the three crossfeed words (kind, convolution room, simple variant), or `None`
/// for values outside the official lists.
fn crossfeed(kind: u32, convolution: u32, simple: u32) -> Option<i32> {
    match kind {
        0 if convolution < 2 => Some(1 + convolution as i32),
        1 if simple < 4 => Some(3 + simple as i32),
        2 => Some(0),
        _ => None,
    }
}

/// The frames the official app sends for a crossfeed choice: the kind, then the room or variant.
fn crossfeed_frames(value: i32) -> Vec<(u16, u32)> {
    match value {
        0 => vec![(CMD_CROSSFEED_TYPE, 2)],
        1 | 2 => vec![(CMD_CROSSFEED_TYPE, 0), (CMD_CROSSFEED_CONVOLUTION, (value - 1) as u32)],
        _ => vec![(CMD_CROSSFEED_TYPE, 1), (CMD_CROSSFEED_SIMPLE, (value - 3) as u32)],
    }
}

/// Whether the official parser accepts a settings block (it ignores one that fails these checks).
fn valid_settings(w: &[u32]) -> bool {
    w.len() == usize::from(SETTINGS_WORDS)
        && w[W_POWERED] <= 1
        && w[10] <= 1
        && w[11] < 8
        && w[12] < 11
        && w[9] <= 198
        && w[32] <= 1
        && w[W_PEQ_ON] <= 1
        && w[W_PEQ_SLOT] <= 9
}

/// A version as the official app reads the DX9 Discrete's: the hexadecimal digits read as a decimal
/// number of hundredths (`0x46` → "0.46"). `None` for 0 or a value with a digit above 9.
fn decimal_version(data: u32) -> Option<String> {
    let digits = format!("{data:x}");
    if data == 0 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u64 = digits.parse().ok()?;
    Some(format!("{}.{:02}", n / 100, n % 100))
}

/// The official writer's pauses for a stored config (module 26162): none after the preamps and flags, 10 ms
/// after every 20 band values, 20 ms at the end and 30 ms before the app goes on. [`peq::runtime_writes`]
/// builds the frames (the same values in the same order); this sets the DX9 Discrete's pauses on them.
fn paced(mut requests: Vec<Request>) -> Vec<Request> {
    for (i, request) in requests.iter_mut().enumerate() {
        request.settle_ms = if i >= 4 && (i - 3) % 20 == 0 { 10 } else { 0 };
    }
    if let Some(last) = requests.last_mut() {
        last.settle_ms = 50;
    }
    requests
}

/// A queued step: a request, or the official app's "ask for the PEQ configs unless they are already
/// coming" check, made when its turn comes.
#[derive(Debug)]
enum Step {
    Send(Request),
    AskForConfigs,
}

/// Driver for the DX9 Discrete.
#[derive(Debug, Default)]
pub struct Dx9DiscreteDriver {
    firmware: Option<String>,
    /// Whether a settings block the official parser accepts has arrived. Nothing is written before.
    settings_read: bool,
    /// Whether the steps after the first settings read are queued.
    steps_queued: bool,
    /// Whether a rejected settings block was already reported.
    warned_settings: bool,
    /// `false` in standby (settings block word 0, power reports).
    powered: Option<bool>,
    values: BTreeMap<SettingId, i32>,
    /// Crossfeed kind, convolution room and simple variant, as last read.
    crossfeed: [Option<u32>; 3],
    /// Inputs the device switches between (bit n = input n).
    input_options: Option<u32>,
    settings: hid::Words,
    upload: ConfigUpload,
    /// Whether upload frames have arrived.
    upload_seen: bool,
    configs: Option<Vec<Option<PeqConfig>>>,
    current: Option<u8>,
    /// The config last reported as one dacctl cannot show, so that the warning comes once.
    warned_config: Option<u8>,
    steps: VecDeque<Step>,
}

impl Dx9DiscreteDriver {
    pub fn new() -> Dx9DiscreteDriver {
        Dx9DiscreteDriver { settings: hid::Words::new(hid::Start::Either, Some(SETTINGS_WORDS)), ..Default::default() }
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        if !self.settings_read {
            return Err(Error::NotReady(id));
        }
        if self.powered == Some(false) {
            return Err(Error::NotAllowed { id, reason: "the DX9 Discrete is in standby; turn it on first" });
        }
        Ok(())
    }

    fn set_value(&mut self, id: SettingId, value: i32, updates: &mut Vec<Update>) {
        if self.values.insert(id, value) != Some(value) {
            updates.push(Update::Setting { id, value });
        }
    }

    /// A field's value from a word or a report, `None` when the official app would ignore it: balance is
    /// signed, in steps of 5 within ±95; a choice must be one of the official values.
    fn field_value(id: SettingId, data: u32) -> Option<i32> {
        match id {
            SettingId::Balance => Some(((data as i32).clamp(-95, 95) as f64 / 5.0).round() as i32 * 5),
            _ => {
                let value = i32::try_from(data).ok()?;
                DX9_DISCRETE.setting(id).filter(|s| s.accepts(value)).map(|_| value)
            }
        }
    }

    fn set_field(&mut self, field: &Field, data: u32, updates: &mut Vec<Update>) {
        if let Some(value) = Self::field_value(field.id, data) {
            self.set_value(field.id, value, updates);
        }
    }

    fn set_crossfeed_part(&mut self, part: usize, data: u32, updates: &mut Vec<Update>) {
        self.crossfeed[part] = Some(data);
        if let [Some(kind), Some(convolution), Some(simple)] = self.crossfeed
            && let Some(value) = crossfeed(kind, convolution, simple)
        {
            self.set_value(SettingId::Crossfeed, value, updates);
        }
    }

    fn settings_block(&mut self, words: &[u32]) -> Vec<Update> {
        let mut updates = Vec::new();
        if !valid_settings(words) {
            if !self.warned_settings {
                self.warned_settings = true;
                updates.push(Update::Warning(
                    "The DX9 Discrete sent settings dacctl does not recognise, so it changes nothing. Its official app needs firmware V0.46 or later."
                        .into(),
                ));
            }
            return updates;
        }
        self.settings_read = true;
        self.powered = Some(words[W_POWERED] == 1);
        if let Some(version) = decimal_version(words[W_MCU_VERSION])
            && self.firmware.as_deref() != Some(&version)
        {
            self.firmware = Some(version.clone());
            updates.push(Update::Firmware(version));
        }
        for field in FIELDS {
            self.set_field(field, words[field.word], &mut updates);
        }
        for (part, &word) in W_CROSSFEED.iter().enumerate() {
            self.crossfeed[part] = Some(words[word]);
        }
        self.set_crossfeed_part(0, words[W_CROSSFEED[0]], &mut updates);
        self.input_options = Some(words[W_INPUT_OPTIONS]);
        self.set_value(SettingId::EqEnabled, i32::from(words[W_PEQ_ON] == 1), &mut updates);
        let slot = words[W_PEQ_SLOT] as u8;
        if self.current != Some(slot) {
            self.current = Some(slot);
            self.eq_changed(&mut updates);
        }
        updates
    }

    fn power(&mut self, on: bool) -> Vec<Update> {
        let was = self.powered.replace(on);
        if on && was == Some(false) {
            // Read everything again after the device wakes.
            self.steps.push_back(Step::Send(Self::settings_read()));
            self.steps.push_back(Step::Send(send(Frame::write(CMD_GET_SAMPLING, 0), LAYOUT, 0)));
        }
        Vec::new()
    }

    fn settings_read() -> Request {
        query(Frame::read(CMD_GET_SETTINGS), LAYOUT, CMD_GET_SETTINGS, 1000, 1, 0)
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
        let shown =
            configs.get(usize::from(current)).and_then(|c| c.as_ref()).and_then(|c| c.linked_eq(peq::BANDS, current));
        if shown.is_some() || usize::from(current) >= configs.len() {
            self.warned_config = None;
            return;
        }
        if self.warned_config != Some(current) {
            self.warned_config = Some(current);
            let n = current + 1;
            let text = match configs[usize::from(current)] {
                None => format!("The DX9 Discrete's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                Some(_) => format!(
                    "The DX9 Discrete's PEQ config EQ{n} has separate left and right channels or fewer than 11 bands, so dacctl only shows its name. Edit it in the official app."
                ),
            };
            updates.push(Update::Warning(text));
        }
    }

    /// The configs of an upload. The config in use comes from the settings block (word 55) and the
    /// device's reports, not from the upload header, whose second word the official DX9 Discrete code
    /// does not read.
    fn uploaded(&mut self, upload: peq::Upload) -> Vec<Update> {
        self.configs = Some(upload.configs);
        let mut updates = Vec::new();
        self.eq_changed(&mut updates);
        updates
    }

    fn reported_config(&mut self, data: u32) -> Vec<Update> {
        let Ok(index) = u8::try_from(data) else { return Vec::new() };
        if index > 9 {
            return Vec::new();
        }
        self.current = Some(index);
        let mut updates = Vec::new();
        self.eq_changed(&mut updates);
        updates
    }
}

impl Driver for Dx9DiscreteDriver {
    fn model(&self) -> &'static DeviceModel {
        &DX9_DISCRETE
    }

    /// The official `dx9d` connect sequence, then the settings read. The sample rate read and the PEQ
    /// config check follow once the settings block starts to arrive ([`Driver::take_requests`]).
    fn init_requests(&self) -> Vec<Request> {
        vec![
            send(Frame::write(cmd::CONNECT_STATE, 2), LAYOUT, CONNECT_SETTLE_MS),
            send(Frame::write(cmd::AGREEMENT_CONFIG, 1), LAYOUT, CONNECT_SETTLE_MS),
            Self::settings_read(),
        ]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        let Some(frame) = hid::parse(report) else { return Vec::new() };
        let mut updates = Vec::new();
        match frame.cmd {
            CMD_GET_SETTINGS => {
                if !self.steps_queued {
                    self.steps_queued = true;
                    self.steps
                        .extend([Step::Send(send(Frame::write(CMD_GET_SAMPLING, 0), LAYOUT, 0)), Step::AskForConfigs]);
                }
                if let Some(words) = self.settings.push(&frame) {
                    updates = self.settings_block(&words);
                }
            }
            CMD_POWER => updates = self.power(frame.data == 1),
            CMD_PEQ_STATE if frame.data <= 1 => self.set_value(SettingId::EqEnabled, frame.data as i32, &mut updates),
            // The official app reads this after selecting a config; bit 0 is the PEQ switch.
            cmd::MCU_EQ_ENABLE_STATE => self.set_value(SettingId::EqEnabled, (frame.data & 1) as i32, &mut updates),
            cmd::MCU_EQ_CURRENT_CONFIG => updates = self.reported_config(frame.data),
            cmd::UPLOAD => {
                self.upload_seen = true;
                if let Some(upload) = self.upload.push(&frame) {
                    updates = self.uploaded(upload);
                }
            }
            CMD_CROSSFEED_TYPE => self.set_crossfeed_part(0, frame.data, &mut updates),
            CMD_CROSSFEED_CONVOLUTION => self.set_crossfeed_part(1, frame.data, &mut updates),
            CMD_CROSSFEED_SIMPLE => self.set_crossfeed_part(2, frame.data, &mut updates),
            CMD_INPUT_OPTION if (1..=0xFF).contains(&frame.data) => self.input_options = Some(frame.data),
            other => {
                if let Some(field) = FIELDS.iter().find(|f| f.cmd == other) {
                    self.set_field(field, frame.data, &mut updates);
                }
            }
        }
        updates
    }

    fn take_requests(&mut self) -> Vec<Request> {
        while let Some(step) = self.steps.pop_front() {
            match step {
                Step::Send(request) => return vec![request],
                Step::AskForConfigs => {
                    if !self.upload_seen && !self.upload.in_progress() {
                        let ask = Frame::write(cmd::AGREEMENT_CONFIG, 1);
                        return vec![query(ask, LAYOUT, cmd::UPLOAD, 2000, 1, 0)];
                    }
                }
            }
        }
        Vec::new()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = DX9_DISCRETE.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        let write = |cmd, data, settle| send(Frame::write(cmd, data), LAYOUT, settle);
        let requests = match id {
            SettingId::EqEnabled => vec![
                write(CMD_PEQ_STATE, value as u32, PEQ_STATE_CHECK_MS),
                send(Frame::read(CMD_GET_SETTINGS), LAYOUT, 0),
            ],
            SettingId::EqPreset => {
                let count = self.config_count().ok_or(Error::NotReady(id))?;
                if value as usize >= count {
                    return Err(Error::NotAllowed { id, reason: "the DX9 Discrete has no PEQ config in that slot" });
                }
                self.current = Some(value as u8);
                vec![
                    write(cmd::SWITCH_MCU_CONFIG, value as u32, SELECT_SETTLE_MS),
                    send(Frame::read(cmd::MCU_EQ_CURRENT_CONFIG), LAYOUT, 0),
                    send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, 120),
                ]
            }
            SettingId::Crossfeed => {
                let frames = crossfeed_frames(value);
                for &(cmd, data) in &frames {
                    let part = [CMD_CROSSFEED_TYPE, CMD_CROSSFEED_CONVOLUTION, CMD_CROSSFEED_SIMPLE]
                        .iter()
                        .position(|&c| c == cmd)
                        .unwrap_or(0);
                    self.crossfeed[part] = Some(data);
                }
                frames.into_iter().map(|(cmd, data)| write(cmd, data, 0)).collect()
            }
            _ => {
                let field = FIELDS.iter().find(|f| f.id == id).ok_or(Error::Unsupported(id))?;
                if id == SettingId::Input && self.input_options.is_some_and(|mask| mask & (1 << value) == 0) {
                    return Err(Error::NotAllowed {
                        id,
                        reason: "that input is turned off in the DX9 Discrete's input options",
                    });
                }
                vec![write(field.cmd, value as u32, 0)]
            }
        };
        self.values.insert(id, value);
        Ok(requests)
    }

    fn value(&self, id: SettingId) -> Option<i32> {
        self.values.get(&id).copied()
    }

    fn firmware(&self) -> Option<&str> {
        self.firmware.as_deref()
    }

    fn eq(&self) -> Option<Eq> {
        let current = self.current?;
        self.configs.as_ref()?.get(usize::from(current))?.as_ref()?.linked_eq(peq::BANDS, current)
    }

    /// Writes the selected config the way the official app saves one: every value with its own frame,
    /// both channels alike. The selected config needs no switch first. No frame is acknowledged.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        DX9_DISCRETE_EQ.validate(&peq::as_peaking(eq)).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        let current = self.current.ok_or(Error::EqNotReady)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let slot = configs.get_mut(usize::from(current)).ok_or(Error::EqNotReady)?;
        let old = slot.as_ref().ok_or(Error::EqNotReady)?;
        if old.linked_eq(peq::BANDS, current).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels or fewer bands; edit it in the official app"
                    .into(),
            ));
        }
        let config = old.with_eq(&DX9_DISCRETE_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        let requests = paced(peq::runtime_writes(LAYOUT, None, &config));
        *slot = Some(config);
        Ok(requests)
    }

    fn keepalive(&self) -> Option<Keepalive> {
        Some(Keepalive { interval_ms: HEARTBEAT_MS, requests: vec![send(Frame::write(CMD_HEARTBEAT, 1), LAYOUT, 0)] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::topping::testing::{Exchange, device_frame, device_words, hex, run, run_init, sent};
    use crate::eq::FilterType;

    /// A simulated DX9 Discrete for flow tests. Its state is invented; replies follow the official
    /// parser's layouts (docs/protocols/topping/dx9-discrete.md).
    struct Sim {
        words: Vec<u32>,
        configs: Vec<PeqConfig>,
        /// Numbering of the settings block frames (0 or 1).
        base: u8,
        /// Sends the PEQ configs in answer to the connect sequence's `agreementConfig`.
        upload_on_connect: bool,
        agreements: usize,
        writes: Vec<(u16, u32)>,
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

    impl Sim {
        fn new() -> Sim {
            let mut words = vec![0u32; 56];
            words[0] = 1; // on
            words[9] = 60; // volume −30 dB (not exposed)
            words[11] = 3; // input COAX1
            words[13] = 1; // high gain
            words[14] = 1; // home screen: VU
            words[15] = 7; // theme: Fantasy Purple
            words[17] = (-15i32) as u32; // balance L 1.5 dB
            words[25] = 3; // brightness auto
            words[26] = 1; // Chinese
            words[30] = 0xFF; // every input in the rotation
            words[33] = 1; // inverted
            words[42] = 1; // crossfeed simple …
            words[44] = 2; // … ChuMoy (S3)
            words[46] = 0x46; // MCU firmware 0.46
            words[51] = 2; // ambient light high
            words[54] = 1; // PEQ on
            words[55] = 1; // EQ2
            Sim {
                words,
                configs: vec![config("devconfig1", 30), config("Bass", -20)],
                base: 0,
                upload_on_connect: true,
                agreements: 0,
                writes: Vec::new(),
            }
        }

        fn upload(&self) -> Vec<Vec<u8>> {
            let mut out =
                vec![device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32), device_frame(cmd::UPLOAD, 2, 1, 0)];
            for c in &self.configs {
                out.extend(device_words(cmd::UPLOAD, &c.words(), 0));
            }
            out
        }

        fn current(&self) -> usize {
            self.words[W_PEQ_SLOT] as usize
        }

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            if f.protocol_type == hid::WRITE_NACK {
                self.writes.push((f.cmd, f.data));
            }
            match (f.cmd, f.protocol_type) {
                (CMD_GET_SETTINGS, hid::READ_NACK) => device_words(CMD_GET_SETTINGS, &self.words, self.base),
                (CMD_GET_SAMPLING, _) => vec![device_frame(CMD_GET_SAMPLING, 1, 0, 2)],
                (cmd::AGREEMENT_CONFIG, _) if f.data == 1 => {
                    self.agreements += 1;
                    if self.agreements > 1 || self.upload_on_connect { self.upload() } else { Vec::new() }
                }
                (cmd::SWITCH_MCU_CONFIG, _) => {
                    self.words[W_PEQ_SLOT] = f.data;
                    Vec::new()
                }
                (cmd::MCU_EQ_CURRENT_CONFIG, hid::READ_NACK) => {
                    vec![device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 1, self.words[W_PEQ_SLOT])]
                }
                (cmd::MCU_EQ_ENABLE_STATE, hid::READ_NACK) => {
                    vec![device_frame(cmd::MCU_EQ_ENABLE_STATE, 1, 1, self.words[W_PEQ_ON])]
                }
                (CMD_PEQ_STATE, _) => {
                    self.words[W_PEQ_ON] = f.data;
                    Vec::new()
                }
                (c, hid::WRITE_NACK) if (0x9101..=0x9B0A).contains(&c) => {
                    let (band, param) = (usize::from((c >> 8) as u8 & 0x0F) - 1, (c & 0xFF) as u8);
                    let current = self.current();
                    let config = &mut self.configs[current];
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
                (0x9C01, _) => {
                    let current = self.current();
                    self.configs[current].preamp_l = f.data;
                    Vec::new()
                }
                (0x9C03, _) => {
                    let current = self.current();
                    self.configs[current].preamp_r = f.data;
                    Vec::new()
                }
                (c, hid::WRITE_NACK) => {
                    let word = match c {
                        CMD_CROSSFEED_TYPE => Some(42),
                        CMD_CROSSFEED_CONVOLUTION => Some(43),
                        CMD_CROSSFEED_SIMPLE => Some(44),
                        _ => FIELDS.iter().find(|x| x.cmd == c).map(|x| x.word),
                    };
                    if let Some(word) = word {
                        self.words[word] = f.data;
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            }
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = DX9_DISCRETE.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    #[test]
    fn connects_in_the_official_order() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), [(0x1101, 2), (0x1120, 1), (0x710C, 0), (0x710F, 0)]);
        // Frames as the official app sends them, shifted (docs/protocols/topping/dx9-discrete.md).
        assert_eq!(ex.sent[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 02 00 00 66 77 00"));
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[2].packet.data(), hex("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[3].packet.data(), hex("22 33 20 01 01 71 0F 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [100, 100, 0, 0]);
        assert!(ex.updates.contains(&Update::Firmware("0.46".into())));
        assert_eq!(d.firmware(), Some("0.46"));
        let values: Vec<_> = DX9_DISCRETE.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::Input, Some(3)),
                (SettingId::Gain, Some(1)),
                (SettingId::Balance, Some(-15)),
                (SettingId::Polarity, Some(1)),
                (SettingId::Crossfeed, Some(5)),
                (SettingId::HomeScreen, Some(1)),
                (SettingId::ScreenBrightness, Some(3)),
                (SettingId::AmbientLight, Some(2)),
                (SettingId::ThemeColor, Some(7)),
                (SettingId::DeviceLanguage, Some(1)),
            ]
        );
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db, eq.bands[0]), (Some(1), 0.0, EqBand::peaking(1000.0, 1.41, -2.0)));
        assert!(ex.updates.contains(&Update::Eq));
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
    }

    #[test]
    fn asks_for_the_configs_when_none_came_with_the_connect_sequence() {
        let mut sim = Sim { upload_on_connect: false, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x1101, 0x1120, 0x710C, 0x710F, 0x1120]);
        assert!(ex.sent[4].reply.is_some());
        assert_eq!(d.eq().unwrap().preset, Some(1));
    }

    /// The official app accepts the settings block numbered from 1 too.
    #[test]
    fn reads_a_settings_block_numbered_from_one() {
        let mut sim = Sim { base: 1, ..Sim::new() };
        let (d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::Gain), Some(1));
    }

    #[test]
    fn ignores_a_settings_block_the_official_parser_rejects() {
        let mut sim = Sim::new();
        sim.words[55] = 12;
        let (mut d, ex) = connect(&mut sim);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("V0.46"))));
        assert_eq!(d.value(SettingId::Gain), None);
        assert_eq!(d.set(SettingId::Gain, 0), Err(Error::NotReady(SettingId::Gain)));
        // A short block is not complete yet.
        let mut d = DX9_DISCRETE.open();
        for frame in device_words(CMD_GET_SETTINGS, &Sim::new().words[..52], 0) {
            assert!(!d.handle_input(0, &frame).iter().any(|u| matches!(u, Update::Setting { .. })));
        }
    }

    #[test]
    fn keeps_a_heartbeat() {
        let d = DX9_DISCRETE.open();
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 5000);
        assert_eq!(keepalive.requests.len(), 1);
        assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 01 71 34 00 00 00 01 00 00 66 77 00"));
        assert!(keepalive.requests[0].reply.is_none());
    }

    /// Writes as the official app's setters send them (writeNack, `01 01`, no CRC).
    #[test]
    fn writes_settings_with_their_own_commands() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let frame = |d: &mut Box<dyn Driver>, id, value| {
            let requests = d.set(id, value).unwrap();
            assert_eq!(requests.len(), 1);
            requests[0].packet.data().to_vec()
        };
        assert_eq!(frame(&mut d, SettingId::Gain, 0), hex("22 33 20 01 01 71 17 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, -30), hex("22 33 20 01 01 71 16 FF FF FF E2 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Polarity, 0), hex("22 33 20 01 01 71 1D 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Input, 7), hex("22 33 20 01 01 71 04 00 00 00 07 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::HomeScreen, 2), hex("22 33 20 01 01 71 13 00 00 00 02 00 00 66 77 00"));
        assert_eq!(
            frame(&mut d, SettingId::ScreenBrightness, 0),
            hex("22 33 20 01 01 71 0A 00 00 00 00 00 00 66 77 00")
        );
        assert_eq!(frame(&mut d, SettingId::AmbientLight, 3), hex("22 33 20 01 01 71 27 00 00 00 03 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::ThemeColor, 8), hex("22 33 20 01 01 71 14 00 00 00 08 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::DeviceLanguage, 0), hex("22 33 20 01 01 71 19 00 00 00 00 00 00 66 77 00"));
        assert_eq!(d.value(SettingId::Balance), Some(-30));
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(d.set(SettingId::Input, 8), Err(Error::OutOfRange { id: SettingId::Input, value: 8 }));
        assert_eq!(d.set(SettingId::Volume, 0), Err(Error::Unsupported(SettingId::Volume)));
        assert_eq!(d.set(SettingId::Output, 0), Err(Error::Unsupported(SettingId::Output)));
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::Unsupported(SettingId::Mute)));
    }

    /// The official list writes the crossfeed kind first, then the room or variant.
    #[test]
    fn writes_crossfeed_as_the_official_list_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let frames = |d: &mut Box<dyn Driver>, value| -> Vec<Vec<u8>> {
            d.set(SettingId::Crossfeed, value).unwrap().iter().map(|r| r.packet.data().to_vec()).collect()
        };
        assert_eq!(frames(&mut d, 0), [hex("22 33 20 01 01 71 2B 00 00 00 02 00 00 66 77 00")]);
        assert_eq!(
            frames(&mut d, 2),
            [
                hex("22 33 20 01 01 71 2B 00 00 00 00 00 00 66 77 00"),
                hex("22 33 20 01 01 71 2C 00 00 00 01 00 00 66 77 00")
            ]
        );
        assert_eq!(
            frames(&mut d, 6),
            [
                hex("22 33 20 01 01 71 2B 00 00 00 01 00 00 66 77 00"),
                hex("22 33 20 01 01 71 2D 00 00 00 03 00 00 66 77 00")
            ]
        );
        assert_eq!(d.value(SettingId::Crossfeed), Some(6));
        // The device's reports of either word move the choice; the room last written was the studio room.
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_CROSSFEED_TYPE, 1, 0, 0)),
            vec![Update::Setting { id: SettingId::Crossfeed, value: 2 }]
        );
        assert_eq!(
            d.handle_input(0, &device_frame(CMD_CROSSFEED_CONVOLUTION, 1, 0, 0)),
            vec![Update::Setting { id: SettingId::Crossfeed, value: 1 }]
        );
        assert_eq!(d.handle_input(0, &device_frame(CMD_CROSSFEED_TYPE, 1, 0, 9)), vec![]);
        assert_eq!(d.value(SettingId::Crossfeed), Some(1));
    }

    #[test]
    fn refuses_an_input_outside_the_input_options() {
        let mut sim = Sim::new();
        sim.words[30] = 0b0000_1001; // USB and COAX1
        let (mut d, _) = connect(&mut sim);
        assert!(matches!(d.set(SettingId::Input, 7), Err(Error::NotAllowed { id: SettingId::Input, .. })));
        assert!(d.set(SettingId::Input, 0).is_ok());
        d.handle_input(0, &device_frame(CMD_INPUT_OPTION, 1, 0, 0xFF));
        assert!(d.set(SettingId::Input, 7).is_ok());
    }

    #[test]
    fn switches_the_peq_and_its_config_as_the_official_app_does() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let requests = d.set(SettingId::EqPreset, 0).unwrap();
        assert_eq!(
            requests.iter().map(|r| (sent(r), r.settle_ms)).collect::<Vec<_>>(),
            [
                (Frame::write(cmd::SWITCH_MCU_CONFIG, 0), 240),
                (Frame::read(cmd::MCU_EQ_CURRENT_CONFIG), 0),
                (Frame::read(cmd::MCU_EQ_ENABLE_STATE), 120),
            ]
        );
        let ex = run(d.as_mut(), requests, |data| sim.answer(data));
        assert!(ex.updates.contains(&Update::Eq));
        assert_eq!(sim.current(), 0);
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 3.0);
        assert!(matches!(d.set(SettingId::EqPreset, 2), Err(Error::NotAllowed { .. })));
        // The PEQ switch, then the settings read the official app checks it with.
        let requests = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 71 32 00 00 00 00 00 00 66 77 00"));
        assert_eq!((requests[0].settle_ms, sent(&requests[1])), (250, Frame::read(CMD_GET_SETTINGS)));
        run(d.as_mut(), requests, |data| sim.answer(data));
        assert_eq!((sim.words[54], d.value(SettingId::EqEnabled)), (0, Some(0)));
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let updates = d.handle_input(0, &device_frame(CMD_HEADPHONE_GAIN, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Gain, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, 40));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Balance, value: 40 }]);
        d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, (-120i32) as u32));
        assert_eq!(d.value(SettingId::Balance), Some(-95));
        // A value outside the official list is ignored.
        assert_eq!(d.handle_input(0, &device_frame(CMD_THEME, 1, 0, 9)), vec![]);
        assert_eq!(d.value(SettingId::ThemeColor), Some(7));
        let updates = d.handle_input(0, &device_frame(CMD_PEQ_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 0));
        assert_eq!(updates[..2], [Update::Setting { id: SettingId::EqPreset, value: 0 }, Update::Eq]);
        assert_eq!(d.handle_input(1, &device_frame(CMD_HEADPHONE_GAIN, 1, 0, 1)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
    }

    #[test]
    fn standby_blocks_writes_and_waking_reads_again() {
        let mut sim = Sim::new();
        sim.words[0] = 0;
        let (mut d, _) = connect(&mut sim);
        assert!(matches!(d.set(SettingId::Gain, 0), Err(Error::NotAllowed { .. })));
        assert!(matches!(d.set_eq(&DX9_DISCRETE_EQ.default_eq()), Err(Error::NotAllowed { .. })));
        sim.words[0] = 1;
        d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 1));
        // The reads go out after the next request, such as a heartbeat.
        let heartbeat = d.keepalive().unwrap().requests;
        let ex = run(d.as_mut(), heartbeat, |data| sim.answer(data));
        assert_eq!(ex.commands(), [0x7134, 0x710C, 0x710F]);
        assert!(d.set(SettingId::Gain, 0).is_ok());
    }

    #[test]
    fn applies_an_eq_to_the_selected_config_as_the_official_app_saves_it() {
        let mut sim = Sim::new();
        sim.configs[1].bands_l[0] = peq::RawBand { enabled: true, filter: 4, gain: -10, freq_hz: 105, q: 7070 };
        sim.configs[1].bands_r[0] = sim.configs[1].bands_l[0];
        let (mut d, _) = connect(&mut sim);
        let mut eq = d.eq().unwrap();
        assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
        eq.preamp_db = -3.5;
        eq.bands[0].gain_db = -2.5;
        eq.bands[1] = EqBand::peaking(1000.0, 1.41, 3.0);
        let requests = d.set_eq(&eq).unwrap();
        // No config switch: the selected config is written.
        assert_eq!(requests.len(), 4 + 10 * peq::BANDS);
        assert_eq!(sent(&requests[0]), Frame::write(peq::CMD_PREAMP_L, 0x0156310D));
        assert_eq!(requests[0].packet.data(), hex("22 33 20 01 01 9C 01 01 56 31 0D 00 00 66 77 00"));
        assert_eq!(sent(&requests[4]), Frame::write(0x9101, 4));
        // 10 ms after every 20 band values, 50 ms after the last frame (official writer).
        let pauses: Vec<(usize, u32)> =
            requests.iter().enumerate().filter(|(_, r)| r.settle_ms > 0).map(|(i, r)| (i, r.settle_ms)).collect();
        assert_eq!(pauses, [(23, 10), (43, 10), (63, 10), (83, 10), (103, 10), (113, 50)]);
        assert!(requests.iter().all(|r| r.reply.is_none()));
        run(d.as_mut(), requests, |data| sim.answer(data));
        let stored = &sim.configs[1];
        assert_eq!(stored.preamp_l, 0x0156310D);
        assert_eq!(stored.bands_l[0], peq::RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
        assert_eq!(stored.bands_r[1], peq::RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 });
        assert_eq!(stored.bands_r[2], peq::RawBand::OFF);
        assert_eq!(stored.name, "Bass");
        let shown = d.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db, shown.bands[0].gain_db), (Some(1), -3.5, -2.5));
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let eq = d.eq().unwrap();
        let mut loud = eq.clone();
        loud.preamp_db = 1.0;
        assert!(matches!(d.set_eq(&loud), Err(Error::InvalidEq(_))));
        // The DX9 Discrete's official writer stops at Q 15.
        let mut wide = eq.clone();
        wide.bands[3].q = 16.0;
        assert!(matches!(d.set_eq(&wide), Err(Error::InvalidEq(_))));
        let mut shelf = eq.clone();
        shelf.bands[3].filter = FilterType::LowShelf;
        assert!(matches!(d.set_eq(&shelf), Err(Error::InvalidEq(m)) if m.contains("peaking")));
    }

    #[test]
    fn shows_a_config_with_separate_channels_read_only() {
        let mut sim = Sim::new();
        sim.configs[1].bands_r[0].gain = 10;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("EQ2"))));
        assert!(matches!(d.set_eq(&DX9_DISCRETE_EQ.default_eq()), Err(Error::InvalidEq(_))));
        d.set(SettingId::EqPreset, 0).unwrap();
        assert!(d.eq().is_some());
    }

    /// The config in use is the settings block's, not the upload header's second word.
    #[test]
    fn takes_the_config_in_use_from_the_settings_block() {
        let mut sim = Sim::new();
        sim.words[55] = 0;
        let (d, _) = connect(&mut sim);
        assert_eq!(d.eq().unwrap().preset, Some(0));
    }

    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let mut d = DX9_DISCRETE.open();
        assert_eq!(d.set(SettingId::Gain, 1), Err(Error::NotReady(SettingId::Gain)));
        assert_eq!(d.set_eq(&DX9_DISCRETE_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.eq(), None);
        assert!(d.take_requests().is_empty());
    }

    #[test]
    fn versions_are_hex_digits_read_as_decimal() {
        assert_eq!(decimal_version(0x46).as_deref(), Some("0.46"));
        assert_eq!(decimal_version(0x102).as_deref(), Some("1.02"));
        assert_eq!(decimal_version(0x1234).as_deref(), Some("12.34"));
        assert_eq!(decimal_version(0x4A), None);
        assert_eq!(decimal_version(0), None);
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut sim = Sim::new();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in DX9_DISCRETE.settings {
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
        d.set(SettingId::EqPreset, 0).unwrap();
        ex.sent.extend(d.set_eq(&DX9_DISCRETE_EQ.default_eq()).unwrap());
        ex.sent.extend(d.keepalive().unwrap().requests);
        // Firmware update, factory reset, Bluetooth, UAC mode, power, scenes, PEQ preview, shutdown state,
        // volume, output, conversion mode, DSD bypass.
        let forbidden = [
            0x712E, 0x710B, 0x7139, 0x7138, 0x7109, 0x7101, 0x7111, 0x7112, 0x7135, 0x7136, 0x7137, 0x1111, 0x7102,
            0x7105, 0x710E, 0x713F, 0x1112,
        ];
        for (cmd, _) in ex.frames() {
            assert!(!forbidden.contains(&cmd), "sent {cmd:04X}");
        }
    }
}
