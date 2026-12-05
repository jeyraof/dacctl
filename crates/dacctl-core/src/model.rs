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
    Gain,
    DigitalFilter,
    DsdFilter,
    PcmTrim,
    /// Matches PCM loudness to DSD. `1` lowers PCM to the DSD reference level.
    PcmDsdVolumeMatch,
    /// Coaxial S/PDIF output.
    CoaxialOutput,
    /// `1` ignores the device's volume keys or knob while its screen is off.
    ScreenOffKeyLock,
    ScreenRotation,
    ScreenTimeout,
    /// Microphone input gain in dB.
    MicGain,
    /// `1` turns the device's EQ on.
    EqEnabled,
    /// The device's selected EQ preset, for devices that keep presets in numbered slots.
    EqPreset,
}

impl SettingId {
    pub const ALL: [SettingId; 14] = [
        SettingId::Volume,
        SettingId::Balance,
        SettingId::Gain,
        SettingId::DigitalFilter,
        SettingId::DsdFilter,
        SettingId::PcmTrim,
        SettingId::PcmDsdVolumeMatch,
        SettingId::CoaxialOutput,
        SettingId::ScreenOffKeyLock,
        SettingId::ScreenRotation,
        SettingId::ScreenTimeout,
        SettingId::MicGain,
        SettingId::EqEnabled,
        SettingId::EqPreset,
    ];

    /// Stable string key for serialization, presets and i18n lookups.
    pub const fn key(self) -> &'static str {
        match self {
            SettingId::Volume => "volume",
            SettingId::Balance => "balance",
            SettingId::Gain => "gain",
            SettingId::DigitalFilter => "digital_filter",
            SettingId::DsdFilter => "dsd_filter",
            SettingId::PcmTrim => "pcm_trim",
            SettingId::PcmDsdVolumeMatch => "pcm_dsd_volume_match",
            SettingId::CoaxialOutput => "coaxial_output",
            SettingId::ScreenOffKeyLock => "screen_off_key_lock",
            SettingId::ScreenRotation => "screen_rotation",
            SettingId::ScreenTimeout => "screen_timeout",
            SettingId::MicGain => "mic_gain",
            SettingId::EqEnabled => "eq_enabled",
            SettingId::EqPreset => "eq_preset",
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
