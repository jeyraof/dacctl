//! TOPPING E50 II.
//!
//! Spec: `docs/protocols/topping/e50-ii.md`. Frames are in [`super::hid`], PEQ configs in [`super::peq`].
//!
//! Connecting follows the official app's `e50ii` profile and controller: announce the PC session, send the
//! agreement, read the PEQ switch, read the 49-word settings block (the official app controls nothing
//! below MCU firmware V1.52), then ask for the PEQ configs. A heartbeat goes out every second from then on
//! ([`Driver::keepalive`]).
//!
//! Supported: mute, input, output level, channel balance, polarity, PCM and DSD filters, screen
//! brightness, auto screen-off time, resident display, auto standby, the PEQ switch, choosing one of the
//! three PEQ configs, and writing the selected config's 10 bands and preamp (both channels alike) the way
//! the official app saves a config. Volume, output selection, decode mode (preamp/DAC), UAC mode,
//! Bluetooth, ADAT, scenes, key and remote mapping, power and factory reset are left out
//! (docs/protocols/topping/e50-ii.md).

use std::collections::{BTreeMap, VecDeque};

use crate::driver::{Driver, Error, Keepalive, Update};
use crate::eq::{DevicePresets, Eq, EqBand, EqSpec, Limits};
use crate::model::{Choice, DeviceModel, SettingId, SettingKind, SettingSpec, Unit};
use crate::transport::Request;

use super::APP_FILTER;
use super::hid::{self, Frame, Layout, Start, cmd, query, send};
use super::peq::{self, ConfigUpload, PeqConfig};

const LAYOUT: Layout = Layout::Shifted;

// E50 II commands (official constant table, module 41306). The 0x71xx numbers are this model's own.
/// Power (standby) state, reported by the device. dacctl never writes it.
const CMD_POWER: u16 = 0x7101;
const CMD_MUTE: u16 = 0x7103;
const CMD_INPUT: u16 = 0x7104;
const CMD_SCREEN_BRIGHTNESS: u16 = 0x710A;
/// The settings block, sent back as 49 frames.
const CMD_GET_SETTINGS: u16 = 0x710C;
const CMD_PCM_FILTER: u16 = 0x710D;
/// Output level (official name `e50iiDacVoltage`).
const CMD_OUTPUT_LEVEL: u16 = 0x7117;
const CMD_BALANCE: u16 = 0x7118;
const CMD_POLARITY: u16 = 0x7119;
const CMD_DSD_FILTER: u16 = 0x711A;
const CMD_DIM_SCREEN_TIMEOUT: u16 = 0x711B;
const CMD_RESIDENT_DISPLAY: u16 = 0x711C;
const CMD_AUTO_POWER_TIMEOUT: u16 = 0x711D;
/// Reported by the device: 1 while its own settings menu is open, when the official app writes nothing.
const CMD_SYSTEM_STATUS: u16 = 0x7134;
const CMD_HEARTBEAT: u16 = 0x7136;

/// Frames of the settings block.
const SETTINGS_WORDS: u8 = 49;
/// The official app controls nothing below this MCU firmware (V1.52; its download page asks for V1.56).
const MIN_MCU_VERSION: u32 = 0x0152;
/// Settings block words (official parser).
const W_POWERED: usize = 0;
const W_EQ_CONFIG: usize = 14;
const W_PEQ: usize = 28;
const W_OUTPUT_LEVEL: usize = 29;
const W_MCU_VERSION: usize = 31;
/// The official heartbeat period.
const HEARTBEAT_MS: u32 = 1000;
/// Bands the official app shows for the E50 II. Configs keep 11; the 11th is written back as read.
const BANDS: usize = 10;
/// PEQ config slots (EQ1–EQ3).
const SLOTS: u8 = 3;

