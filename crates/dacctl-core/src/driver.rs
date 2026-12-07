use std::fmt;

use crate::eq::Eq;
// TOPPING PEQ
use crate::eq::{EqEdit, EqEditing, StereoEq};
use crate::model::{ActionId, ActionSpec, Confirm, DeviceModel, Reconnect, Section, SettingId};
use crate::transport::Request;

/// A state change learned from the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Setting {
        id: SettingId,
        value: i32,
    },
    Firmware(String),
    /// The EQ changed, became known, or has nothing to show any more ([`crate::eq::DevicePresets`]).
    /// Read it with [`Driver::eq`].
    Eq,
    /// The device reported something the driver will not work with, such as an EQ band count the model
    /// does not expect. Platforms show it to the user and log it.
    Warning(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The device has no such setting.
    Unsupported(SettingId),
    OutOfRange {
        id: SettingId,
        value: i32,
    },
    /// The setting shares a packet with other settings whose current values are not known yet.
    /// Finish the init requests first.
    NotReady(SettingId),
    /// The device has no EQ.
    NoEq,
    /// The EQ write needs device state that is not known yet. Finish the init requests first.
    EqNotReady,
    /// The EQ is outside what the device accepts.
    InvalidEq(String),
    /// The device would not take this change in its current state.
    NotAllowed {
        id: SettingId,
        reason: &'static str,
    },
    /// The device has no such action.
    UnsupportedAction(ActionId),
    /// The device would not take this action in its current state.
    ActionNotAllowed {
        id: ActionId,
        reason: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unsupported(id) => write!(f, "device has no `{}` setting", id.key()),
            Error::OutOfRange { id, value } => {
                write!(f, "{value} is not a valid value for `{}`", id.key())
            }
            Error::NotReady(id) => {
                write!(f, "current state for `{}` is not known yet", id.key())
            }
            Error::NoEq => write!(f, "device has no EQ"),
            Error::EqNotReady => write!(f, "current EQ state is not known yet"),
            Error::InvalidEq(reason) => write!(f, "invalid EQ: {reason}"),
            Error::NotAllowed { reason, .. } | Error::ActionNotAllowed { reason, .. } => f.write_str(reason),
            Error::UnsupportedAction(id) => write!(f, "device has no `{}` action", id.key()),
        }
    }
}

impl std::error::Error for Error {}

/// Requests a device needs repeated while it is connected, such as a heartbeat its official app sends so
/// that the device keeps the PC session. The core owns no timers: the platform runner sends `requests`
/// every `interval_ms` and asks [`Driver::keepalive`] again each time, stopping when it returns `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keepalive {
    pub interval_ms: u32,
    pub requests: Vec<Request>,
}

/// Protocol state machine for one connected device. Performs no I/O.
pub trait Driver: Send {
    fn model(&self) -> &'static DeviceModel;

    /// Queries to send right after connecting, in order.
    fn init_requests(&self) -> Vec<Request>;

    /// Applies one input report and returns what changed. `report_id` is 0 for unnumbered reports;
    /// `report` excludes the report id. Unknown or malformed reports are ignored.
    fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Vec<Update>;

    /// Queries the driver needs because of what it just learned, such as one per EQ band once the
    /// device has reported how many it has. Platform runners call this after each request they send
    /// (from [`Driver::init_requests`], [`Driver::set`] or [`Driver::set_eq`]) and send what it returns
    /// next, before the remaining requests. A driver may also hand out its queries this way, one at a
    /// time, so that each frame is built just before it is sent.
    fn take_requests(&mut self) -> Vec<Request> {
        Vec::new()
    }

    /// Builds the requests that change one setting. The new value is assumed to apply.
    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error>;

    /// Last known value, or `None` before the device reported it.
    fn value(&self, id: SettingId) -> Option<i32>;

    fn firmware(&self) -> Option<&str>;

