//! JCally devices. None is supported: every model with official control software gets its USB ids,
//! features and EQ limits from an online service, JCally's own or WalkPlay's (see
//! `docs/protocols/jcally/official-tools.md`). The brand lists only models it does not support.

use crate::model::{DeviceModel, UnsupportedModel};

/// JCally models dacctl supports: none yet. The registry picks this list up.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static MODELS: &[&DeviceModel] = &[
];

/// Why the models below are not supported (official web tool and app, see `docs/protocols/README.md`), and
/// the same as a label.
const SERVER_ONLY: &str =
    "Its USB ids, features and EQ limits exist only in JCally's online service, which DACctl doesn't use.";
const SERVER_ONLY_SUMMARY: &str = "Needs JCally's server";
/// The same for a model whose official app is WalkPlay's. Other brands' WalkPlay models share this
/// summary.
const WALKPLAY_SERVER: &str = "Its official app gets its USB ids, features and EQ limits from WalkPlay's online service, which DACctl doesn't use.";
const WALKPLAY_SERVER_SUMMARY: &str = "Needs WalkPlay's server";

/// JCally models dacctl does not support, with the reason, in the order the web app lists them. Their
/// product strings are unknown.
// One model per line, so that changes adding models touch separate lines.
#[rustfmt::skip]
pub(crate) static UNSUPPORTED: &[&UnsupportedModel] = &[
    &UnsupportedModel { id: "jcally.jm98max2", vendor: "JCally", name: "JM98MAX2", summary: SERVER_ONLY_SUMMARY, reason: SERVER_ONLY, product_names: &[] },
    &UnsupportedModel { id: "jcally.galaxy-sonata", vendor: "JCally", name: "Galaxy Sonata", summary: SERVER_ONLY_SUMMARY, reason: SERVER_ONLY, product_names: &[] },
    &UnsupportedModel { id: "jcally.jm98max", vendor: "JCally", name: "JM98MAX", summary: SERVER_ONLY_SUMMARY, reason: SERVER_ONLY, product_names: &[] },
    &UnsupportedModel { id: "jcally.jm20pro", vendor: "JCally", name: "JM20PRO", summary: WALKPLAY_SERVER_SUMMARY, reason: WALKPLAY_SERVER, product_names: &[] },
];
