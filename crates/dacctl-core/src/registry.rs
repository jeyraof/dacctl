use crate::devices::{fiio, ibasso, nicehck};
use crate::model::DeviceModel;
use crate::transport::{HidDeviceInfo, HidFilter, HidId};

/// Every brand's model list, in the order the web app shows the brands. Each brand keeps its own list
/// in `devices/<brand>/mod.rs`, so adding a model does not touch this file; adding a brand does.
static BRANDS: &[&[&DeviceModel]] = &[ibasso::MODELS, nicehck::MODELS, fiio::MODELS];

/// Devices that no driver may open, whatever they are called: firmware bootloaders and repair modes that
/// official apps also ask the browser for.
static NEVER_OPEN: &[&[HidId]] = &[fiio::NEVER_OPEN];

/// Every supported device model, brand by brand.
pub fn models() -> impl Iterator<Item = &'static DeviceModel> + Clone {
    BRANDS.iter().flat_map(|brand| brand.iter().copied())
}

/// Finds the model for a HID device: by (VID, PID) first, then by USB product string among models
/// from the same vendor or whose `name_filters` accept the device. Never for a device in
/// [`NEVER_OPEN`].
pub fn identify(info: &HidDeviceInfo) -> Option<&'static DeviceModel> {
    identify_among(models(), info)
}

fn identify_among<'a>(
    models: impl Iterator<Item = &'a DeviceModel> + Clone,
    info: &HidDeviceInfo,
) -> Option<&'a DeviceModel> {
    let id = HidId { vendor_id: info.vendor_id, product_id: info.product_id };
    if NEVER_OPEN.iter().any(|ids| ids.contains(&id)) {
        return None;
    }
    if let Some(model) = models.clone().find(|m| m.hid_ids.contains(&id)) {
        return Some(model);
    }
    let name = info.product_name.trim();
    models.into_iter().find(|m| {
        let by_name = m.hid_ids.iter().any(|h| h.vendor_id == info.vendor_id)
            || m.name_filters.iter().any(|f| f.matches(info.vendor_id, info.product_id));
        by_name && m.product_names.iter().any(|n| n.eq_ignore_ascii_case(name))
    })
}

/// Filters for the platform's HID picker (for example WebHID `requestDevice`): every vendor in the
/// models' `hid_ids`, and the models' `name_filters`. Sorted, without duplicates or filters that a
/// vendor-wide one already covers.
pub fn hid_filters() -> Vec<HidFilter> {
    filters_among(models())
}

