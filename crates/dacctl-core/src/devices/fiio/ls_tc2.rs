//! FiiO LS-TC2 (headphone cable with a DSP Type-C plug). Not checked on a device.
//!
//! Spec: `docs/protocols/fiio/ls-tc2.md`. The protocol is in [`super::hid`]; what the LS-TC2 shares
//! with FiiO's other IEMs and DSP cables is in [`super::dsp_cables`].

use crate::driver::Driver;
use crate::eq::{EqSpec, Limits};
use crate::model::DeviceModel;

use super::dsp_cables;
use super::hid::{EqSwitch, FiioDriver, Profile};

/// The official app's range for the LS-TC2: −12 to +12 dB.
static LS_TC2_EQ: EqSpec = dsp_cables::eq_spec(Limits { min: -12.0, max: 12.0, step: 0.1 });

/// The official app checks the switch before reading anything else (connect pre-check).
pub(super) static LS_TC2_PROFILE: Profile = dsp_cables::profile(EqSwitch::ToggleReadsNeedOn);

fn open_ls_tc2() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&LS_TC2, &LS_TC2_PROFILE))
}

/// FiiO LS-TC2 (`docs/protocols/fiio/ls-tc2.md`). PID unknown: found by product string. The official
/// app also takes a device named exactly `FIIO DSP Audio` for an LS-TC2.
pub static LS_TC2: DeviceModel = DeviceModel {
    id: "fiio.ls-tc2",
    vendor: "FiiO",
    name: "LS-TC2",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO LS-TC2", "FIIO DSP Audio"],
    name_filters: super::APP_FILTERS,
    settings: dsp_cables::SETTINGS,
    eq: Some(&LS_TC2_EQ),
    open: open_ls_tc2,
};
