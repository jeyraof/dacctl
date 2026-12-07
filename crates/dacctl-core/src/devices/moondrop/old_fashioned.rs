//! MOONDROP OLD FASHIONED: on-ear headphones whose USB-C cable carries a KTMicro DSP.
//!
//! Spec: `docs/protocols/moondrop/old-fashioned.md`. The protocol is in [`super::ktmicro`].

use crate::driver::Driver;
use crate::eq::EqSpec;
use crate::model::DeviceModel;
use crate::transport::HidId;

use super::VENDOR_ID;
use super::ktmicro::{KTMICRO_EQ, KtmicroDriver, Profile};

/// The official web app's product id for "Old Fashioned" (290).
pub const PRODUCT_ID_OLD_FASHIONED: u16 = 0x0122;

/// The official app's ranges for the protocol (Q from its default minimum of 0.1).
static OLD_FASHIONED_EQ: EqSpec = KTMICRO_EQ;

pub(super) static OLD_FASHIONED_PROFILE: Profile = Profile { model: &OLD_FASHIONED };

fn open_old_fashioned() -> Box<dyn Driver> {
    Box::new(KtmicroDriver::new(&OLD_FASHIONED_PROFILE))
}

/// MOONDROP OLD FASHIONED (`docs/protocols/moondrop/old-fashioned.md`). Named as moondroplab.com's product list
/// spells it.
pub static OLD_FASHIONED: DeviceModel = DeviceModel {
    id: "moondrop.old-fashioned",
    vendor: "MOONDROP",
    name: "OLD FASHIONED",
    verified: false,
    hid_ids: &[HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_OLD_FASHIONED }],
    product_names: &[],
    name_filters: &[],
    settings: &[],
    eq: Some(&OLD_FASHIONED_EQ),
    open: open_old_fashioned,
};
