//! TOPPING DX5 II.
//!
//! Spec: `docs/protocols/topping/dx5-ii.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app: announce the PC session, read the firmware version (the official
//! app controls nothing below V2.37), then read the settings block, the sample rate and the PEQ preview
//! state, and, with the device on, ask for its PEQ configs if it has not sent them by itself within 1.2 s.
//! A heartbeat goes out every 5 s from then on ([`Driver::keepalive`]).
//!
//! Supported: mute, PCM filter, headphone gain, channel balance, polarity, home screen, screen brightness,
//! auto screen-off time (V2.40), theme, language, the PEQ switch, choosing a PEQ config, and writing the
//! selected config's bands and preamp (both channels alike) the way the official app saves a config.
//! Volume, inputs and outputs, line mode (preamp/DAC), UAC mode, Bluetooth, triggers, scenes, crossfeed,
//! power and factory reset are left out (docs/protocols/topping/dx5-ii.md).

use std::collections::{BTreeMap, VecDeque};

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, cmd, query, send};
use super::peq::{self, ConfigUpload, PeqConfig};

const LAYOUT: Layout = Layout::Shifted;

// DX5 II commands (official constant table, module 20323). The 0x71xx numbers are this model's own.
/// Power (standby) state, reported by the device. dacctl never writes it.
const CMD_POWER: u16 = 0x7101;
const CMD_MUTE: u16 = 0x7103;
const CMD_SCREEN_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as at least 45 frames.
const CMD_GET_SETTINGS: u16 = 0x710C;
const CMD_PCM_FILTER: u16 = 0x710D;
/// The sample rate; the official app sends this read as a write frame.
const CMD_GET_SAMPLING: u16 = 0x710F;
const CMD_HOME_PAGE: u16 = 0x7113;
const CMD_THEME: u16 = 0x7114;
const CMD_BALANCE: u16 = 0x7116;
const CMD_HEADPHONE_GAIN: u16 = 0x7117;
const CMD_LANGUAGE: u16 = 0x7119;
const CMD_POLARITY: u16 = 0x711D;
const CMD_PEQ_STATE: u16 = 0x7132;
const CMD_HEARTBEAT: u16 = 0x7134;
/// The official app's PEQ preview from its cloud library, three frames.
const CMD_PEQ_PREVIEW_STATE: u16 = 0x7137;
const CMD_DIM_SCREEN_TIMEOUT: u16 = 0x713A;

/// The official app blocks control below this firmware (its download page asks for V2.39).
const MIN_FIRMWARE: (u8, u8) = (2, 37);
/// The settings block has at least this many words; from V2.40 on, 52.
const SETTINGS_WORDS: usize = 45;
const SETTINGS_WORDS_V240: usize = 52;
/// Settings block words (official parser).
const W_POWERED: usize = 0;
/// The official heartbeat period.
const HEARTBEAT_MS: u32 = 5000;
/// How long the official app waits for the PEQ configs to arrive by themselves before asking.
const PASSIVE_UPLOAD_MS: u32 = 1200;

/// A setting written with its own command and read from one word of the settings block.
struct Field {
    id: SettingId,
    cmd: u16,
    word: usize,
}

/// The settings block words and commands of the settings dacctl exposes (official parser and writers).
const FIELDS: &[Field] = &[
    Field { id: SettingId::Mute, cmd: CMD_MUTE, word: 10 },
    Field { id: SettingId::Gain, cmd: CMD_HEADPHONE_GAIN, word: 13 },
    Field { id: SettingId::HomeScreen, cmd: CMD_HOME_PAGE, word: 14 },
    Field { id: SettingId::ThemeColor, cmd: CMD_THEME, word: 15 },
    Field { id: SettingId::Balance, cmd: CMD_BALANCE, word: 17 },
    Field { id: SettingId::DigitalFilter, cmd: CMD_PCM_FILTER, word: 18 },
    Field { id: SettingId::ScreenBrightness, cmd: CMD_SCREEN_BRIGHTNESS, word: 25 },
    Field { id: SettingId::DeviceLanguage, cmd: CMD_LANGUAGE, word: 26 },
    Field { id: SettingId::Polarity, cmd: CMD_POLARITY, word: 33 },
    // V2.40 settings: only in a 52-word block.
    Field { id: SettingId::ScreenTimeout, cmd: CMD_DIM_SCREEN_TIMEOUT, word: 48 },
];

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// The official app's names (English).
const PCM_FILTERS: &[Choice] = &[
    choice(0, "f1", "F-1 · Minimum Phase"),
    choice(1, "f2", "F-2 · Linear Phase Fast Roll-off Apodizing"),
    choice(2, "f3", "F-3 · Linear Phase Fast Roll-off"),
    choice(3, "f4", "F-4 · Linear Phase Fast Roll-off Low Ripple"),
    choice(4, "f5", "F-5 · Linear Phase Slow Roll-off"),
    choice(5, "f6", "F-6 · Minimum Phase Fast Roll-off"),
    choice(6, "f7", "F-7 · Minimum Phase Slow Roll-off"),
    choice(7, "f8", "F-8 · Minimum Phase Slow Roll-off Low Dispersion"),
];

