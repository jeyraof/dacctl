use crate::driver::Driver;
use crate::eq::EqSpec;
use crate::transport::{HidFilter, HidId};

/// Vendor-neutral identifier of a user-facing setting.
///
/// The same id means the same thing on every device, so UIs and presets can be shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SettingId {
    Volume,
    /// Signed channel balance. Negative values lean left, `0` is centre.
    Balance,
    /// Output (amplifier) gain.
    Gain,
    /// DAC output gain, on devices that set it apart from the amplifier's [`SettingId::Gain`].
    DacGain,
    DigitalFilter,
    DsdFilter,
    /// iBasso "HP Filter". `1` turns it on; the vendor does not say which filter it is.
    HpFilter,
    PcmTrim,
    /// Matches PCM loudness to DSD. `1` lowers PCM to the DSD reference level.
    PcmDsdVolumeMatch,
    /// DAC operating mode. Choices are per model.
    DacMode,
    /// Dynamic range enhancement of the DAC. Choices are per model.
    Dre,
    /// Operating mode of the amplifier or analog stage, such as tube or solid state, or the class of
    /// its supply. Choices are per model.
    AmpMode,
    /// Supply voltage of the headphone amplifier, in tenths of a volt.
    OpVoltage,
    /// Coaxial S/PDIF output.
    CoaxialOutput,
    /// `1` ignores the device's volume keys or knob while its screen is off.
    ScreenOffKeyLock,
    ScreenRotation,
    ScreenTimeout,
    /// Brightness of the device's screen or its backlight: choices, or a range in the model's own steps, per
    /// model.
    ScreenBrightness,
    /// What the device's screen shows at rest, such as the normal page, a VU meter or a spectrum.
    /// Choices are per model.
    HomeScreen,
    /// Ambient lighting of the device. Choices are per model.
    AmbientLight,
    /// Selected audio input. Choices are per model.
    Input,
    /// Selected audio output. Choices are per model.
    Output,
    /// `1` mutes the output.
    Mute,
    /// Absolute polarity of the output. Choices are per model (normal, inverted).
    Polarity,
    /// Headphone crossfeed. Choices are per model.
    Crossfeed,
    /// The reading a device's segment display keeps showing, such as the volume or the sample rate (unlike
    /// [`SettingId::HomeScreen`], which picks a page of a graphic screen). Choices are per model.
    ResidentDisplay,
    /// Idle time before the device goes to standby by itself. Choice values are per model (minutes, `0` never).
    AutoStandby,
    /// `1` lets the device's infrared remote control it.
    RemoteControl,
    /// Language of the device's own screen. Choice values are per model.
    DeviceLanguage,
    /// Accent colour of the device's screen. Choices are per model.
    ThemeColor,
    /// Theme of the device's screen, such as static or animated. Choices are per model.
    ThemeMode,
    /// `1` turns on the device's microphone input (a USB recording device).
    MicInput,
    /// Microphone input gain in dB.
    MicGain,
    /// `1` turns the device's EQ on.
    EqEnabled,
    /// The device's selected EQ preset, for devices that keep presets in numbered slots.
    EqPreset,
    /// `1` resamples PCM input to the device's highest rate before the DAC (Fosi Audio DS3: 352.8 or
    /// 384 kHz).
    Upsampling,
    /// `1` turns on the device's LED light, such as a status indicator or an ambient light.
    Led,
    /// Microphone input level in the device's own steps, for devices that do not give it in dB (for that,
    /// [`SettingId::MicGain`]). Fosi Audio C1: 0 to 25.
    MicVolume,
    /// `1` plays the microphone back in the headphones (sidetone, "monitor").
    MicMonitor,
    /// `1` turns on the device's noise reduction for the microphone.
    MicNoiseReduction,
    /// What the device's buttons do, such as change its own volume, send volume keys to the host or skip
    /// tracks. Choices are per model.
    ButtonFunction,
    /// Volume the device starts with when it powers on, in the steps of its [`SettingId::Volume`].
    PowerOnVolume,
    /// Idle time after which a battery-powered device switches itself off. Choice values are per model.
    AutoPowerOff,
    /// `1` runs the device, `0` puts it in standby (its power button). In standby a device takes no other
    /// change.
    Power,
    /// How the line outputs follow the volume: `0` variable (preamp), `1` fixed at full level (DAC mode, "fixed
    /// 0 dB"). A toggle on models whose official app shows a switch.
    LineOutMode,
    /// Read only: the incoming sample rate in Hz, `0` when there is no signal ([`Status::SampleRate`]).
    SampleRate,
    /// `1` makes the digital (optical) output's volume follow the analog volume.
    VolumeLink,
    /// Which output the volume control adjusts, on devices that keep separate volumes. Choices are per model.
    VolumeTarget,
    /// Channel balance of the optical output, on devices that set it apart from the analog outputs'
    /// [`SettingId::Balance`]. Same values as that one.
    OptBalance,
    /// Mode of the optical input receiver. Choices are per model.
    OptInputMode,
    /// Which outputs the parametric EQ acts on. Choices are per model.
    PeqOutputRoute,
    /// The outputs (or output combinations) the device's buttons cycle through: a [`SettingKind::Mask`].
    OutputOptions,
    /// [`SettingId::OutputOptions`] while the line outputs are fixed at full level ([`SettingId::LineOutMode`]).
    FixedOutputOptions,
    /// The [`SettingId::PeqOutputRoute`] choices the device's buttons cycle through.
    PeqOutputRouteOptions,
    /// The PCM filters ([`SettingId::DigitalFilter`]) the device's buttons cycle through.
    PcmFilterOptions,
    /// The PEQ states (off, then each preset) the device's buttons cycle through.
    PeqOptions,
    /// The scenes the device's buttons cycle through.
    SceneOptions,
    /// What one press of the device's knob does. Choices are per model.
    KnobFunction,
    /// What a double press of the device's knob does. Choices are per model.
    KnobDoubleFunction,
    /// What the remote's left and right buttons do. Choices are per model.
    RemoteLrMode,
    /// What the remote's mute button does. Choices are per model.
    RemoteMuteMode,
    /// `1` mutes the device's microphone input (its recording level), unlike [`SettingId::MicInput`], which turns
    /// the recording interface on or off.
    MicMute,
    // E50 II
    /// The USB audio class the device enumerates as (UAC 2.0 or 1.0). Changing it makes the device drop off USB
    /// and come back (TOPPING E50 II; dacctl expects the same of the DX5 II and the D900). Choices are per model.
    UacMode,
    /// When the device's Bluetooth receiver is on, such as always, only on the Bluetooth input, or never (or just
    /// off and on, as on the TOPPING D900, or the TOPPING DX5 II's off, on, and on for the Bluetooth input only).
    /// Choices are per model.
    BluetoothMode,
    /// `1` allows the aptX codec on the device's Bluetooth receiver (the E50 II's: aptX Adaptive; the DX5 II's:
    /// aptX; the D900's: aptX, and LDAC when off).
    BluetoothAptx,
    /// Read only: whether a Bluetooth source is connected. Codes are per model ([`SettingKind::Status`]).
    BluetoothConnected,
    /// The ADAT sample-rate mode of the optical input (channels per frame). Choices are per model.
    AdatRate,
    /// The channel pair the optical input takes from an ADAT stream. Choices are per model.
    AdatChannel,
    /// What one press of the device's key does (TOPPING E50 II: SEL). Choices are per model.
    KeyAction,
    /// What a double press of the device's key does. Choices are per model.
    KeyDoubleAction,
    /// What the remote's first custom button (C1) does. Choices are per model.
    RemoteC1Action,
    /// What the remote's second custom button (C2) does. Choices are per model.
    RemoteC2Action,
    /// The inputs ([`SettingId::Input`]) the device's buttons (and its automatic input switching) cycle through: a
    /// [`SettingKind::Mask`].
    InputOptions,
    /// The screen brightness levels the device's buttons cycle through.
    BrightnessOptions,
    /// The DSD filters ([`SettingId::DsdFilter`]) the device's buttons cycle through.
    DsdFilterOptions,
    // DX9 Discrete
    /// How far one step of the device's volume knob goes, such as 0.5 dB or 1 dB. Choices are per model.
    VolumeStep,
    /// Whether the device switches inputs by itself when a signal comes (auto) or only when told (manual).
    /// Choices are per model.
    InputSwitchMode,
    /// Phase of the I²S (IIS) input. Choices are per model (standard, inverted).
    I2sPhase,
    /// Channel order of DSD on the I²S (IIS) input. Choices are per model (standard, swapped).
    I2sDsdChannel,
    /// Polarity of the I²S (IIS) input's DSD mute signal. Choices are per model.
    I2sDsdMute,
    /// `1` lets DSD pass without the device's DSP.
    DsdBypass,
    /// The output level a classic VU meter's 0 dB stands for, such as +4 dBu. Choices are per model.
    VuMeterReference,
    /// The look of the device's VU meter. Choices are per model.
    VuMeterStyle,
    /// The level meter (bar) the device's screen shows, or where it shows it (TOPPING DX5 II: VU Bar). Choices
    /// are per model.
    LevelMeter,
    /// Orientation or arrangement of the device's screen, such as normal or inverted. Choices are per model.
    ScreenMode,
    /// The device's power trigger: what switches it, and the equipment on its 12 V trigger, on and off, such as
    /// an audio signal, a 12 V trigger input, or nothing (TOPPING DX9 Discrete, DX5 II, D900: Signal, 12V, Off).
    /// Choices are per model.
    PowerTrigger,
    /// Whether the device keeps a volume per input, per output, or one for all. Choices are per model.
    VolumeMemory,
    /// Whether the device keeps an EQ choice per input, per output, or one for all. Choices are per model.
    EqMemory,
    /// What the remote control's button A does. Choices are per model.
    RemoteButtonA,
    /// What the remote control's button B does. Choices are per model.
    RemoteButtonB,
    // DX5 II
    /// The crossfeed settings ([`SettingId::Crossfeed`]) the device's buttons cycle through.
    CrossfeedOptions,
    /// What the screen shows once it turns itself off. Choices are per model.
    ScreenOffDisplay,
    /// What the device's 12 V trigger output follows, such as its power or its line output. Choices are per model.
    TriggerOutput,
    /// Whether the device keeps a crossfeed choice per input, per output, or one for all. Choices are per model.
    CrossfeedMemory,
    /// Mode of the S/PDIF (optical and coaxial) receiver. Choices are per model.
    SpdifMode,
    /// How readily the device's DC protection trips. Choices are per model.
    DcDetectSensitivity,
    // D900
    /// Which USB port the device uses (USB-B, USB-C, either). Choices are per model.
    UsbSelect,
    /// Read only: whether the device's own screen is on (`1`) or off (`0`).
    ScreenAwake,
}

