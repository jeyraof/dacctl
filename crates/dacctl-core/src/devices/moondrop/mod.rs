//! MOONDROP devices. Those the official web app MOONDROP HUB drives with its "MOONDROP HID" protocol class
//! speak [`hid`]; each model is a [`DeviceModel`] with a [`hid::Profile`] for its driver.
//! Those it drives with its KTMicro register class speak [`ktmicro`], with a [`ktmicro::Profile`].
//! Those whose band frames carry only the band's values (the device computing its coefficients: the MM3A
//! speakers and the Gaming Maestro headsets) speak [`param_hid`], with a [`param_hid::Profile`].

pub mod chu_ii_dsp;
pub mod dawn_pro_2;
pub mod dha15;
pub mod es_combo;
pub mod freedsp_mini;
pub mod freedsp_pro;
pub mod gm01;
pub mod gm01_pro;
pub mod hid;
pub mod ktmicro;
pub mod marigold;
pub mod mm3a;
pub mod moonriver_3;
pub mod old_fashioned;
pub mod param_hid;
pub mod position;
pub mod rays;

use crate::model::{DeviceModel, UnsupportedModel};

/// MOONDROP's USB vendor id (the official web app's default vendor id, 13784).
pub const VENDOR_ID: u16 = 0x35D8;

/// MOONDROP models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &moonriver_3::MOONRIVER_3,
    &dawn_pro_2::DAWN_PRO_2,
    &freedsp_pro::FREEDSP_PRO,
    &freedsp_mini::FREEDSP_MINI,
    &dha15::DHA15,
    &rays::RAYS,
    &marigold::MARIGOLD,
    &position::POSITION,
    &es_combo::ES_COMBO,
    &chu_ii_dsp::CHU_II_DSP,
    &old_fashioned::OLD_FASHIONED,
    &mm3a::MM3A,
    &gm01_pro::GM01_PRO,
    &gm01::GM01,
];

/// MOONDROP models dacctl does not support, with the reason, in the order the web app lists them. None yet;
/// the list is kept so that models found unsupportable can be added one per line.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SettingId;

    /// Opening checks that a model's settings and EQ agree with its profile (debug builds), and every model
    /// reads something at connect.
    #[test]
    fn every_model_opens() {
        for model in MODELS {
            assert_eq!(model.vendor, "MOONDROP", "{}", model.id);
            assert!(model.id.starts_with("moondrop."), "{}", model.id);
            assert!(!model.verified, "{}: no MOONDROP model has been checked on a device yet", model.id);
            assert!(model.hid_ids.iter().all(|h| h.vendor_id == VENDOR_ID), "{}", model.id);
            let driver = model.open();
            assert!(!driver.init_requests().is_empty(), "{}", model.id);
            let spec = model.eq.expect("every MOONDROP model has a PEQ");
            assert_eq!(spec.default_bands.len(), spec.bands, "{}", model.id);
            assert_eq!(spec.device_presets.is_some(), model.setting(SettingId::EqPreset).is_some(), "{}", model.id);
        }
    }
}