const GAINS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

const POLARITIES: &[Choice] = &[choice(0, "normal", "Normal"), choice(1, "inverted", "Inverted")];

const HOME_SCREENS: &[Choice] =
    &[choice(0, "normal", "Normal"), choice(1, "vu", "VU Meter"), choice(2, "fft", "Spectrum")];

const BRIGHTNESS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];

/// Seconds, as the device stores them; in the official app's order.
const SCREEN_TIMEOUTS: &[Choice] =
    &[choice(10, "10s", "10 s"), choice(30, "30s", "30 s"), choice(60, "60s", "60 s"), choice(0, "off", "Off")];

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

const LANGUAGES: &[Choice] = &[
    choice(0, "english", "English"),
    choice(1, "simplified_chinese", "Simplified Chinese"),
    choice(2, "japanese", "Japanese"),
    choice(3, "traditional_chinese", "Traditional Chinese"),
];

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

const DX5_II_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    spec(SettingId::DigitalFilter, "PCM Filter", SettingKind::Choice(PCM_FILTERS)),
    spec(SettingId::Gain, "Headphone Gain", SettingKind::Choice(GAINS)),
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
    spec(SettingId::ScreenTimeout, "Auto Screen-off Time", SettingKind::Choice(SCREEN_TIMEOUTS)),
    spec(SettingId::ThemeColor, "Theme", SettingKind::Choice(THEMES)),
    spec(SettingId::DeviceLanguage, "Language", SettingKind::Choice(LANGUAGES)),
];

/// The official app's empty band, in every slot of a new config.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official app clamps them. dacctl writes no positive preamp (the official app allows up
/// to +12 dB, where its value table is off by a step), and lets users choose peaking bands only (filter
/// types 2–5 are kept as read, see [`peq::FILTER_CODES`]). The device computes its own coefficients; the
/// sample rate is the official curve's default, for drawing only.
static DX5_II_EQ: EqSpec = EqSpec {
    bands: peq::BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 20.0, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; peq::BANDS],
    presets: &[],
    filter_types: &peq::EDITABLE_FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] }),
};

fn open_dx5_ii() -> Box<dyn Driver> {
    Box::new(Dx5IiDriver::new())
}

/// TOPPING DX5 II (`docs/protocols/topping/dx5-ii.md`).
pub static DX5_II: DeviceModel = DeviceModel {
    id: "topping.dx5-ii",
    vendor: "TOPPING",
    name: "DX5 II",
    verified: false,
    hid_ids: &[],
    product_names: &["DX52", "DX5II", "DX5"],
    name_filters: &[APP_FILTER],
    settings: DX5_II_SETTINGS,
    eq: Some(&DX5_II_EQ),
    open: open_dx5_ii,
};

/// A queued step: a request, or the official app's "ask for the PEQ configs unless they came by
/// themselves" check, made when its turn comes.
#[derive(Debug)]
enum Step {
    Send(Request),
    AskForConfigs,
}

/// The settings reads of the official app's `requestDx5iiSettings`, then the PEQ config check. With
/// `announce`, the PC session is announced again first (after the device wakes from standby).
fn settings_reads(announce: bool) -> Vec<Step> {
    let mut steps = Vec::new();
    if announce {
        steps.push(Step::Send(send(Frame::write(cmd::CONNECT_STATE, 2), LAYOUT, 80)));
    }
    steps.extend([
        Step::Send(query(Frame::read(CMD_GET_SETTINGS), LAYOUT, CMD_GET_SETTINGS, 1000, 1, 30)),
        Step::Send(send(Frame::write(CMD_GET_SAMPLING, 0), LAYOUT, 20)),
        Step::Send(send(Frame::read(CMD_PEQ_PREVIEW_STATE), LAYOUT, PASSIVE_UPLOAD_MS)),
        Step::AskForConfigs,
    ]);
    steps
}

