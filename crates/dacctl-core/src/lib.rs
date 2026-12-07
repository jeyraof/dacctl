//! Transport-agnostic (sans-IO) protocol core for dacctl.
//!
//! This crate never performs I/O, never blocks, never spawns tasks and owns no timers.
//! It only turns user intent into bytes and incoming bytes into state, so every platform
//! (WebHID in the browser, hidapi on desktop, USB host APIs on mobile) can reuse it unchanged.
//!
//! A platform runner does three things:
//!
//! 1. Identify the connected device with [`identify`] and open a [`Driver`] for it.
//! 2. Send every [`Request`] the driver returns, one at a time. When a request expects a reply,
//!    wait up to [`Request::timeout_ms`] for an input report that [`Request::is_reply`] accepts,
//!    and resend it up to [`Request::retries`] times. Then wait [`Request::settle_ms`] before the next one,
//!    and send whatever [`Driver::take_requests`] returns before the remaining requests.
//!    [`Packet::HidOutputPadded`] data is zero-padded to the device's output report length first.
//!    When the reply is a feature report ([`Request::feature_report_id`]), read that feature report after
//!    sending, again until [`Request::is_reply`] accepts it or the timeout passes, and pass each read,
//!    without its report id prefix ([`Request::feature_data`]), to [`Driver::handle_input`].
//! 3. Pass **every** input report, with its report id, to [`Driver::handle_input`], whether or not a
//!    request is waiting.
//! 4. Once the init requests are done, send what [`Driver::keepalive`] returns every
//!    [`Keepalive::interval_ms`] for as long as it returns something (a heartbeat some devices need).
//!
//! ```
//! use dacctl_core::{identify, HidDeviceInfo, SettingId, Update};
//!
//! let info = HidDeviceInfo { vendor_id: 0x2FC6, product_id: 0x6011, product_name: "iBasso DC-Tonfa" };
//! let model = identify(&info).expect("known device");
//! let mut driver = model.open();
//!
//! for request in driver.init_requests() {
//!     // Platform: send `request.packet`, then wait for a report where `request.is_reply(report)`.
//!     let _ = request;
//! }
//!
//! // A reply to the codec-group query arrives (S/PDIF off, balance centre, gain low).
//! let updates = driver.handle_input(0, &[0x60, 0, 0, 0, 0, 10, 0, 0]);
//! assert!(updates.contains(&Update::Setting { id: SettingId::Gain, value: 0 }));
//!
//! // Switching the gain rewrites the whole group with the other fields preserved.
//! let requests = driver.set(SettingId::Gain, 1).unwrap();
//! assert_eq!(requests[0].packet.data(), &[0x19, 0x30, 0xCF, 0x00, 0x00, 0x0A, 0x01, 0x00]);
//! ```
//!
//! Protocol details live in `docs/protocols/`; this crate implements them.

pub mod devices;
mod driver;
pub mod eq;
mod model;
mod registry;
mod transport;

pub use driver::{Driver, Error, Keepalive, Update};
pub use eq::{DevicePresets, Eq, EqBand, EqPreset, EqSpec, FilterType};
pub use model::{
    ActionId, ActionSpec, AfterAction, Choice, Confirm, DeviceModel, Reconnect, Section, SectionItem, SettingId,
    SettingKind, SettingSpec, Status, Unit, UnsupportedModel,
};
pub use registry::{hid_filters, identify, identify_unsupported, models, unsupported};
pub use transport::{HidDeviceInfo, HidFilter, HidId, Packet, ReplyMatch, Request};