impl SettingId {
    pub const ALL: [SettingId; 98] = [
        SettingId::Volume,
        SettingId::Balance,
        SettingId::Gain,
        SettingId::DacGain,
        SettingId::DigitalFilter,
        SettingId::DsdFilter,
        SettingId::HpFilter,
        SettingId::PcmTrim,
        SettingId::PcmDsdVolumeMatch,
        SettingId::DacMode,
        SettingId::Dre,
        SettingId::AmpMode,
        SettingId::OpVoltage,
        SettingId::CoaxialOutput,
        SettingId::ScreenOffKeyLock,
        SettingId::ScreenRotation,
        SettingId::ScreenTimeout,
        SettingId::ScreenBrightness,
        SettingId::HomeScreen,
        SettingId::AmbientLight,
        SettingId::Input,
        SettingId::Output,
        SettingId::Mute,
        SettingId::Polarity,
        SettingId::Crossfeed,
        SettingId::ResidentDisplay,
        SettingId::AutoStandby,
        SettingId::RemoteControl,
        SettingId::DeviceLanguage,
        SettingId::ThemeColor,
        SettingId::ThemeMode,
        SettingId::MicInput,
        SettingId::MicGain,
        SettingId::EqEnabled,
        SettingId::EqPreset,
        SettingId::Upsampling,
        SettingId::Led,
        SettingId::MicVolume,
        SettingId::MicMonitor,
        SettingId::MicNoiseReduction,
        SettingId::ButtonFunction,
        SettingId::PowerOnVolume,
        SettingId::AutoPowerOff,
        SettingId::Power,
        SettingId::LineOutMode,
        SettingId::SampleRate,
        SettingId::VolumeLink,
        SettingId::VolumeTarget,
        SettingId::OptBalance,
        SettingId::OptInputMode,
        SettingId::PeqOutputRoute,
        SettingId::OutputOptions,
        SettingId::FixedOutputOptions,
        SettingId::PeqOutputRouteOptions,
        SettingId::PcmFilterOptions,
        SettingId::PeqOptions,
        SettingId::SceneOptions,
        SettingId::KnobFunction,
        SettingId::KnobDoubleFunction,
        SettingId::RemoteLrMode,
        SettingId::RemoteMuteMode,
        SettingId::MicMute,
        // E50 II
        SettingId::UacMode,
        SettingId::BluetoothMode,
        SettingId::BluetoothAptx,
        SettingId::BluetoothConnected,
        SettingId::AdatRate,
        SettingId::AdatChannel,
        SettingId::KeyAction,
        SettingId::KeyDoubleAction,
        SettingId::RemoteC1Action,
        SettingId::RemoteC2Action,
        SettingId::InputOptions,
        SettingId::BrightnessOptions,
        SettingId::DsdFilterOptions,
        // DX9 Discrete
        SettingId::VolumeStep,
        SettingId::InputSwitchMode,
        SettingId::I2sPhase,
        SettingId::I2sDsdChannel,
        SettingId::I2sDsdMute,
        SettingId::DsdBypass,
        SettingId::VuMeterReference,
        SettingId::VuMeterStyle,
        SettingId::LevelMeter,
        SettingId::ScreenMode,
        SettingId::PowerTrigger,
        SettingId::VolumeMemory,
        SettingId::EqMemory,
        SettingId::RemoteButtonA,
        SettingId::RemoteButtonB,
        // DX5 II
        SettingId::CrossfeedOptions,
        SettingId::ScreenOffDisplay,
        SettingId::TriggerOutput,
        SettingId::CrossfeedMemory,
        SettingId::SpdifMode,
        SettingId::DcDetectSensitivity,
        // D900
        SettingId::UsbSelect,
        SettingId::ScreenAwake,
    ];

