use std::fmt;

use crate::eq::Eq;
use crate::model::{DeviceModel, SettingId};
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
            Error::NotAllowed { reason, .. } => f.write_str(reason),
        }
    }
}

impl std::error::Error for Error {}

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
}
