//! TANCHJIM devices that the official TANCHJIM Android app controls over USB.
//!
//! The app speaks several protocols. Its "TTGK" devices (STARGATE II, the SPACE II series, DSP M and the
//! USB DSP earphones and cables) use a WalkPlay-family protocol on HID report `0x4B` ([`ttgk`]); each
//! model is a [`ttgk::Profile`]. Its "DSP" earphones on KT Micro chips use a register protocol, also on
//! report `0x4B` ([`ktmicro`], models in [`dsp_earphones`]). LUNA, LUNA AT and the first SPACE take USB
//! vendor control requests, which WebHID cannot send ([`UNSUPPORTED`]).
//!
//! The app picks the model by USB product string. Its firmware update and recovery device
//! (`0666:0888`) is never identified: no model has its USB ids (the FiiO module's `NEVER_OPEN` also lists
//! it).
//!
//! Spec: `docs/protocols/tanchjim/`.

pub mod dsp_earphones;
pub mod ktmicro;
pub mod space;
pub mod stargate_ii;
pub mod ttgk;
pub mod ttgk_wired;

use crate::model::{DeviceModel, UnsupportedModel};

/// USB vendor id of TANCHJIM's TTGK devices (WalkPlay's; other brands' WalkPlay devices share it).
pub const VENDOR_ID: u16 = 0x3302;

/// USB vendor id of TANCHJIM's DSP earphones: KT Micro's, the chip maker's (devicePEQ captures of a real ONE
/// DSP, BUNNY and FISSION). Other brands' KT Micro devices share it. The official app does not check it.
pub const VENDOR_ID_KTMICRO: u16 = 0x31B2;

/// TANCHJIM models, in the order the web app lists them. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines. Each group adds its lines under
// its own comment.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
    // TTGK: STARGATE II
    &stargate_ii::STARGATE_II,
    // TTGK: SPACE series
    &space::SPACE_II,
    &space::SPACE_PRO,
    &space::SPACE_PRO_AT,
    // TTGK: wired earphones and DSP M
    &ttgk_wired::OLA_II_DSP,
    &ttgk_wired::BUNNY_G,
    &ttgk_wired::DSP_M,
    // KTMicro: DSP earphones
    &dsp_earphones::ONE_DSP,
    &dsp_earphones::ZERO_DSP,
    &dsp_earphones::TANYA_DSP,
    &dsp_earphones::ZERO_ULTIMA,
    &dsp_earphones::BUNNY,
    &dsp_earphones::FISSION,
    &dsp_earphones::FISSION_RATIONAL,
    &dsp_earphones::EA_FORCE,
    &dsp_earphones::FOLA,
    &dsp_earphones::ORIGIN_LOST_MANOR,
    &dsp_earphones::DSP_S,
];

/// Why the models below are not supported (official app 2.5.8, see `docs/protocols/README.md`), and the same
/// as a label.
const VENDOR_REQUESTS: &str =
    "Its official app controls it with USB vendor requests, not HID reports. DACctl's web app speaks WebHID only.";
const VENDOR_REQUESTS_SUMMARY: &str = "Vendor requests, not HID";