    /// Stable string key for serialization, presets and i18n lookups.
    pub const fn key(self) -> &'static str {
        match self {
            SettingId::Volume => "volume",
            SettingId::Balance => "balance",
            SettingId::Gain => "gain",
            SettingId::DacGain => "dac_gain",
            SettingId::DigitalFilter => "digital_filter",
            SettingId::DsdFilter => "dsd_filter",
            SettingId::HpFilter => "hp_filter",
            SettingId::PcmTrim => "pcm_trim",
            SettingId::PcmDsdVolumeMatch => "pcm_dsd_volume_match",
            SettingId::DacMode => "dac_mode",
            SettingId::Dre => "dre",
            SettingId::AmpMode => "amp_mode",
            SettingId::OpVoltage => "op_voltage",
            SettingId::CoaxialOutput => "coaxial_output",
            SettingId::ScreenOffKeyLock => "screen_off_key_lock",
            SettingId::ScreenRotation => "screen_rotation",
            SettingId::ScreenTimeout => "screen_timeout",
            SettingId::ScreenBrightness => "screen_brightness",
            SettingId::HomeScreen => "home_screen",
            SettingId::AmbientLight => "ambient_light",
            SettingId::Input => "input",
            SettingId::Output => "output",
            SettingId::Mute => "mute",
            SettingId::Polarity => "polarity",
            SettingId::Crossfeed => "crossfeed",
            SettingId::ResidentDisplay => "resident_display",
            SettingId::AutoStandby => "auto_standby",
            SettingId::RemoteControl => "remote_control",
            SettingId::DeviceLanguage => "device_language",
            SettingId::ThemeColor => "theme_color",
            SettingId::ThemeMode => "theme_mode",
            SettingId::MicInput => "mic_input",
            SettingId::MicGain => "mic_gain",
            SettingId::EqEnabled => "eq_enabled",
            SettingId::EqPreset => "eq_preset",
            SettingId::Upsampling => "upsampling",
            SettingId::Led => "led",
            SettingId::MicVolume => "mic_volume",
            SettingId::MicMonitor => "mic_monitor",
            SettingId::MicNoiseReduction => "mic_noise_reduction",
            SettingId::ButtonFunction => "button_function",
            SettingId::PowerOnVolume => "power_on_volume",
            SettingId::AutoPowerOff => "auto_power_off",
            SettingId::Power => "power",
            SettingId::LineOutMode => "line_out_mode",
            SettingId::SampleRate => "sample_rate",
            SettingId::VolumeLink => "volume_link",
            SettingId::VolumeTarget => "volume_target",
            SettingId::OptBalance => "opt_balance",
            SettingId::OptInputMode => "opt_input_mode",
            SettingId::PeqOutputRoute => "peq_output_route",
            SettingId::OutputOptions => "output_options",
            SettingId::FixedOutputOptions => "fixed_output_options",
            SettingId::PeqOutputRouteOptions => "peq_output_route_options",
            SettingId::PcmFilterOptions => "pcm_filter_options",
            SettingId::PeqOptions => "peq_options",
            SettingId::SceneOptions => "scene_options",
            SettingId::KnobFunction => "knob_function",
            SettingId::KnobDoubleFunction => "knob_double_function",
            SettingId::RemoteLrMode => "remote_lr_mode",
            SettingId::RemoteMuteMode => "remote_mute_mode",
            SettingId::MicMute => "mic_mute",
            // E50 II
            SettingId::UacMode => "uac_mode",
            SettingId::BluetoothMode => "bluetooth_mode",
            SettingId::BluetoothAptx => "bluetooth_aptx",
            SettingId::BluetoothConnected => "bluetooth_connected",
            SettingId::AdatRate => "adat_rate",
            SettingId::AdatChannel => "adat_channel",
            SettingId::KeyAction => "key_action",
            SettingId::KeyDoubleAction => "key_double_action",
            SettingId::RemoteC1Action => "remote_c1_action",
            SettingId::RemoteC2Action => "remote_c2_action",
            SettingId::InputOptions => "input_options",
            SettingId::BrightnessOptions => "brightness_options",
            SettingId::DsdFilterOptions => "dsd_filter_options",
            // DX9 Discrete
            SettingId::VolumeStep => "volume_step",
            SettingId::InputSwitchMode => "input_switch_mode",
            SettingId::I2sPhase => "i2s_phase",
            SettingId::I2sDsdChannel => "i2s_dsd_channel",
            SettingId::I2sDsdMute => "i2s_dsd_mute",
            SettingId::DsdBypass => "dsd_bypass",
            SettingId::VuMeterReference => "vu_meter_reference",
            SettingId::VuMeterStyle => "vu_meter_style",
            SettingId::LevelMeter => "level_meter",
            SettingId::ScreenMode => "screen_mode",
            SettingId::PowerTrigger => "power_trigger",
            SettingId::VolumeMemory => "volume_memory",
            SettingId::EqMemory => "eq_memory",
            SettingId::RemoteButtonA => "remote_button_a",
            SettingId::RemoteButtonB => "remote_button_b",
            // DX5 II
            SettingId::CrossfeedOptions => "crossfeed_options",
            SettingId::ScreenOffDisplay => "screen_off_display",
            SettingId::TriggerOutput => "trigger_output",
            SettingId::CrossfeedMemory => "crossfeed_memory",
            SettingId::SpdifMode => "spdif_mode",
            SettingId::DcDetectSensitivity => "dc_detect_sensitivity",
            // D900
            SettingId::UsbSelect => "usb_select",
            SettingId::ScreenAwake => "screen_awake",
        }
    }

    pub fn from_key(key: &str) -> Option<SettingId> {
        SettingId::ALL.into_iter().find(|id| id.key() == key)
    }
}

