use crate::devices::{fiio, fosi, ibasso, jcally, moondrop, nicehck, shanling, tanchjim, topping};
use crate::model::{DeviceModel, UnsupportedModel};
use crate::transport::{HidDeviceInfo, HidFilter, HidId};

/// Every brand's model list, in the order the web app shows the brands. Each brand keeps its own list
/// in `devices/<brand>/mod.rs`, so adding a model does not touch this file; adding a brand does.
static BRANDS: &[&[&DeviceModel]] = &[
    ibasso::MODELS,
    nicehck::MODELS,
    fiio::MODELS,
    topping::MODELS,
    jcally::MODELS,
    tanchjim::MODELS,
    moondrop::MODELS,
    fosi::MODELS,
    shanling::MODELS,
];

/// Every brand's list of models it does not support, in the same brand order. Also kept per brand.
static UNSUPPORTED: &[&[&UnsupportedModel]] = &[
    ibasso::UNSUPPORTED,
    nicehck::UNSUPPORTED,
    fiio::UNSUPPORTED,
    topping::UNSUPPORTED,
    jcally::UNSUPPORTED,
    tanchjim::UNSUPPORTED,
    moondrop::UNSUPPORTED,
    fosi::UNSUPPORTED,
    shanling::UNSUPPORTED,
];

/// Devices that no driver may open, whatever they are called: firmware bootloaders and repair modes that
/// official apps also ask the browser for.
static NEVER_OPEN: &[&[HidId]] = &[fiio::NEVER_OPEN];

/// Brands whose official app tells models apart by a normalised product string rather than a whole one:
/// each rule returns the model for a device it accepts. Tried after USB ids and whole product strings.
static NAME_RULES: &[fn(&HidDeviceInfo) -> Option<&'static DeviceModel>] = &[topping::identify_by_name];

/// Every supported device model, brand by brand.
pub fn models() -> impl Iterator<Item = &'static DeviceModel> + Clone {
    BRANDS.iter().flat_map(|brand| brand.iter().copied())
}

/// Every model known not to be supported, with the reason, brand by brand. None of them is ever
/// identified or offered in the picker.
pub fn unsupported() -> impl Iterator<Item = &'static UnsupportedModel> + Clone {
    UNSUPPORTED.iter().flat_map(|brand| brand.iter().copied())
}

/// For a HID device that [`identify`] does not know, the unsupported model it is, by USB product string
/// (trimmed, case-insensitive, whole string), so that a UI can say why it doesn't work. `None` for a
/// supported device, and for a device in [`NEVER_OPEN`].
pub fn identify_unsupported(info: &HidDeviceInfo) -> Option<&'static UnsupportedModel> {
    let id = HidId { vendor_id: info.vendor_id, product_id: info.product_id };
    if NEVER_OPEN.iter().any(|ids| ids.contains(&id)) || identify(info).is_some() {
        return None;
    }
    let name = info.product_name.trim();
    unsupported().find(|m| m.product_names.iter().any(|n| n.eq_ignore_ascii_case(name)))
}

/// Finds the model for a HID device: by (VID, PID) first, then by USB product string among models
/// from the same vendor or whose `name_filters` accept the device, then by a brand's own product string
/// rule ([`NAME_RULES`]). Never for a device in [`NEVER_OPEN`].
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
    let whole = models.into_iter().find(|m| {
        let by_name = m.hid_ids.iter().any(|h| h.vendor_id == info.vendor_id)
            || m.name_filters.iter().any(|f| f.matches(info.vendor_id, info.product_id));
        by_name && m.product_names.iter().any(|n| n.eq_ignore_ascii_case(name))
    });
    whole.or_else(|| NAME_RULES.iter().find_map(|rule| rule(info)))
}

/// USB vendor ids that many brands' devices use (`0x152A` is Thesycon's, whose USB audio stack many
/// XMOS-based DACs ship with; Fosi Audio also uses `0x152B`). The picker asks for the models' own products
/// there, never for the whole vendor, so that it does not list every other brand's DAC.
static SHARED_VENDORS: &[u16] = &[0x152A, 0x152B];

/// Filters for the platform's HID picker (for example WebHID `requestDevice`): every vendor in the
/// models' `hid_ids` (only the listed products for a [`SHARED_VENDORS`] vendor), and the models'
/// `name_filters`. Sorted, without duplicates or filters that a vendor-wide one already covers.
pub fn hid_filters() -> Vec<HidFilter> {
    filters_among(models())
}

fn picker_filter(id: &HidId) -> HidFilter {
    if SHARED_VENDORS.contains(&id.vendor_id) {
        HidFilter::product(id.vendor_id, id.product_id)
    } else {
        HidFilter::vendor(id.vendor_id)
    }
}

