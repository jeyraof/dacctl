//! TOPPING devices that the official TOPPING Home WEB app controls on `152A:8750`. They speak the TOPPING
//! HID protocol ([`hid`]); models that keep PEQ configs share [`peq`]. Each model file defines its
//! [`DeviceModel`] and its driver.
//!
//! The official app opens every device of VID `0x152A` and tells models apart by USB product string: many
//! models share PID `0x8750`, and `0x152A` is Thesycon's VID, used by other brands too. dacctl's picker
//! asks for `152A:8750` only ([`APP_FILTER`]), and a model is identified by its `product_names`, matched as
//! the official app does ([`identify_by_name`]).

pub mod d900;
pub mod dx1_ii;
pub mod dx5_ii;
pub mod dx9_discrete;
pub mod e50_ii;
pub mod hid;
pub mod peq;
#[cfg(test)]
pub(crate) mod testing;

use crate::model::{DeviceModel, UnsupportedModel};
use crate::transport::{HidDeviceInfo, HidFilter};

/// USB vendor id the official app asks the browser for (Thesycon's, shared with other brands).
pub const VENDOR_ID: u16 = 0x152A;
/// USB product id shared by the DX1 II, DX5 II, E50 II, DX9 Discrete, D900 and other TOPPING models
/// (official app). `0x8752` (E2x2) and `0x8754` (E4x4) are audio interfaces, left out.
pub const PRODUCT_ID: u16 = 0x8750;

/// The picker filter and `name_filters` of every TOPPING model.
pub const APP_FILTER: HidFilter = HidFilter::product(VENDOR_ID, PRODUCT_ID);

/// TOPPING models, in the order the web app lists them. The registry picks this list up.
///
/// `product_names` are the official app's patterns, compared with [`hid::product_key`] of the device's
/// product string: the key contains the pattern, or ends with it when the pattern ends in `$`
/// ([`hid::key_matches`]). For example the DX5 II's `["DX52", "DX5II", "DX5"]`, the E50 II's `["E50II$"]`.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    &dx1_ii::DX1_II,
    &dx5_ii::DX5_II,
    &e50_ii::E50_II,
    &d900::D900,
    &dx9_discrete::DX9_DISCRETE,
];

/// TOPPING models dacctl does not support, with the reason.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
];