/// One option of a [`SettingKind::Choice`] setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub value: i32,
    /// Stable key for i18n lookups.
    pub key: &'static str,
    /// Default English label.
    pub label: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    Range {
        min: i32,
        max: i32,
        step: i32,
    },
    /// `0` is off, `1` is on.
    Toggle,
    Choice(&'static [Choice]),
    /// A set of items: the value is a bit mask, and each of `bits` names one bit (its `value` is that bit, such
    /// as `1 << 3`). At least `min_set` bits stay set; a UI keeps the last ones from being cleared.
    Mask {
        bits: &'static [Choice],
        min_set: u8,
    },
    /// Read only: a value the device reports and only shows. Writing it is refused.
    Status(Status),
}

/// How to show a [`SettingKind::Status`] value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// A sample rate in Hz, `0` when there is no signal. Rates above 768 kHz are DSD rates.
    SampleRate,
    /// A code, shown by its choice's label.
    Choices(&'static [Choice]),
}

impl SettingKind {
    /// The bits a [`SettingKind::Mask`] defines (0 for the other kinds).
    pub fn mask_bits(&self) -> u32 {
        match self {
            SettingKind::Mask { bits, .. } => bits.iter().fold(0, |all, c| all | c.value as u32),
            _ => 0,
        }
    }
}