/// Driver for the DX5 II.
#[derive(Debug, Default)]
pub struct Dx5IiDriver {
    firmware: Option<String>,
    /// Whether the firmware is one the official app controls. Nothing but the version is read before.
    supported: Option<bool>,
    /// `false` in standby (settings block word 0, power reports).
    powered: Option<bool>,
    settings_read: bool,
    values: BTreeMap<SettingId, i32>,
    settings: hid::Words,
    upload: ConfigUpload,
    /// Whether upload frames arrived since the settings reads were queued.
    upload_seen: bool,
    configs: Option<Vec<Option<PeqConfig>>>,
    current: Option<u8>,
    /// The config last reported as one dacctl cannot show, so that the warning comes once.
    warned_config: Option<u8>,
    steps: VecDeque<Step>,
}

impl Dx5IiDriver {
    pub fn new() -> Dx5IiDriver {
        Dx5IiDriver::default()
    }

    fn ready(&self) -> bool {
        self.supported == Some(true) && self.settings_read
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        if !self.ready() {
            return Err(Error::NotReady(id));
        }
        if self.powered == Some(false) {
            return Err(Error::NotAllowed { id, reason: "the DX5 II is in standby; turn it on first" });
        }
        Ok(())
    }

    fn queue_settings_reads(&mut self, announce: bool) {
        self.upload_seen = false;
        self.steps.extend(settings_reads(announce));
    }

    fn version(&mut self, data: u32) -> Vec<Update> {
        let Some((major, minor)) = hid::nibble_version(data) else { return Vec::new() };
        let mut updates = Vec::new();
        let text = format!("{major}.{minor:02}");
        if self.firmware.as_deref() != Some(&text) {
            updates.push(Update::Firmware(text.clone()));
            self.firmware = Some(text.clone());
        }
        let supported = (major, minor) >= MIN_FIRMWARE;
        self.supported = Some(supported);
        if supported {
            self.queue_settings_reads(false);
        } else {
            updates.push(Update::Warning(format!(
                "This DX5 II runs firmware V{text}; its official app controls it from V2.37 on, so dacctl leaves it alone. Update the firmware first."
            )));
        }
        updates
    }

    fn set_value(&mut self, id: SettingId, value: i32, updates: &mut Vec<Update>) {
        if self.values.insert(id, value) != Some(value) {
            updates.push(Update::Setting { id, value });
        }
    }

    /// A field's value from a word or a report: balance is signed, in steps of 5 within ±95, as the
    /// official app reads it.
    fn field_value(id: SettingId, data: u32) -> i32 {
        match id {
            SettingId::Balance => ((data as i32).clamp(-95, 95) as f64 / 5.0).round() as i32 * 5,
            _ => data.min(i32::MAX as u32) as i32,
        }
    }

    fn apply_settings(&mut self, words: &[u32]) -> Vec<Update> {
        let mut updates = Vec::new();
        if words.len() < SETTINGS_WORDS {
            return updates;
        }
        self.settings_read = true;
        let powered = words[W_POWERED] == 1;
        self.powered = Some(powered);
        for field in FIELDS {
            if field.word >= SETTINGS_WORDS && words.len() < SETTINGS_WORDS_V240 {
                continue;
            }
            if let Some(&word) = words.get(field.word) {
                self.set_value(field.id, Self::field_value(field.id, word), &mut updates);
            }
        }
        updates
    }

    fn power(&mut self, on: bool) -> Vec<Update> {
        let was = self.powered.replace(on);
        if on && was == Some(false) && self.supported == Some(true) {
            // The official app reads everything again, announcing the session first.
            self.queue_settings_reads(true);
        }
        Vec::new()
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
                None => format!("The DX5 II's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                Some(_) => format!(
                    "The DX5 II's PEQ config EQ{n} has separate left and right channels or fewer than 11 bands, so dacctl only shows its name. Edit it in the official app."
                ),
            };
            updates.push(Update::Warning(text));
        }
    }

    fn uploaded(&mut self, upload: peq::Upload) -> Vec<Update> {
        let count = upload.configs.len();
        self.configs = Some(upload.configs);
        if let Some(current) = upload.current.filter(|&c| (c as usize) < count) {
            self.current = Some(current as u8);
        } else if self.current.is_some_and(|c| usize::from(c) >= count) {
            self.current = None;
        }
        let mut updates = Vec::new();
        self.eq_changed(&mut updates);
        updates
    }

    fn reported_config(&mut self, data: u32) -> Vec<Update> {
        let count = self.config_count();
        let index = match count {
            Some(n) if n > 0 => data.min(n as u32 - 1),
            _ => data,
        };
        let Ok(index) = u8::try_from(index) else { return Vec::new() };
        self.current = Some(index);
        let mut updates = Vec::new();
        self.eq_changed(&mut updates);
        updates
    }
}