/// A value check of the official settings parser, also applied to the device's reports.
#[derive(Debug, Clone, Copy)]
enum Check {
    /// Anything (name and version words).
    Any,
    Range(i32, i32),
    OneOf(&'static [i32]),
    /// −95 to 95 in steps of 5 (balance, tenths of a dB).
    Balance,
    /// Only these bits may be set.
    Bits(u32),
    /// A non-empty subset of these bits.
    Mask(u32),
}

impl Check {
    fn accepts(self, data: u32) -> bool {
        let v = data as i32;
        match self {
            Check::Any => true,
            Check::Range(min, max) => (min..=max).contains(&v),
            Check::OneOf(values) => values.contains(&v),
            Check::Balance => (-95..=95).contains(&v) && v % 5 == 0,
            Check::Bits(bits) => data & !bits == 0,
            Check::Mask(bits) => data != 0 && data & !bits == 0,
        }
    }
}

const BOOL: Check = Check::Range(0, 1);
const KEY_ACTION: Check = Check::Range(0, 16);
const SCREEN_OFF_SECONDS: &[i32] = &[0, 5, 10, 30, 60];
const STANDBY_MINUTES: &[i32] = &[0, 1, 5, 10];

/// The official parser's check of each of the 49 words; it drops the whole block when one fails.
const BLOCK: [Check; SETTINGS_WORDS as usize] = [
    BOOL, // 0 powered
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,
    Check::Any,                       // 1–8 device name
    Check::Range(0, 149),             // 9 volume
    BOOL,                             // 10 muted
    Check::Range(0, 3),               // 11 input
    Check::Range(0, 2),               // 12 output
    Check::Bits(0xC1),                // 13 PEQ switch (bit 0)
    Check::Range(0, 2),               // 14 PEQ config
    Check::Range(0, 2),               // 15 Bluetooth mode
    BOOL,                             // 16 aptX Adaptive
    BOOL,                             // 17 Bluetooth connected
    BOOL,                             // 18 remote
    BOOL,                             // 19 UAC mode
    Check::Range(0, 2),               // 20 screen brightness
    Check::Range(0, 2),               // 21 ADAT rate
    Check::Range(0, 3),               // 22 ADAT channel
    Check::Range(0, 5),               // 23 PCM filter
    BOOL,                             // 24 DSD filter
    BOOL,                             // 25 decode mode
    Check::OneOf(STANDBY_MINUTES),    // 26 auto standby
    Check::Range(0, 16),              // 27 sample rate code
    Check::Range(0, 3),               // 28 PEQ: 0 off, n config n − 1
    BOOL,                             // 29 output level
    Check::Any,                       // 30 XMOS version
    Check::Any,                       // 31 MCU version
    Check::Any,                       // 32 Bluetooth version
    Check::Balance,                   // 33 balance
    BOOL,                             // 34 polarity
    Check::OneOf(SCREEN_OFF_SECONDS), // 35 auto screen-off
    BOOL,                             // 36 resident display
    BOOL,                             // 37 remote left/right
    BOOL,                             // 38 remote mute
    KEY_ACTION,                       // 39 SEL single
    KEY_ACTION,                       // 40 SEL double
    KEY_ACTION,                       // 41 remote C1
    KEY_ACTION,                       // 42 remote C2
    Check::Mask(15),                  // 43 input cycle
    Check::Mask(7),                   // 44 brightness cycle
    Check::Mask(63),                  // 45 PCM filter cycle
    Check::Mask(3),                   // 46 DSD filter cycle
    Check::Mask(15),                  // 47 PEQ cycle
    Check::Mask(7),                   // 48 output cycle
];

/// A setting written with its own command and read from one word of the settings block.
struct Field {
    id: SettingId,
    cmd: u16,
    word: usize,
}

/// The settings block words and commands of the settings dacctl exposes (official parser and writers).
const FIELDS: &[Field] = &[
    Field { id: SettingId::Mute, cmd: CMD_MUTE, word: 10 },
    Field { id: SettingId::Input, cmd: CMD_INPUT, word: 11 },
    Field { id: SettingId::ScreenBrightness, cmd: CMD_SCREEN_BRIGHTNESS, word: 20 },
    Field { id: SettingId::DigitalFilter, cmd: CMD_PCM_FILTER, word: 23 },
    Field { id: SettingId::DsdFilter, cmd: CMD_DSD_FILTER, word: 24 },
    Field { id: SettingId::AutoStandby, cmd: CMD_AUTO_POWER_TIMEOUT, word: 26 },
    Field { id: SettingId::Gain, cmd: CMD_OUTPUT_LEVEL, word: W_OUTPUT_LEVEL },
    Field { id: SettingId::Balance, cmd: CMD_BALANCE, word: 33 },
    Field { id: SettingId::Polarity, cmd: CMD_POLARITY, word: 34 },
    Field { id: SettingId::ScreenTimeout, cmd: CMD_DIM_SCREEN_TIMEOUT, word: 35 },
    Field { id: SettingId::ResidentDisplay, cmd: CMD_RESIDENT_DISPLAY, word: 36 },
];

const fn choice(value: i32, key: &'static str, label: &'static str) -> Choice {
    Choice { value, key, label }
}

/// In the device's order; the official input buttons show USB, BT, OPT, COAX.
const INPUTS: &[Choice] = &[
    choice(0, "usb", "USB"),
    choice(1, "optical", "Optical"),
    choice(2, "coaxial", "Coaxial"),
    choice(3, "bluetooth", "Bluetooth"),
];

/// The official app's names (English).
const PCM_FILTERS: &[Choice] = &[
    choice(0, "f1", "F-1 · Sharp Roll-Off"),
    choice(1, "f2", "F-2 · Slow Roll-Off"),
    choice(2, "f3", "F-3 · SD Sharp Roll-Off"),
    choice(3, "f4", "F-4 · SD Slow Roll-Off"),
    choice(4, "f5", "F-5 · Super Slow Roll-Off"),
    choice(5, "f6", "F-6 · LD Short Delay"),
];

const DSD_FILTERS: &[Choice] = &[choice(0, "f1", "F-1 · 37 kHz"), choice(1, "f2", "F-2 · 65 kHz")];

/// Low 2.6 / 5.3 Vrms, high 5.6 / 11.3 Vrms (single-ended / balanced, product page).
const OUTPUT_LEVELS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "high", "High")];

const POLARITIES: &[Choice] = &[choice(0, "normal", "Standard"), choice(1, "inverted", "Inverted")];

const BRIGHTNESS: &[Choice] = &[choice(0, "low", "Low"), choice(1, "mid", "Medium"), choice(2, "high", "High")];

/// Seconds, as the device stores them; in the official app's order.
const SCREEN_TIMEOUTS: &[Choice] = &[
    choice(5, "5s", "5 s"),
    choice(10, "10s", "10 s"),
    choice(30, "30s", "30 s"),
    choice(60, "60s", "60 s"),
    choice(0, "never", "Never"),
];

const RESIDENT_DISPLAYS: &[Choice] = &[choice(0, "volume", "Volume"), choice(1, "sample_rate", "Sample Rate")];

/// Minutes, as the device stores them; in the official app's order.
const STANDBY_TIMES: &[Choice] = &[
    choice(1, "1min", "1 min"),
    choice(5, "5min", "5 min"),
    choice(10, "10min", "10 min"),
    choice(0, "never", "Never"),
];

/// The three PEQ configs, as the official app's selector names them.
const CONFIGS: &[Choice] = &[choice(0, "eq1", "EQ1"), choice(1, "eq2", "EQ2"), choice(2, "eq3", "EQ3")];

const fn spec(id: SettingId, label: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { id, label, kind, unit: Unit::NONE }
}

const E50_II_SETTINGS: &[SettingSpec] = &[
    spec(SettingId::EqEnabled, "PEQ", SettingKind::Toggle),
    spec(SettingId::EqPreset, "PEQ Config", SettingKind::Choice(CONFIGS)),
    spec(SettingId::Mute, "Mute", SettingKind::Toggle),
    spec(SettingId::Input, "Input", SettingKind::Choice(INPUTS)),
    spec(SettingId::Gain, "Output Level", SettingKind::Choice(OUTPUT_LEVELS)),
    // Tenths of a dB in 0.5 dB steps; negative leans left (official app: "L 9.5 dB" … "R 9.5 dB").
    SettingSpec {
        id: SettingId::Balance,
        label: "Channel Balance",
        kind: SettingKind::Range { min: -95, max: 95, step: 5 },
        unit: Unit::DB_TENTHS,
    },
    spec(SettingId::Polarity, "Polarity", SettingKind::Choice(POLARITIES)),
    spec(SettingId::DigitalFilter, "PCM Filter", SettingKind::Choice(PCM_FILTERS)),
    spec(SettingId::DsdFilter, "DSD Filter", SettingKind::Choice(DSD_FILTERS)),
    spec(SettingId::ScreenBrightness, "Screen Brightness", SettingKind::Choice(BRIGHTNESS)),
    spec(SettingId::ScreenTimeout, "Auto Screen-off Time", SettingKind::Choice(SCREEN_TIMEOUTS)),
    spec(SettingId::ResidentDisplay, "Resident Display", SettingKind::Choice(RESIDENT_DISPLAYS)),
    spec(SettingId::AutoStandby, "Auto Standby", SettingKind::Choice(STANDBY_TIMES)),
];

