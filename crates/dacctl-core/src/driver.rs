use std::fmt;

use crate::model::{DeviceModel, SettingId};
use crate::transport::Request;

/// A state change learned from the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Setting { id: SettingId, value: i32 },
    Firmware(String),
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

    /// Builds the requests that change one setting. The new value is assumed to apply.
    fn set(&mut self, id: SettingId, value: i32) -> Result<Vec<Request>, Error>;

    /// Last known value, or `None` before the device reported it.
    fn value(&self, id: SettingId) -> Option<i32>;

    fn firmware(&self) -> Option<&str>;
}
