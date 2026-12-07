import { type Eq, type EqBand, type EqSpec, eqResponse, type FilterType, type Limits, type SettingSpec } from "../wasm/dacctl_wasm.js";
import { choiceLabel, coreText, settingLabel } from "./core-text.ts";
import { type MessageKey, t } from "./i18n.ts";
import { exportPresets, loadPresets, mergePresets, readPresetFile, savePresets, type UserPreset } from "./presets.ts";

/**
 * Parametric EQ editor. Band and Global Gain edits stay local until "Apply to device", because applying
 * writes the device's flash. Devices that keep their own presets (`spec.devicePresets`) get their EQ switch
 * (if the model has the `eq_enabled` setting) and preset choice in the panel, which change the device at
 * once (`setSetting`), and edit only their user presets. Without the setting the EQ counts as on unless the
 * driver reports `eq_enabled` 0.
 */
export interface EqPanel {
  readonly root: HTMLElement;
  /**
   * Shows the device's EQ. `undefined` means the driver has none to show: it is not known yet or, on
   * devices that keep their own presets, the EQ is off or the selected preset's values cannot be read.
   */
  show(eq: Eq | undefined): void;
  /** Shows an EQ setting the panel hosts (`eq_enabled`, `eq_preset`); others are ignored. */
  showSetting(key: string, value: number | undefined): void;
  /** Whether the panel holds edits not applied to the device ("Edited, not applied"), which a reload would lose. */
  hasUnappliedEdits(): boolean;
}

export interface EqActions {
  apply(eq: Eq): Promise<void>;
  /** Changes a setting the panel hosts. */
  setSetting?(key: string, value: number): Promise<void>;
  /** The name a device stores with one of its presets (`Driver.eqPresetName`), shown beside its number. */
  presetName?(preset: number): string | undefined;
  /** Renames a device preset, for devices that can (`Driver.eqPresetNameMax`, the longest name in bytes). */
  renamePreset?: { max: number; rename(preset: number, name: string): Promise<void> };
  /** Creates a device preset, for devices that can; `unavailable` says why not now. */
  createPreset?: { unavailable(): string | undefined; create(): Promise<void> };
}

/** The EQ settings a panel hosts for devices that keep their own presets. */
export interface EqDeviceSettings {
  enabled?: SettingSpec;
  preset?: SettingSpec;
}

/** Keys of the settings an EQ panel hosts instead of the settings list. */
export const EQ_PANEL_SETTINGS = ["eq_enabled", "eq_preset"];

/** Filter shapes with the short name of the sliders' menus (the same in every language) and the long name's key. */
const FILTERS: [FilterType, string, MessageKey][] = [
  ["peaking", "PK", "eq.filterPeaking"],
  ["low_shelf", "LS", "eq.filterLowShelf"],
  ["high_shelf", "HS", "eq.filterHighShelf"],
  ["band_pass", "BP", "eq.filterBandPass"],
  ["low_pass", "LP", "eq.filterLowPass"],
  ["high_pass", "HP", "eq.filterHighPass"],
  ["all_pass", "AP", "eq.filterAllPass"],
];

type View = "sliders" | "table";
type SliderMode = "gain" | "q";

const SVG_NS = "http://www.w3.org/2000/svg";
/** Chart coordinates: the height is fixed, the width follows the element so the chart never stretches. */
const WIDTH = 600;
const HEIGHT = 200;
const DB_RANGE = 18;
const CURVE_POINTS = 160;
/** Q sliders move on a log scale over this many steps. */
const Q_STEPS = 1000;
const VIEW_KEY = "dacctl.eqView";

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  return node;
}

/**
 * Whether the EQ has a global gain to set. A spec whose global gain range is a single value has none (TANCHJIM's
 * KT Micro earphones keep it at 0 dB): the panel hides its row and the start page leaves it out of the summary.
 */
export function hasGlobalGain(spec: Pick<EqSpec, "preampDb">): boolean {
  return spec.preampDb.min !== spec.preampDb.max;
}

function clone(eq: Eq): Eq {
  return { preampDb: eq.preampDb, bands: eq.bands.map((b) => ({ ...b })), preset: eq.preset };
}

const filterOf = (b: EqBand): FilterType => b.filter ?? "peaking";

