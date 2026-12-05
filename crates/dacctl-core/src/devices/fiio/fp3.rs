//! FiiO FP3 (IEM with a DSP Type-C cable). Not checked on a device.
//!
//! Spec: `docs/protocols/fiio/fp3.md`. The protocol is in [`super::hid`]; what the FP3 shares with
//! FiiO's other IEMs and DSP cables is in [`super::dsp_cables`].

use crate::driver::Driver;
use crate::eq::{EqSpec, Limits};
use crate::model::DeviceModel;

use super::dsp_cables;
use super::hid::{EqSwitch, FiioDriver, Profile};

/// The official app's range for the FP3: −24 to +12 dB.
static FP3_EQ: EqSpec = dsp_cables::eq_spec(Limits { min: -24.0, max: 12.0, step: 0.1 });

/// The official app checks the switch before reading anything else (connect pre-check).
pub(super) static FP3_PROFILE: Profile = dsp_cables::profile(EqSwitch::ToggleReadsNeedOn);

fn open_fp3() -> Box<dyn Driver> {
    Box::new(FiioDriver::new(&FP3, &FP3_PROFILE))
}

/// FiiO FP3 (`docs/protocols/fiio/fp3.md`). PID unknown: found by product string.
pub static FP3: DeviceModel = DeviceModel {
    id: "fiio.fp3",
    vendor: "FiiO",
    name: "FP3",
    verified: false,
    hid_ids: &[],
    product_names: &["FIIO FP3"],
    name_filters: super::APP_FILTERS,
    settings: dsp_cables::SETTINGS,
    eq: Some(&FP3_EQ),
    open: open_fp3,
};