fn filters_among<'a>(models: impl Iterator<Item = &'a DeviceModel>) -> Vec<HidFilter> {
    let mut filters: Vec<HidFilter> =
        models.flat_map(|m| m.hid_ids.iter().map(picker_filter).chain(m.name_filters.iter().copied())).collect();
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
        assert_eq!(identify(&info(0x35D8, 0x011D, "")).unwrap().id, "moondrop.dawn-pro-2");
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

    /// TOPPING models share a PID and go by the official app's product string rule; other devices on
    /// Thesycon's VID are not taken.
    #[test]
    fn identifies_topping_models_by_their_name_rule() {
        assert_eq!(identify(&info(0x152A, 0x8750, "TOPPING DX5Ⅱ")).unwrap().id, "topping.dx5-ii");
        assert_eq!(identify(&info(0x152A, 0x8750, "DX5 II")).unwrap().id, "topping.dx5-ii");
        assert!(identify(&info(0x152A, 0x8750, "Some other DAC")).is_none());
        assert!(identify(&info(0x152A, 0x8751, "DX5 II")).is_none());
        assert!(hid_filters().contains(&HidFilter::product(0x152A, 0x8750)));
        assert!(!hid_filters().contains(&HidFilter::vendor(0x152A)));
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

    /// Unsupported models get ids like supported ones, under the same brands and vendor names. A brand
    /// with no supported model (JCally) still names its vendor one way.
    #[test]
    fn unsupported_ids_are_brand_dot_model() {
        let part = |s: &str| !s.is_empty() && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'));
        for entry in unsupported() {
            let (brand, name) = entry.id.split_once('.').unwrap_or_default();
            assert!(part(brand) && part(name), "bad id `{}`", entry.id);
            let prefix = format!("{brand}.");
            let mut vendors: Vec<_> = models().filter(|m| m.id.starts_with(&prefix)).map(|m| m.vendor).collect();
            if vendors.is_empty() {
                vendors = unsupported().filter(|m| m.id.starts_with(&prefix)).map(|m| m.vendor).collect();
            }
            assert!(vendors.iter().all(|&v| v == entry.vendor), "{}: vendor `{}`", entry.id, entry.vendor);
        }
    }

    #[test]
    fn unsupported_ids_are_unique_and_never_a_supported_id() {
        let mut ids: Vec<_> = models().map(|m| m.id).chain(unsupported().map(|m| m.id)).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }

    /// The UI shows the reason under the name, so both are needed, and the reason is short, ending with a full stop.
    #[test]
    fn unsupported_models_have_a_name_and_a_reason() {
        assert!(unsupported().count() > 0);
        for entry in unsupported() {
            assert!(!entry.name.trim().is_empty(), "{}", entry.id);
            assert!(!entry.reason.trim().is_empty(), "{}", entry.id);
            assert!(entry.reason.len() <= 120 && entry.reason.ends_with('.'), "{}: `{}`", entry.id, entry.reason);
            assert!(entry.product_names.iter().all(|n| !n.trim().is_empty()), "{}", entry.id);
        }
    }

    /// The list shows the summary under the name, on one line: a label of a few words, without a full
    /// stop, one per reason.
    #[test]
    fn unsupported_models_have_a_short_summary_per_reason() {
        for entry in unsupported() {
            let summary = entry.summary;
            assert!(!summary.trim().is_empty() && summary.trim() == summary, "{}: `{summary}`", entry.id);
            assert!(summary.chars().count() <= 32 && !summary.ends_with('.'), "{}: `{summary}`", entry.id);
            for other in unsupported().filter(|o| o.reason == entry.reason) {
                assert_eq!(other.summary, summary, "{} and {} share a reason", entry.id, other.id);
            }
        }
    }

    #[test]
    fn unsupported_product_names_never_select_a_supported_model() {
        for entry in unsupported() {
            for name in entry.product_names {
                assert!(!models().any(|m| m.product_names.iter().any(|n| n.eq_ignore_ascii_case(name))), "{name}");
                for &HidFilter { vendor_id, .. } in &hid_filters() {
                    assert!(identify(&info(vendor_id, 0x7777, name)).is_none(), "{name}");
                }
            }
        }
    }

    #[test]
    fn identifies_unsupported_devices_by_product_name() {
        let found = |vid, pid, name| identify_unsupported(&info(vid, pid, name)).map(|m| m.id);
        assert_eq!(found(0x2972, 0x1234, "FIIO K17"), Some("fiio.k17"));
        assert_eq!(found(0x2972, 0x1234, " fiio k17 r2r "), Some("fiio.k17-r2r"));
        assert_eq!(found(0x2972, 0x1234, "SNOWSKY MAGE"), Some("fiio.snowsky-mage"));
        assert_eq!(found(0x262A, 0x1A0B, "Macaron"), Some("ibasso.macaron"));
        // The QX11 in game mode; in hi-fi mode it is the supported model.
        assert_eq!(found(0x2972, 0x4014, "FIIO QX11"), Some("fiio.qx11-game"));
        assert_eq!(found(0x2972, 0x0130, "FIIO QX11"), None);
        assert_eq!(identify(&info(0x2972, 0x0130, "FIIO QX11")).map(|m| m.id), Some("fiio.qx11"));
        // Whole names only; supported devices and unknown names are not unsupported models.
        assert_eq!(found(0x2972, 0x1234, "FIIO K17 Pro"), None);
        assert_eq!(found(0x2972, 0x1234, "FIIO BTR25"), None);
        assert_eq!(found(0x2FC6, 0x6011, ""), None);
        assert_eq!(found(0x2972, 0x1234, ""), None);
        for &HidId { vendor_id, product_id } in fiio::NEVER_OPEN {
            assert_eq!(found(vendor_id, product_id, "FIIO K17"), None);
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
        for vendor_id in [0x0661, 0x2972, 0x2FC6, 0x3302, 0x35D8] {
            assert!(filters.contains(&HidFilter::vendor(vendor_id)));
        }
        // Vendor ids many brands share are asked for product by product.
        for &vendor_id in SHARED_VENDORS {
            assert!(!filters.contains(&HidFilter::vendor(vendor_id)));
        }
    }

    #[test]
    fn picker_filters_drop_products_a_vendor_filter_covers() {
        // The WalkPlay PIDs of the FiiO app's list are covered by NiceHCK's vendor id; the CSR one is not.
        // Thesycon's vendor id (0x152A), and 0x152B, are never asked for as a whole.
        assert_eq!(
            filters_among(with_by_name()),
            [
                HidFilter::vendor(0x0661),
                HidFilter::product(0x0A12, 0x4007),
                HidFilter::product(0x152A, 0x26C1),
                HidFilter::product(0x152A, 0x27C1),
                HidFilter::product(0x152A, 0x80D5),
                HidFilter::product(0x152A, 0x8750),
                HidFilter::product(0x152A, 0x889B),
                HidFilter::product(0x152A, 0x8988),
                HidFilter::product(0x152A, 0x8989),
                HidFilter::product(0x152B, 0x26C1),
                HidFilter::product(0x152B, 0x27C1),
                // SHANLING models are found by the PIDs their official app opens, not by XMOS's vendor id.
                HidFilter::product(0x20B1, 0x301F),
                HidFilter::product(0x20B1, 0x3021),
                HidFilter::product(0x20B1, 0x3033),
                HidFilter::product(0x20B1, 0x3039),
                HidFilter::product(0x20B1, 0x303A),
                HidFilter::vendor(0x2972),
                HidFilter::vendor(0x2FC6),
                HidFilter::product(0x31B2, 0x0111),
                HidFilter::product(0x31B2, 0x0113),
                HidFilter::product(0x31B2, 0x1112),
                HidFilter::product(0x31B2, 0x1119),
                HidFilter::vendor(0x3302),
                HidFilter::vendor(0x35D8)
            ]
        );
    }
    /// SHANLING's H7, H5, H2, H0 and EH3 share PID `0x301F` with the UA1s, which their official app drives
    /// with USB vendor requests. Only the product string tells them apart.
    #[test]
    fn the_ua1s_is_not_an_h_series_model() {
        let ua1s = info(0x20B1, 0x301F, "Shanling UA1s");
        assert_eq!(identify(&ua1s).map(|m| m.id), None);
        assert_eq!(identify_unsupported(&ua1s).map(|m| m.id), Some("shanling.ua1s"));
        for (name, id) in [
            ("Shanling H7", "shanling.h7"),
            ("Shanling H5", "shanling.h5"),
            ("Shanling H2", "shanling.h2"),
            ("Shanling H0", "shanling.h0"),
            ("Shanling EH3", "shanling.eh3"),
        ] {
            let device = info(0x20B1, 0x301F, name);
            assert_eq!(identify(&device).map(|m| m.id), Some(id));
            assert_eq!(identify_unsupported(&device).map(|m| m.id), None);
            // Another PID of the same vendor is not one of them.
            assert_eq!(identify(&info(0x20B1, 0x3039, name)).map(|m| m.id), None);
        }
        // The ONIX models of the same screen are another brand's.
        assert_eq!(identify(&info(0x20B1, 0x301F, "ONIX XP10")).map(|m| m.id), None);
    }
}