/**
 * Same values at the device's resolution (half a step of 1/256 for Q and gain, a twentieth of a dB for
 * the global gain), ignoring the preset number.
 */
function sameEq(a: Eq, b: Eq): boolean {
  const near = (x: number, y: number, tolerance: number) => Math.abs(x - y) <= tolerance;
  return (
    near(a.preampDb, b.preampDb, 0.05) &&
    a.bands.length === b.bands.length &&
    a.bands.every(
      (x, i) =>
        near(x.freqHz, b.bands[i].freqHz, 0.5) &&
        near(x.q, b.bands[i].q, 0.5 / 256) &&
        near(x.gainDb, b.bands[i].gainDb, 0.5 / 256) &&
        filterOf(x) === filterOf(b.bands[i]),
    )
  );
}

/** The EQ at the device's resolution, as it would read back. */
function quantize(eq: Eq, spec: EqSpec): Eq {
  const snap = (v: number, l: Limits) => (l.step > 0 ? Math.round(v / l.step) * l.step : v);
  return {
    ...eq,
    preampDb: snap(eq.preampDb, spec.preampDb),
    bands: eq.bands.map((b) => ({ ...b, freqHz: snap(b.freqHz, spec.freqHz), q: snap(b.q, spec.q), gainDb: snap(b.gainDb, spec.gainDb) })),
  };
}

function inLimits(value: number, l: Limits): boolean {
  return Number.isFinite(value) && value >= l.min && value <= l.max;
}

function round(value: number, digits: number): number {
  const f = 10 ** digits;
  return Math.round(value * f) / f;
}

function formatFreq(hz: number): string {
  return hz >= 1000 ? `${round(hz / 1000, 2)}k` : String(Math.round(hz));
}

/** Tells a styled vertical slider how far to colour its track (see `input.vertical` in style.css). */
function showFill(slider: HTMLInputElement): void {
  const min = Number(slider.min);
  const span = Number(slider.max) - min;
  const fraction = span > 0 ? (Number(slider.value) - min) / span : 0;
  slider.style.setProperty("--fill", String(Math.min(1, Math.max(0, fraction))));
}

function segmented<T extends string>(options: [T, string][], onChange: (value: T) => void) {
  const buttons = options.map(([value, label]) => {
    const b = el("button", { type: "button", textContent: label });
    b.addEventListener("click", () => onChange(value));
    return [value, b] as const;
  });
  return {
    root: el("div", { className: "toggle" }, ...buttons.map(([, b]) => b)),
    select(value: T) {
      for (const [v, b] of buttons) b.classList.toggle("on", v === value);
    },
  };
}

