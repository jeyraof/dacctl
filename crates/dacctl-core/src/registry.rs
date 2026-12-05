use crate::devices::fiio;
use crate::devices::ibasso::hid8;
use crate::devices::nicehck;
use crate::model::DeviceModel;
use crate::transport::{HidDeviceInfo, HidId};

static MODELS: &[&DeviceModel] = &[&hid8::DC_TONFA, &hid8::DC_ELITE, &nicehck::OCTAVE, &fiio::BTR25];

/// Every supported device model.
pub fn models() -> &'static [&'static DeviceModel] {
    MODELS
}

/// Finds the model for a HID device: by (VID, PID) first, then by USB product string
/// among models from the same vendor.
pub fn identify(info: &HidDeviceInfo) -> Option<&'static DeviceModel> {
    let id = HidId { vendor_id: info.vendor_id, product_id: info.product_id };
    if let Some(model) = MODELS.iter().copied().find(|m| m.hid_ids.contains(&id)) {
        return Some(model);
    }
    let name = info.product_name.trim();
    MODELS.iter().copied().find(|m| {
        m.hid_ids.iter().any(|h| h.vendor_id == info.vendor_id)
            && m.product_names.iter().any(|n| n.eq_ignore_ascii_case(name))
    })
}

/// Vendor ids to request from the platform's HID picker (for example WebHID `requestDevice` filters).
pub fn hid_vendor_ids() -> Vec<u16> {
    let mut ids: Vec<u16> = MODELS.iter().flat_map(|m| m.hid_ids.iter().map(|h| h.vendor_id)).collect();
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

    #[test]
    fn falls_back_to_product_name_within_vendor() {
        assert_eq!(identify(&info(0x2FC6, 0x1234, " ibasso dc-elite ")).unwrap().id, "ibasso.dc-elite");
        assert!(identify(&info(0x1234, 0x1234, "iBasso DC-Elite")).is_none());
        assert!(identify(&info(0x2FC6, 0x1234, "Something else")).is_none());
    }

    #[test]
    fn model_ids_are_unique() {
        let mut ids: Vec<_> = models().iter().map(|m| m.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), models().len());
    }

    #[test]
    fn vendor_ids_cover_all_models() {
        assert_eq!(hid_vendor_ids(), vec![0x2972, 0x2FC6, 0x3302]);
    }
}
