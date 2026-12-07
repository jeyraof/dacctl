//! wasm-bindgen bindings that expose `dacctl-core` to JavaScript.
//!
//! The bindings only convert types. Protocol logic stays in `dacctl-core`, and I/O (WebHID,
//! timers) stays in the JavaScript runner.
//!
//! Settings are addressed by their stable string key (`SettingId::key`), for example `"gain"`.

use dacctl_core::eq::{self, Limits};
use dacctl_core::{
    self as core, ActionId, AfterAction, Choice, Confirm, DeviceModel, EqBand, EqSpec, FilterType, HidDeviceInfo,
    HidFilter, Reconnect, SectionItem, SettingId, SettingKind, Status, UnsupportedModel, Update,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TS_TYPES: &str = r#"
export interface HidId {
  vendorId: number;
  productId: number;
}

/** A device filter, shaped like a WebHID `requestDevice` filter. */
export interface HidFilter {
  vendorId: number;
  /** Left out: every product of the vendor. */
  productId?: number;
}

export interface Choice {
  value: number;
  /** Stable key for i18n lookups. */
  key: string;
  /** Default English label. */
  label: string;
}

export type SettingKind =
  | { type: "range"; min: number; max: number; step: number }
  | { type: "toggle" }
  | { type: "choice"; choices: Choice[] }
  /** A bit mask: each of `bits` names one bit (its `value`). At least `minSet` stay set. */
  | { type: "mask"; bits: Choice[]; minSet: number }
  /** Read only: a value the device reports. */
  | { type: "status"; status: StatusKind };

/** How to show a status value: a sample rate in Hz (0 no signal, above 768 kHz DSD), or a code by its choice. */
export type StatusKind = { type: "sample_rate" } | { type: "choices"; choices: Choice[] };

/** A question to ask before a risky change. `{choice}` in the title stands for the chosen value's label. */
export interface Confirm {
  title: string;
  body: string;
  /** The label of the button that goes ahead. */
  button: string;
}

/** A one-shot command, such as recalling a scene. */
export interface ActionSpec {
  /** Vendor-neutral action key, such as "scene_recall". */
  key: string;
  /** Default English label. */
  label: string;
  /** One button per choice; none: one button, value 0. */
  choices: Choice[];
  /** Asked before every use (see also `Driver.actionConfirmation`). */
  confirm: Confirm | null;
  /** What to do once its requests are sent: nothing, read the settings again, or expect a reconnect. */
  after: "nothing" | "reread" | "reconnect";
  /** For `after: "reconnect"`: how long to watch for the drop and to wait for the device to come back. */
  reconnect: Reconnect | null;
}

/** A disconnect expected after a change: the device drops off USB and comes back (`Driver.reconnectAfter`). */
export interface Reconnect {
  /** How long after the change the device may drop off. */
  watchMs: number;
  /** How long to wait for it to come back. */
  timeoutMs: number;
}

/** A titled group of settings and actions, in the official app's order. */
export interface Section {
  key: string;
  /** Default English title. */
  label: string;
  /** A note under the title, or "". */
  note: string;
  items: ({ type: "setting"; key: string } | { type: "action"; key: string })[];
}

export interface SettingSpec {
  /** Vendor-neutral setting key, such as "volume" or "digital_filter". */
  key: string;
  /** Default English label. */
  label: string;
  kind: SettingKind;
  /** How to show a range value: `value / 10 ** decimals`, then `symbol` (may be empty). */
  unit: { symbol: string; decimals: number };
}

export interface ModelInfo {
  /** Stable id, `vendor.model`. */
  id: string;
  vendor: string;
  name: string;
  /**
   * Tested on a real device (stage L3). Unverified models (stage L2) were implemented from official
   * sources only; they work the same.
   */
  verified: boolean;
  hidIds: HidId[];
  /** USB product strings that identify the model when its PID is unknown. */
  productNames: string[];
  /** Devices identified by `productNames` alone (FiiO models whose PIDs are unknown). */
  nameFilters: HidFilter[];
  settings: SettingSpec[];
  /** Parametric EQ, or null when the device has none. */
  eq: EqSpec | null;
}

/** A model known not to be supported, listed with the reason. It cannot be opened. */
export interface UnsupportedModelInfo {
  /** Stable id, `vendor.model`; never the id of a supported model. */
  id: string;
  vendor: string;
  name: string;
  /** The reason as a label of a few words (at most 32 characters), shared by the models with that reason. */
  summary: string;
  /** Why it is not supported: a short English text, one or two sentences. */
  reason: string;
  /** USB product strings the official app knows it by (may be empty). */
  productNames: string[];
}

export interface Limits {
  min: number;
  max: number;
  /** Smallest step the device stores. */
  step: number;
}

export type FilterType = "peaking" | "low_shelf" | "high_shelf" | "band_pass" | "low_pass" | "high_pass" | "all_pass";

export interface EqBand {
  freqHz: number;
  q: number;
  gainDb: number;
  /** Peaking when left out. Pass filters ignore the gain. */
  filter?: FilterType;
}

export interface Eq {
  preampDb: number;
  bands: EqBand[];
  /**
   * Preset number stored with the EQ, for devices that keep one (NiceHCK: 1-4 official, 32 and up
   * user presets). Read from the device; leave it out on write to let the driver choose.
   */
  preset?: number;
}

export interface EqSpec {
  bands: number;
  freqHz: Limits;
  gainDb: Limits;
  q: Limits;
  preampDb: Limits;
  sampleRateHz: number;
  /** The device's flat setting. */
  defaultBands: EqBand[];
  /** Official presets, in the order the official app lists them (empty when the device keeps its own). */
  presets: EqPreset[];
  /** Filter shapes the device accepts. */
  filterTypes: FilterType[];
  /**
   * Set when the device keeps numbered presets itself, chosen with the `eq_preset` setting. Only the
   * `editable` ones can be changed with `setEq`, which writes into the selected preset.
   */
  devicePresets: { editable: number[] } | null;
}

export interface EqPreset {
  /** Stable key for i18n lookups. */
  key: string;
  /** Name as the official app shows it. */
  name: string;
  eq: Eq;
}

export type Update =
  | { type: "setting"; key: string; value: number }
  | { type: "firmware"; version: string }
  /** The EQ changed or became known; read it with `Driver.eq()`. */
  | { type: "eq" }
  /** The device reported something the driver will not work with. Show it to the user. */
  | { type: "warning"; text: string };

// TOPPING PEQ: EQs with separate channels and band switches that are written as the user edits.

/** Which channels an EQ edit covers: both alike (L+R), or one of them. */
export type EqChannel = "both" | "left" | "right";

/**
 * One change made in an EQ editor that writes as the user edits (`Driver.liveEq`). A band (from 0): the values it
 * changes, left out when they stay; `on` its switch. A preamp: the global gain of the channels it covers.
 */
export type EqEdit =
  | { type: "band"; channel: EqChannel; band: number; filter?: FilterType; freqHz?: number; gainDb?: number; q?: number; on?: boolean }
  | { type: "preamp"; channel: EqChannel; db: number };

/**
 * An EQ whose left and right channels the device keeps apart, with an on/off switch per band (`leftOn`, `rightOn`,
 * one per band). `separate`: the device edits the channels apart (L/R) rather than as one (L+R). `left.preset` is
 * the preset's number.
 */
export interface StereoEq {
  left: Eq;
  right: Eq;
  leftOn: boolean[];
  rightOn: boolean[];
  separate: boolean;
}

/** The official editor's timing for writing as the user edits (ms). The platform keeps the timers. */
export interface LiveEq {
  /** While a value is dragged: one write at a time, the latest value, the next no sooner than this after the last started. */
  dragMs: number;
  /** After a change: when the changes made go out together, once no drag or write is going on. */
  settleMs: number;
  /** After the last change: when to store the whole preset (`saveEq(false)`). */
  saveMs: number;
  /** After the last value written: when to send `liveEqRefresh()`. */
  refreshMs: number;
}

/** How the device's EQ editor works beyond its `EqSpec`. Every field off: one channel, every band on, "Apply". */
export interface EqEditing {
  /** The channels can be edited apart (L+R / L / R): `stereoEq`, `setEqSeparate`. */
  channels: boolean;
  /** Each band has an on/off switch. */
  bandSwitches: boolean;
  /** Written as the user edits, with these timings; `null`: with "Apply". */
  live: LiveEq | null;
  /** Warn when the response goes above 0 dB, as the official editor does. */
  clippingWarning: boolean;
  /** Choosing a preset while the EQ is off turns it on (the official selector), so it can be chosen then. */
  presetTurnsOn: boolean;
}
"#;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HidIdJs {
    vendor_id: u16,
    product_id: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HidFilterJs {
    vendor_id: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    product_id: Option<u16>,
}

impl From<&HidFilter> for HidFilterJs {
    fn from(f: &HidFilter) -> Self {
        HidFilterJs { vendor_id: f.vendor_id, product_id: f.product_id }
    }
}

#[derive(Serialize)]
struct ChoiceJs {
    value: i32,
    key: &'static str,
    label: &'static str,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum SettingKindJs {
    Range {
        min: i32,
        max: i32,
        step: i32,
    },
    Toggle,
    Choice {
        choices: Vec<ChoiceJs>,
    },
    #[serde(rename_all = "camelCase")]
    Mask {
        bits: Vec<ChoiceJs>,
        min_set: u8,
    },
    Status {
        status: StatusJs,
    },
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum StatusJs {
    SampleRate,
    Choices { choices: Vec<ChoiceJs> },
}

fn choices_js(choices: &[Choice]) -> Vec<ChoiceJs> {
    choices.iter().map(|c| ChoiceJs { value: c.value, key: c.key, label: c.label }).collect()
}

fn kind_js(kind: SettingKind) -> SettingKindJs {
    match kind {
        SettingKind::Range { min, max, step } => SettingKindJs::Range { min, max, step },
        SettingKind::Toggle => SettingKindJs::Toggle,
        SettingKind::Choice(choices) => SettingKindJs::Choice { choices: choices_js(choices) },
        SettingKind::Mask { bits, min_set } => SettingKindJs::Mask { bits: choices_js(bits), min_set },
        SettingKind::Status(Status::SampleRate) => SettingKindJs::Status { status: StatusJs::SampleRate },
        SettingKind::Status(Status::Choices(choices)) => {
            SettingKindJs::Status { status: StatusJs::Choices { choices: choices_js(choices) } }
        }
    }
}

#[derive(Serialize)]
struct ConfirmJs {
    title: &'static str,
    body: &'static str,
    button: &'static str,
}

impl From<&Confirm> for ConfirmJs {
    fn from(c: &Confirm) -> Self {
        ConfirmJs { title: c.title, body: c.body, button: c.button }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReconnectJs {
    watch_ms: u32,
    timeout_ms: u32,
}

impl From<Reconnect> for ReconnectJs {
    fn from(r: Reconnect) -> Self {
        ReconnectJs { watch_ms: r.watch_ms, timeout_ms: r.timeout_ms }
    }
}

#[derive(Serialize)]
struct ActionSpecJs {
    key: &'static str,
    label: &'static str,
    choices: Vec<ChoiceJs>,
    confirm: Option<ConfirmJs>,
    after: &'static str,
    reconnect: Option<ReconnectJs>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum SectionItemJs {
    Setting { key: &'static str },
    Action { key: &'static str },
}

#[derive(Serialize)]
struct SectionJs {
    key: &'static str,
    label: &'static str,
    note: &'static str,
    items: Vec<SectionItemJs>,
}

#[derive(Serialize)]
struct SettingSpecJs {
    key: &'static str,
    label: &'static str,
    kind: SettingKindJs,
    unit: UnitJs,
}

#[derive(Serialize)]
struct UnitJs {
    symbol: &'static str,
    decimals: u8,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelInfoJs {
    id: &'static str,
    vendor: &'static str,
    name: &'static str,
    verified: bool,
    hid_ids: Vec<HidIdJs>,
    product_names: &'static [&'static str],
    name_filters: Vec<HidFilterJs>,
    settings: Vec<SettingSpecJs>,
    eq: Option<EqSpecJs>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UnsupportedModelInfoJs {
    id: &'static str,
    vendor: &'static str,
    name: &'static str,
    summary: &'static str,
    reason: &'static str,
    product_names: &'static [&'static str],
}

impl From<&UnsupportedModel> for UnsupportedModelInfoJs {
    fn from(m: &UnsupportedModel) -> Self {
        UnsupportedModelInfoJs {
            id: m.id,
            vendor: m.vendor,
            name: m.name,
            summary: m.summary,
            reason: m.reason,
            product_names: m.product_names,
        }
    }
}

#[derive(Serialize)]
struct LimitsJs {
    min: f64,
    max: f64,
    step: f64,
}

impl From<Limits> for LimitsJs {
    fn from(l: Limits) -> Self {
        LimitsJs { min: l.min, max: l.max, step: l.step }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EqBandJs {
    freq_hz: f64,
    q: f64,
    gain_db: f64,
    #[serde(default = "peaking_key")]
    filter: String,
}

fn peaking_key() -> String {
    FilterType::Peaking.key().to_owned()
}

impl From<&EqBand> for EqBandJs {
    fn from(b: &EqBand) -> Self {
        EqBandJs { freq_hz: b.freq_hz, q: b.q, gain_db: b.gain_db, filter: b.filter.key().to_owned() }
    }
}

impl TryFrom<EqBandJs> for EqBand {
    type Error = JsError;

    fn try_from(b: EqBandJs) -> Result<Self, JsError> {
        let filter =
            FilterType::from_key(&b.filter).ok_or_else(|| JsError::new(&format!("unknown filter `{}`", b.filter)))?;
        Ok(EqBand { freq_hz: b.freq_hz, q: b.q, gain_db: b.gain_db, filter })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EqJs {
    preamp_db: f64,
    bands: Vec<EqBandJs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preset: Option<u8>,
}

impl From<&core::Eq> for EqJs {
    fn from(e: &core::Eq) -> Self {
        EqJs { preamp_db: e.preamp_db, bands: e.bands.iter().map(EqBandJs::from).collect(), preset: e.preset }
    }
}

impl TryFrom<EqJs> for core::Eq {
    type Error = JsError;

    fn try_from(e: EqJs) -> Result<Self, JsError> {
        Ok(core::Eq {
            preset: e.preset,
            preamp_db: e.preamp_db,
            bands: e.bands.into_iter().map(EqBand::try_from).collect::<Result<_, _>>()?,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EqSpecJs {
    bands: usize,
    freq_hz: LimitsJs,
    gain_db: LimitsJs,
    q: LimitsJs,
    preamp_db: LimitsJs,
    sample_rate_hz: f64,
    default_bands: Vec<EqBandJs>,
    presets: Vec<EqPresetJs>,
    filter_types: Vec<&'static str>,
    device_presets: Option<DevicePresetsJs>,
}

#[derive(Serialize)]
struct DevicePresetsJs {
    editable: &'static [u8],
}

#[derive(Serialize)]
struct EqPresetJs {
    key: &'static str,
    name: &'static str,
    eq: EqJs,
}

impl From<&EqSpec> for EqSpecJs {
    fn from(s: &EqSpec) -> Self {
        EqSpecJs {
            bands: s.bands,
            freq_hz: s.freq_hz.into(),
            gain_db: s.gain_db.into(),
            q: s.q.into(),
            preamp_db: s.preamp_db.into(),
            sample_rate_hz: s.sample_rate_hz,
            default_bands: s.default_bands.iter().map(EqBandJs::from).collect(),
            presets: s
                .presets
                .iter()
                .map(|p| EqPresetJs { key: p.key, name: p.name, eq: EqJs::from(&p.eq()) })
                .collect(),
            filter_types: s.filter_types.iter().map(|t| t.key()).collect(),
            device_presets: s.device_presets.as_ref().map(|p| DevicePresetsJs { editable: p.editable }),
        }
    }
}

fn eq_from_js(value: JsValue) -> Result<core::Eq, JsError> {
    let eq: EqJs = serde_wasm_bindgen::from_value(value).map_err(|e| JsError::new(&e.to_string()))?;
    eq.try_into()
}

// TOPPING PEQ

fn channel_from_key(key: &str) -> Result<eq::EqChannel, JsError> {
    eq::EqChannel::from_key(key).ok_or_else(|| JsError::new(&format!("unknown channel `{key}`")))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StereoEqJs {
    left: EqJs,
    right: EqJs,
    left_on: Vec<bool>,
    right_on: Vec<bool>,
    separate: bool,
}

impl From<&eq::StereoEq> for StereoEqJs {
    fn from(e: &eq::StereoEq) -> Self {
        StereoEqJs {
            left: EqJs::from(&e.left),
            right: EqJs::from(&e.right),
            left_on: e.left_on.clone(),
            right_on: e.right_on.clone(),
            separate: e.separate,
        }
    }
}

impl TryFrom<StereoEqJs> for eq::StereoEq {
    type Error = JsError;

    fn try_from(e: StereoEqJs) -> Result<Self, JsError> {
        Ok(eq::StereoEq {
            left: e.left.try_into()?,
            right: e.right.try_into()?,
            left_on: e.left_on,
            right_on: e.right_on,
            separate: e.separate,
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum EqEditJs {
    #[serde(rename_all = "camelCase")]
    Band {
        channel: String,
        band: usize,
        #[serde(default)]
        filter: Option<String>,
        #[serde(default)]
        freq_hz: Option<f64>,
        #[serde(default)]
        gain_db: Option<f64>,
        #[serde(default)]
        q: Option<f64>,
        #[serde(default)]
        on: Option<bool>,
    },
    Preamp {
        channel: String,
        db: f64,
    },
}

impl TryFrom<EqEditJs> for eq::EqEdit {
    type Error = JsError;

    fn try_from(e: EqEditJs) -> Result<Self, JsError> {
        Ok(match e {
            EqEditJs::Band { channel, band, filter, freq_hz, gain_db, q, on } => {
                let filter = filter
                    .map(|f| FilterType::from_key(&f).ok_or_else(|| JsError::new(&format!("unknown filter `{f}`"))))
                    .transpose()?;
                eq::EqEdit::Band {
                    channel: channel_from_key(&channel)?,
                    band,
                    change: eq::BandChange { filter, freq_hz, gain_db, q, on },
                }
            }
            EqEditJs::Preamp { channel, db } => eq::EqEdit::Preamp { channel: channel_from_key(&channel)?, db },
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveEqJs {
    drag_ms: u32,
    settle_ms: u32,
    save_ms: u32,
    refresh_ms: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EqEditingJs {
    channels: bool,
    band_switches: bool,
    live: Option<LiveEqJs>,
    clipping_warning: bool,
    preset_turns_on: bool,
}

impl From<eq::EqEditing> for EqEditingJs {
    fn from(e: eq::EqEditing) -> Self {
        EqEditingJs {
            channels: e.channels,
            band_switches: e.band_switches,
            live: e.live.map(|l| LiveEqJs {
                drag_ms: l.drag_ms,
                settle_ms: l.settle_ms,
                save_ms: l.save_ms,
                refresh_ms: l.refresh_ms,
            }),
            clipping_warning: e.clipping_warning,
            preset_turns_on: e.preset_turns_on,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum UpdateJs {
    Setting { key: &'static str, value: i32 },
    Firmware { version: String },
    Eq,
    Warning { text: String },
}

fn model_info(model: &DeviceModel) -> ModelInfoJs {
    ModelInfoJs {
        id: model.id,
        vendor: model.vendor,
        name: model.name,
        verified: model.verified,
        hid_ids: model.hid_ids.iter().map(|h| HidIdJs { vendor_id: h.vendor_id, product_id: h.product_id }).collect(),
        product_names: model.product_names,
        name_filters: model.name_filters.iter().map(HidFilterJs::from).collect(),
        settings: model
            .settings
            .iter()
            .map(|s| SettingSpecJs {
                key: s.id.key(),
                label: s.label,
                unit: UnitJs { symbol: s.unit.symbol, decimals: s.unit.decimals },
                kind: kind_js(s.kind),
            })
            .collect(),
        eq: model.eq.map(EqSpecJs::from),
    }
}

fn update_js(update: Update) -> UpdateJs {
    match update {
        Update::Setting { id, value } => UpdateJs::Setting { key: id.key(), value },
        Update::Firmware(version) => UpdateJs::Firmware { version },
        Update::Eq => UpdateJs::Eq,
        Update::Warning(text) => UpdateJs::Warning { text },
    }
}

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    serde_wasm_bindgen::to_value(value).map_err(|e| JsError::new(&e.to_string()))
}

fn setting_id(key: &str) -> Result<SettingId, JsError> {
    SettingId::from_key(key).ok_or_else(|| JsError::new(&format!("unknown setting `{key}`")))
}

fn action_id(key: &str) -> Result<ActionId, JsError> {
    ActionId::from_key(key).ok_or_else(|| JsError::new(&format!("unknown action `{key}`")))
}

fn find_model(id: &str) -> Option<&'static DeviceModel> {
    core::models().find(|m| m.id == id)
}

/// Every supported device model.
#[wasm_bindgen(unchecked_return_type = "ModelInfo[]")]
pub fn models() -> Result<JsValue, JsError> {
    to_js(&core::models().map(model_info).collect::<Vec<_>>())
}

/// Every model known not to be supported, with the reason, brand by brand.
#[wasm_bindgen(js_name = unsupportedModels, unchecked_return_type = "UnsupportedModelInfo[]")]
pub fn unsupported_models() -> Result<JsValue, JsError> {
    to_js(&core::unsupported().map(UnsupportedModelInfoJs::from).collect::<Vec<_>>())
}

/// For a HID device that `identify()` does not know, the id of the unsupported model it is (by product
/// string), or `undefined`.
#[wasm_bindgen(js_name = identifyUnsupported)]
pub fn identify_unsupported(vendor_id: u16, product_id: u16, product_name: &str) -> Option<String> {
    core::identify_unsupported(&HidDeviceInfo { vendor_id, product_id, product_name }).map(|m| m.id.to_owned())
}

/// Filters for `navigator.hid.requestDevice` that show every supported device.
#[wasm_bindgen(js_name = hidFilters, unchecked_return_type = "HidFilter[]")]
pub fn hid_filters() -> Result<JsValue, JsError> {
    to_js(&core::hid_filters().iter().map(HidFilterJs::from).collect::<Vec<_>>())
}

/// Total EQ response in dB (preamp plus every band) at each frequency, for drawing the curve.
#[wasm_bindgen(js_name = eqResponse)]
pub fn eq_response(
    #[wasm_bindgen(unchecked_param_type = "Eq")] eq: JsValue,
    sample_rate_hz: f64,
    freqs_hz: &[f64],
) -> Result<Vec<f64>, JsError> {
    Ok(eq::response_db(&eq_from_js(eq)?, sample_rate_hz, freqs_hz))
}

/// Model id for a HID device, or `undefined` when it is not supported.
#[wasm_bindgen]
pub fn identify(vendor_id: u16, product_id: u16, product_name: &str) -> Option<String> {
    core::identify(&HidDeviceInfo { vendor_id, product_id, product_name }).map(|m| m.id.to_owned())
}

/// Protocol state machine for one connected device. Performs no I/O.
#[wasm_bindgen(js_name = Driver)]
pub struct JsDriver {
    inner: Box<dyn core::Driver>,
}

#[wasm_bindgen(js_class = Driver)]
impl JsDriver {
    /// Creates a driver with no known device state for a model id from `models()` or `identify()`.
    #[wasm_bindgen(constructor)]
    pub fn new(model_id: &str) -> Result<JsDriver, JsError> {
        let model = find_model(model_id).ok_or_else(|| JsError::new(&format!("unknown model `{model_id}`")))?;
        Ok(JsDriver { inner: model.open() })
    }

    #[wasm_bindgen(getter, unchecked_return_type = "ModelInfo")]
    pub fn model(&self) -> Result<JsValue, JsError> {
        to_js(&model_info(self.inner.model()))
    }

    /// Queries to send right after connecting, in order.
    #[wasm_bindgen(js_name = initRequests)]
    pub fn init_requests(&self) -> Vec<DeviceRequest> {
        self.inner.init_requests().into_iter().map(DeviceRequest::from).collect()
    }

    /// Queries the driver needs because of what it just learned (for example one per EQ band once the
    /// band count is known). Call after each init request and send these next.
    #[wasm_bindgen(js_name = takeRequests)]
    pub fn take_requests(&mut self) -> Vec<DeviceRequest> {
        self.inner.take_requests().into_iter().map(DeviceRequest::from).collect()
    }

    /// Applies one input report and returns what changed. `report_id` is 0 for unnumbered reports;
    /// `report` excludes it, as WebHID delivers it.
    #[wasm_bindgen(js_name = handleInput, unchecked_return_type = "Update[]")]
    pub fn handle_input(&mut self, report_id: u8, report: &[u8]) -> Result<JsValue, JsError> {
        to_js(&self.inner.handle_input(report_id, report).into_iter().map(update_js).collect::<Vec<_>>())
    }

    /// Builds the requests that change one setting. Throws when the value is invalid or the
    /// device state the write depends on is not known yet.
    pub fn set(&mut self, key: &str, value: i32) -> Result<Vec<DeviceRequest>, JsError> {
        let requests = self.inner.set(setting_id(key)?, value)?;
        Ok(requests.into_iter().map(DeviceRequest::from).collect())
    }

    /// Last known value, or `undefined` before the device reported it.
    pub fn value(&self, key: &str) -> Result<Option<i32>, JsError> {
        Ok(self.inner.value(setting_id(key)?))
    }

    #[wasm_bindgen(getter)]
    pub fn firmware(&self) -> Option<String> {
        self.inner.firmware().map(str::to_owned)
    }

    /// Last known EQ, or `undefined` before the device reported all of it (or has no EQ). Devices that
    /// cannot report their built-in presets' values also return `undefined` while one of those is
    /// selected or the EQ is off; an `eq` update follows every such change.
    #[wasm_bindgen(unchecked_return_type = "Eq | undefined")]
    pub fn eq(&self) -> Result<JsValue, JsError> {
        match self.inner.eq() {
            Some(eq) => to_js(&EqJs::from(&eq)),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// Builds the requests that apply a whole EQ. Throws when it is invalid or the device state it
    /// needs is not known yet. On devices whose presets live in the app this writes the device's
    /// flash; on devices that keep their own (`EqSpec.devicePresets`) it writes the selected preset.
    #[wasm_bindgen(js_name = setEq)]
    pub fn set_eq(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Eq")] eq: JsValue,
    ) -> Result<Vec<DeviceRequest>, JsError> {
        let requests = self.inner.set_eq(&eq_from_js(eq)?)?;
        Ok(requests.into_iter().map(DeviceRequest::from).collect())
    }

    /// The name the device stores with an EQ preset, or `undefined`.
    #[wasm_bindgen(js_name = eqPresetName)]
    pub fn eq_preset_name(&self, preset: u8) -> Option<String> {
        self.inner.eq_preset_name(preset)
    }

    /// The longest EQ preset name the device stores (bytes of printable ASCII), or `undefined` when presets
    /// cannot be renamed.
    #[wasm_bindgen(js_name = eqPresetNameMax)]
    pub fn eq_preset_name_max(&self) -> Option<usize> {
        self.inner.eq_preset_name_max()
    }

    /// Builds the requests that rename an EQ preset.
    #[wasm_bindgen(js_name = renameEqPreset)]
    pub fn rename_eq_preset(&mut self, preset: u8, name: &str) -> Result<Vec<DeviceRequest>, JsError> {
        let requests = self.inner.rename_eq_preset(preset, name)?;
        Ok(requests.into_iter().map(DeviceRequest::from).collect())
    }

    /// Whether the device can create EQ presets at all.
    #[wasm_bindgen(js_name = createsEqPresets)]
    pub fn creates_eq_presets(&self) -> bool {
        self.inner.creates_eq_presets()
    }

    /// Why a new EQ preset cannot be created now (in English), or `undefined` when it can.
    #[wasm_bindgen(js_name = createEqPresetUnavailable)]
    pub fn create_eq_preset_unavailable(&self) -> Option<String> {
        self.inner.create_eq_preset_unavailable().map(str::to_owned)
    }

    /// Builds the requests that create a new EQ preset (a copy of the selected one) and select it.
    #[wasm_bindgen(js_name = createEqPreset)]
    pub fn create_eq_preset(&mut self) -> Result<Vec<DeviceRequest>, JsError> {
        let requests = self.inner.create_eq_preset()?;
        Ok(requests.into_iter().map(DeviceRequest::from).collect())
    }

    /// An input report as a log compares it with earlier ones (what changes on its own zeroed), or `undefined`
    /// to compare it as it is.
    #[wasm_bindgen(js_name = logKey)]
    pub fn log_key(&self, report_id: u8, report: &[u8]) -> Option<Vec<u8>> {
        self.inner.log_key(report_id, report)
    }

    /// One-shot commands the device offers, such as recalling a scene (may change as the device reports its
    /// firmware).
    #[wasm_bindgen(unchecked_return_type = "ActionSpec[]")]
    pub fn actions(&self) -> Result<JsValue, JsError> {
        let actions: Vec<ActionSpecJs> = self
            .inner
            .actions()
            .iter()
            .map(|a| ActionSpecJs {
                key: a.id.key(),
                label: a.label,
                choices: choices_js(a.choices),
                confirm: a.confirm.as_ref().map(ConfirmJs::from),
                after: match a.after {
                    AfterAction::Nothing => "nothing",
                    AfterAction::Reread => "reread",
                    AfterAction::Reconnect(_) => "reconnect",
                },
                reconnect: match a.after {
                    AfterAction::Reconnect(r) => Some(r.into()),
                    _ => None,
                },
            })
            .collect();
        to_js(&actions)
    }

    /// Builds the requests of an action with one of its values. Throws when the device would not take it now.
    pub fn act(&mut self, key: &str, value: i32) -> Result<Vec<DeviceRequest>, JsError> {
        let requests = self.inner.act(action_id(key)?, value)?;
        Ok(requests.into_iter().map(DeviceRequest::from).collect())
    }

    /// The settings and actions grouped as the official app groups them (empty: one list).
    #[wasm_bindgen(unchecked_return_type = "Section[]")]
    pub fn sections(&self) -> Result<JsValue, JsError> {
        let sections: Vec<SectionJs> = self
            .inner
            .sections()
            .iter()
            .map(|s| SectionJs {
                key: s.key,
                label: s.label,
                note: s.note,
                items: s
                    .items
                    .iter()
                    .map(|item| match item {
                        SectionItem::Setting(id) => SectionItemJs::Setting { key: id.key() },
                        SectionItem::Action(id) => SectionItemJs::Action { key: id.key() },
                    })
                    .collect(),
            })
            .collect();
        to_js(&sections)
    }

    /// Whether setting `key` to `value` makes the device drop off USB and come back: how long to watch for the
    /// drop and to wait for it to return, or `undefined`.
    #[wasm_bindgen(js_name = reconnectAfter, unchecked_return_type = "Reconnect | undefined")]
    pub fn reconnect_after(&self, key: &str, value: i32) -> Result<JsValue, JsError> {
        match self.inner.reconnect_after(setting_id(key)?, value) {
            Some(r) => to_js(&ReconnectJs::from(r)),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// A question to ask before setting `key` to `value`, or `undefined`.
    #[wasm_bindgen(unchecked_return_type = "Confirm | undefined")]
    pub fn confirmation(&self, key: &str, value: i32) -> Result<JsValue, JsError> {
        match self.inner.confirmation(setting_id(key)?, value) {
            Some(c) => to_js(&ConfirmJs::from(c)),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// A question to ask before using an action with `value`, or `undefined`.
    #[wasm_bindgen(js_name = actionConfirmation, unchecked_return_type = "Confirm | undefined")]
    pub fn action_confirmation(&self, key: &str, value: i32) -> Result<JsValue, JsError> {
        match self.inner.action_confirmation(action_id(key)?, value) {
            Some(c) => to_js(&ConfirmJs::from(c)),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// Why a setting cannot be changed now (in English), or `undefined` when it can.
    pub fn unavailable(&self, key: &str) -> Result<Option<String>, JsError> {
        Ok(self.inner.unavailable(setting_id(key)?).map(str::to_owned))
    }

    /// Whether one choice of a setting cannot be chosen now.
    #[wasm_bindgen(js_name = choiceUnavailable)]
    pub fn choice_unavailable(&self, key: &str, value: i32) -> Result<bool, JsError> {
        Ok(self.inner.choice_unavailable(setting_id(key)?, value))
    }

    /// Why an action cannot be used now (in English), or `undefined` when it can.
    #[wasm_bindgen(js_name = actionUnavailable)]
    pub fn action_unavailable(&self, key: &str) -> Result<Option<String>, JsError> {
        Ok(self.inner.action_unavailable(action_id(key)?).map(str::to_owned))
    }

    /// The value one −/+ step from `value`, for settings whose steps the device makes uneven, or `undefined`
    /// (step by the setting's own `step`).
    pub fn step(&self, key: &str, value: i32, up: bool) -> Result<Option<i32>, JsError> {
        Ok(self.inner.step(setting_id(key)?, value, up))
    }

    /// What to send every `intervalMs` while connected (a heartbeat some devices need), or `undefined`.
    /// Ask once the init requests are done and again at each tick; stop when it returns `undefined`.
    pub fn keepalive(&self) -> Option<Keepalive> {
        self.inner.keepalive().map(|k| Keepalive { interval_ms: k.interval_ms, requests: k.requests })
    }

    // TOPPING PEQ: two channels, band switches, writes as the user edits, preset delete.

    /// How the device's EQ editor works beyond its `EqSpec`.
    #[wasm_bindgen(js_name = eqEditing, unchecked_return_type = "EqEditing")]
    pub fn eq_editing(&self) -> Result<JsValue, JsError> {
        to_js(&EqEditingJs::from(self.inner.eq_editing()))
    }

    /// Why the EQ cannot be written now (in English), or `undefined` when it can.
    #[wasm_bindgen(js_name = eqUnavailable)]
    pub fn eq_unavailable(&self) -> Option<String> {
        self.inner.eq_unavailable().map(str::to_owned)
    }

    /// The selected preset with both channels and the bands' switches, or `undefined` before it is read.
    #[wasm_bindgen(js_name = stereoEq, unchecked_return_type = "StereoEq | undefined")]
    pub fn stereo_eq(&self) -> Result<JsValue, JsError> {
        match self.inner.stereo_eq() {
            Some(eq) => to_js(&StereoEqJs::from(&eq)),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// Builds the requests the official editor sends for edits of the selected preset (`EqEditing.live`).
    #[wasm_bindgen(js_name = liveEq)]
    pub fn live_eq(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "EqEdit[]")] edits: JsValue,
    ) -> Result<Vec<DeviceRequest>, JsError> {
        let edits: Vec<EqEditJs> = serde_wasm_bindgen::from_value(edits).map_err(|e| JsError::new(&e.to_string()))?;
        let edits = edits.into_iter().map(eq::EqEdit::try_from).collect::<Result<Vec<_>, _>>()?;
        Ok(self.inner.live_eq(&edits)?.into_iter().map(DeviceRequest::from).collect())
    }

    /// What the official editor sends a while after the last value it wrote (`LiveEq.refreshMs`).
    #[wasm_bindgen(js_name = liveEqRefresh)]
    pub fn live_eq_refresh(&mut self) -> Vec<DeviceRequest> {
        self.inner.live_eq_refresh().into_iter().map(DeviceRequest::from).collect()
    }

    /// Builds the requests that store the selected preset as edited, selecting it first or not; none when nothing
    /// changed. Stores to the device's flash.
    #[wasm_bindgen(js_name = saveEq)]
    pub fn save_eq(&mut self, select: bool) -> Result<Vec<DeviceRequest>, JsError> {
        Ok(self.inner.save_eq(select)?.into_iter().map(DeviceRequest::from).collect())
    }

    /// Builds the requests that store a whole two-channel EQ into the selected preset. Stores to the device's flash.
    #[wasm_bindgen(js_name = setStereoEq)]
    pub fn set_stereo_eq(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "StereoEq")] eq: JsValue,
    ) -> Result<Vec<DeviceRequest>, JsError> {
        let eq: StereoEqJs = serde_wasm_bindgen::from_value(eq).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(self.inner.set_stereo_eq(&eq.try_into()?)?.into_iter().map(DeviceRequest::from).collect())
    }

    /// Builds the requests that edit the selected preset's channels apart (`true`) or as one. Going back to one while
    /// they differ copies the left channel over the right and stores the preset: ask first.
    #[wasm_bindgen(js_name = setEqSeparate)]
    pub fn set_eq_separate(&mut self, separate: bool) -> Result<Vec<DeviceRequest>, JsError> {
        Ok(self.inner.set_eq_separate(separate)?.into_iter().map(DeviceRequest::from).collect())
    }

    /// Whether the device can delete EQ presets at all.
    #[wasm_bindgen(js_name = deletesEqPresets)]
    pub fn deletes_eq_presets(&self) -> bool {
        self.inner.deletes_eq_presets()
    }

    /// Why an EQ preset cannot be deleted now (in English), or `undefined` when it can.
    #[wasm_bindgen(js_name = deleteEqPresetUnavailable)]
    pub fn delete_eq_preset_unavailable(&self, preset: u8) -> Option<String> {
        self.inner.delete_eq_preset_unavailable(preset).map(str::to_owned)
    }

    /// Builds the requests that delete an EQ preset. Ask first.
    #[wasm_bindgen(js_name = deleteEqPreset)]
    pub fn delete_eq_preset(&mut self, preset: u8) -> Result<Vec<DeviceRequest>, JsError> {
        Ok(self.inner.delete_eq_preset(preset)?.into_iter().map(DeviceRequest::from).collect())
    }
}

/// Requests to repeat while connected, and how often.
#[wasm_bindgen]
pub struct Keepalive {
    interval_ms: u32,
    requests: Vec<core::Request>,
}

#[wasm_bindgen]
impl Keepalive {
    #[wasm_bindgen(getter, js_name = intervalMs)]
    pub fn interval_ms(&self) -> u32 {
        self.interval_ms
    }

    /// The requests to send at each tick, in order.
    pub fn requests(&self) -> Vec<DeviceRequest> {
        self.requests.iter().cloned().map(DeviceRequest::from).collect()
    }
}

/// One packet to send, and how to recognise its reply.
#[wasm_bindgen]
pub struct DeviceRequest {
    inner: core::Request,
}

impl From<core::Request> for DeviceRequest {
    fn from(inner: core::Request) -> Self {
        DeviceRequest { inner }
    }
}

#[wasm_bindgen]
impl DeviceRequest {
    /// HID report id for `HIDDevice.sendReport`. 0 means unnumbered reports.
    #[wasm_bindgen(getter, js_name = reportId)]
    pub fn report_id(&self) -> u8 {
        self.inner.packet.report_id()
    }

    /// Report payload, without the report id.
    #[wasm_bindgen(getter)]
    pub fn data(&self) -> Vec<u8> {
        self.inner.packet.data().to_vec()
    }

    /// Whether to zero-pad `data` to the device's output report length for `reportId` (from its report
    /// descriptor) before sending, when it is shorter.
    #[wasm_bindgen(getter, js_name = padToReportSize)]
    pub fn pad_to_report_size(&self) -> bool {
        self.inner.packet.pads_to_report_size()
    }

    /// Whether to wait for a reply before sending the next request.
    #[wasm_bindgen(getter, js_name = expectsReply)]
    pub fn expects_reply(&self) -> bool {
        self.inner.reply.is_some()
    }

    #[wasm_bindgen(getter, js_name = timeoutMs)]
    pub fn timeout_ms(&self) -> u32 {
        self.inner.timeout_ms
    }

    /// How many times to resend when no reply arrives in time.
    #[wasm_bindgen(getter)]
    pub fn retries(&self) -> u8 {
        self.inner.retries
    }

    /// How long to wait after this request (once sent, or once its reply arrived) before the next.
    #[wasm_bindgen(getter, js_name = settleMs)]
    pub fn settle_ms(&self) -> u32 {
        self.inner.settle_ms
    }

    /// Whether an input report is the reply to this request. `report_id` is 0 for unnumbered reports.
    #[wasm_bindgen(js_name = isReply)]
    pub fn is_reply(&self, report_id: u8, report: &[u8]) -> bool {
        self.inner.is_reply(report_id, report)
    }

    /// The feature report to read with `HIDDevice.receiveFeatureReport` after sending, when the reply comes
    /// as a feature report; `undefined` when it comes as an input report or there is none.
    #[wasm_bindgen(getter, js_name = featureReportId)]
    pub fn feature_report_id(&self) -> Option<u8> {
        self.inner.feature_report_id()
    }

    /// Feature report data as `receiveFeatureReport` returned it, without the report id that Chrome puts
    /// first for numbered reports: what to pass to `isReply` and `Driver.handleInput`.
    #[wasm_bindgen(js_name = featureData)]
    pub fn feature_data(&self, report_id: u8, data: &[u8]) -> Vec<u8> {
        self.inner.feature_data(report_id, data).to_vec()
    }
}