/// How to show a [`SettingKind::Range`] value: `value / 10^decimals`, followed by `symbol`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    pub symbol: &'static str,
    /// Values are counted in steps of `10^-decimals` of the unit (1 for tenths).
    pub decimals: u8,
}

impl Unit {
    pub const NONE: Unit = Unit { symbol: "", decimals: 0 };
    pub const DB: Unit = Unit { symbol: "dB", decimals: 0 };
    /// Tenths of a decibel.
    pub const DB_TENTHS: Unit = Unit { symbol: "dB", decimals: 1 };
}

/// A setting a device exposes, with enough metadata to render a control for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingSpec {
    pub id: SettingId,
    /// Default English label.
    pub label: &'static str,
    pub kind: SettingKind,
    pub unit: Unit,
}

impl SettingSpec {
    pub fn accepts(&self, value: i32) -> bool {
        match self.kind {
            SettingKind::Range { min, max, step } => (min..=max).contains(&value) && (value - min) % step == 0,
            SettingKind::Toggle => matches!(value, 0 | 1),
            SettingKind::Choice(choices) => choices.iter().any(|c| c.value == value),
            SettingKind::Mask { min_set, .. } => {
                let bits = value as u32;
                value >= 0 && bits & !self.kind.mask_bits() == 0 && bits.count_ones() >= u32::from(min_set)
            }
            SettingKind::Status(_) => false,
        }
    }
}

