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

use crate::model::{DeviceModel, UnsupportedModel};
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

/// Why the models below are not supported (official app 4.5.2, see `docs/protocols/README.md`), and the same
/// as labels.
const WEB_SERIAL: &str = "Its official app controls it over Web Serial, not USB HID, which is all DACctl speaks.";
const BLUETOOTH: &str =
    "A USB Bluetooth transmitter with no EQ. Its app only sets Bluetooth options, via commands DACctl doesn't send.";
const GAMING: &str = "A gaming EQ with game and cinema presets and effects that DACctl can't represent yet.";
const WEB_SERIAL_SUMMARY: &str = "Web Serial, not USB HID";
const BLUETOOTH_SUMMARY: &str = "Bluetooth settings only";
const GAMING_SUMMARY: &str = "Gaming EQ unsupported";

const fn unsupported(
    id: &'static str,
    name: &'static str,
    product_names: &'static [&'static str],
    summary: &'static str,
    reason: &'static str,
) -> UnsupportedModel {
    UnsupportedModel { id, vendor: "FiiO", name, summary, reason, product_names }
}

/// Products the official app knows (FiiO's, JadeAudio's and SNOWSKY's) that dacctl does not support, with
/// the reason, in the order the web app lists them. Product strings are the official app's. Products the
/// app offers only in its beta, without public product information, are left out.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    &unsupported("fiio.k15", "K15", &["FIIO K15"], WEB_SERIAL_SUMMARY, WEB_SERIAL),
    &unsupported("fiio.k17", "K17", &["FIIO K17"], WEB_SERIAL_SUMMARY, WEB_SERIAL),
    &unsupported("fiio.k17-r2r", "K17 R2R", &["FIIO K17 R2R"], WEB_SERIAL_SUMMARY, WEB_SERIAL),
    &unsupported("fiio.k19", "K19", &["FIIO K19"], WEB_SERIAL_SUMMARY, WEB_SERIAL),
    &unsupported("fiio.bt11", "BT11", &["FIIO BT11"], BLUETOOTH_SUMMARY, BLUETOOTH),
    &unsupported("fiio.air-link", "Air Link", &["FIIO Air Link"], BLUETOOTH_SUMMARY, BLUETOOTH),
    &unsupported("fiio.fg3", "FG3", &["FIIO FG3"], GAMING_SUMMARY, GAMING),
    &unsupported("fiio.jd1-gaming", "JD1 GAMING", &["FIIO JD1 GAMING"], GAMING_SUMMARY, GAMING),
    &unsupported("fiio.game-engine", "GAME ENGINE", &["FIIO GAME ENGINE"], GAMING_SUMMARY, GAMING),
    &unsupported("fiio.game-engine-mini", "GAME ENGINE MINI", &["FIIO GAME ENGINE MINI"], GAMING_SUMMARY, GAMING),
    &unsupported("fiio.snowsky-mage", "SNOWSKY MAGE", &["SNOWSKY MAGE"], GAMING_SUMMARY, GAMING),
    &unsupported("fiio.kg13", "KG13", &["FIIO KG13"], GAMING_SUMMARY, GAMING),
    // The QX11 in game mode (PID `0x4014`). In hi-fi mode it is a supported model, which claims that PID.
    &unsupported("fiio.qx11-game", "QX11 (game mode)", &["FIIO QX11"], GAMING_SUMMARY, GAMING),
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