export function createEqPanel(
  spec: EqSpec,
  modelId: string,
  actions: EqActions,
  deviceSettings: EqDeviceSettings = {},
): EqPanel {
  const devicePresets = spec.devicePresets;
  const hasFilters = spec.filterTypes.length > 1;
  const filterOptions = (short: boolean) =>
    FILTERS.filter(([type]) => spec.filterTypes.includes(type)).map(([type, abbreviation, name]) =>
      el("option", { value: type, textContent: short ? abbreviation : t(name) }),
    );
  const fMin = spec.freqHz.min;
  const fMax = spec.freqHz.max;
  let width = WIDTH;
  const x = (f: number) => (Math.log10(f / fMin) / Math.log10(fMax / fMin)) * width;
  const y = (db: number) => HEIGHT / 2 - (db / DB_RANGE) * (HEIGHT / 2);
  const freqs = Float64Array.from({ length: CURVE_POINTS }, (_, i) => fMin * (fMax / fMin) ** (i / (CURVE_POINTS - 1)));
  const qToSlider = (q: number) => (Math.log(q / spec.q.min) / Math.log(spec.q.max / spec.q.min)) * Q_STEPS;
  const sliderToQ = (v: number) => round(spec.q.min * (spec.q.max / spec.q.min) ** (v / Q_STEPS), 2);
  /** The flat setting, numbered as the official preset with the same values (NiceHCK "Balanced"). */
  const flat = (): Eq => {
    const eq: Eq = { preampDb: 0, bands: spec.defaultBands.map((b) => ({ ...b })) };
    return { ...eq, preset: spec.presets.find((p) => sameEq(p.eq, eq))?.eq.preset };
  };

  let device: Eq | undefined;
  /** Set when the driver last reported that it has no EQ to show (`show(undefined)`). */
  let noEq = false;
  let draft = flat();
  let busy = false;
  /** Set when the device reported its EQ while an apply was under way (drivers that read back). */
  let readBack = false;
  /** Device EQ switch and selected preset, for devices that keep their own presets. */
  let eqOn: number | undefined;
  let devicePreset: number | undefined;
  let userPresets = loadPresets(modelId, spec.bands);
  let view: View = localStorage.getItem(VIEW_KEY) === "table" ? "table" : "sliders";
  let mode: SliderMode = "gain";
  /** The validation problem the message shows, if any: cleared once the edit is valid again. */
  let problemShown: string | null = null;

  // Curve
  const chart = svg("svg", { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, class: "eq-curve", role: "img" });
  chart.setAttribute("aria-label", t("eq.response"));
  const grid = svg("g", {});
  const drawGrid = () => {
    grid.replaceChildren();
    for (const db of [-12, -6, 0, 6, 12]) {
      grid.append(svg("line", { x1: 0, x2: width, y1: y(db), y2: y(db), class: db === 0 ? "grid zero" : "grid" }));
      grid.append(Object.assign(svg("text", { x: 4, y: y(db) - 3, class: "axis" }), { textContent: `${db > 0 ? "+" : ""}${db}` }));
    }
    for (const f of [100, 1000, 10000]) {
      grid.append(svg("line", { x1: x(f), x2: x(f), y1: 0, y2: HEIGHT, class: "grid" }));
      grid.append(Object.assign(svg("text", { x: x(f) + 3, y: HEIGHT - 4, class: "axis" }), { textContent: formatFreq(f) }));
    }
  };
  drawGrid();
  const devicePath = svg("path", { class: "curve device" });
  const draftPath = svg("path", { class: "curve draft" });
  chart.append(grid, devicePath, draftPath);
  // Widen the coordinate space with the element, so a wide window gets a wide chart, not a tall one.
  new ResizeObserver(() => {
    const { width: w, height: h } = chart.getBoundingClientRect();
    const next = h > 0 ? Math.round((w / h) * HEIGHT) : 0;
    if (next <= 0 || next === width) return;
    width = next;
    chart.setAttribute("viewBox", `0 0 ${width} ${HEIGHT}`);
    drawGrid();
    render(false);
  }).observe(chart);
  const pathFor = (eq: Eq) => {
    const db = eqResponse(eq, spec.sampleRateHz, freqs);
    return Array.from(db, (v, i) => `${i === 0 ? "M" : "L"}${x(freqs[i]).toFixed(1)},${y(Math.max(-DB_RANGE, Math.min(DB_RANGE, v))).toFixed(1)}`).join("");
  };

  // Preset bar
  const presetSelect = el("select", { className: "eq-preset" });
  presetSelect.addEventListener("change", () => {
    const preset = presetByNumber(Number(presetSelect.value));
    if (preset) draft = { ...clone(preset.eq), preset: preset.number };
    message.textContent = "";
    render(true);
  });
  const saveButton = el("button", { type: "button", textContent: t("eq.save") });
  const saveAsButton = el("button", { type: "button", textContent: t("eq.saveAs") });
  const deleteButton = el("button", { type: "button", textContent: t("eq.delete") });
  const exportButton = el("button", { type: "button", textContent: t("eq.export") });
  const importButton = el("button", { type: "button", textContent: t("eq.import") });
  const importInput = el("input", { type: "file", accept: "application/json,.json", hidden: true });

  const storeUser = (presets: UserPreset[]) => {
    userPresets = presets;
    savePresets(modelId, presets);
  };
  const values = (eq: Eq): Eq => ({ preampDb: eq.preampDb, bands: eq.bands.map((b) => ({ ...b })) });
  const currentUser = () => userPresets.find((p) => p.index === draft.preset);
  saveButton.addEventListener("click", () => {
    const preset = currentUser();
    if (!preset) return;
    storeUser(userPresets.map((p) => (p === preset ? { ...p, eq: values(draft) } : p)));
    message.textContent = t("eq.saved", { name: preset.name });
    render(false);
  });
  saveAsButton.addEventListener("click", () => {
    const name = prompt(t("eq.presetName"), currentUser()?.name ?? t("eq.defaultName"))?.trim();
    if (!name) return;
    if (userPresets.some((p) => p.name === name) && !confirm(t("eq.confirmReplace", { name }))) return;
    try {
      storeUser(mergePresets(userPresets, [{ name, eq: values(draft) }]));
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
      return;
    }
    // The device learns the new number when this EQ is applied.
    draft.preset = userPresets.find((p) => p.name === name)?.index;
    message.textContent = t("eq.savedAs", { name, index: String(draft.preset) });
    render(false);
  });
  deleteButton.addEventListener("click", () => {
    const preset = currentUser();
    if (!preset || !confirm(t("eq.confirmDelete", { name: preset.name }))) return;
    storeUser(userPresets.filter((p) => p !== preset));
    message.textContent = t("eq.deleted", { name: preset.name });
    render(false);
  });
  exportButton.addEventListener("click", () => exportPresets(modelId, userPresets));
  importButton.addEventListener("click", () => importInput.click());
  importInput.addEventListener("change", async () => {
    const file = importInput.files?.[0];
    importInput.value = "";
    if (!file) return;
    try {
      const incoming = await readPresetFile(file, modelId, spec.bands);
      storeUser(mergePresets(userPresets, incoming));
      message.textContent = t("eq.imported", { count: incoming.length });
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
    }
    render(false);
  });

  // Device presets: EQ switch, preset choice and saving, in place of the preset library.
  const eqSwitch = el("input", { type: "checkbox", className: "switch" });
  eqSwitch.setAttribute("role", "switch");
  const switchLabel = deviceSettings.enabled ? settingLabel(deviceSettings.enabled) : t("eq.switch");
  eqSwitch.setAttribute("aria-label", switchLabel);
  const deviceSelect = el("select", { className: "eq-preset" });
  deviceSelect.setAttribute("aria-label", deviceSettings.preset ? settingLabel(deviceSettings.preset) : t("eq.preset"));
  const presetChoices = (deviceSettings.preset?.kind.type === "choice" ? deviceSettings.preset.kind.choices : []).map((c) => ({
    ...c,
    label: choiceLabel("eq_preset", c),
  }));
  const editable = (n: number | undefined) => n !== undefined && (devicePresets?.editable.includes(n) ?? false);
  const unknownPreset = el("option", { value: "", textContent: "—", hidden: true });
  deviceSelect.append(
    unknownPreset,
    el("optgroup", { label: t("eq.builtIn") }, ...presetChoices.filter((c) => !editable(c.value)).map((c) => el("option", { value: String(c.value), textContent: c.label }))),
    el("optgroup", { label: t("eq.user") }, ...presetChoices.filter((c) => editable(c.value)).map((c) => el("option", { value: String(c.value), textContent: c.label }))),
  );
  // Device presets with stored names show them: "EQ1: Bass 1" (as the official app's selector).
  const renameButton = el("button", { type: "button", textContent: t("eq.rename") });
  const createButton = el("button", { type: "button", textContent: t("eq.newPreset") });
  const nameOptions = () => {
    for (const option of deviceSelect.querySelectorAll("option")) {
      const choice = presetChoices.find((c) => String(c.value) === option.value);
      const name = choice && actions.presetName?.(choice.value);
      if (choice) option.textContent = name ? `${choice.label}: ${name}` : choice.label;
    }
  };
  renameButton.addEventListener("click", () => {
    const rename = actions.renamePreset;
    if (!rename || devicePreset === undefined) return;
    const name = prompt(t("eq.renamePrompt", { max: rename.max }), actions.presetName?.(devicePreset) ?? "");
    if (name === null) return;
    busy = true;
    render(true);
    void rename
      .rename(devicePreset, name)
      .catch((error: unknown) => (message.textContent = error instanceof Error ? error.message : String(error)))
      .finally(() => {
        busy = false;
        render(true);
      });
  });
  createButton.addEventListener("click", () => {
    const create = actions.createPreset;
    if (!create || create.unavailable() !== undefined || !confirm(t("eq.newPresetConfirm"))) return;
    busy = true;
    render(true);
    void create
      .create()
      .catch((error: unknown) => (message.textContent = error instanceof Error ? error.message : String(error)))
      .finally(() => {
        busy = false;
        render(true);
      });
  });
  const userLabels = presetChoices.filter((c) => editable(c.value)).map((c) => c.label);
  /** The presets that can be edited, for the hint: "USER1–USER10". */
  const userPresetNames = userLabels.length > 1 ? `${userLabels[0]}–${userLabels.at(-1)}` : (userLabels[0] ?? t("eq.aUserPreset"));
  const hint = el("p", { className: "eq-hint muted" });
  const setSetting = async (key: string, value: number) => {
    busy = true;
    render(true);
    try {
      await actions.setSetting?.(key, value);
    } finally {
      busy = false;
      render(true);
    }
  };
  eqSwitch.addEventListener("change", () => void setSetting("eq_enabled", eqSwitch.checked ? 1 : 0));
  deviceSelect.addEventListener("change", () => void setSetting("eq_preset", Number(deviceSelect.value)));
  const presetLabel = (n: number | undefined) => presetChoices.find((c) => c.value === n)?.label ?? (n === undefined ? "—" : `#${n}`);
  // Without an EQ switch here, the EQ counts as on unless the driver reported it off on the device.
  const hasSwitch = deviceSettings.enabled !== undefined;
  const isOn = () => (hasSwitch ? eqOn === 1 : eqOn !== 0);
  const offHint = t(hasSwitch ? "eq.hintOffSwitch" : "eq.hintOffDevice");

  // Sliders view
  const viewToggle = segmented<View>(
    [
      ["sliders", t("eq.sliders")],
      ["table", t("eq.table")],
    ],
    (v) => {
      view = v;
      localStorage.setItem(VIEW_KEY, v);
      render(true);
    },
  );
  const modeToggle = segmented<SliderMode>(
    [
      ["gain", t("eq.gain")],
      ["q", t("eq.q")],
    ],
    (m) => {
      mode = m;
      render(true);
    },
  );
  modeToggle.root.classList.add("mode");
  const columns = spec.defaultBands.map((_, i) => {
    const freq = el("input", { type: "number", className: "freq", min: String(fMin), max: String(fMax), step: "1" });
    const slider = el("input", { type: "range", className: "vertical" });
    const value = el("input", { type: "number", className: "value" });
    freq.addEventListener("input", () => edit(i, { freqHz: Number(freq.value) }));
    slider.addEventListener("input", () =>
      edit(i, mode === "gain" ? { gainDb: Number(slider.value) } : { q: sliderToQ(Number(slider.value)) }),
    );
    value.addEventListener("input", () => edit(i, mode === "gain" ? { gainDb: Number(value.value) } : { q: Number(value.value) }));
    const unit = el("span", { className: "unit" });
    const filter = el("select", { className: "filter" }, ...filterOptions(true));
    filter.setAttribute("aria-label", t("eq.bandFilter", { band: i + 1 }));
    filter.addEventListener("change", () => edit(i, { filter: filter.value as FilterType }));
    const root = el("div", { className: "eq-column" }, el("span", { className: "muted" }, String(i + 1)), freq, ...(hasFilters ? [filter] : []), unit, slider, value);
    return { root, freq, slider, value, unit, filter };
  });
  const slidersView = el("div", { className: "eq-sliders" }, ...columns.map((c) => c.root));

  // Table view
  const numberInput = (l: Limits, step: number) =>
    el("input", { type: "number", min: String(l.min), max: String(l.max), step: String(step) });
  const rows = spec.defaultBands.map((_, i) => {
    const freq = numberInput(spec.freqHz, 1);
    const gain = numberInput(spec.gainDb, 0.1);
    const gainSlider = el("input", { type: "range", min: String(spec.gainDb.min), max: String(spec.gainDb.max), step: "0.1" });
    const q = numberInput(spec.q, 0.01);
    freq.addEventListener("input", () => edit(i, { freqHz: Number(freq.value) }));
    q.addEventListener("input", () => edit(i, { q: Number(q.value) }));
    gain.addEventListener("input", () => edit(i, { gainDb: Number(gain.value) }));
    gainSlider.addEventListener("input", () => edit(i, { gainDb: Number(gainSlider.value) }));
    const filter = el("select", {}, ...filterOptions(false));
    filter.setAttribute("aria-label", t("eq.bandFilter", { band: i + 1 }));
    filter.addEventListener("change", () => edit(i, { filter: filter.value as FilterType }));
    const tr = el(
      "tr",
      {},
      el("td", { className: "muted" }, String(i + 1)),
      ...(hasFilters ? [el("td", {}, filter)] : []),
      el("td", {}, freq),
      el("td", { className: "gain" }, gainSlider, gain),
      el("td", {}, q),
    );
    return { tr, freq, gain, gainSlider, q, filter };
  });
  const table = el(
    "table",
    { className: "eq-bands" },
    el(
      "thead",
      {},
      el("tr", {}, el("th", {}, "#"), ...(hasFilters ? [el("th", {}, t("eq.columnType"))] : []), el("th", {}, t("eq.columnFreq")), el("th", {}, t("eq.columnGain")), el("th", {}, t("eq.q"))),
    ),
    el("tbody", {}, ...rows.map((r) => r.tr)),
  );

  const preampSlider = el("input", {
    type: "range",
    min: String(spec.preampDb.min),
    max: String(spec.preampDb.max),
    step: String(spec.preampDb.step || 1),
  });
  const preampValue = el("output", { className: "range-value" });
  preampSlider.addEventListener("input", () => {
    draft.preampDb = Number(preampSlider.value);
    render(false);
  });
  const preamp = el("div", { className: "eq-preamp" }, el("span", { className: "setting-label" }, t("eq.globalGain")), preampSlider, preampValue);
  preamp.hidden = !hasGlobalGain(spec);

  // Actions
  const applyButton = el("button", { type: "button", className: "primary", textContent: t("eq.apply") });
  const revertButton = el("button", { type: "button", textContent: t("eq.revert") });
  const flatButton = el("button", { type: "button", textContent: t("eq.flat") });
  const message = el("span", { className: "eq-message muted" });
  const status = el("span", { className: "muted" });

  applyButton.addEventListener("click", async () => {
    busy = true;
    render(true);
    message.textContent = t("eq.applying");
    readBack = false;
    try {
      const applied = clone(draft);
      await actions.apply(applied);
      if (!readBack) {
        device = applied;
      } else if (!sameEq(device!, quantize(applied, spec))) {
        // The device's own values are shown; the edits stay so they can be applied again.
        message.textContent = t("eq.notTaken");
        return;
      } else {
        draft = clone(device!);
      }
      message.textContent = devicePresets ? t("eq.appliedTo", { preset: presetLabel(devicePreset) }) : t("eq.applied");
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
    } finally {
      busy = false;
      render(true);
    }
  });
  revertButton.addEventListener("click", () => {
    if (device) draft = clone(device);
    message.textContent = "";
    render(true);
  });
  flatButton.addEventListener("click", () => {
    draft = devicePresets ? { ...flat(), preset: devicePreset } : flat();
    message.textContent = "";
    render(true);
  });

  const root = el(
    "section",
    { className: "card eq" },
    el("div", { className: "device-head" }, el("h2", {}, t("eq.title")), status),
    devicePresets
      ? el(
          "div",
          { className: "eq-toolbar" },
          ...(hasSwitch ? [el("label", { className: "eq-switch" }, eqSwitch, switchLabel)] : []),
          deviceSelect,
          ...(actions.renamePreset ? [renameButton] : []),
          ...(actions.createPreset ? [createButton] : []),
        )
      : el(
          "div",
          { className: "eq-toolbar" },
          presetSelect,
          saveButton,
          saveAsButton,
          deleteButton,
          el("span", { className: "spacer" }),
          exportButton,
          importButton,
          importInput,
        ),
    hint,
    chart,
    el("div", { className: "eq-toolbar" }, viewToggle.root, modeToggle.root),
    slidersView,
    table,
    preamp,
    el("div", { className: "eq-actions" }, applyButton, revertButton, flatButton, message),
  );

  function edit(i: number, change: Partial<EqBand>): void {
    Object.assign(draft.bands[i], change);
    render(false);
  }

  function problem(): string | null {
    if (!inLimits(draft.preampDb, spec.preampDb)) return t("eq.problemPreamp", { min: spec.preampDb.min, max: spec.preampDb.max });
    for (const [i, b] of draft.bands.entries()) {
      if (!inLimits(b.freqHz, spec.freqHz)) return t("eq.problemFreq", { band: i + 1, min: fMin, max: fMax });
      if (!inLimits(b.gainDb, spec.gainDb)) return t("eq.problemGain", { band: i + 1, min: spec.gainDb.min, max: spec.gainDb.max });
      if (!inLimits(b.q, spec.q)) return t("eq.problemQ", { band: i + 1, min: spec.q.min, max: spec.q.max });
    }
    return null;
  }

  /** Official or user preset stored under a preset number. */
  function presetByNumber(number: number | undefined): { name: string; number: number; eq: Eq } | undefined {
    if (number === undefined) return undefined;
    const official = spec.presets.find((p) => p.eq.preset === number);
    if (official) return { name: official.name, number, eq: official.eq };
    const user = userPresets.find((p) => p.index === number);
    return user && { name: user.name, number, eq: user.eq };
  }

  /**
   * How an EQ is called, going by its preset number as the official tool does: the preset's name,
   * "(edited)" when the values differ from it, or the bare number when no preset here has it.
   */
  function eqName(eq: Eq): string {
    const preset = presetByNumber(eq.preset);
    if (preset) return sameEq(preset.eq, eq) ? preset.name : t("eq.nameEdited", { name: preset.name });
    if (eq.preset !== undefined) return t("eq.nameCustom", { index: eq.preset });
    return spec.presets.find((p) => sameEq(p.eq, eq))?.name ?? t("eq.nameUnsaved");
  }

  function renderPresets(): void {
    const preset = presetByNumber(draft.preset);
    const selected = preset && sameEq(preset.eq, draft) ? String(preset.number) : "";
    const option = (number: number | undefined, label: string) =>
      el("option", { value: String(number), textContent: label, selected: String(number) === selected });
    presetSelect.replaceChildren(
      el("option", { value: "", textContent: eqName(draft), disabled: true, hidden: selected !== "", selected: selected === "" }),
      el("optgroup", { label: t("eq.official") }, ...spec.presets.map((p) => option(p.eq.preset, p.name))),
      el("optgroup", { label: t("eq.myPresets") }, ...userPresets.map((p) => option(p.index, `${p.name} (#${p.index})`))),
    );
  }

  /** Redraws. `inputs` also rewrites every input field (skipped while the user is typing). */
  function isEdited(): boolean {
    // A different preset number counts as a change too: applying writes it to the device.
    return device !== undefined && (!sameEq(draft, device) || (draft.preset !== undefined && draft.preset !== device.preset));
  }

  function render(inputs: boolean): void {
    const known = device !== undefined;
    const edited = isEdited();
    const invalid = problem();
    const typing = (input: HTMLInputElement) => !inputs && document.activeElement === input;

    columns.forEach((c, i) => {
      const b = draft.bands[i];
      if (mode === "gain") {
        Object.assign(c.slider, { min: String(spec.gainDb.min), max: String(spec.gainDb.max), step: "0.1" });
        Object.assign(c.value, { min: String(spec.gainDb.min), max: String(spec.gainDb.max), step: "0.1" });
        if (!typing(c.slider)) c.slider.value = String(b.gainDb);
        if (!typing(c.value)) c.value.value = String(round(b.gainDb, 2));
      } else {
        Object.assign(c.slider, { min: "0", max: String(Q_STEPS), step: "1" });
        Object.assign(c.value, { min: String(spec.q.min), max: String(spec.q.max), step: "0.01" });
        if (!typing(c.slider)) c.slider.value = String(qToSlider(b.q));
        if (!typing(c.value)) c.value.value = String(round(b.q, 2));
      }
      showFill(c.slider);
      c.filter.value = filterOf(b);
      if (!typing(c.freq)) c.freq.value = String(b.freqHz);
      c.unit.textContent = t(mode === "gain" ? "eq.unitGain" : "eq.unitQ");
    });
    rows.forEach((r, i) => {
      const b = draft.bands[i];
      if (!typing(r.freq)) r.freq.value = String(b.freqHz);
      if (!typing(r.gain)) r.gain.value = String(round(b.gainDb, 2));
      if (!typing(r.gainSlider)) r.gainSlider.value = String(b.gainDb);
      if (!typing(r.q)) r.q.value = String(round(b.q, 2));
      r.filter.value = filterOf(b);
    });
    preampSlider.value = String(draft.preampDb);
    preampValue.value = String(draft.preampDb);

    viewToggle.select(view);
    modeToggle.select(mode);
    root.classList.toggle("q-mode", mode === "q");
    modeToggle.root.hidden = view !== "sliders";
    slidersView.hidden = view !== "sliders";
    table.hidden = view !== "table";
    if (!devicePresets) renderPresets();
    // On devices that keep their own presets only a user preset with the EQ on can be edited.
    const on = isOn();
    const off = eqOn === 0;
    const canEdit = !devicePresets || (on && editable(devicePreset));
    // Nothing to read, rather than not read yet: the EQ is off or a preset without readable values is on.
    const unreadable = !known && noEq && eqOn !== undefined && !canEdit;

    for (const input of root.querySelectorAll<HTMLInputElement | HTMLSelectElement>("input, select")) {
      input.disabled = !known || busy || !canEdit;
    }
    importInput.disabled = false;
    eqSwitch.checked = eqOn === 1;
    eqSwitch.disabled = eqOn === undefined || busy;
    nameOptions();
    deviceSelect.value = devicePreset === undefined ? "" : String(devicePreset);
    renameButton.disabled = devicePreset === undefined || busy || actions.presetName?.(devicePreset) === undefined;
    const cannotCreate = actions.createPreset?.unavailable();
    createButton.disabled = busy || cannotCreate !== undefined;
    createButton.title = cannotCreate === undefined ? "" : coreText(cannotCreate);
    unknownPreset.hidden = devicePreset !== undefined;
    // As the official app, presets are chosen only with the EQ on.
    deviceSelect.disabled = devicePreset === undefined || !on || busy;
    // Shown once the EQ is known to be off (its values may never be read then), or on a built-in preset.
    hint.hidden = !devicePresets || !(off || ((known || unreadable) && on && !canEdit));
    hint.textContent = off ? offHint : t("eq.hintReadOnly", { names: userPresetNames });
    const currentPreset = currentUser();
    saveButton.disabled = !known || busy || !currentPreset || sameEq(currentPreset.eq, draft) || invalid !== null;
    saveAsButton.disabled = !known || busy || invalid !== null;
    deleteButton.disabled = !known || busy || !currentPreset;
    exportButton.disabled = userPresets.length === 0;
    applyButton.disabled = !edited || invalid !== null || busy || !canEdit;
    revertButton.disabled = !edited || busy;
    flatButton.disabled = !known || busy || !canEdit;
    status.textContent = !known
      ? unreadable
        ? t("eq.statusOnDevice", { name: off ? t("eq.statusOff") : presetLabel(devicePreset) })
        : off
          ? t("eq.statusOff")
          : t("eq.statusReading")
      : edited
        ? t("eq.statusEdited")
        : t("eq.statusOnDevice", { name: devicePresets ? presetLabel(devicePreset) : eqName(device!) });
    if (invalid) message.textContent = invalid;
    else if (problemShown !== null && message.textContent === problemShown) message.textContent = "";
    problemShown = invalid;
    chart.classList.toggle("edited", edited && !invalid);
    devicePath.setAttribute("d", known ? pathFor(device!) : "");
    draftPath.setAttribute("d", !invalid && edited ? pathFor(draft) : "");
  }

  render(true);
  return {
    root,
    show(eq) {
      // Another device preset was chosen: its values replace any edits.
      const switched = devicePresets !== null && eq !== undefined && device !== undefined && eq.preset !== device.preset;
      const editing = device !== undefined && !sameEq(draft, device) && !switched;
      if (busy) readBack = true;
      device = eq ? clone(eq) : undefined;
      noEq = eq === undefined;
      if (eq && !editing) draft = clone(eq);
      // A device preset without values to show: the editor goes back to flat rather than keep the values
      // of the preset before it.
      else if (!eq && devicePresets) draft = flat();
      render(true);
    },
    showSetting(key, value) {
      if (key === "eq_enabled") eqOn = value;
      else if (key === "eq_preset") devicePreset = value;
      else return;
      render(true);
    },
    hasUnappliedEdits() {
      return isEdited();
    },
  };
}
