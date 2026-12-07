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
}

impl SettingId {
    pub const ALL: [SettingId; 43] = [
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
        }
    }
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