/// A one-shot command that is not a setting: recalling or saving a scene. Vendor-neutral, like [`SettingId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ActionId {
    /// Recalls a stored scene (input, outputs, volume, EQ choice …). The value picks the scene.
    SceneRecall,
    /// Stores the current state as a scene, in the device's flash. The value picks the scene.
    SceneSave,
    // E50 II
    /// Presses the device's key as a finger would (TOPPING E50 II: SEL), running whatever is assigned to it. The
    /// value picks the press (one or two clicks).
    SelPress,
    /// Clears every Bluetooth pairing the device remembers (TOPPING E50 II, DX5 II). Cannot be taken back.
    BtPairingClear,
}

impl ActionId {
    pub const ALL: [ActionId; 4] = [
        ActionId::SceneRecall,
        ActionId::SceneSave,
        // E50 II
        ActionId::SelPress,
        ActionId::BtPairingClear,
    ];

    /// Stable string key for i18n lookups.
    pub const fn key(self) -> &'static str {
        match self {
            ActionId::SceneRecall => "scene_recall",
            ActionId::SceneSave => "scene_save",
            // E50 II
            ActionId::SelPress => "sel_press",
            ActionId::BtPairingClear => "bt_pairing_clear",
        }
    }

    pub fn from_key(key: &str) -> Option<ActionId> {
        ActionId::ALL.into_iter().find(|id| id.key() == key)
    }
}

/// A question a UI asks before a change that cannot be taken back or that is risky (such as fixing the line
/// outputs at full level), in English. The official app's wording where it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm {
    pub title: &'static str,
    pub body: &'static str,
    /// The label of the button that goes ahead.
    pub button: &'static str,
}

/// A disconnect a platform expects after a change: the device drops off USB and comes back (a TOPPING DX1 II
/// waking from standby re-enumerates). The platform does not report it as lost, waits for the same device
/// (vendor and product id, product string) to come back, opens it again and reads its settings
/// ([`Driver::reconnect_after`](crate::Driver::reconnect_after), [`AfterAction::Reconnect`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reconnect {
    /// How long after the change the device may drop off. A disconnect later than that is a real one.
    pub watch_ms: u32,
    /// How long to wait for it to come back before reporting it lost.
    pub timeout_ms: u32,
}