/// The official app's empty band.
const EMPTY: EqBand = EqBand::peaking(632.0, 0.707, 0.0);

/// Ranges as the official app clamps them, for its 10 E50 II bands. As on the DX5 II, dacctl writes no
/// positive preamp and lets users choose peaking bands only (filter types 2–5 are kept as read, see
/// [`peq::FILTER_CODES`]). The device computes its own coefficients; the sample rate is for drawing only.
static E50_II_EQ: EqSpec = EqSpec {
    bands: BANDS,
    freq_hz: Limits { min: 20.0, max: 20_000.0, step: 1.0 },
    gain_db: Limits { min: -12.0, max: 12.0, step: 0.1 },
    q: Limits { min: 0.1, max: 20.0, step: 0.0001 },
    preamp_db: Limits { min: -12.0, max: 0.0, step: 0.1 },
    sample_rate_hz: 48_000.0,
    default_bands: &[EMPTY; BANDS],
    presets: &[],
    filter_types: &peq::EDITABLE_FILTER_TYPES,
    device_presets: Some(DevicePresets { editable: &[0, 1, 2] }),
};

fn open_e50_ii() -> Box<dyn Driver> {
    Box::new(E50IiDriver::new())
}

/// TOPPING E50 II (`docs/protocols/topping/e50-ii.md`).
pub static E50_II: DeviceModel = DeviceModel {
    id: "topping.e50-ii",
    vendor: "TOPPING",
    name: "E50 II",
    verified: false,
    hid_ids: &[],
    product_names: &["E50II$"],
    name_filters: &[APP_FILTER],
    settings: E50_II_SETTINGS,
    eq: Some(&E50_II_EQ),
    open: open_e50_ii,
};

/// A config's first [`BANDS`] bands as one EQ, when both channels are on and alike. The band count
/// stored in the config is not checked: the official app shows 10 bands on the E50 II whatever it says.
fn shown_eq(config: &PeqConfig, slot: u8) -> Option<Eq> {
    PeqConfig { filter_num: BANDS as u8, ..config.clone() }.linked_eq(BANDS, slot)
}

/// The official E50 II save timing on the frames of [`peq::runtime_writes`] (same frames, DX5 II waits):
/// 60 ms after selecting the config, the preamps back to back, 10 ms after every second band and 20 ms
/// after the last.
fn retime(mut requests: Vec<Request>) -> Vec<Request> {
    const HEAD: usize = 5;
    for (i, request) in requests.iter_mut().enumerate() {
        request.settle_ms = match i {
            0 => 60,
            1..HEAD => 0,
            _ => {
                let (band, param) = ((i - HEAD) / 10, (i - HEAD) % 10);
                match (param, band) {
                    (9, b) if b == peq::BANDS - 1 => 20,
                    (9, b) if b % 2 == 1 => 10,
                    _ => 0,
                }
            }
        };
    }
    requests
}

/// Driver for the E50 II.
#[derive(Debug)]
pub struct E50IiDriver {
    firmware: Option<String>,
    /// Whether the firmware is one the official app controls (settings block, MCU version).
    supported: Option<bool>,
    /// `false` in standby (settings block word 0, power reports).
    powered: Option<bool>,
    /// `true` while the device's own settings menu is open.
    menu_open: bool,
    settings_read: bool,
    /// The settings block did not read as the official parser expects (warned once).
    warned_block: bool,
    values: BTreeMap<SettingId, i32>,
    settings: hid::Words,
    upload: ConfigUpload,
    configs: Option<Vec<Option<PeqConfig>>>,
    /// The PEQ config in use, kept by the device while the PEQ is off too.
    slot: Option<u8>,
    warned_config: Option<u8>,
    steps: VecDeque<Request>,
}

impl Default for E50IiDriver {
    fn default() -> Self {
        E50IiDriver {
            firmware: None,
            supported: None,
            powered: None,
            menu_open: false,
            settings_read: false,
            warned_block: false,
            values: BTreeMap::new(),
            settings: hid::Words::new(Start::Either, Some(SETTINGS_WORDS)),
            upload: ConfigUpload::default(),
            configs: None,
            slot: None,
            warned_config: None,
            steps: VecDeque::new(),
        }
    }
}

impl E50IiDriver {
    pub fn new() -> E50IiDriver {
        E50IiDriver::default()
    }

    fn ready(&self) -> bool {
        self.supported == Some(true) && self.settings_read
    }

    fn check_writable(&self, id: SettingId) -> Result<(), Error> {
        if !self.ready() {
            return Err(Error::NotReady(id));
        }
        if self.powered == Some(false) {
            return Err(Error::NotAllowed { id, reason: "the E50 II is in standby; turn it on first" });
        }
        if self.menu_open {
            return Err(Error::NotAllowed { id, reason: "the E50 II's own settings menu is open; close it first" });
        }
        Ok(())
    }

    fn set_value(&mut self, id: SettingId, value: i32, updates: &mut Vec<Update>) {
        if self.values.insert(id, value) != Some(value) {
            updates.push(Update::Setting { id, value });
        }
    }

