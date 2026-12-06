//! MOONDROP CHU II DSP (the official web app's "Chu2 DSP"): the CHU II in-ear monitors with a USB-C DSP cable.
//!
//! Spec: `docs/protocols/moondrop/chu-ii-dsp.md`. The protocol is in [`super::ktmicro`].

use crate::driver::Driver;
use crate::eq::{EqSpec, Limits};
use crate::model::DeviceModel;
use crate::transport::HidFilter;

use super::ktmicro::{KTMICRO_EQ, KtmicroDriver, Profile};

/// The vendor id the official web app lists for "Chu2 DSP" (12722): KTMicro's, not MOONDROP's.
pub const VENDOR_ID_KTMICRO: u16 = 0x31B2;
/// The official web app's product id for "Chu2 DSP" (275). A generic KTMicro KT0211L id that other brands'
/// devices report too, so it does not identify the model alone.
pub const PRODUCT_ID_CHU_II_DSP: u16 = 0x0113;

/// The official app's ranges for the protocol, with its Q minimum of 0.2 for this model.
static CHU_II_DSP_EQ: EqSpec = EqSpec { q: Limits { min: 0.2, ..KTMICRO_EQ.q }, ..KTMICRO_EQ };

pub(super) static CHU_II_DSP_PROFILE: Profile = Profile { model: &CHU_II_DSP };

fn open_chu_ii_dsp() -> Box<dyn Driver> {
    Box::new(KtmicroDriver::new(&CHU_II_DSP_PROFILE))
}

/// MOONDROP CHU II DSP (`docs/protocols/moondrop/chu-ii-dsp.md`). Named after moondroplab.com's "CHU II" and
/// the "DSP" that retailers and MOONDROP's Japanese distributor add for this version; moondroplab.com has no page
/// for it.
///
/// Identified only by the product string "Chu2 DSP" under its USB ids: the official app takes every
/// `0x31B2:0x0113` device for this model, but other brands' KTMicro devices report the same ids. The product
/// string comes from devicePEQ (community, unconfirmed); a device that reports another one is not identified.
pub static CHU_II_DSP: DeviceModel = DeviceModel {
    id: "moondrop.chu-ii-dsp",
    vendor: "MOONDROP",
    name: "CHU II DSP",
    verified: false,
    hid_ids: &[],
    product_names: &["Chu2 DSP"],
    name_filters: &[HidFilter::product(VENDOR_ID_KTMICRO, PRODUCT_ID_CHU_II_DSP)],
    settings: &[],
    eq: Some(&CHU_II_DSP_EQ),
    open: open_chu_ii_dsp,
};