/// What a platform does once an action's requests are sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterAction {
    Nothing,
    /// Reads the settings again ([`Driver::init_requests`](crate::Driver::init_requests)).
    Reread,
    /// Expects the device to drop off USB and come back ([`Reconnect`]).
    Reconnect(Reconnect),
}

/// An action a device offers ([`Driver::actions`](crate::Driver::actions)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionSpec {
    pub id: ActionId,
    /// Default English label.
    pub label: &'static str,
    /// The values to act with, such as the scenes C1–C3, each a button. Empty: one button, value 0.
    pub choices: &'static [Choice],
    /// Asked before every use.
    pub confirm: Option<Confirm>,
    pub after: AfterAction,
}

/// One entry of a [`Section`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionItem {
    Setting(SettingId),
    Action(ActionId),
}

/// A titled group of settings and actions, in the official app's order ([`Driver::sections`](crate::Driver::sections)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section {
    /// Stable key for i18n lookups.
    pub key: &'static str,
    /// Default English title.
    pub label: &'static str,
    /// A note shown under the title, such as the official app's hint for the group. Empty for none.
    pub note: &'static str,
    pub items: &'static [SectionItem],
}

/// Static description of a supported device model.
#[derive(Debug)]
pub struct DeviceModel {
    /// Stable id, `vendor.model`.
    pub id: &'static str,
    pub vendor: &'static str,
    pub name: &'static str,
    /// Tested on a real device (stage L3). `false` for models implemented from official sources only
    /// (stage L2): they work the same, and the UI asks users to report how they behave.
    pub verified: bool,
    /// USB HID ids that select this model.
    pub hid_ids: &'static [HidId],
    /// USB product strings that select this model when the PID is unknown (trimmed, case-insensitive,
    /// whole string): for a device of a vendor in `hid_ids`, or one that `name_filters` accepts.
    pub product_names: &'static [&'static str],
    /// Devices identified by `product_names` alone, for models whose official app identifies them by
    /// product string and whose PIDs are unknown (FiiO). Also offered in the device picker. `&[]` for
    /// models identified by `hid_ids`.
    pub name_filters: &'static [HidFilter],
    pub settings: &'static [SettingSpec],
    /// Parametric EQ, for devices that have one. See [`Driver::eq`].
    pub eq: Option<&'static EqSpec>,
    pub(crate) open: fn() -> Box<dyn Driver>,
}

impl DeviceModel {
    /// Creates a fresh driver with no known device state.
    pub fn open(&self) -> Box<dyn Driver> {
        (self.open)()
    }

    pub fn setting(&self, id: SettingId) -> Option<&'static SettingSpec> {
        self.settings.iter().find(|s| s.id == id)
    }
}

/// A model that dacctl does not support and, from what research found, cannot support for now. Listed so
/// that users see why. It is metadata only: no driver, no USB ids, never in the picker filters, and
/// [`crate::identify`] never returns it.
#[derive(Debug)]
pub struct UnsupportedModel {
    /// Stable id, `vendor.model` like a [`DeviceModel`]'s, and never the id of a supported model.
    pub id: &'static str,
    pub vendor: &'static str,
    pub name: &'static str,
    /// The reason as a label of a few words, such as "Web Serial, not USB HID": the web app shows it under
    /// the name, where about 24 characters fit on a line (at most 32, no full stop). Models with the same
    /// reason share it.
    pub summary: &'static str,
    /// Why it is not supported: a short English text for the UI, one or two sentences.
    pub reason: &'static str,
    /// USB product strings the official app knows the device by (trimmed, case-insensitive, whole
    /// string), so that a device picked by mistake can be told why it doesn't work. `&[]` when unknown.
    pub product_names: &'static [&'static str],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for id in SettingId::ALL {
            assert_eq!(SettingId::from_key(id.key()), Some(id));
        }
        assert_eq!(SettingId::from_key("nope"), None);
    }

    #[test]
    fn range_respects_step() {
        let spec = SettingSpec {
            id: SettingId::Volume,
            label: "Volume",
            kind: SettingKind::Range { min: -10, max: 10, step: 2 },
            unit: Unit::NONE,
        };
        assert!(spec.accepts(-10) && spec.accepts(0) && spec.accepts(10));
        assert!(!spec.accepts(-9) && !spec.accepts(12));
    }
}