impl Driver for Dx5IiDriver {
    fn model(&self) -> &'static DeviceModel {
        &DX5_II
    }

    /// The official app's connect: announce the PC session (value 2), then read the version from 700 ms on.
    fn init_requests(&self) -> Vec<Request> {
        vec![
            send(Frame::write(cmd::CONNECT_STATE, 2), LAYOUT, 700),
            query(Frame::read(cmd::SOFTWARE_VERSION), LAYOUT, cmd::SOFTWARE_VERSION, 1000, 3, 0),
        ]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        let Some(frame) = hid::parse(report) else { return Vec::new() };
        if frame.cmd == cmd::SOFTWARE_VERSION {
            return self.version(frame.data);
        }
        // As in the official app, nothing else counts until the firmware is known to be supported.
        if self.supported != Some(true) {
            return Vec::new();
        }
        let mut updates = Vec::new();
        match frame.cmd {
            CMD_GET_SETTINGS => {
                if let Some(words) = self.settings.push(&frame) {
                    updates = self.apply_settings(&words);
                }
            }
            CMD_POWER => updates = self.power(frame.data == 1),
            CMD_PEQ_STATE => self.set_value(SettingId::EqEnabled, i32::from(frame.data == 1), &mut updates),
            cmd::MCU_EQ_CURRENT_CONFIG => updates = self.reported_config(frame.data),
            cmd::UPLOAD => {
                self.upload_seen = true;
                if let Some(upload) = self.upload.push(&frame) {
                    updates = self.uploaded(upload);
                }
            }
            other => {
                if let Some(field) = FIELDS.iter().find(|f| f.cmd == other) {
                    let value = Self::field_value(field.id, frame.data);
                    self.set_value(field.id, value, &mut updates);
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
                    if self.powered == Some(true) && !self.upload_seen && !self.upload.in_progress() {
                        let ask = Frame::write(cmd::AGREEMENT_CONFIG, 1);
                        return vec![query(ask, LAYOUT, cmd::UPLOAD, 2000, 1, 0)];
                    }
                }
            }
        }
        Vec::new()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = DX5_II.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        let request = match id {
            SettingId::EqEnabled => send(Frame::write(CMD_PEQ_STATE, value as u32), LAYOUT, 0),
            SettingId::EqPreset => {
                let count = self.config_count().ok_or(Error::NotReady(id))?;
                if value as usize >= count {
                    return Err(Error::NotAllowed { id, reason: "the DX5 II has no PEQ config in that slot" });
                }
                self.current = Some(value as u8);
                send(Frame::write(cmd::SWITCH_MCU_CONFIG, value as u32), LAYOUT, 120)
            }
            _ => {
                let field = FIELDS.iter().find(|f| f.id == id).ok_or(Error::Unsupported(id))?;
                // A setting the firmware's settings block does not have (auto screen-off before V2.40).
                if !self.values.contains_key(&id) {
                    return Err(Error::NotReady(id));
                }
                send(Frame::write(field.cmd, value as u32), LAYOUT, 0)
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
        self.configs.as_ref()?.get(usize::from(current))?.as_ref()?.linked_eq(peq::BANDS, current)
    }

    /// Writes the selected config the way the official app saves one: select it, then every value with
    /// its own frame, both channels alike. No frame is acknowledged and nothing is read back.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        DX5_II_EQ.validate(&peq::as_peaking(eq)).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        if self.values.get(&SettingId::EqEnabled) == Some(&0) {
            return Err(Error::NotAllowed { id: SettingId::EqEnabled, reason: "turn the PEQ on first" });
        }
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
        let config = old.with_eq(&DX5_II_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        let requests = peq::runtime_writes(LAYOUT, Some(current), &config);
        *slot = Some(config);
        Ok(requests)
    }

    fn keepalive(&self) -> Option<Keepalive> {
        (self.supported == Some(true)).then(|| Keepalive {
            interval_ms: HEARTBEAT_MS,
            requests: vec![send(Frame::write(CMD_HEARTBEAT, 1), LAYOUT, 0)],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::topping::testing::{Exchange, device_frame, device_words, hex, run, run_init, sent};
    use crate::eq::FilterType;

    /// A simulated DX5 II for flow tests. Its state is invented; replies follow the official parser's
    /// layouts (docs/protocols/topping/dx5-ii.md).
    struct Sim {
        version: u32,
        words: Vec<u32>,
        configs: Vec<PeqConfig>,
        current: u32,
        peq_on: bool,
        /// Sends the PEQ configs by itself after the settings block, which the official app waits for.
        passive_upload: bool,
        /// Reports the PEQ switch after the settings block (assumed: the official app never asks for it,
        /// and drops reports that come before the firmware check; see the model doc).
        report_peq_state: bool,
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
            let mut words = vec![0u32; 52];
            words[0] = 1; // on
            words[13] = 1; // high gain
            words[14] = 2; // home screen: FFT
            words[15] = 2; // theme: Peru
            words[17] = (-15i32) as u32; // balance L 1.5 dB
            words[18] = 3; // F-4
            words[25] = 1; // medium brightness
            words[26] = 0; // English
            words[33] = 1; // inverted
            words[48] = 30; // 30 s
            Sim {
                version: 0x0240,
                words,
                configs: vec![config("devconfig1", 30), config("Bass", -20)],
                current: 1,
                peq_on: true,
                passive_upload: false,
                report_peq_state: true,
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

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            if f.protocol_type == hid::WRITE_NACK {
                self.writes.push((f.cmd, f.data));
            }
            match (f.cmd, f.protocol_type) {
                (cmd::SOFTWARE_VERSION, hid::READ_NACK) => {
                    vec![device_frame(cmd::SOFTWARE_VERSION, 1, 0, self.version)]
                }
                (CMD_GET_SETTINGS, hid::READ_NACK) => {
                    let mut out = device_words(CMD_GET_SETTINGS, &self.words, 0);
                    if self.report_peq_state {
                        out.push(device_frame(CMD_PEQ_STATE, 1, 0, u32::from(self.peq_on)));
                    }
                    if self.passive_upload && self.words[0] == 1 {
                        out.extend(self.upload());
                    }
                    out
                }
                (cmd::AGREEMENT_CONFIG, _) if f.data == 1 => self.upload(),
                (cmd::SWITCH_MCU_CONFIG, _) => {
                    self.current = f.data;
                    Vec::new()
                }
                (CMD_PEQ_STATE, _) => {
                    self.peq_on = f.data == 1;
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
                (0x9C01, _) => {
                    self.configs[self.current as usize].preamp_l = f.data;
                    Vec::new()
                }
                (0x9C03, _) => {
                    self.configs[self.current as usize].preamp_r = f.data;
                    Vec::new()
                }
                (c, hid::WRITE_NACK) => {
                    if let Some(field) = FIELDS.iter().find(|x| x.cmd == c) {
                        self.words[field.word] = f.data;
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            }
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = DX5_II.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    #[test]
    fn connects_in_the_official_order() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), [(0x1101, 2), (0x1202, 0), (0x710C, 0), (0x710F, 0), (0x7137, 0), (0x1120, 1),]);
        // Frames as the official app sends them, shifted.
        assert_eq!(ex.sent[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 02 00 00 66 77 00"));
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 10 01 01 12 02 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[3].packet.data(), hex("22 33 20 01 01 71 0F 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [700, 0, 30, 20, 1200, 0]);
        assert!(ex.updates.contains(&Update::Firmware("2.40".into())));
        assert_eq!(d.firmware(), Some("2.40"));
        let values: Vec<_> = DX5_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::DigitalFilter, Some(3)),
                (SettingId::Gain, Some(1)),
                (SettingId::Balance, Some(-15)),
                (SettingId::Polarity, Some(1)),
                (SettingId::HomeScreen, Some(2)),
                (SettingId::ScreenBrightness, Some(1)),
                (SettingId::ScreenTimeout, Some(30)),
                (SettingId::ThemeColor, Some(2)),
                (SettingId::DeviceLanguage, Some(0)),
            ]
        );
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db, eq.bands[0]), (Some(1), 0.0, EqBand::peaking(1000.0, 1.41, -2.0)));
        assert!(ex.updates.contains(&Update::Eq));
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
    }

    #[test]
    fn waits_for_configs_the_device_sends_by_itself() {
        let mut sim = Sim { passive_upload: true, ..Sim::new() };
        let (d, ex) = connect(&mut sim);
        assert!(!ex.commands().contains(&cmd::AGREEMENT_CONFIG));
        assert!(d.eq().is_some());
    }

    #[test]
    fn leaves_old_firmware_alone() {
        let mut sim = Sim { version: 0x0236, ..Sim::new() };
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x1101, 0x1202]);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("V2.36"))));
        assert_eq!(d.keepalive(), None);
        assert_eq!(d.set(SettingId::Gain, 0), Err(Error::NotReady(SettingId::Gain)));
        // Nothing but the version counts before the firmware is known to be supported.
        assert_eq!(d.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 0, 2)), vec![]);
    }

    #[test]
    fn keeps_a_heartbeat_once_supported() {
        let d = DX5_II.open();
        assert_eq!(d.keepalive(), None);
        let mut sim = Sim::new();
        let (d, _) = connect(&mut sim);
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 5000);
        assert_eq!(keepalive.requests.len(), 1);
        assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 01 71 34 00 00 00 01 00 00 66 77 00"));
        assert!(keepalive.requests[0].reply.is_none());
    }

    /// Writes as the official app's setters send them (one frame each, write without acknowledgement).
    #[test]
    fn writes_settings_with_their_own_commands() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let frame = |d: &mut Box<dyn Driver>, id, value| {
            let requests = d.set(id, value).unwrap();
            assert_eq!(requests.len(), 1);
            requests[0].packet.data().to_vec()
        };
        assert_eq!(frame(&mut d, SettingId::DigitalFilter, 7), hex("22 33 20 01 01 71 0D 00 00 00 07 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Gain, 0), hex("22 33 20 01 01 71 17 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, -95), hex("22 33 20 01 01 71 16 FF FF FF A1 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, 50), hex("22 33 20 01 01 71 16 00 00 00 32 00 00 66 77 00"));
        assert_eq!(
            frame(&mut d, SettingId::ScreenBrightness, 2),
            hex("22 33 20 01 01 71 0A 00 00 00 02 00 00 66 77 00")
        );
        assert_eq!(frame(&mut d, SettingId::ScreenTimeout, 60), hex("22 33 20 01 01 71 3A 00 00 00 3C 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::ThemeColor, 8), hex("22 33 20 01 01 71 14 00 00 00 08 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::DeviceLanguage, 3), hex("22 33 20 01 01 71 19 00 00 00 03 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Mute, 1), hex("22 33 20 01 01 71 03 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Polarity, 0), hex("22 33 20 01 01 71 1D 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::HomeScreen, 1), hex("22 33 20 01 01 71 13 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::EqEnabled, 0), hex("22 33 20 01 01 71 32 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::EqPreset, 0), hex("22 33 20 01 01 11 0E 00 00 00 00 00 00 66 77 00"));
        assert_eq!(d.value(SettingId::Balance), Some(50));
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(d.set(SettingId::Balance, 100), Err(Error::OutOfRange { id: SettingId::Balance, value: 100 }));
        assert_eq!(d.set(SettingId::Volume, 0), Err(Error::Unsupported(SettingId::Volume)));
        assert!(matches!(d.set(SettingId::EqPreset, 2), Err(Error::NotAllowed { .. })));
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let updates = d.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 0, 5));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::DigitalFilter, value: 5 }]);
        let updates = d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, 40));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Balance, value: 40 }]);
        // A balance word is read as the official app reads it: signed, in steps of 5 within ±95.
        d.handle_input(0, &device_frame(CMD_BALANCE, 1, 0, (-120i32) as u32));
        assert_eq!(d.value(SettingId::Balance), Some(-95));
        let updates = d.handle_input(0, &device_frame(CMD_PEQ_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 0));
        assert_eq!(updates[..2], [Update::Setting { id: SettingId::EqPreset, value: 0 }, Update::Eq]);
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 3.0);
        // Another report id, or not a frame.
        assert_eq!(d.handle_input(1, &device_frame(CMD_PCM_FILTER, 1, 0, 1)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
    }

    #[test]
    fn a_settings_block_without_v240_words_leaves_the_screen_timeout_unknown() {
        let mut sim = Sim::new();
        sim.words.truncate(45);
        let (mut d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::ScreenTimeout), None);
        assert_eq!(d.value(SettingId::DigitalFilter), Some(3));
        assert_eq!(d.set(SettingId::ScreenTimeout, 10), Err(Error::NotReady(SettingId::ScreenTimeout)));
    }

    #[test]
    fn standby_blocks_writes_and_waking_reads_again() {
        let mut sim = Sim::new();
        sim.words[0] = 0;
        let (mut d, ex) = connect(&mut sim);
        // No PEQ configs are asked for in standby.
        assert!(!ex.commands().contains(&cmd::AGREEMENT_CONFIG));
        assert!(matches!(d.set(SettingId::Gain, 0), Err(Error::NotAllowed { .. })));
        sim.words[0] = 1;
        d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 1));
        // The reads go out after the next request, such as a heartbeat.
        let heartbeat = d.keepalive().unwrap().requests;
        let ex = run(d.as_mut(), heartbeat, |data| sim.answer(data));
        assert_eq!(ex.commands(), [0x7134, 0x1101, 0x710C, 0x710F, 0x7137, 0x1120]);
        assert!(d.set(SettingId::Gain, 0).is_ok());
        assert!(d.eq().is_some());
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
        assert_eq!(sent(&requests[0]), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        assert_eq!(requests.len(), 1 + 4 + 10 * peq::BANDS);
        run(d.as_mut(), requests, |data| sim.answer(data));
        let stored = &sim.configs[1];
        assert_eq!(stored.preamp_l, 0x0156310D);
        assert_eq!(stored.bands_l[0], peq::RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
        assert_eq!(stored.bands_r[1], peq::RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 });
        assert_eq!(stored.bands_r[2], peq::RawBand::OFF);
        assert_eq!(stored.name, "Bass");
        let shown = d.eq().unwrap();
        let expected = DX5_II_EQ.quantize(&eq);
        assert_eq!((shown.preset, shown.preamp_db), (Some(1), -3.5));
        for (a, b) in shown.bands.iter().zip(&expected.bands) {
            assert_eq!((a.filter, a.freq_hz, a.gain_db), (b.filter, b.freq_hz, b.gain_db));
            assert!((a.q - b.q).abs() < 1e-9);
        }
    }

    #[test]
    fn refuses_eqs_it_cannot_store() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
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
        // Filter types 2-5 are not set by dacctl.
        let mut shelf = eq.clone();
        shelf.bands[3].filter = FilterType::LowShelf;
        assert!(matches!(d.set_eq(&shelf), Err(Error::InvalidEq(m)) if m.contains("peaking")));
        d.set(SettingId::EqEnabled, 0).unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::NotAllowed { id: SettingId::EqEnabled, .. })));
    }

    #[test]
    fn shows_a_config_with_separate_channels_read_only() {
        let mut sim = Sim::new();
        sim.configs[1].bands_r[0].gain = 10;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(d.eq(), None);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("EQ2"))));
        let flat = DX5_II_EQ.default_eq();
        assert!(matches!(d.set_eq(&flat), Err(Error::InvalidEq(_))));
        // The other config is fine.
        d.set(SettingId::EqPreset, 0).unwrap();
        assert!(d.eq().is_some());
    }

    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let mut d = DX5_II.open();
        assert_eq!(d.set(SettingId::Gain, 1), Err(Error::NotReady(SettingId::Gain)));
        assert_eq!(d.set_eq(&DX5_II_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.eq(), None);
        assert!(d.take_requests().is_empty());
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut sim = Sim::new();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in DX5_II.settings {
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
        d.set(SettingId::EqEnabled, 1).unwrap();
        d.set(SettingId::EqPreset, 0).unwrap();
        ex.sent.extend(d.set_eq(&DX5_II_EQ.default_eq()).unwrap());
        ex.sent.extend(d.keepalive().unwrap().requests);
        // Factory reset, firmware update, Bluetooth pairing clear, power, UAC mode, shutdown state, scenes.
        let forbidden = [0x710B, 0x712E, 0x7139, 0x7101, 0x7109, 0x1111, 0x7111, 0x7112, 0x7135, 0x7136, 0x7102];
        for (cmd, _) in ex.frames() {
            assert!(!forbidden.contains(&cmd), "sent {cmd:04X}");
        }
    }
}
