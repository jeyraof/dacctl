//! Fosi Audio devices. They speak Fosi's XMOS HID protocol ([`hid`]); each model is a [`DeviceModel`]
//! with a [`hid::Profile`] for its driver.

pub mod ds3;
pub mod hid;

use crate::model::{DeviceModel, UnsupportedModel};

/// Fosi Audio's USB vendor id for the DS3. TOPPING uses it too, so models claim exact PIDs and names only.
pub const VENDOR_ID: u16 = 0x152A;

/// The PID of the DS3 in UAC 2.0 mode, which the ZH3 also uses. The official app decides by product
/// string first and takes a device with another name as a ZH3, so no model lists it in `hid_ids`.
pub const PRODUCT_ID_SHARED: u16 = 0x889B;

/// Fosi Audio models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &ds3::DS3,
];

/// Why the models below are not supported (official web app, see `docs/protocols/README.md`), and the same
/// as a label.
const PICTURE_TOOL: &str =
    "Its official web app only converts pictures for its screen into files. It sends nothing to the device.";
const PICTURE_TOOL_SUMMARY: &str = "Picture tool only";

/// Fosi Audio models dacctl does not support, with the reason, in the order the web app lists them.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    // The MD3 page of the official app is an image editor; its product string and USB ids are unknown.
    &UnsupportedModel { id: "fosi.md3", vendor: "Fosi Audio", name: "MD3", summary: PICTURE_TOOL_SUMMARY, reason: PICTURE_TOOL, product_names: &[] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{hid_filters, identify};
    use crate::transport::{HidDeviceInfo, HidFilter, HidId};

    fn found(vendor_id: u16, product_id: u16, product_name: &str) -> Option<&'static str> {
        identify(&HidDeviceInfo { vendor_id, product_id, product_name }).map(|m| m.id)
    }

    #[test]
    fn every_model_opens() {
        for model in MODELS {
            assert_eq!(model.vendor, "Fosi Audio", "{}", model.id);
            assert!(!model.open().init_requests().is_empty(), "{}", model.id);
        }
    }

    /// The DS3 in UAC 1.0 mode by its PID; in UAC 2.0 mode by its product string, as the official app
    /// does, since the ZH3 has the same PID.
    #[test]
    fn the_ds3_is_identified_like_the_official_app_does() {
        assert_eq!(found(VENDOR_ID, ds3::PRODUCT_ID_UAC1, ""), Some("fosi.ds3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio DS3"), Some("fosi.ds3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, " fosi ds3 "), Some("fosi.ds3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "DS3"), Some("fosi.ds3"));
        // The shared PID with another name or none is not a DS3 (the official app takes it as a ZH3).
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio ZH3"), None);
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, ""), None);
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio DS3 Pro"), None);
        assert_eq!(found(0x152B, ds3::PRODUCT_ID_UAC1, ""), None);
    }

    #[test]
    fn no_model_claims_the_shared_pid() {
        let shared = HidId { vendor_id: VENDOR_ID, product_id: PRODUCT_ID_SHARED };
        for model in crate::registry::models() {
            assert!(!model.hid_ids.contains(&shared), "{}", model.id);
        }
        assert!(hid_filters().iter().any(|f| f.matches(VENDOR_ID, PRODUCT_ID_SHARED)));
        assert!(ds3::DS3.name_filters.contains(&HidFilter::product(VENDOR_ID, PRODUCT_ID_SHARED)));
    }
}
