//! TANCHJIM's "DSP" earphones and DSP plugs on KT Micro chips, the official app's `DSP_DEVICE_TYPES`. They
//! share one protocol ([`super::ktmicro`]) and differ only in their product string, whether they store half
//! the frequency, and whether the app shows their microphone gain.
//!
//! Spec: `docs/protocols/tanchjim/ktmicro.md` (the models are in its model table).

use crate::driver::Driver;
use crate::model::DeviceModel;

use super::ktmicro::{
    EQ, EQ_HALF_FREQUENCY, KtMicroDriver, NAME_FILTERS, Profile, WITH_MICROPHONE, WITHOUT_MICROPHONE,
};

/// One model: its [`DeviceModel`], its [`Profile`] and the function that opens its driver.
///
/// - `half_frequency`: the official app halves the frequency it writes and doubles what it reads (its
///   `DSPProductType`: ZERO, ONE, TANYA).
/// - `microphone`: the app shows the Microphone Gain screen (the model is not in `NO_MICROPHONE`).
///
/// Every model is identified by the app's product string ([`NAME_FILTERS`]); none claims a PID.
macro_rules! ktmicro_model {
    (
        $model:ident, $profile:ident, $open:ident,
        id: $id:literal, name: $name:literal, product: $product:literal,
        half_frequency: $half:literal, microphone: $mic:literal $(,)?
    ) => {
        static $profile: Profile = Profile { model: &$model, half_frequency: $half };

        fn $open() -> Box<dyn Driver> {
            Box::new(KtMicroDriver::new(&$profile))
        }

        pub static $model: DeviceModel = DeviceModel {
            id: $id,
            vendor: "TANCHJIM",
            name: $name,
            verified: false,
            hid_ids: &[],
            product_names: &[$product],
            name_filters: NAME_FILTERS,
            settings: if $mic { WITH_MICROPHONE } else { WITHOUT_MICROPHONE },
            eq: Some(if $half { &EQ_HALF_FREQUENCY } else { &EQ }),
            open: $open,
        };
    };
}

// Product strings are the official app's (`DeviceBaseInfo.originName`). The FISSION's has two spaces.
ktmicro_model!(ONE_DSP, ONE_DSP_PROFILE, open_one_dsp,
    id: "tanchjim.one-dsp", name: "ONE DSP", product: "TANCHJIM-ONE DSP", half_frequency: true, microphone: true);
ktmicro_model!(ZERO_DSP, ZERO_DSP_PROFILE, open_zero_dsp,
    id: "tanchjim.zero-dsp", name: "ZERO DSP", product: "TANCHJIM-ZERO DSP", half_frequency: true, microphone: true);
ktmicro_model!(TANYA_DSP, TANYA_DSP_PROFILE, open_tanya_dsp,
    id: "tanchjim.tanya-dsp", name: "TANYA DSP", product: "TANCHJIM TANYA DSP", half_frequency: true, microphone: true);
ktmicro_model!(ZERO_ULTIMA, ZERO_ULTIMA_PROFILE, open_zero_ultima,
    id: "tanchjim.zero-ultima", name: "ZERO ULTIMA", product: "TANCHJIM-ZERO ULTIMA DSP", half_frequency: false,
    microphone: true);
ktmicro_model!(BUNNY, BUNNY_PROFILE, open_bunny,
    id: "tanchjim.bunny", name: "BUNNY", product: "TANCHJIM BUNNY DSP", half_frequency: false, microphone: true);
ktmicro_model!(FISSION, FISSION_PROFILE, open_fission,
    id: "tanchjim.fission", name: "FISSION", product: "TANCHJIM-FISSION  DSP", half_frequency: false, microphone: false);
ktmicro_model!(FISSION_RATIONAL, FISSION_RATIONAL_PROFILE, open_fission_rational,
    id: "tanchjim.fission-rational", name: "FISSION Rational HiFi Edition", product: "FISSION-Rational HiFi Edition",
    half_frequency: false, microphone: false);
ktmicro_model!(EA_FORCE, EA_FORCE_PROFILE, open_ea_force,
    id: "tanchjim.ea-force", name: "EA FORCE", product: "TANCHJIM-EA FORCE", half_frequency: false, microphone: false);
ktmicro_model!(FOLA, FOLA_PROFILE, open_fola,
    id: "tanchjim.fola", name: "FOLA", product: "TANCHJIM-FOLA", half_frequency: false, microphone: false);
ktmicro_model!(ORIGIN_LOST_MANOR, ORIGIN_LOST_MANOR_PROFILE, open_origin_lost_manor,
    id: "tanchjim.origin-lost-manor", name: "ORIGIN Lost Manor", product: "TANCHJIM-ORIGIN AT", half_frequency: false,
    microphone: false);
// The official app takes any product string that contains "TANCHJIM-DSP S" for the DSP S; dacctl matches
// the whole string.
ktmicro_model!(DSP_S, DSP_S_PROFILE, open_dsp_s,
    id: "tanchjim.dsp-s", name: "DSP S", product: "TANCHJIM-DSP S", half_frequency: false, microphone: false);
