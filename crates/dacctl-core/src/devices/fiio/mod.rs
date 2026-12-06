//! FiiO devices, and JadeAudio's and SNOWSKY's that the official FiiO app controls. They speak the FiiO
//! HID protocol ([`hid`]); each model is a [`DeviceModel`] with a [`hid::Profile`] for its driver.

pub mod btr25;
pub mod hid;
#[cfg(test)]
pub(crate) mod testing;
// Model files of the groups being added, each group under its own comment.
// fiio-legacy-dongles
pub mod btr13;
pub mod btr17;
pub mod ka15;
pub mod ka17;
// snowsky-jade-legacy
pub mod jadeaudio_ja11;
pub mod jadeaudio_jiezi;
mod snowsky_jade;
pub mod snowsky_melody;
pub mod snowsky_retro_nano;
pub mod snowsky_tiny_a;
pub mod snowsky_tiny_b;
// fiio-dsp-cables
mod dsp_cables;
pub mod fp3;
pub mod fx17;
pub mod fx25;
pub mod ls_tc2;
pub mod oak_nano;
// fiio-desktop-legacy
pub mod air_amp;
pub mod br15_r2r;
mod desktop;
pub mod k13;
pub mod k13_r2r;
// fiio-adapter-hid
pub mod btr15;
pub mod btr19;
pub mod qx11;
pub mod qx13;

use crate::model::DeviceModel;
use crate::transport::{HidFilter, HidId};

/// FiiO's USB vendor id.
pub const VENDOR_ID: u16 = 0x2972;

/// The official FiiO Control app's device picker filters (app 4.5.2), without the two devices of its list
/// that dacctl must never open ([`NEVER_OPEN`]). The official app tells models apart by USB product string
/// only, so models whose PIDs are unknown use these as `name_filters`. Which products use the WalkPlay
/// (`3302:3BC0`…`3BC2`) and CSR (`0A12:4007`) ids is unknown.
pub const APP_FILTERS: &[HidFilter] = &[
    HidFilter::vendor(VENDOR_ID),
    HidFilter::product(0x3302, 0x3BC0),
    HidFilter::product(0x3302, 0x3BC1),
    HidFilter::product(0x3302, 0x3BC2),
    HidFilter::product(0x0A12, 0x4007),
];

/// Devices the official app also lists that are not control interfaces: the firmware bootloader its
/// updater writes firmware to (`0666:0888`), and the serial device of its firmware repair page
/// (`31B2:FFF8`). No model may claim them, and the registry never identifies them.
pub const NEVER_OPEN: &[HidId] =
    &[HidId { vendor_id: 0x0666, product_id: 0x0888 }, HidId { vendor_id: 0x31B2, product_id: 0xFFF8 }];

/// FiiO models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines. Each group of models adds its
// lines under its own comment.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &btr25::BTR25,
    // fiio-legacy-dongles
    &ka17::KA17,
    &ka15::KA15,
    &btr13::BTR13,
    &btr17::BTR17,
    // snowsky-jade-legacy
    &snowsky_melody::MELODY,
    &snowsky_tiny_a::TINY_A,
    &snowsky_tiny_b::TINY_B,
    &snowsky_retro_nano::RETRO_NANO,
    &jadeaudio_jiezi::JIEZI,
    &jadeaudio_ja11::JA11,
    // fiio-dsp-cables
    &fx17::FX17,
    &fp3::FP3,
    &ls_tc2::LS_TC2,
    &oak_nano::OAK_NANO,
    &fx25::FX25,
    // fiio-desktop-legacy
    &k13::K13,
    &k13_r2r::K13_R2R,
    &br15_r2r::BR15_R2R,
    &air_amp::AIR_AMP,
    // fiio-adapter-hid
    &btr19::BTR19,
    &btr15::BTR15,
    &qx13::QX13,
    &qx11::QX11,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SettingId;

    #[test]
    fn app_filters_leave_out_the_bootloader_and_repair_device() {
        for id in NEVER_OPEN {
            assert!(!APP_FILTERS.iter().any(|f| f.matches(id.vendor_id, id.product_id)));
        }
    }

    /// Opening checks that a model's settings agree with its profile (debug builds), and every model
    /// reads something at connect.
    #[test]
    fn every_model_opens() {
        for model in MODELS {
            assert_eq!(model.vendor, "FiiO", "{}", model.id);
            let driver = model.open();
            assert!(!driver.init_requests().is_empty(), "{}", model.id);
            if let Some(spec) = model.eq {
                assert_eq!(spec.default_bands.len(), spec.bands, "{}", model.id);
                assert!(spec.device_presets.is_some(), "{}: FiiO devices keep their presets", model.id);
                assert!(model.setting(SettingId::EqPreset).is_some(), "{}", model.id);
            }
        }
    }
}