fn filters_among<'a>(models: impl Iterator<Item = &'a DeviceModel>) -> Vec<HidFilter> {
    let mut filters: Vec<HidFilter> = models
        .flat_map(|m| m.hid_ids.iter().map(|h| HidFilter::vendor(h.vendor_id)).chain(m.name_filters.iter().copied()))
        .collect();
    filters.sort_unstable();
    filters.dedup();
    let vendors: Vec<u16> = filters.iter().filter(|f| f.product_id.is_none()).map(|f| f.vendor_id).collect();
    filters.retain(|f| f.product_id.is_none() || !vendors.contains(&f.vendor_id));
    filters
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::Driver;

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

    /// A model without USB ids is found by product string only, so it needs both.
    #[test]
    fn every_model_can_be_identified() {
        for model in models() {
            let by_name = !model.name_filters.is_empty() && !model.product_names.is_empty();
            assert!(!model.hid_ids.is_empty() || by_name, "{} has no USB ids and no product string filter", model.id);
        }
    }

    #[test]
    fn falls_back_to_product_name_within_vendor() {
        assert_eq!(identify(&info(0x2FC6, 0x1234, " ibasso dc-elite ")).unwrap().id, "ibasso.dc-elite");
        assert!(identify(&info(0x1234, 0x1234, "iBasso DC-Elite")).is_none());
        assert!(identify(&info(0x2FC6, 0x1234, "Something else")).is_none());
        assert_eq!(identify(&info(0x2972, 0x1234, "FIIO BTR25")).unwrap().id, "fiio.btr25");
    }

    fn unopenable() -> Box<dyn Driver> {
        unreachable!("test model")
    }

    /// A model found by product string alone, as FiiO models are (PID unknown). Its product string is
    /// made up, so that no real model answers to it.
    static BY_NAME: DeviceModel = DeviceModel {
        id: "test.by-name",
        vendor: "FiiO",
        name: "Test",
        verified: false,
        hid_ids: &[],
        product_names: &["FIIO TEST"],
        name_filters: fiio::APP_FILTERS,
        settings: &[],
        eq: None,
        open: unopenable,
    };

    fn with_by_name() -> impl Iterator<Item = &'static DeviceModel> + Clone {
        models().chain([&BY_NAME])
    }

    #[test]
    fn identifies_by_product_name_under_name_filters() {
        let found = |vid, pid, name| identify_among(with_by_name(), &info(vid, pid, name)).map(|m| m.id);
        assert_eq!(found(0x2972, 0x7777, "FIIO TEST"), Some("test.by-name"));
        assert_eq!(found(0x2972, 0x7778, " fiio test "), Some("test.by-name"));
        assert_eq!(found(0x3302, 0x3BC1, "FIIO TEST"), Some("test.by-name"));
        assert_eq!(found(0x0A12, 0x4007, "FIIO TEST"), Some("test.by-name"));
        // Whole names only, and only under the filters.
        assert_eq!(found(0x2972, 0x7777, "FIIO TEST Pro"), None);
        assert_eq!(found(0x3302, 0x3BC3, "FIIO TEST"), None);
        assert_eq!(found(0x1234, 0x7777, "FIIO TEST"), None);
        // Known PIDs still win.
        assert_eq!(found(0x3302, 0x39C3, "FIIO TEST"), Some("nicehck.octave"));
        assert_eq!(found(0x2972, 0x0095, "FIIO TEST"), Some("fiio.btr25"));
    }

    /// The official FiiO app also lists its firmware bootloader and repair device. dacctl never opens
    /// them, whatever they are called and whatever a model lists.
    #[test]
    fn bootloader_and_repair_devices_are_never_identified() {
        for &HidId { vendor_id, product_id } in fiio::NEVER_OPEN {
            for name in ["FIIO TEST", "FIIO KA15", "FIIO BTR25", ""] {
                assert!(identify_among(with_by_name(), &info(vendor_id, product_id, name)).is_none());
            }
            assert!(!hid_filters().iter().any(|f| f.matches(vendor_id, product_id)));
            for model in with_by_name() {
                assert!(!model.hid_ids.contains(&HidId { vendor_id, product_id }), "{}", model.id);
                assert!(!model.name_filters.iter().any(|f| f.matches(vendor_id, product_id)), "{}", model.id);
            }
        }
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
    fn picker_filters_cover_all_models() {
        let filters = hid_filters();
        assert!(filters.windows(2).all(|w| w[0] < w[1]), "sorted, without duplicates");
        for model in models() {
            for h in model.hid_ids {
                assert!(filters.iter().any(|f| f.matches(h.vendor_id, h.product_id)), "{}", model.id);
            }
            for &f in model.name_filters {
                let covered = filters.contains(&f) || filters.contains(&HidFilter::vendor(f.vendor_id));
                assert!(covered, "{}", model.id);
            }
        }
        for vendor_id in [0x0661, 0x2972, 0x2FC6, 0x3302] {
            assert!(filters.contains(&HidFilter::vendor(vendor_id)));
        }
    }

    #[test]
    fn picker_filters_drop_products_a_vendor_filter_covers() {
        // The WalkPlay PIDs of the FiiO app's list are covered by NiceHCK's vendor id; the CSR one is not.
        assert_eq!(
            filters_among(with_by_name()),
            [
                HidFilter::vendor(0x0661),
                HidFilter::product(0x0A12, 0x4007),
                HidFilter::vendor(0x2972),
                HidFilter::vendor(0x2FC6),
                HidFilter::vendor(0x3302)
            ]
        );
    }
}