    fn apply_settings(&mut self, words: &[u32]) -> Vec<Update> {
        let mut updates = Vec::new();
        if words.len() != BLOCK.len() || !words.iter().zip(BLOCK).all(|(&w, check)| check.accepts(w)) {
            if !self.warned_block {
                self.warned_block = true;
                updates.push(Update::Warning(
                    "The E50 II's settings did not read as its official app expects, so dacctl leaves it alone. Please report this."
                        .into(),
                ));
            }
            return updates;
        }
        let mcu = words[W_MCU_VERSION];
        let text = format!("{}.{:02X}", (mcu >> 8) & 0xFF, mcu & 0xFF);
        if self.firmware.as_deref() != Some(&text) {
            updates.push(Update::Firmware(text.clone()));
            self.firmware = Some(text.clone());
        }
        let supported = mcu >= MIN_MCU_VERSION;
        self.supported = Some(supported);
        if !supported {
            updates.push(Update::Warning(format!(
                "This E50 II runs firmware V{text}; its official app controls it from V1.52 on, so dacctl leaves it alone. Update the firmware first."
            )));
            return updates;
        }
        self.settings_read = true;
        self.powered = Some(words[W_POWERED] == 1);
        for field in FIELDS {
            self.set_value(field.id, words[field.word] as i32, &mut updates);
        }
        let peq = words[W_PEQ] as u8;
        let slot = if peq > 0 { peq - 1 } else { words[W_EQ_CONFIG] as u8 };
        self.set_value(SettingId::EqEnabled, i32::from(peq > 0), &mut updates);
        self.select(slot, &mut updates);
        if !self.upload.in_progress() && self.steps.is_empty() {
            self.steps.push_back(query(Frame::read(cmd::UPLOAD), LAYOUT, cmd::UPLOAD, 2000, 1, 0));
        }
        updates
    }

    fn config_count(&self) -> usize {
        self.configs.as_ref().map_or(usize::from(SLOTS), Vec::len)
    }

    /// The config in use changed (or became known).
    fn select(&mut self, slot: u8, updates: &mut Vec<Update>) {
        if self.slot == Some(slot) {
            return;
        }
        self.slot = Some(slot);
        self.eq_changed(updates);
    }

    /// The EQ updates after the configs or the config in use changed, with a warning when that config is
    /// one dacctl cannot show.
    fn eq_changed(&mut self, updates: &mut Vec<Update>) {
        if let Some(slot) = self.slot {
            self.set_value(SettingId::EqPreset, i32::from(slot), updates);
        }
        updates.push(Update::Eq);
        let (Some(configs), Some(slot)) = (&self.configs, self.slot) else { return };
        let Some(config) = configs.get(usize::from(slot)) else { return };
        if config.as_ref().and_then(|c| shown_eq(c, slot)).is_some() {
            self.warned_config = None;
            return;
        }
        if self.warned_config != Some(slot) {
            self.warned_config = Some(slot);
            let n = slot + 1;
            let text = match config {
                None => format!("The E50 II's PEQ config EQ{n} did not arrive in full. Re-read to try again."),
                Some(_) => format!(
                    "The E50 II's PEQ config EQ{n} has separate left and right channels, so dacctl only shows its name. Edit it in the official app."
                ),
            };
            updates.push(Update::Warning(text));
        }
    }

    fn uploaded(&mut self, upload: peq::Upload) -> Vec<Update> {
        let count = upload.configs.len();
        self.configs = Some(upload.configs);
        // The settings block's config comes first; the upload header's only when none is known.
        if self.slot.is_none_or(|s| usize::from(s) >= count) {
            self.slot = upload.current.filter(|&c| (c as usize) < count).map(|c| c as u8);
        }
        let mut updates = Vec::new();
        self.eq_changed(&mut updates);
        updates
    }

    /// A report of the PEQ config in use, by `SWITCH_MCU_CONFIG` (−1 is off) or `MCU_EQ_CURRENT_CONFIG`.
    fn reported_slot(&mut self, data: u32, updates: &mut Vec<Update>) {
        if let Ok(slot) = u8::try_from(data)
            && slot < SLOTS
        {
            self.select(slot, updates);
        }
    }
}

