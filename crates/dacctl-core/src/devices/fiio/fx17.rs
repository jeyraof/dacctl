//! FiiO FX17 (IEM with a DSP Type-C cable). Not checked on a device.
//!
//! Spec: `docs/protocols/fiio/fx17.md`. The protocol is in [`super::hid`]; what the FX17 shares with
//! FiiO's other IEMs and DSP cables is in [`super::dsp_cables`].

use crate::driver::Driver;
use crate::eq::{EqSpec, Limits};
use crate::model::DeviceModel;

use super::dsp_cables;
use super::hid::{EqSwitch, FiioDriver, Profile};

/// The official app's range for the FX17: −24 to +12 dB. The official app currently offers all seven
/// filter types for it, but its changelog once added a filter list for the FX17, FP3 and LS-TC2, and the
/// siblings' lists are peaking and shelves only, so dacctl offers those three.
static FX17_EQ: EqSpec = dsp_cables::eq_spec(Limits { min: -24.0, max: 12.0, step: 0.1 });

/// The official app checks the switch before reading anything else (connect pre-check).
pub(super) static FX17_PROFILE: Profile = dsp_cables::profile(EqSwitch::ToggleReadsNeedOn);

fn open_fx17() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&FX17, &FX17_PROFILE))
}

/// FiiO FX17 (`docs/protocols/fiio/fx17.md`). PID unknown: found by product string.
pub static FX17: DeviceModel = DeviceModel {
    id: "fiio.fx17",
    vendor: "FiiO",
    name: "FX17",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO FX17"],
    name_filters: super::APP_FILTERS,
    settings: dsp_cables::SETTINGS,
    eq: Some(&FX17_EQ),
    open: open_fx17,
};