/// TANCHJIM models dacctl does not support, with the reason, in the order the web app lists them. Product
/// strings are the official app's.
// One model per line, so that changes adding models touch separate lines. Each group adds its lines under
// its own comment.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    // USB vendor control requests
    &UnsupportedModel { id: "tanchjim.luna", vendor: "TANCHJIM", name: "LUNA", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["TANCHJIM-LUNA"] },
    &UnsupportedModel { id: "tanchjim.luna-at", vendor: "TANCHJIM", name: "LUNA AT", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["TANCHJIM-LUNA AT"] },
    &UnsupportedModel { id: "tanchjim.space", vendor: "TANCHJIM", name: "SPACE", summary: VENDOR_REQUESTS_SUMMARY, reason: VENDOR_REQUESTS, product_names: &["TANCHJIM-SPACE"] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SettingId;
    use crate::transport::HidDeviceInfo;

    /// Every model reads something at connect, and reads a setting at connect exactly when it has it.
    #[test]
    fn every_model_opens() {
        for model in MODELS {
            assert_eq!(model.vendor, "TANCHJIM", "{}", model.id);
            let requests = model.open().init_requests();
            assert!(!requests.is_empty(), "{}", model.id);
            if model.name_filters == ktmicro::NAME_FILTERS {
                ktmicro_model_opens(model, &requests);
                continue;
            }
            let reads = |cmd: u8| requests.iter().any(|r| r.packet.data()[..2] == [0x80, cmd]);
            assert_eq!(reads(0x02), model.setting(SettingId::MicGain).is_some(), "{}: microphone gain", model.id);
            assert_eq!(reads(0x09) && reads(0x03), model.eq.is_some(), "{}: EQ", model.id);
            for (id, cmd) in ttgk::BYTE_SETTINGS {
                assert_eq!(reads(cmd), model.setting(id).is_some(), "{}: {id:?}", model.id);
            }
            let balance = requests.iter().filter(|r| r.packet.data()[..2] == [0x80, 0x16]).count();
            assert_eq!(
                balance,
                if model.setting(SettingId::Balance).is_some() { 2 } else { 0 },
                "{}: balance",
                model.id
            );
            if let Some(spec) = model.eq {
                assert_eq!(spec.default_bands.len(), spec.bands, "{}", model.id);
                assert!(spec.validate(&spec.default_eq()).is_ok(), "{}", model.id);
                let bands = requests.iter().filter(|r| r.packet.data()[..2] == [0x80, 0x09]).count();
                assert_eq!(bands, spec.bands, "{}", model.id);
            }
        }
    }

    /// A KT Micro model reads its ten EQ band registers, and the microphone gain register exactly when it has
    /// the setting, and nothing else.
    fn ktmicro_model_opens(model: &DeviceModel, requests: &[crate::transport::Request]) {
        let reads: Vec<u8> = requests
            .iter()
            .map(|r| {
                let data = r.packet.data();
                assert_eq!(
                    (r.packet.report_id(), data.len(), data[4]),
                    (0x4B, ktmicro::FRAME_LEN, 0x52),
                    "{}",
                    model.id
                );
                data[0]
            })
            .collect();
        let mut expected = vec![0x27, 0x29, 0x2B, 0x2D, 0x2F, 0x26, 0x28, 0x2A, 0x2C, 0x2E];
        if model.setting(SettingId::MicGain).is_some() {
            expected.push(0x65);
        }
        assert_eq!(reads, expected, "{}", model.id);
        let spec = model.eq.expect("KT Micro models have an EQ");
        assert_eq!(spec.default_bands.len(), spec.bands, "{}", model.id);
        assert!(spec.validate(&spec.default_eq()).is_ok(), "{}", model.id);
        assert!(model.hid_ids.is_empty(), "{}: identified by product string only", model.id);
    }

    #[test]
    fn identifies_by_pid_and_product_string() {
        let info = |vendor_id, product_id, product_name| HidDeviceInfo { vendor_id, product_id, product_name };
        let found = |vid, pid, name| crate::identify(&info(vid, pid, name)).map(|m| m.id);
        assert_eq!(found(0x3302, 0x43D4, ""), Some("tanchjim.stargate-ii"));
        assert_eq!(found(0x3302, 0xF3D4, ""), Some("tanchjim.stargate-ii"));
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-STARGATE II"), Some("tanchjim.stargate-ii"));
        assert_eq!(found(0x3302, 0x39C3, "TANCHJIM-STARGATE II"), Some("nicehck.octave"));
        // SPACE series: PIDs from the official app's table, SPACE PRO AT by product string only.
        assert_eq!(found(0x3302, 0x4381, ""), Some("tanchjim.space-ii"));
        assert_eq!(found(0x3302, 0x4367, ""), Some("tanchjim.space-pro"));
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-SPACE II"), Some("tanchjim.space-ii"));
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-SPACE PRO"), Some("tanchjim.space-pro"));
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-SPACE PRO AT"), Some("tanchjim.space-pro-at"));
        // A known PID wins, as for every model (the two editions work alike).
        assert_eq!(found(0x3302, 0x4367, "TANCHJIM-SPACE PRO AT"), Some("tanchjim.space-pro"));
        assert_eq!(found(0x1234, 0x7777, "TANCHJIM-SPACE PRO AT"), None);
        assert_eq!(found(0x3302, 0x7777, "TANCHJIM-SPACE PRO ATX"), None);
        // The firmware update and recovery device, whatever it is called.
        for name in ["TANCHJIM-STARGATE II", ""] {
            assert_eq!(found(0x0666, 0x0888, name), None);
            assert_eq!(crate::identify_unsupported(&info(0x0666, 0x0888, name)).map(|m| m.id), None);
        }
        assert!(!crate::hid_filters().iter().any(|f| f.matches(0x0666, 0x0888)));
    }

    /// KT Micro models by the official app's product strings, under the KT Micro PIDs seen on real devices.
    /// The same PIDs on other products (Kiwi Ears' Allegro family uses `31B2:0111`) are not TANCHJIM's.
    #[test]
    fn identifies_ktmicro_models_by_product_string() {
        let info = |product_id, product_name| HidDeviceInfo { vendor_id: 0x31B2, product_id, product_name };
        let found = |pid, name| crate::identify(&info(pid, name)).map(|m| m.id);
        assert_eq!(found(0x0111, "TANCHJIM-ONE DSP"), Some("tanchjim.one-dsp"));
        assert_eq!(found(0x1112, "TANCHJIM BUNNY DSP"), Some("tanchjim.bunny"));
        // Two spaces, as the official app and a real device have it.
        assert_eq!(found(0x1119, "TANCHJIM-FISSION  DSP"), Some("tanchjim.fission"));
        assert_eq!(found(0x1119, "TANCHJIM-FISSION DSP"), None);
        let names = [
            ("TANCHJIM-ZERO DSP", "tanchjim.zero-dsp"),
            ("TANCHJIM TANYA DSP", "tanchjim.tanya-dsp"),
            ("TANCHJIM-ZERO ULTIMA DSP", "tanchjim.zero-ultima"),
            ("FISSION-Rational HiFi Edition", "tanchjim.fission-rational"),
            ("TANCHJIM-EA FORCE", "tanchjim.ea-force"),
            ("TANCHJIM-FOLA", "tanchjim.fola"),
            ("TANCHJIM-ORIGIN AT", "tanchjim.origin-lost-manor"),
            ("TANCHJIM-DSP S", "tanchjim.dsp-s"),
        ];
        for (name, id) in names {
            for pid in [0x0111, 0x1112, 0x1119] {
                assert_eq!(found(pid, name), Some(id), "{name}");
            }
        }
        assert_eq!(found(0x0111, "Kiwi Ears-Allegro PRO"), None);
        assert_eq!(found(0x0111, ""), None);
        // Not under another PID or vendor, and never FiiO's firmware repair device.
        assert_eq!(found(0x7777, "TANCHJIM-ONE DSP"), None);
        let other_vendor = HidDeviceInfo { vendor_id: 0x3302, product_id: 0x0111, product_name: "TANCHJIM-ONE DSP" };
        assert_eq!(crate::identify(&other_vendor).map(|m| m.id), None);
        assert_eq!(found(0xFFF8, "TANCHJIM-ONE DSP"), None);
        assert!(!crate::hid_filters().iter().any(|f| f.matches(0x31B2, 0xFFF8)));
        for pid in [0x0111, 0x1112, 0x1119] {
            assert!(crate::hid_filters().iter().any(|f| f.matches(0x31B2, pid)));
        }
    }

    #[test]
    fn identifies_unsupported_models_by_product_string() {
        let found = |name| {
            crate::identify_unsupported(&HidDeviceInfo { vendor_id: 0x3302, product_id: 0x7777, product_name: name })
                .map(|m| m.id)
        };
        assert_eq!(found("TANCHJIM-LUNA"), Some("tanchjim.luna"));
        assert_eq!(found("TANCHJIM-LUNA AT"), Some("tanchjim.luna-at"));
        assert_eq!(found("TANCHJIM-SPACE"), Some("tanchjim.space"));
        assert_eq!(found("TANCHJIM-STARGATE II"), None);
        // The supported SPACE series is not the first SPACE.
        for name in ["TANCHJIM-SPACE II", "TANCHJIM-SPACE PRO", "TANCHJIM-SPACE PRO AT"] {
            assert_eq!(found(name), None, "{name}");
        }
    }
}