    /// Last known EQ, once the device has reported all of it. `None` for devices without EQ.
    fn eq(&self) -> Option<Eq> {
        None
    }

    /// Builds the requests that apply a whole EQ. The new EQ is assumed to apply.
    fn set_eq(&mut self, _eq: &Eq) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }

    /// What to send periodically while connected, for devices whose official app keeps a heartbeat.
    /// Platform runners ask once the init requests are done and again before each send; `None` means
    /// nothing (yet, or any more). Requests the driver queues meanwhile ([`Driver::take_requests`]) go
    /// out after a keepalive like after any other request.
    fn keepalive(&self) -> Option<Keepalive> {
        None
    }

    /// The name a device stores with one of its numbered EQ presets ([`crate::eq::DevicePresets`]), once
    /// read. `None` for devices whose presets have no stored name.
    fn eq_preset_name(&self, _preset: u8) -> Option<String> {
        None
    }

    /// The longest name the device stores for an EQ preset, in bytes of printable ASCII, for devices whose
    /// presets can be renamed ([`Driver::rename_eq_preset`]). `None`: no renaming.
    fn eq_preset_name_max(&self) -> Option<usize> {
        None
    }

    /// Builds the requests that rename an EQ preset. The driver cleans the name up as the official app does
    /// (and reports the name it keeps with [`Driver::eq_preset_name`]).
    fn rename_eq_preset(&mut self, _preset: u8, _name: &str) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }

    /// Whether the device can create EQ presets at all ([`Driver::create_eq_preset`]).
    fn creates_eq_presets(&self) -> bool {
        false
    }

    /// Why a new EQ preset cannot be created now, `None` when it can ([`Driver::create_eq_preset`]).
    fn create_eq_preset_unavailable(&self) -> Option<&'static str> {
        Some("this device does not create EQ presets")
    }

    /// Builds the requests that create a new EQ preset on the device, a copy of the selected one, and select
    /// it.
    fn create_eq_preset(&mut self) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }

    /// An input report as a log compares it with earlier ones to leave out routine traffic: with what changes on
    /// its own zeroed, such as a sequence number and the checksum over it, so that only a real change shows.
    /// `None`: the report as it is (most devices).
    fn log_key(&self, _report_id: u8, _report: &[u8]) -> Option<Vec<u8>> {
        None
    }

    /// One-shot commands the device offers, such as recalling a scene. Empty for most devices.
    fn actions(&self) -> &'static [ActionSpec] {
        &[]
    }

    /// Builds the requests of an action ([`Driver::actions`]) with one of its values.
    fn act(&mut self, id: ActionId, _value: i32) -> Result<Vec<Request>, Error> {
        Err(Error::UnsupportedAction(id))
    }

    /// The settings and actions grouped as the official app groups them, in its order. Empty: one list, in the
    /// model's settings order. Settings no section names follow in a last, untitled group.
    fn sections(&self) -> &'static [Section] {
        &[]
    }

    /// A question to ask before using an action with `value`: its spec's, unless the device's state words it
    /// otherwise.
    fn action_confirmation(&self, id: ActionId, _value: i32) -> Option<&'static Confirm> {
        self.actions().iter().find(|a| a.id == id).and_then(|a| a.confirm.as_ref())
    }

    /// Whether setting `id` to `value` makes the device drop off USB and come back (`None`: it does not). Ask
    /// before [`Driver::set`], which may change the answer. Its requests then do not wait for an answer the
    /// device will not send; the platform expects the disconnect, waits for the same device to come back and
    /// connects again (an action says the same with [`AfterAction::Reconnect`](crate::AfterAction::Reconnect)).
    fn reconnect_after(&self, _id: SettingId, _value: i32) -> Option<Reconnect> {
        None
    }

    /// A question to ask before setting `id` to `value` (a risky change), or `None`.
    fn confirmation(&self, _id: SettingId, _value: i32) -> Option<&'static Confirm> {
        None
    }

    /// Why a setting cannot be changed now (the official app greys it out), or `None` when it can, as far as the
    /// driver knows. [`Driver::set`] refuses the same. A value the device has not reported is a separate matter
    /// ([`Driver::value`]).
    fn unavailable(&self, _id: SettingId) -> Option<&'static str> {
        None
    }

    /// Whether one choice of a setting cannot be chosen now, while the others can (such as the outputs that
    /// include the headphones while the line outputs are fixed at full level).
    fn choice_unavailable(&self, _id: SettingId, _value: i32) -> bool {
        false
    }

    /// Why an action cannot be used now, or `None` when it can.
    fn action_unavailable(&self, _id: ActionId) -> Option<&'static str> {
        None
    }

    /// The value one step up or down from `value`, as the device's own −/+ steps go, for settings whose steps
    /// are not even (a volume in 1 dB steps below −10 dB and 0.5 dB above). `None`: the setting's own `step`.
    fn step(&self, _id: SettingId, _value: i32, _up: bool) -> Option<i32> {
        None
    }

    // TOPPING PEQ: the shared PEQ features of devices whose official editor keeps the left and right channels apart,
    // switches each band on and off, writes as the user edits and deletes presets (docs/architecture.md "EQ 편집").
    // The defaults keep every other device's EQ as it was: one channel, every band on, written with "Apply".

    /// How the device's EQ editor works beyond its [`crate::eq::EqSpec`].
    fn eq_editing(&self) -> EqEditing {
        EqEditing::default()
    }

    /// Why the EQ cannot be written now (the official editor greys it out), or `None` when it can as far as the driver
    /// knows. Writes of the EQ refuse the same.
    fn eq_unavailable(&self) -> Option<&'static str> {
        None
    }

    /// The selected preset with both channels and the bands' switches ([`EqEditing::channels`]), once read. The
    /// default is [`Driver::eq`] on both channels, every band on.
    fn stereo_eq(&self) -> Option<StereoEq> {
        self.eq().map(|eq| StereoEq::linked(&eq))
    }

    /// Builds the requests the official editor sends for edits made in the selected preset ([`EqEditing::live`]), in
    /// order. The edits are assumed to apply. Errors (out of range, device state) send nothing.
    fn live_eq(&mut self, _edits: &[EqEdit]) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }

    /// What the official editor sends a while after the last value it wrote ([`crate::eq::LiveEq::refresh_ms`]), such as a read of
    /// the PEQ state. Empty for none.
    fn live_eq_refresh(&mut self) -> Vec<Request> {
        Vec::new()
    }

    /// Builds the requests that store the selected preset as edited ([`Driver::live_eq`]): the official editor's save,
    /// `select` choosing the preset first (when the user leaves it) or not (the save a while after the last change).
    /// Empty when nothing changed since the preset was read or last stored. Stores to the device's flash.
    fn save_eq(&mut self, _select: bool) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }

    /// Builds the requests that store a whole two-channel EQ into the selected preset, choosing it first (the official
    /// editor's reset). Stores to the device's flash.
    fn set_stereo_eq(&mut self, _eq: &StereoEq) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }

    /// Builds the requests that switch the selected preset between editing its channels apart (`true`) and as one. Going
    /// back to one while the channels differ copies the left channel over the right and stores the preset; ask first.
    fn set_eq_separate(&mut self, _separate: bool) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }

    /// Whether the device can delete EQ presets at all ([`Driver::delete_eq_preset`]).
    fn deletes_eq_presets(&self) -> bool {
        false
    }

    /// Why `preset` cannot be deleted now, `None` when it can.
    fn delete_eq_preset_unavailable(&self, _preset: u8) -> Option<&'static str> {
        Some("this device does not delete EQ presets")
    }

    /// Builds the requests that delete an EQ preset from the device. Ask first: it cannot be taken back.
    fn delete_eq_preset(&mut self, _preset: u8) -> Result<Vec<Request>, Error> {
        Err(Error::NoEq)
    }
}
