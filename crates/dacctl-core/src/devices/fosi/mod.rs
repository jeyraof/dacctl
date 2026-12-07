//! Fosi Audio devices. They speak Fosi's XMOS HID protocol ([`hid`]); each model is a [`DeviceModel`]
//! with a [`hid::Profile`] for its driver.

pub mod c1;
pub mod ds3;
pub mod hid;
pub mod zh;
pub mod zh1;
pub mod zh3;

use crate::model::{DeviceModel, UnsupportedModel};

/// Fosi Audio's USB vendor id for most models. It is Thesycon's (the USB audio stack of many XMOS-based
/// DACs, TOPPING's among them), so models claim exact PIDs and names only, and the device picker asks for
/// those products only (`registry.rs` `SHARED_VENDORS`, `docs/protocols/fosi/hid.md`).
pub const VENDOR_ID: u16 = 0x152A;

/// The PID of the DS3 in UAC 2.0 mode, which the ZH3 also uses. The official app decides by product
/// string first and takes a device with another name as a ZH3, so no model lists it in `hid_ids`.
pub const PRODUCT_ID_SHARED: u16 = 0x889B;

/// Fosi Audio models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &ds3::DS3,
    &c1::C1,
    &zh3::ZH3,
    &zh1::ZH1,
];

/// Why the models below are not supported (official web app, see `docs/protocols/README.md`), and the same
/// as a label.
const PICTURE_TOOL: &str =
    "Its official web app only converts pictures for its screen into files. It sends nothing to the device.";
const PICTURE_TOOL_SUMMARY: &str = "Picture tool only";
const C3_MODES: &str =
    "Its official app sets no volume or gain. Its EQ and mic switches depend on modes that reconnect it.";
const C3_MODES_SUMMARY: &str = "Controls vary by mode";

/// Fosi Audio models dacctl does not support, with the reason, in the order the web app lists them.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    // The MD3 page of the official app is an image editor; its product string and USB ids are unknown.
    &UnsupportedModel { id: "fosi.md3", vendor: "Fosi Audio", name: "MD3", summary: PICTURE_TOOL_SUMMARY, reason: PICTURE_TOOL, product_names: &[] },
    // The official app drives the C3 with three pages by firmware; see `docs/protocols/fosi/hid.md` ("C3").
    &UnsupportedModel { id: "fosi.c3", vendor: "Fosi Audio", name: "C3", summary: C3_MODES_SUMMARY, reason: C3_MODES, product_names: &["Fosi Audio C3", "Fosi C3", "C3"] },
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
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio ZH3"), Some("fosi.zh3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, ""), None);
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio DS3 Pro"), None);
        assert_eq!(found(0x152B, ds3::PRODUCT_ID_UAC1, ""), None);
    }

    /// The C1 by its four USB ids, and by its product strings under its vendor ids; the C3's ids and names
    /// select nothing.
    #[test]
    fn the_c1_is_identified_and_the_c3_is_not() {
        for vendor_id in [VENDOR_ID, c1::VENDOR_ID_ALT] {
            for product_id in c1::PRODUCT_IDS {
                assert_eq!(found(vendor_id, product_id, ""), Some("fosi.c1"));
            }
            assert_eq!(found(vendor_id, 0x7777, " fosi stepsense c1 "), Some("fosi.c1"));
            // The C3's PIDs in the official app (`20C1` and `21C1` are not the C1's).
            for product_id in [0x889C, 0x26C3, 0x20C1, 0x21C1, 0x8D77, 0x27C3, 0x8977] {
                assert_eq!(found(vendor_id, product_id, ""), None);
                assert_eq!(found(vendor_id, product_id, "Fosi Audio C3"), None);
            }
        }
        let c3 = HidDeviceInfo { vendor_id: c1::VENDOR_ID_ALT, product_id: 0x26C3, product_name: "Fosi Audio C3" };
        assert_eq!(crate::registry::identify_unsupported(&c3).map(|m| m.id), Some("fosi.c3"));
        for product_id in c1::PRODUCT_IDS {
            assert!(hid_filters().contains(&HidFilter::product(c1::VENDOR_ID_ALT, product_id)));
        }
    }

    /// The official app asks the browser for every device with its two vendor usage pages, whatever the
    /// vendor. dacctl asks only for the products its models name: `0x152A` is Thesycon's and other brands'
    /// DACs use it too (`docs/protocols/fosi/hid.md`).
    #[test]
    fn the_picker_asks_for_fosi_products_only() {
        let filters = hid_filters();
        for vendor_id in [VENDOR_ID, c1::VENDOR_ID_ALT] {
            assert!(!filters.contains(&HidFilter::vendor(vendor_id)));
        }
        for model in MODELS {
            for &HidId { vendor_id, product_id } in model.hid_ids {
                assert!(filters.contains(&HidFilter::product(vendor_id, product_id)), "{}", model.id);
            }
            for f in model.name_filters {
                assert!(f.product_id.is_some() && filters.contains(f), "{}", model.id);
            }
        }
        // Other products of these vendors are not offered.
        assert!(!filters.iter().any(|f| f.matches(VENDOR_ID, 0x7777) || f.matches(c1::VENDOR_ID_ALT, 0x7777)));
    }

    /// The ZH3 by its product string on the shared PID; a DS3 name stays a DS3, and no name is neither (the
    /// official app would take it as a ZH3).
    #[test]
    fn the_zh3_is_identified_by_name_on_the_shared_pid() {
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio ZH3"), Some("fosi.zh3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, " fosi zh3 "), Some("fosi.zh3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "ZH3"), Some("fosi.zh3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio DS3"), Some("fosi.ds3"));
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, ""), None);
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "Fosi Audio ZH3 Pro"), None);
        assert_eq!(found(VENDOR_ID, PRODUCT_ID_SHARED, "USB Audio"), None);
        assert!(zh3::ZH3.name_filters.contains(&HidFilter::product(VENDOR_ID, PRODUCT_ID_SHARED)));
    }

    #[test]
    fn the_zh1_is_identified_by_its_pids() {
        assert_eq!(found(VENDOR_ID, zh1::PRODUCT_ID_UAC1, ""), Some("fosi.zh1"));
        assert_eq!(found(VENDOR_ID, zh1::PRODUCT_ID_UAC2, "Fosi Audio ZH1"), Some("fosi.zh1"));
        assert_eq!(found(0x152B, zh1::PRODUCT_ID_UAC2, ""), None);
        assert!(hid_filters().iter().any(|f| f.matches(VENDOR_ID, zh1::PRODUCT_ID_UAC1)));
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