impl Driver for E50IiDriver {
    fn model(&self) -> &'static DeviceModel {
        &E50_II
    }

    /// The official profile's connect (100, 100 and 250 ms apart), then the settings block. Its 49 frames
    /// arrive before the PEQ configs are asked for (the official app waits 350 ms).
    fn init_requests(&self) -> Vec<Request> {
        vec![
            send(Frame::write(cmd::CONNECT_STATE, 1), LAYOUT, 100),
            send(Frame::write(cmd::AGREEMENT_CONFIG, 1), LAYOUT, 100),
            send(Frame::read(cmd::MCU_EQ_ENABLE_STATE), LAYOUT, 250),
            query(Frame::read(CMD_GET_SETTINGS), LAYOUT, CMD_GET_SETTINGS, 2000, 1, 350),
        ]
    }

    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update> {
        if report_id != 0 {
            return Vec::new();
        }
        let Some(frame) = hid::parse(report) else { return Vec::new() };
        // A single-frame report, as the official parser takes them.
        let single = frame.total == 1 && frame.cur <= 1;
        match frame.cmd {
            CMD_GET_SETTINGS => {
                return match self.settings.push(&frame) {
                    Some(words) => self.apply_settings(&words),
                    None => Vec::new(),
                };
            }
            CMD_SYSTEM_STATUS if single && BOOL.accepts(frame.data) => {
                self.menu_open = frame.data == 1;
                return Vec::new();
            }
            _ => {}
        }
        // As in the official app, nothing else counts until the firmware is known to be supported.
        if self.supported != Some(true) {
            return Vec::new();
        }
        let mut updates = Vec::new();
        match frame.cmd {
            cmd::UPLOAD => {
                if let Some(upload) = self.upload.push(&frame) {
                    updates = self.uploaded(upload);
                }
            }
            _ if !single => {}
            CMD_POWER if BOOL.accepts(frame.data) => self.powered = Some(frame.data == 1),
            cmd::SWITCH_MCU_CONFIG => {
                if frame.data == u32::MAX {
                    self.set_value(SettingId::EqEnabled, 0, &mut updates);
                } else if frame.data < u32::from(SLOTS) {
                    self.set_value(SettingId::EqEnabled, 1, &mut updates);
                    self.reported_slot(frame.data, &mut updates);
                }
            }
            cmd::MCU_EQ_ENABLE_STATE => self.set_value(SettingId::EqEnabled, (frame.data & 1) as i32, &mut updates),
            cmd::MCU_EQ_CURRENT_CONFIG => self.reported_slot(frame.data, &mut updates),
            other => {
                if let Some(field) = FIELDS.iter().find(|f| f.cmd == other)
                    && BLOCK[field.word].accepts(frame.data)
                {
                    self.set_value(field.id, frame.data as i32, &mut updates);
                }
            }
        }
        updates
    }

    fn take_requests(&mut self) -> Vec<Request> {
        self.steps.pop_front().into_iter().collect()
    }

    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error> {
        let spec = E50_II.setting(id).ok_or(Error::Unsupported(id))?;
        if !spec.accepts(value) {
            return Err(Error::OutOfRange { id, value });
        }
        self.check_writable(id)?;
        let peq_on = self.values.get(&SettingId::EqEnabled) == Some(&1);
        let request = match id {
            // Off is config −1; on selects the config in use again (official app).
            SettingId::EqEnabled => {
                let data = if value == 1 { u32::from(self.slot.ok_or(Error::NotReady(id))?) } else { u32::MAX };
                send(Frame::write(cmd::SWITCH_MCU_CONFIG, data), LAYOUT, if value == 1 { 170 } else { 90 })
            }
            // Selecting a config also turns the PEQ on, so it is only offered while the PEQ is on.
            SettingId::EqPreset => {
                if !peq_on {
                    return Err(Error::NotAllowed {
                        id,
                        reason: "the PEQ is off; turn it on first (choosing a config turns it on)",
                    });
                }
                if value as usize >= self.config_count() {
                    return Err(Error::NotAllowed { id, reason: "the E50 II has no PEQ config in that slot" });
                }
                self.slot = Some(value as u8);
                send(Frame::write(cmd::SWITCH_MCU_CONFIG, value as u32), LAYOUT, 170)
            }
            _ => {
                if id == SettingId::DsdFilter && self.values.get(&SettingId::Gain) == Some(&1) {
                    return Err(Error::NotAllowed {
                        id,
                        reason: "the E50 II keeps DSD filter F-1 at the high output level; switch to low first",
                    });
                }
                let field = FIELDS.iter().find(|f| f.id == id).ok_or(Error::Unsupported(id))?;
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
        let slot = self.slot?;
        shown_eq(self.configs.as_ref()?.get(usize::from(slot))?.as_ref()?, slot)
    }

    /// Writes the config in use the way the official app saves one: select it, then every value with its
    /// own frame, both channels alike, the 11th band as read. No frame is acknowledged.
    fn set_eq(&mut self, eq: &Eq) -> Result<Vec<Request>, Error> {
        E50_II_EQ.validate(&peq::as_peaking(eq)).map_err(Error::InvalidEq)?;
        self.check_writable(SettingId::EqPreset)?;
        if self.values.get(&SettingId::EqEnabled) != Some(&1) {
            return Err(Error::NotAllowed { id: SettingId::EqEnabled, reason: "turn the PEQ on first" });
        }
        let slot = self.slot.ok_or(Error::EqNotReady)?;
        let configs = self.configs.as_mut().ok_or(Error::EqNotReady)?;
        let stored = configs.get_mut(usize::from(slot)).ok_or(Error::EqNotReady)?;
        let old = stored.as_ref().ok_or(Error::EqNotReady)?;
        if shown_eq(old, slot).is_none() {
            return Err(Error::InvalidEq(
                "this PEQ config has separate left and right channels; edit it in the official app".into(),
            ));
        }
        let mut config = old.with_eq(&E50_II_EQ.quantize(eq)).map_err(Error::InvalidEq)?;
        config.filter_num = old.filter_num;
        config.bands_l[BANDS..].copy_from_slice(&old.bands_l[BANDS..]);
        config.bands_r[BANDS..].copy_from_slice(&old.bands_r[BANDS..]);
        let requests = retime(peq::runtime_writes(LAYOUT, Some(slot), &config));
        *stored = Some(config);
        Ok(requests)
    }

    fn keepalive(&self) -> Option<Keepalive> {
        (self.supported != Some(false)).then(|| Keepalive {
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

    /// A simulated E50 II for flow tests. Its state is invented; replies follow the official parser's
    /// layouts (docs/protocols/topping/e50-ii.md). Like the real device as the official app expects it,
    /// it echoes setting writes with the same command and value.
    struct Sim {
        words: Vec<u32>,
        configs: Vec<PeqConfig>,
        /// Words per config in the upload (74 or 78; which one a real E50 II sends is unconfirmed).
        config_words: usize,
        /// Numbering of the settings block frames (0 or 1).
        base: u8,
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
            let mut words = vec![0u32; 49];
            words[0] = 1; // on
            words[1] = 0x3035_3445; // "E50 II" (invented name)
            words[2] = 0x0000_4949;
            words[9] = 100; // −50 dB (not exposed)
            words[11] = 2; // coaxial
            words[12] = 2; // RCA + TRS
            words[13] = 1; // PEQ on
            words[14] = 1; // config 2
            words[20] = 1; // medium brightness
            words[23] = 2; // F-3
            words[24] = 1; // DSD F-2
            words[26] = 5; // standby after 5 min
            words[28] = 2; // PEQ: config 2
            words[29] = 0; // low output level
            words[31] = 0x0156; // MCU V1.56
            words[33] = (-15i32) as u32; // balance L 1.5 dB
            words[34] = 1; // inverted
            words[35] = 30; // screen off after 30 s
            words[36] = 1; // sample rate shown
            words[43..49].copy_from_slice(&[15, 7, 63, 3, 15, 7]);
            Sim {
                words,
                configs: vec![config("devconfig1", 30), config("Bass", -20), config("devconfig3", 0)],
                config_words: peq::CONFIG_WORDS,
                base: 0,
                writes: Vec::new(),
            }
        }

        fn upload(&self) -> Vec<Vec<u8>> {
            let current = self.words[W_EQ_CONFIG];
            let mut out = vec![
                device_frame(cmd::UPLOAD, 2, 0, self.configs.len() as u32),
                device_frame(cmd::UPLOAD, 2, 1, current),
            ];
            for c in &self.configs {
                out.extend(device_words(cmd::UPLOAD, &c.words()[..self.config_words], 0));
            }
            out
        }

        fn current(&mut self) -> &mut PeqConfig {
            let slot = self.words[W_EQ_CONFIG] as usize;
            &mut self.configs[slot]
        }

        fn answer(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
            let f = hid::parse(data).unwrap();
            if f.protocol_type == hid::WRITE_NACK {
                self.writes.push((f.cmd, f.data));
            }
            match (f.cmd, f.protocol_type) {
                (cmd::MCU_EQ_ENABLE_STATE, hid::READ_NACK) => {
                    vec![device_frame(cmd::MCU_EQ_ENABLE_STATE, 1, 0, u32::from(self.words[W_PEQ] > 0))]
                }
                (CMD_GET_SETTINGS, hid::READ_NACK) => {
                    let mut out = device_words(CMD_GET_SETTINGS, &self.words, self.base);
                    out.push(device_frame(CMD_SYSTEM_STATUS, 1, 0, 0));
                    out
                }
                (cmd::UPLOAD, hid::READ_NACK) => self.upload(),
                (cmd::SWITCH_MCU_CONFIG, hid::WRITE_NACK) => {
                    if f.data == u32::MAX {
                        self.words[W_PEQ] = 0;
                        self.words[13] = 0;
                    } else {
                        self.words[W_EQ_CONFIG] = f.data;
                        self.words[W_PEQ] = f.data + 1;
                        self.words[13] = 1;
                    }
                    vec![device_frame(cmd::SWITCH_MCU_CONFIG, 1, 0, f.data)]
                }
                (c, hid::WRITE_NACK) if (0x9101..=0x9B0A).contains(&c) => {
                    let (band, param) = (usize::from((c >> 8) as u8 & 0x0F) - 1, (c & 0xFF) as u8);
                    let config = self.current();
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
                    self.current().preamp_l = f.data;
                    Vec::new()
                }
                (peq::CMD_PREAMP_R, _) => {
                    self.current().preamp_r = f.data;
                    Vec::new()
                }
                (c, hid::WRITE_NACK) => match FIELDS.iter().find(|x| x.cmd == c) {
                    Some(field) => {
                        self.words[field.word] = f.data;
                        vec![device_frame(c, 1, 0, f.data)]
                    }
                    None => Vec::new(),
                },
                _ => Vec::new(),
            }
        }
    }

    fn connect(sim: &mut Sim) -> (Box<dyn Driver>, Exchange) {
        let mut d = E50_II.open();
        let ex = run_init(d.as_mut(), |data| sim.answer(data));
        (d, ex)
    }

    #[test]
    fn connects_in_the_official_order() {
        let mut sim = Sim::new();
        let (d, ex) = connect(&mut sim);
        assert_eq!(ex.frames(), [(0x1101, 1), (0x1120, 1), (0x1204, 0), (0x710C, 0), (0x1106, 0)]);
        // Frames as the official app sends them, shifted.
        assert_eq!(ex.sent[0].packet.data(), hex("22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[1].packet.data(), hex("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00"));
        assert_eq!(ex.sent[2].packet.data(), hex("22 33 10 01 01 12 04 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[3].packet.data(), hex("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent[4].packet.data(), hex("22 33 10 01 01 11 06 00 00 00 00 00 00 66 77 00"));
        assert_eq!(ex.sent.iter().map(|r| r.settle_ms).collect::<Vec<_>>(), [100, 100, 250, 350, 0]);
        assert!(ex.updates.contains(&Update::Firmware("1.56".into())));
        assert_eq!(d.firmware(), Some("1.56"));
        let values: Vec<_> = E50_II.settings.iter().map(|s| (s.id, d.value(s.id))).collect();
        assert_eq!(
            values,
            [
                (SettingId::EqEnabled, Some(1)),
                (SettingId::EqPreset, Some(1)),
                (SettingId::Mute, Some(0)),
                (SettingId::Input, Some(2)),
                (SettingId::Gain, Some(0)),
                (SettingId::Balance, Some(-15)),
                (SettingId::Polarity, Some(1)),
                (SettingId::DigitalFilter, Some(2)),
                (SettingId::DsdFilter, Some(1)),
                (SettingId::ScreenBrightness, Some(1)),
                (SettingId::ScreenTimeout, Some(30)),
                (SettingId::ResidentDisplay, Some(1)),
                (SettingId::AutoStandby, Some(5)),
            ]
        );
        let eq = d.eq().unwrap();
        assert_eq!((eq.preset, eq.preamp_db, eq.bands.len()), (Some(1), 0.0, 10));
        assert_eq!(eq.bands[0], EqBand::peaking(1000.0, 1.41, -2.0));
        assert!(!ex.updates.iter().any(|u| matches!(u, Update::Warning(_))));
    }

    #[test]
    fn takes_settings_numbered_from_one_and_74_word_configs() {
        let mut sim = Sim { base: 1, config_words: 74, ..Sim::new() };
        let (d, _) = connect(&mut sim);
        assert_eq!(d.value(SettingId::DigitalFilter), Some(2));
        assert_eq!(d.eq().unwrap().bands[0].gain_db, -2.0);
    }

    #[test]
    fn leaves_old_firmware_alone() {
        let mut sim = Sim::new();
        sim.words[W_MCU_VERSION] = 0x0151;
        let (mut d, ex) = connect(&mut sim);
        assert_eq!(ex.commands(), [0x1101, 0x1120, 0x1204, 0x710C]);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("V1.51"))));
        assert_eq!(d.keepalive(), None);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert_eq!(d.value(SettingId::Mute), None);
        // Nothing but the settings block counts before the firmware is known to be supported.
        assert_eq!(d.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 0, 2)), vec![]);
    }

    /// A block the official parser would drop (here a PEQ config index of 3) is not used at all.
    #[test]
    fn drops_a_settings_block_the_official_parser_rejects() {
        let mut sim = Sim::new();
        sim.words[W_EQ_CONFIG] = 3;
        let (mut d, ex) = connect(&mut sim);
        assert!(ex.updates.iter().any(|u| matches!(u, Update::Warning(w) if w.contains("did not read"))));
        assert_eq!(d.firmware(), None);
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert!(!ex.commands().contains(&cmd::UPLOAD));
    }

    #[test]
    fn keeps_a_heartbeat_every_second() {
        let d = E50_II.open();
        let keepalive = d.keepalive().unwrap();
        assert_eq!(keepalive.interval_ms, 1000);
        assert_eq!(keepalive.requests.len(), 1);
        assert_eq!(keepalive.requests[0].packet.data(), hex("22 33 20 01 01 71 36 00 00 00 01 00 00 66 77 00"));
        assert!(keepalive.requests[0].reply.is_none());
        let mut sim = Sim::new();
        let (d, _) = connect(&mut sim);
        assert_eq!(d.keepalive().unwrap().interval_ms, 1000);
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
        assert_eq!(frame(&mut d, SettingId::Mute, 1), hex("22 33 20 01 01 71 03 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Input, 3), hex("22 33 20 01 01 71 04 00 00 00 03 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::DigitalFilter, 5), hex("22 33 20 01 01 71 0D 00 00 00 05 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::DsdFilter, 0), hex("22 33 20 01 01 71 1A 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Gain, 1), hex("22 33 20 01 01 71 17 00 00 00 01 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, -15), hex("22 33 20 01 01 71 18 FF FF FF F1 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Balance, 95), hex("22 33 20 01 01 71 18 00 00 00 5F 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::Polarity, 0), hex("22 33 20 01 01 71 19 00 00 00 00 00 00 66 77 00"));
        assert_eq!(
            frame(&mut d, SettingId::ScreenBrightness, 2),
            hex("22 33 20 01 01 71 0A 00 00 00 02 00 00 66 77 00")
        );
        assert_eq!(frame(&mut d, SettingId::ScreenTimeout, 0), hex("22 33 20 01 01 71 1B 00 00 00 00 00 00 66 77 00"));
        assert_eq!(frame(&mut d, SettingId::ScreenTimeout, 60), hex("22 33 20 01 01 71 1B 00 00 00 3C 00 00 66 77 00"));
        assert_eq!(
            frame(&mut d, SettingId::ResidentDisplay, 0),
            hex("22 33 20 01 01 71 1C 00 00 00 00 00 00 66 77 00")
        );
        assert_eq!(frame(&mut d, SettingId::AutoStandby, 10), hex("22 33 20 01 01 71 1D 00 00 00 0A 00 00 66 77 00"));
        assert_eq!(d.value(SettingId::Balance), Some(95));
        assert_eq!(d.set(SettingId::Balance, 7), Err(Error::OutOfRange { id: SettingId::Balance, value: 7 }));
        assert_eq!(
            d.set(SettingId::ScreenTimeout, 20),
            Err(Error::OutOfRange { id: SettingId::ScreenTimeout, value: 20 })
        );
        for held in [SettingId::Volume, SettingId::Output, SettingId::DacMode, SettingId::Crossfeed] {
            assert_eq!(d.set(held, 0), Err(Error::Unsupported(held)));
        }
    }

    #[test]
    fn the_dsd_filter_stays_at_f1_at_the_high_output_level() {
        let mut sim = Sim::new();
        sim.words[W_OUTPUT_LEVEL] = 1;
        let (mut d, _) = connect(&mut sim);
        assert!(matches!(d.set(SettingId::DsdFilter, 1), Err(Error::NotAllowed { id: SettingId::DsdFilter, .. })));
        d.set(SettingId::Gain, 0).unwrap();
        assert!(d.set(SettingId::DsdFilter, 1).is_ok());
    }

    #[test]
    fn follows_values_the_device_reports() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let updates = d.handle_input(0, &device_frame(CMD_PCM_FILTER, 1, 0, 4));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::DigitalFilter, value: 4 }]);
        let updates = d.handle_input(0, &device_frame(CMD_BALANCE, 1, 1, (-40i32) as u32));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::Balance, value: -40 }]);
        // Values the official parser drops: out of range, not in steps of 5, or a multi-frame report.
        for (c, data) in [(CMD_PCM_FILTER, 6), (CMD_BALANCE, 7), (CMD_DIM_SCREEN_TIMEOUT, 20), (CMD_INPUT, 4)] {
            assert_eq!(d.handle_input(0, &device_frame(c, 1, 0, data)), vec![], "{c:04X}");
        }
        assert_eq!(d.handle_input(0, &device_frame(CMD_PCM_FILTER, 2, 0, 1)), vec![]);
        // The PEQ switch and config: −1 is off; a config turns it on.
        let updates = d.handle_input(0, &device_frame(cmd::SWITCH_MCU_CONFIG, 1, 0, u32::MAX));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        assert_eq!(d.value(SettingId::EqPreset), Some(1));
        let updates = d.handle_input(0, &device_frame(cmd::SWITCH_MCU_CONFIG, 1, 0, 0));
        assert_eq!(
            updates[..3],
            [
                Update::Setting { id: SettingId::EqEnabled, value: 1 },
                Update::Setting { id: SettingId::EqPreset, value: 0 },
                Update::Eq
            ]
        );
        assert_eq!(d.eq().unwrap().bands[0].gain_db, 3.0);
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_ENABLE_STATE, 1, 0, 0));
        assert_eq!(updates, vec![Update::Setting { id: SettingId::EqEnabled, value: 0 }]);
        let updates = d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 2));
        assert_eq!(updates[..2], [Update::Setting { id: SettingId::EqPreset, value: 2 }, Update::Eq]);
        assert_eq!(d.handle_input(0, &device_frame(cmd::MCU_EQ_CURRENT_CONFIG, 1, 0, 3)), vec![]);
        // Another report id, or not a frame.
        assert_eq!(d.handle_input(1, &device_frame(CMD_PCM_FILTER, 1, 0, 1)), vec![]);
        assert_eq!(d.handle_input(0, &[0x01, 0x02]), vec![]);
    }

    #[test]
    fn writes_nothing_while_the_device_menu_is_open_or_in_standby() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        d.handle_input(0, &device_frame(CMD_SYSTEM_STATUS, 1, 0, 1));
        assert!(matches!(d.set(SettingId::Mute, 1), Err(Error::NotAllowed { reason, .. }) if reason.contains("menu")));
        let eq = d.eq().unwrap();
        assert!(matches!(d.set_eq(&eq), Err(Error::NotAllowed { .. })));
        d.handle_input(0, &device_frame(CMD_SYSTEM_STATUS, 1, 0, 0));
        assert!(d.set(SettingId::Mute, 1).is_ok());
        d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 0));
        assert!(
            matches!(d.set(SettingId::Mute, 0), Err(Error::NotAllowed { reason, .. }) if reason.contains("standby"))
        );
        d.handle_input(0, &device_frame(CMD_POWER, 1, 0, 1));
        assert!(d.set(SettingId::Mute, 0).is_ok());
    }

    #[test]
    fn switches_the_peq_with_config_minus_one_or_the_config_in_use() {
        let mut sim = Sim::new();
        let (mut d, _) = connect(&mut sim);
        let off = d.set(SettingId::EqEnabled, 0).unwrap();
        assert_eq!(off[0].packet.data(), hex("22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00"));
        assert_eq!(off[0].settle_ms, 90);
        run(d.as_mut(), off, |data| sim.answer(data));
        assert_eq!((d.value(SettingId::EqEnabled), d.value(SettingId::EqPreset)), (Some(0), Some(1)));
        // Choosing a config would turn the PEQ on, so it waits until the PEQ is on.
        assert!(matches!(d.set(SettingId::EqPreset, 2), Err(Error::NotAllowed { id: SettingId::EqPreset, .. })));
        let on = d.set(SettingId::EqEnabled, 1).unwrap();
        assert_eq!(on[0].packet.data(), hex("22 33 20 01 01 11 0E 00 00 00 01 00 00 66 77 00"));
        run(d.as_mut(), on, |data| sim.answer(data));
        let choose = d.set(SettingId::EqPreset, 2).unwrap();
        assert_eq!(choose[0].packet.data(), hex("22 33 20 01 01 11 0E 00 00 00 02 00 00 66 77 00"));
        run(d.as_mut(), choose, |data| sim.answer(data));
        assert_eq!(sim.words[W_PEQ], 3);
        assert_eq!(d.eq().unwrap().preset, Some(2));
    }

    #[test]
    fn applies_an_eq_to_the_config_in_use_as_the_official_app_saves_it() {
        let mut sim = Sim::new();
        sim.configs[1].bands_l[0] = peq::RawBand { enabled: true, filter: 4, gain: -10, freq_hz: 105, q: 7070 };
        // The 11th band, which the official app does not show on the E50 II.
        sim.configs[1].bands_l[10] = peq::RawBand { enabled: true, filter: 1, gain: 5, freq_hz: 9000, q: 20000 };
        sim.configs[1].bands_r = sim.configs[1].bands_l;
        let (mut d, _) = connect(&mut sim);
        let mut eq = d.eq().unwrap();
        assert_eq!(eq.bands.len(), 10);
        assert_eq!(eq.bands[0].filter, FilterType::LowShelf);
        eq.preamp_db = -3.5;
        eq.bands[0].gain_db = -2.5;
        eq.bands[1] = EqBand::peaking(1000.0, 1.41, 3.0);
        let requests = d.set_eq(&eq).unwrap();
        assert_eq!(sent(&requests[0]), Frame::write(cmd::SWITCH_MCU_CONFIG, 1));
        assert_eq!(requests.len(), 1 + 4 + 10 * peq::BANDS);
        // The official E50 II timing: 60 ms after the switch, 10 ms after every second band, 20 ms at the end.
        let settles: Vec<(usize, u32)> =
            requests.iter().enumerate().filter(|(_, r)| r.settle_ms > 0).map(|(i, r)| (i, r.settle_ms)).collect();
        assert_eq!(settles, [(0, 60), (24, 10), (44, 10), (64, 10), (84, 10), (104, 10), (114, 20)]);
        run(d.as_mut(), requests, |data| sim.answer(data));
        let stored = &sim.configs[1];
        assert_eq!(stored.preamp_l, 0x0156310D);
        assert_eq!(stored.bands_l[0], peq::RawBand { enabled: true, filter: 4, gain: -25, freq_hz: 105, q: 7070 });
        assert_eq!(stored.bands_r[1], peq::RawBand { enabled: true, filter: 1, gain: 30, freq_hz: 1000, q: 14100 });
        assert_eq!(stored.bands_r[2], peq::RawBand::OFF);
        assert_eq!(stored.bands_r[10], peq::RawBand { enabled: true, filter: 1, gain: 5, freq_hz: 9000, q: 20000 });
        assert_eq!(stored.name, "Bass");
        let shown = d.eq().unwrap();
        assert_eq!((shown.preset, shown.preamp_db), (Some(1), -3.5));
        assert_eq!(shown.bands[1], EqBand::peaking(1000.0, 1.41, 3.0));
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
        let mut eleven = eq.clone();
        eleven.bands.push(EMPTY);
        assert!(matches!(d.set_eq(&eleven), Err(Error::InvalidEq(_))));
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
        assert!(matches!(d.set_eq(&E50_II_EQ.default_eq()), Err(Error::InvalidEq(_))));
        d.set(SettingId::EqPreset, 0).unwrap();
        assert!(d.eq().is_some());
    }

    #[test]
    fn nothing_is_written_before_the_settings_are_read() {
        let mut d = E50_II.open();
        assert_eq!(d.set(SettingId::Mute, 1), Err(Error::NotReady(SettingId::Mute)));
        assert_eq!(d.set_eq(&E50_II_EQ.default_eq()), Err(Error::NotReady(SettingId::EqPreset)));
        assert_eq!(d.eq(), None);
        assert!(d.take_requests().is_empty());
    }

    /// The forbidden commands never leave the driver, whatever is asked of it.
    #[test]
    fn never_sends_forbidden_commands() {
        let mut sim = Sim::new();
        let (mut d, mut ex) = connect(&mut sim);
        for spec in E50_II.settings {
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
        ex.sent.extend(d.set_eq(&E50_II_EQ.default_eq()).unwrap());
        ex.sent.extend(d.keepalive().unwrap().requests);
        // Power, volume, output, UAC mode, factory reset, decode mode, scenes, Bluetooth, ADAT, SEL keys,
        // scene saves, unused numbers, shutdown state, PEQ config management.
        let forbidden = [
            0x7101, 0x7102, 0x7105, 0x7106, 0x7107, 0x7108, 0x7109, 0x710B, 0x710E, 0x7110, 0x7111, 0x7112, 0x7113,
            0x7114, 0x7115, 0x7116, 0x7126, 0x7127, 0x712E, 0x712F, 0x7130, 0x7133, 0x1111, 0x110A, 0x110B, 0x110C,
            0x110D, 0x1112,
        ];
        for (cmd, _) in ex.frames() {
            assert!(!forbidden.contains(&cmd), "sent {cmd:04X}");
        }
    }
}
