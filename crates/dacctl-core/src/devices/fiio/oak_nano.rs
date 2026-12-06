//! FiiO OAK NANO (IEM with a DSP Type-C cable; called FD17 in earlier versions of the official app).
//! Not checked on a device.
//!
//! Spec: `docs/protocols/fiio/oak-nano.md`. The protocol is in [`super::hid`]; what the OAK NANO shares
//! with FiiO's other IEMs and DSP cables is in [`super::dsp_cables`].

use crate::driver::Driver;
use crate::eq::{EqSpec, Limits};
use crate::model::DeviceModel;

use super::dsp_cables;
use super::hid::{EqSwitch, FiioDriver, Profile};

/// The official app's range for the OAK NANO: −24 to +12 dB.
static OAK_NANO_EQ: EqSpec = dsp_cables::eq_spec(Limits { min: -24.0, max: 12.0, step: 0.1 });

/// The official app checks the switch before reading anything else: per its changelog, an OAK NANO
/// does not answer commands while its EQ is off.
pub(super) static OAK_NANO_PROFILE: Profile = dsp_cables::profile(EqSwitch::ToggleReadsNeedOn);

fn open_oak_nano() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&OAK_NANO, &OAK_NANO_PROFILE))
}

/// FiiO OAK NANO (`docs/protocols/fiio/oak-nano.md`). PID unknown: found by product string. The official
/// app also takes names that contain `OAK NANO`, such as `FIIO OAK NANO` (devicePEQ's guess).
pub static OAK_NANO: DeviceModel = DeviceModel {
    id: "fiio.oak-nano",
    vendor: "FiiO",
    name: "OAK NANO",
    verified: false,
    hid_ids: &[],
    product_names: &["OAK NANO", "FIIO OAK NANO"],
    name_filters: super::APP_FILTERS,
    settings: dsp_cables::SETTINGS,
    eq: Some(&OAK_NANO_EQ),
    open: open_oak_nano,
};
