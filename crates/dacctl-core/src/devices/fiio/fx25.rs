//! FiiO FX25 (IEM with a DSP Type-C cable). Not checked on a device.
//!
//! Spec: `docs/protocols/fiio/fx25.md`. The protocol is in [`super::hid`]; what the FX25 shares with
//! FiiO's other IEMs and DSP cables is in [`super::dsp_cables`].

use crate::driver::Driver;
use crate::eq::{EqSpec, Limits};
use crate::model::DeviceModel;

use super::dsp_cables;
use super::hid::{EqSwitch, FiioDriver, Profile};

/// The official app's range for the FX25: −12 to +12 dB. Its band count (8) is a guess from the FX17;
/// the driver leaves the EQ alone if the device reports another.
static FX25_EQ: EqSpec = dsp_cables::eq_spec(Limits { min: -12.0, max: 12.0, step: 0.1 });

/// Unlike its siblings, the official app reads the FX25's whole EQ at connect whatever the switch says.
pub(super) static FX25_PROFILE: Profile = dsp_cables::profile(EqSwitch::Toggle);

fn open_fx25() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&FX25, &FX25_PROFILE))
}

/// FiiO FX25 (`docs/protocols/fiio/fx25.md`). PID unknown: found by product string.
pub static FX25: DeviceModel = DeviceModel {
    id: "fiio.fx25",
    vendor: "FiiO",
    name: "FX25",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO FX25"],
    name_filters: super::APP_FILTERS,
    settings: dsp_cables::SETTINGS,
    eq: Some(&FX25_EQ),
    open: open_fx25,
};
