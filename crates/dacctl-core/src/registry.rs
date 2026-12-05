use crate::devices::{fiio, ibasso, nicehck};
use crate::model::DeviceModel;
use crate::transport::{HidDeviceInfo, HidId};

/// Every brand's model list, in the order the web app shows the brands. Each brand keeps its own list
/// in `devices/<brand>/mod.rs`, so adding a model does not touch this file; adding a brand does.
static BRANDS: &[&[&DeviceModel]] = &[ibasso::MODELS, nicehck::MODELS, fiio::MODELS];

/// Every supported device model, brand by brand.
pub fn models() -> impl Iterator<Item = &'static DeviceModel> {
    BRANDS.iter().flat_map(|brand| brand.iter().copied())
}

/// Finds the model for a HID device: by (VID, PID) first, then by USB product string
/// among models from the same vendor.
pub fn identify(info: &HidDeviceInfo) -> Option<&'static DeviceModel> {
    let id = HidId { vendor_id: info.vendor_id, product_id: info.product_id };
    if let Some(model) = models().find(|m| m.hid_ids.contains(&id)) {
        return Some(model);
    }
    let name = info.product_name.trim();
    models().find(|m| {
        m.hid_ids.iter().any(|h| h.vendor_id == info.vendor_id)
            && m.product_names.iter().any(|n| n.eq_ignore_ascii_case(name))
    })
}

/// Vendor ids to request from the platform's HID picker (for example WebHID `requestDevice` filters).
pub fn hid_vendor_ids() -> Vec<u16> {
    let mut ids: Vec<u16> = models().flat_map(|m| m.hid_ids.iter().map(|h| h.vendor_id)).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(vendor_id: u16, product_id: u16, product_name: &str) -> HidDeviceInfo<'_> {
        HidDeviceInfo { vendor_id, product_id, product_name }
    }

    #[test]
    fn identifies_by_pid() {
        assert_eq!(identify(&info(0x2FC6, 0x6011, "")).unwrap().id, "ibasso.dc-tonfa");
        assert_eq!(identify(&info(0x2FC6, 0xF0B5, "")).unwrap().id, "ibasso.dc-elite");
        assert_eq!(identify(&info(0x3302, 0x39C3, "")).unwrap().id, "nicehck.octave");
        assert_eq!(identify(&info(0x2972, 0x0095, "")).unwrap().id, "fiio.btr25");
    }

    /// Also: no two models claim the same USB ids.
    #[test]
    fn every_model_is_identified_by_its_own_ids() {
        for model in models() {
            for &HidId { vendor_id, product_id } in model.hid_ids {
                assert_eq!(identify(&info(vendor_id, product_id, "")).map(|m| m.id), Some(model.id));
            }
        }
    }

    #[test]
    fn falls_back_to_product_name_within_vendor() {
        assert_eq!(identify(&info(0x2FC6, 0x1234, " ibasso dc-elite ")).unwrap().id, "ibasso.dc-elite");
        assert!(identify(&info(0x1234, 0x1234, "iBasso DC-Elite")).is_none());
        assert!(identify(&info(0x2FC6, 0x1234, "Something else")).is_none());
    }

    #[test]
    fn model_ids_are_unique() {
        let mut ids: Vec<_> = models().map(|m| m.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), models().count());
    }

    /// Ids are `brand.model` in lowercase letters, digits and dashes. The web app finds a model's
    /// picture by its id (`assets/devices/<brand>/<model>.webp`).
    #[test]
    fn model_ids_are_brand_dot_model() {
        let part = |s: &str| !s.is_empty() && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'));
        for model in models() {
            let (brand, name) = model.id.split_once('.').unwrap_or_default();
            assert!(part(brand) && part(name), "bad model id `{}`", model.id);
        }
    }

    #[test]
    fn vendor_ids_cover_all_models() {
        let ids = hid_vendor_ids();
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "sorted, without duplicates");
        for model in models() {
            assert!(model.hid_ids.iter().all(|h| ids.contains(&h.vendor_id)), "{}", model.id);
        }
        assert!([0x2972, 0x2FC6, 0x3302].iter().all(|id| ids.contains(id)));
    }
}