/// The TOPPING model of a `152A:8750` device whose product string matches one of the model's
/// `product_names` patterns, normalised as the official app's profiles do ([`hid::product_key`]) or as
/// its model codes do ([`hid::alnum_key`]). When several models match, the longest matching pattern wins (then the
/// earlier model), so that a short pattern such as the DX5 II's `DX5` never takes a name another model's
/// pattern describes better; the official app gets the same by checking E50 II before DX5 II. The
/// registry asks this after USB ids and whole product strings.
pub(crate) fn identify_by_name(info: &HidDeviceInfo) -> Option<&'static DeviceModel> {
    if !APP_FILTER.matches(info.vendor_id, info.product_id) {
        return None;
    }
    let keys = [hid::product_key(info.product_name), hid::alnum_key(info.product_name)];
    let mut found: Option<(&'static DeviceModel, usize)> = None;
    for &model in MODELS {
        let matches = |p: &&&str| keys.iter().any(|k| hid::key_matches(k, p));
        let longest = model.product_names.iter().filter(matches).map(|p| p.len()).max();
        if let Some(len) = longest
            && found.is_none_or(|(_, l)| len > l)
        {
            found = Some((model, len));
        }
    }
    found.map(|(model, _)| model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(product_id: u16, product_name: &str) -> HidDeviceInfo<'_> {
        HidDeviceInfo { vendor_id: VENDOR_ID, product_id, product_name }
    }

    /// Every model opens, reads something at connect and is a TOPPING model on the shared PID.
    #[test]
    fn every_model_opens() {
        for model in MODELS {
            assert_eq!(model.vendor, "TOPPING", "{}", model.id);
            assert!(model.id.starts_with("topping."), "{}", model.id);
            assert_eq!(model.name_filters, &[APP_FILTER], "{}", model.id);
            assert!(model.hid_ids.is_empty(), "{}: the PID is shared, so models go by name", model.id);
            assert!(!model.product_names.is_empty(), "{}", model.id);
            assert!(!model.open().init_requests().is_empty(), "{}", model.id);
            if let Some(spec) = model.eq {
                assert_eq!(spec.default_bands.len(), spec.bands, "{}", model.id);
            }
        }
    }

    #[test]
    fn identifies_by_the_official_name_rules() {
        let found = |pid, name| identify_by_name(&info(pid, name)).map(|m| m.id);
        for name in ["DX5 II", "TOPPING DX5 II", "TOPPING DX5Ⅱ", "dx5ii", "DX52", "TOPPING-DX5"] {
            assert_eq!(found(PRODUCT_ID, name), Some("topping.dx5-ii"), "{name}");
        }
        for name in ["DX9 Discrete", "TOPPING DX9 Discrete", "TOPPING DX9-Discrete", "DX9D", "dx9d"] {
            assert_eq!(found(PRODUCT_ID, name), Some("topping.dx9-discrete"), "{name}");
        }
        // The DX9 (not Discrete) is not one of the official app's models.
        assert_eq!(found(PRODUCT_ID, "TOPPING DX9"), None);
        // Another PID, another vendor, or another model's name.
        assert_eq!(found(0x8752, "DX5 II"), None);
        assert!(
            identify_by_name(&HidDeviceInfo { vendor_id: 0x1234, product_id: PRODUCT_ID, product_name: "DX5 II" })
                .is_none()
        );
        for name in ["E50 II", "TOPPING E50 II", "TOPPING E50Ⅱ", "e50ii", "TOPPING-E50-II"] {
            assert_eq!(found(PRODUCT_ID, name), Some("topping.e50-ii"), "{name}");
        }
        // The E50 II rule is "equals or ends with" (official profile), so neither a longer name nor `E502`.
        assert_eq!(found(PRODUCT_ID, "E50 II Pro"), None);
        assert_eq!(found(PRODUCT_ID, "TOPPING E502"), None);
        for name in ["D900", "TOPPING D900", "topping-d900", "TOPPING_D900", "Ｄ９００"] {
            assert_eq!(found(PRODUCT_ID, name), Some("topping.d900"), "{name}");
        }
        // The official rule: equal to D900 or ending with it.
        assert_eq!(found(PRODUCT_ID, "D900 Pro"), None);
        // DX1 II: the official model code rule (letters and digits only), not taken by the DX5 II's `DX5`.
        for name in ["DX1 II", "TOPPING DX1 II", "TOPPING DX1Ⅱ", "dx1-ii", "DX12", "DX1 II (UAC2)"] {
            assert_eq!(found(PRODUCT_ID, name), Some("topping.dx1-ii"), "{name}");
        }
        assert_eq!(found(PRODUCT_ID, "DX1"), None);
        assert_eq!(found(PRODUCT_ID, "TOPPING D10 III"), None);
        assert_eq!(found(PRODUCT_ID, "TOPPING UC5"), None);
        assert_eq!(found(PRODUCT_ID, ""), None);
    }

    /// No model's pattern selects another model's own name: the order of [`MODELS`] does not matter.
    #[test]
    fn name_patterns_do_not_overlap() {
        for model in MODELS {
            for other in MODELS.iter().filter(|o| o.id != model.id) {
                let key = hid::product_key(&format!("TOPPING {}", other.name));
                assert!(
                    !model.product_names.iter().any(|p| hid::key_matches(&key, p)),
                    "{} takes {}",
                    model.id,
                    other.name
                );
            }
            let own = hid::product_key(&format!("TOPPING {}", model.name));
            assert!(model.product_names.iter().any(|p| hid::key_matches(&own, p)), "{}", model.id);
        }
    }
}
