//! TANCHJIM devices that the official TANCHJIM Android app controls over USB.
//!
//! The app speaks several protocols. Its "TTGK" devices (STARGATE II, the SPACE II series, DSP M and the
//! USB DSP earphones and cables) use a WalkPlay-family protocol on HID report `0x4B` ([`ttgk`]); each
//! model is a [`ttgk::Profile`]. The DSP earphones on KT Micro chips use another one. LUNA, LUNA AT and
//! the first SPACE take USB vendor control requests, which WebHID cannot send ([`UNSUPPORTED`]).
//!
//! The app picks the model by USB product string. Its firmware update and recovery device
//! (`0666:0888`) is never identified: no model has its USB ids (the FiiO module's `NEVER_OPEN` also lists
//! it).
//!
//! Spec: `docs/protocols/tanchjim/`.

pub mod space;
pub mod stargate_ii;
pub mod ttgk;
pub mod ttgk_wired;

use crate::model::{DeviceModel, UnsupportedModel};

/// USB vendor id of TANCHJIM's TTGK devices (WalkPlay's; other brands' WalkPlay devices share it).
pub const VENDOR_ID: u16 = 0x3302;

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
