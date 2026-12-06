import {
  type Eq,
  type EqSpec,
  eqResponse,
  type FilterType,
  type Limits,
  type ModelInfo,
  type UnsupportedModelInfo,
} from "../wasm/dacctl_wasm.js";
import { deviceImage, seal, verifiedMark } from "./devices.ts";
import { icon, PLUG, svgIcon } from "./icons.ts";
import { demoName } from "./mocks/index.ts";
import type { HidBlockerText } from "./support.ts";

// Pure helpers, tested in test/start.test.ts.

/** The brands of `models`, in the order they first come (the core lists models brand by brand). */
export function brandsOf(models: readonly Pick<ModelInfo, "vendor">[]): string[] {
  return [...new Set(models.map((m) => m.vendor))];
}

export interface ModelFilter {
  /** Only this brand's models (`null`: every brand). */
  brand: string | null;
  /** What was typed in the search box. */
  query: string;
}

/** Lower case, letters and digits only: "DC-Tonfa" and "dc tonfa" both come out "dctonfa". */
function fold(text: string): string {
  return text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
}

/**
 * Whether a model passes the brand chip and the search box: each word typed must appear in its brand and
 * name, ignoring case, spaces and punctuation ("btr 25", "fiio btr25" and "BTR-25" all find the BTR25).
 */
export function matchesFilter(model: Pick<ModelInfo, "vendor" | "name">, { brand, query }: ModelFilter): boolean {
  if (brand !== null && model.vendor !== brand) return false;
  const haystack = fold(model.vendor + model.name);
  return query.split(/\s+/).every((word) => haystack.includes(fold(word)));
}

/** "PCM/DSD Volume Match" as "PCM/DSD volume match": capitalised words after the first lose their capital. */
function sentenceCase(label: string): string {
  return label.replace(/(?<=\s)([A-Z])([a-z]+)\b/g, (_, first: string, rest: string) => first.toLowerCase() + rest);
}

/** Settings the summary gives a short name of its own, in the order it names them. */
const SHORT_NAMES: [key: string, name: string][] = [
  ["gain", "Gain"],
  ["digital_filter", "Digital filter"],
  ["balance", "Balance"],
  ["volume", "Volume"],
  ["pcm_trim", "PCM trim"],
  ["coaxial_output", "Coaxial out"],
];

/**
 * What a model's page offers, in a few short names, most telling first: its parametric EQ, the settings in
 * `SHORT_NAMES`, EQ presets and the EQ's global gain, then any other setting by its label. For the
 * Verified cards, such as "Gain · Digital filter · Balance · Volume".
 */
export function controlSummary({ settings, eq }: Pick<ModelInfo, "settings" | "eq">, limit = 4): string[] {
  const has = (key: string) => settings.some((s) => s.key === key);
  const names: string[] = [];
  if (eq) names.push(`${eq.bands}-band PEQ`);
  for (const [key, name] of SHORT_NAMES) {
    if (!has(key)) continue;
    names.push(key === "digital_filter" && has("dsd_filter") ? "Digital & DSD filter" : name);
  }
  if (has("eq_preset") || (eq?.presets.length ?? 0) > 0) names.push("Presets");
  if (eq) names.push("Global gain");
  // The EQ switch belongs to the PEQ; the DSD filter was named with the digital filter.
  const named = new Set([...SHORT_NAMES.map(([key]) => key), "eq_enabled", "eq_preset"]);
  if (has("digital_filter")) named.add("dsd_filter");
  const others = settings.filter((s) => !named.has(s.key)).map((s) => sentenceCase(s.label));
  return [...names, ...others].slice(0, limit);
}

/** How the EQ replica's chart maps frequency and gain to its coordinates, as the EQ panel's chart does. */
export interface CurveView {
  width: number;
  height: number;
  fMin: number;
  fMax: number;
  /** Gain at the top edge, and its negative at the bottom. */
  dbRange: number;
}

/** `count` frequencies from `fMin` to `fMax`, evenly spaced on a log scale. */
export function logSpaced(fMin: number, fMax: number, count: number): Float64Array {
  return Float64Array.from({ length: count }, (_, i) => fMin * (fMax / fMin) ** (i / (count - 1)));
}

/** Where a frequency and gain go on the chart. Gains beyond the range sit on its edge. */
export function curvePoint(view: CurveView, freqHz: number, db: number): [x: number, y: number] {
  const x = (Math.log10(freqHz / view.fMin) / Math.log10(view.fMax / view.fMin)) * view.width;
  const clamped = Math.max(-view.dbRange, Math.min(view.dbRange, db));
  return [x, view.height / 2 - (clamped / view.dbRange) * (view.height / 2)];
}

/** An SVG path through the response `db` at `freqs`. */
export function curvePath(view: CurveView, freqs: ArrayLike<number>, db: ArrayLike<number>): string {
  return Array.from({ length: freqs.length }, (_, i) => {
    const [x, y] = curvePoint(view, freqs[i], db[i]);
    return `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
  }).join("");
}

/** How far a slider at `value` is along its range, 0 to 1: the `--fill` of a styled slider. */
export function sliderFill(value: number, { min, max }: Pick<Limits, "min" | "max">): number {
  return max > min ? Math.min(1, Math.max(0, (value - min) / (max - min))) : 0;
}

/**
 * The example EQ of the start screen's replica, at the device's default frequencies: an edit (`draft`) and,
 * gentler, what the device has. Low shelf, peaks, high shelf; the same shapes and Q in both.
 */
const REPLICA_BANDS: { filter: FilterType; q: number; draft: number; device: number }[] = [
  { filter: "low_shelf", q: 0.7, draft: 0, device: 0 },
  { filter: "peaking", q: 0.8, draft: 4.5, device: 2.5 },
  { filter: "peaking", q: 1, draft: 2, device: 1 },
  { filter: "peaking", q: 1, draft: -1.5, device: -0.75 },
  { filter: "peaking", q: 1, draft: -1, device: -0.5 },
  { filter: "peaking", q: 1, draft: 0, device: 0 },
  { filter: "peaking", q: 1.2, draft: 1.5, device: 0.75 },
  { filter: "peaking", q: 1.4, draft: 3, device: 1 },
  { filter: "peaking", q: 2, draft: -2, device: 0 },
  { filter: "high_shelf", q: 0.7, draft: -1, device: -0.5 },
];
const REPLICA_PREAMP_DB = -3;

/** The replica's two EQs for a device with `spec`; bands it has beyond the example's stay flat. */
export function replicaEqs(spec: EqSpec): { device: Eq; draft: Eq } {
  const eq = (which: "draft" | "device"): Eq => ({
    preampDb: REPLICA_PREAMP_DB,
    bands: spec.defaultBands.map((band, i) => {
      const example = REPLICA_BANDS[i];
      return example ? { freqHz: band.freqHz, q: example.q, gainDb: example[which], filter: example.filter } : { ...band };
    }),
  });
  return { device: eq("device"), draft: eq("draft") };
}

// The screen

export interface StartScreenOptions {
  /** Supported models, in the core's order. */
  models: readonly ModelInfo[];
  /** Models known not to work, counted in the footnote. */
  unsupported: readonly UnsupportedModelInfo[];
  /**
   * Why this browser can't connect (`null`: it can). Its sentence replaces the lead, and the Connect
   * buttons are marked unavailable but still clickable, to say why.
   */
  blocker: HidBlockerText | null;
  /** A Connect button was pressed: on a model's card or tile, or the hero's (any supported device). */
  onConnect(model?: ModelInfo): void;
  /** The footnote's "Unsupported" was pressed. */
  onShowUnsupported(): void;
}

export interface StartScreen {
  readonly root: HTMLElement;
}

/** The model whose EQ page the hero shows, and whose simulator it offers. */
const HERO_MODEL = "fiio.btr25";
/** A triangle pointing right: open a simulator. Filled, not stroked (style.css). */
const PLAY = "M8 5.5v13l10.5-6.5Z";
const CHECK = "m5 12.5 4.5 4.5L19 7.5";
const SEARCH = ["M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14Z", "m20 20-4-4"];
const SVG_NS = "http://www.w3.org/2000/svg";

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>, text?: string): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  if (text !== undefined) node.textContent = text;
  return node;
}

function playIcon(): SVGSVGElement {
  return svgIcon({ d: PLAY, className: "play" });
}

/** The `?demo=` link of a model's simulator, or `undefined` without one. */
function simulatorHref(modelId: string): string | undefined {
  const name = demoName(modelId);
  return name === undefined ? undefined : `?${new URLSearchParams({ demo: name })}`;
}

/** A product photo, or an empty box without one. Below the fold until scrolled to, so it loads lazily. */
function photo(model: ModelInfo, className: string): HTMLElement {
  const src = deviceImage(model.id);
  const box = el("span", { className });
  if (src) box.append(el("img", { src, alt: "", loading: "lazy", decoding: "async" }));
  return box;
}

function formatFreq(hz: number): string {
  return hz >= 1000 ? `${Math.round(hz / 10) / 100}k` : String(Math.round(hz));
}

function formatGain(db: number): string {
  return db > 0 ? `+${db}` : String(db);
}

/**
 * A still copy of a device's EQ panel (`model.eq`) holding an edit that is not applied: the device's curve
 * dashed, the edit solid. Built from the same classes as the real panel (eq.ts) so it looks the same, but
 * inert: nothing in it can be focused or clicked. To assistive tech it is one picture with a summary.
 */
function eqReplica(model: ModelInfo): HTMLElement | null {
  const spec = model.eq;
  if (!spec) return null;
  const { device, draft } = replicaEqs(spec);
  const view: CurveView = { width: 600, height: 170, fMin: spec.freqHz.min, fMax: spec.freqHz.max, dbRange: 18 };

  const chart = svg("svg", { viewBox: `0 0 ${view.width} ${view.height}`, class: "eq-curve edited" });
  for (const db of [-12, -6, 0, 6, 12]) {
    const [, y] = curvePoint(view, view.fMin, db);
    chart.append(svg("line", { x1: 0, x2: view.width, y1: y, y2: y, class: db === 0 ? "grid zero" : "grid" }));
    chart.append(svg("text", { x: 4, y: y - 3, class: "axis" }, `${db > 0 ? "+" : ""}${db}`));
  }
  for (const f of [100, 1000, 10000]) {
    const [x] = curvePoint(view, f, 0);
    chart.append(svg("line", { x1: x, x2: x, y1: 0, y2: view.height, class: "grid" }));
    chart.append(svg("text", { x: x + 3, y: view.height - 4, class: "axis" }, formatFreq(f)));
  }
  const freqs = logSpaced(view.fMin, view.fMax, 160);
  for (const [eq, className] of [
    [device, "curve device"],
    [draft, "curve draft"],
  ] as const) {
    chart.append(svg("path", { class: className, d: curvePath(view, freqs, eqResponse(eq, spec.sampleRateHz, freqs)) }));
  }
  // A dot on the edit at each band it boosts or cuts.
  const shaped = draft.bands.filter((b) => b.gainDb !== 0);
  const atBands = eqResponse(draft, spec.sampleRateHz, shaped.map((b) => b.freqHz));
  shaped.forEach((band, i) => {
    const [cx, cy] = curvePoint(view, band.freqHz, atBands[i]);
    chart.append(svg("circle", { class: "dot", cx: cx.toFixed(1), cy: cy.toFixed(1), r: 3.5 }));
  });

  const toggle = (labels: string[]) =>
    el("div", { className: "toggle" }, ...labels.map((label, i) => el("button", { type: "button", className: i === 0 ? "on" : "" }, label)));
  const enabled = model.settings.find((s) => s.key === "eq_enabled");
  const presets = model.settings.find((s) => s.key === "eq_preset");
  const firstUser = spec.devicePresets?.editable[0];
  const presetName = presets?.kind.type === "choice" ? presets.kind.choices.find((c) => c.value === firstUser)?.label : undefined;
  const toolbar = el(
    "div",
    { className: "eq-toolbar" },
    ...(enabled ? [el("label", { className: "eq-switch" }, el("input", { type: "checkbox", className: "switch", checked: true }), enabled.label)] : []),
    ...(presetName ? [el("select", { className: "eq-preset" }, el("option", {}, presetName))] : []),
    el("span", { className: "spacer" }),
    toggle(["Sliders", "Table"]),
    toggle(["Gain", "Q"]),
  );

  const columns = draft.bands.map((band, i) => {
    const slider = el("input", {
      type: "range",
      className: "vertical",
      min: String(spec.gainDb.min),
      max: String(spec.gainDb.max),
      step: "0.1",
      value: String(band.gainDb),
    });
    slider.style.setProperty("--fill", String(sliderFill(band.gainDb, spec.gainDb)));
    const changed = band.gainDb !== device.bands[i].gainDb;
    return el(
      "div",
      { className: changed ? "eq-column changed" : "eq-column" },
      el("span", { className: "muted" }, String(i + 1)),
      el("span", { className: "box" }, formatFreq(band.freqHz)),
      slider,
      el("span", { className: "box value" }, formatGain(band.gainDb)),
    );
  });
  const preamp = el(
    "div",
    { className: "eq-preamp" },
    el("span", { className: "setting-label" }, "Global Gain (dB)"),
    el("input", {
      type: "range",
      min: String(spec.preampDb.min),
      max: String(spec.preampDb.max),
      step: "0.1",
      value: String(draft.preampDb),
    }),
    el("output", { className: "range-value" }, String(draft.preampDb)),
  );
  const sliders = el("div", { className: "eq-sliders" }, ...columns);
  sliders.style.setProperty("--bands", String(columns.length));
  const panel = el(
    "div",
    { className: "card eq start-eq", inert: true },
    el("div", { className: "device-head" }, el("span", { className: "start-eq-title" }, "Parametric EQ"), el("span", { className: "muted" }, "Edited, not applied")),
    toolbar,
    chart,
    sliders,
    preamp,
    el(
      "div",
      { className: "eq-actions" },
      el("button", { type: "button", className: "primary" }, "Apply to device"),
      el("button", { type: "button" }, "Revert"),
      el("button", { type: "button" }, "Flat"),
    ),
  );

  const figure = el(
    "figure",
    { className: "start-preview" },
    el("span", { className: "start-preview-label" }, `What a device page looks like · ${model.name} simulator`),
    panel,
    el(
      "figcaption",
      {},
      el("span", { className: "start-key start-key-device" }, "On the device"),
      el("span", { className: "start-key" }, "Your edit, sent when you press Apply to device"),
    ),
  );
  figure.setAttribute("role", "img");
  figure.setAttribute(
    "aria-label",
    `Example of a device page: the ${model.name}'s parametric EQ with an edit, drawn as a solid line over the ` +
      "dashed curve on the device. The edit is sent only when you press Apply to device.",
  );
  return figure;
}

/** A sparkline of an EQ curve for the "Parametric EQ" chip. */
function sparkline(): SVGSVGElement {
  const points = Array.from({ length: 40 }, (_, i) => {
    const t = i / 39;
    const v = Math.sin(t * Math.PI * 2.2) * 0.6 + Math.sin(t * Math.PI * 5) * 0.25;
    return `${i === 0 ? "M" : "L"}${(t * 64).toFixed(1)},${(11 - v * 7).toFixed(1)}`;
  });
  const spark = svg("svg", { viewBox: "0 0 64 22", class: "start-spark" });
  spark.append(svg("line", { x1: 0, x2: 64, y1: 11, y2: 11 }), svg("path", { d: points.join("") }));
  return spark;
}

/**
 * The kinds of settings, each with a still miniature of its control. The names are read out as a list; the
 * miniatures are hidden from assistive tech.
 */
function settingChips(): HTMLElement {
  const mini = (className: string, ...children: (Node | string)[]) => {
    const node = el("span", { className }, ...children);
    node.setAttribute("aria-hidden", "true");
    return node;
  };
  const segmented = (labels: string[], on: string) =>
    mini("start-mini-segmented", ...labels.map((label) => el("span", { className: label === on ? "on" : "" }, label)));
  const select = (value: string) => mini("start-mini-select", value);
  const range = (at: number) => {
    const node = mini("start-mini-range");
    node.style.setProperty("--at", String(at));
    return node;
  };
  const value = (text: string) => mini("start-mini-value", text);
  const chips: [string, ...(Node | string)[]][] = [
    ["Gain", segmented(["Low", "High"], "High")],
    ["Digital filter", select("FAST-LL")],
    ["Channel balance", range(0.5), value("Centre")],
    ["Parametric EQ", mini("start-mini-spark", sparkline())],
    ["Presets", select("USER1")],
    ["Global gain", value("-3 dB")],
    ["Coaxial output", mini("start-mini-switch")],
    ["Volume", range(0.4), value("40")],
  ];
  const titleId = "start-settings-title";
  const section = el(
    "section",
    { className: "start-settings" },
    el("h2", { className: "start-label", id: titleId }, "Settings you can change"),
    el(
      "ul",
      { className: "start-chips" },
      ...chips.map(([name, ...control]) => el("li", { className: "start-chip" }, el("span", { className: "start-chip-name" }, name), ...control)),
    ),
    el("p", { className: "start-note" }, "Which ones depends on the model: each page shows only what that device has."),
  );
  section.setAttribute("aria-labelledby", titleId);
  return section;
}

/** Marks a Connect button unavailable in a browser that can't connect, described by the sentence saying why. */
function markBlocked(button: HTMLButtonElement, reasonId: string): void {
  button.setAttribute("aria-disabled", "true");
  button.setAttribute("aria-describedby", reasonId);
}

/**
 * The start screen, shown while no device is open. A hero says what DACctl does, with Connect, the BTR25
 * simulator and a still copy of its EQ page; chips show the kinds of settings; then every supported model:
 * Verified ones as large photo cards (what each controls, Connect, Try simulator), Unverified ones as compact
 * tiles (a click connects, ▸ opens the simulator). Brand chips and a search box filter both; a section left
 * empty hides. A footnote counts the models known not to work and points to "Unsupported" in the sidebar.
 */
export function createStartScreen({ models, unsupported, blocker, onConnect, onShowUnsupported }: StartScreenOptions): StartScreen {
  const brands = brandsOf(models);
  const reasonId = "start-lead";

  // Hero
  const connect = el("button", { type: "button", className: "primary" }, icon(...PLUG), "Connect device");
  connect.addEventListener("click", () => onConnect());
  if (blocker) markBlocked(connect, reasonId);
  const heroModel = models.find((m) => m.id === HERO_MODEL);
  const heroDemo = heroModel && simulatorHref(heroModel.id);
  const everySimulated = models.every((m) => simulatorHref(m.id) !== undefined);
  const facts: (Node | string)[][] = [
    ["Reads the current settings first and writes nothing until you change something."],
    ["Most settings change right away; EQ band edits wait until you press ", el("strong", {}, "Apply to device"), "."],
    [everySimulated ? "No device at hand? Every model below opens in a simulator." : "No device at hand? Try a simulator below."],
  ];
  const replica = heroModel ? eqReplica(heroModel) : null;
  const hero = el(
    "section",
    { className: "start-hero" },
    el(
      "div",
      { className: "start-hero-text" },
      el("p", { className: "start-eyebrow" }, `USB DACs and amps · ${brands.join(", ")}`),
      el("h1", {}, "Tune your DAC from a browser tab"),
      el(
        "p",
        { className: "start-lead", id: reasonId },
        blocker?.intro ??
          `Gain, digital filter, channel balance and parametric EQ for ${models.length} models. ` +
            "Works in Chrome or Edge on a computer; nothing to install.",
      ),
      el(
        "div",
        { className: "start-actions" },
        connect,
        ...(heroModel && heroDemo
          ? [el("a", { className: "start-button", href: heroDemo }, playIcon(), `Try the ${heroModel.name} simulator`)]
          : []),
      ),
      el("ul", { className: "start-facts" }, ...facts.map((fact) => el("li", {}, icon(CHECK), el("span", {}, ...fact)))),
    ),
    ...(replica ? [replica] : []),
  );

  // Verified models: large cards.
  const cards = models
    .filter((m) => m.verified)
    .map((model) => {
      const connectModel = el("button", { type: "button", className: "primary" }, icon(...PLUG), "Connect");
      connectModel.setAttribute("aria-label", `Connect ${model.name}`);
      connectModel.addEventListener("click", () => onConnect(model));
      if (blocker) markBlocked(connectModel, reasonId);
      const demo = simulatorHref(model.id);
      const tryIt = demo ? el("a", { className: "start-button", href: demo }, playIcon(), "Try simulator") : null;
      tryIt?.setAttribute("aria-label", `Try simulator for ${model.name}`);
      const li = el(
        "li",
        { className: "start-card" },
        photo(model, "start-plate"),
        el("span", { className: "start-card-brand" }, model.vendor),
        el("h4", { className: "start-card-name" }, model.name, verifiedMark()),
        // Each name and the dot after it make a box (style.css), so lines break only between names.
        el(
          "p",
          { className: "start-card-does" },
          ...controlSummary(model).flatMap((name, i, all) => [
            i === 0 ? "" : " ",
            el("span", {}, i === all.length - 1 ? name : `${name} ·`),
          ]),
        ),
        el("div", { className: "start-card-actions" }, connectModel, ...(tryIt ? [tryIt] : [])),
      );
      return { model, li };
    });

  // Unverified models: compact tiles. The tile is one button that connects; ▸ beside it opens the simulator.
  const tiles = models
    .filter((m) => !m.verified)
    .map((model) => {
      const main = el(
        "button",
        { type: "button", className: "start-tile-main" },
        photo(model, "start-thumb"),
        el(
          "span",
          { className: "start-tile-text" },
          el("span", { className: "start-tile-name" }, model.name),
          el("span", { className: "start-tile-meta" }, model.vendor, " ", el("span", { className: "start-tag" }, "Unverified")),
        ),
      );
      main.setAttribute("aria-label", `Connect ${model.name}, ${model.vendor}, Unverified`);
      main.addEventListener("click", () => onConnect(model));
      const demo = simulatorHref(model.id);
      const sim = demo ? el("a", { className: "start-tile-sim", href: demo }, playIcon()) : null;
      if (sim) {
        sim.setAttribute("aria-label", `Try simulator for ${model.name}`);
        sim.dataset.tip = "Try simulator";
      }
      return { model, li: el("li", { className: "start-tile" }, main, ...(sim ? [sim] : [])) };
    });

  // Filters
  const filter: ModelFilter = { brand: null, query: "" };
  const search = el("input", { type: "search", placeholder: "Find your model", autocomplete: "off", spellcheck: false });
  const searchBox = el("label", { className: "start-search" }, icon(...SEARCH), el("span", { className: "visually-hidden" }, "Find your model"), search);
  const brandButtons = [null, ...brands].map((brand) => {
    const count = brand === null ? 0 : models.filter((m) => m.vendor === brand).length;
    const button = el(
      "button",
      { type: "button" },
      brand ?? "All brands",
      ...(brand === null ? [] : [el("span", { className: "start-count" }, String(count))]),
    );
    button.addEventListener("click", () => {
      filter.brand = brand;
      render();
    });
    return { brand, button };
  });
  const brandGroup = el("div", { className: "start-brands" }, ...brandButtons.map((b) => b.button));
  brandGroup.setAttribute("role", "group");
  brandGroup.setAttribute("aria-label", "Brand");

  /** A section of models under a label with how many it shows, such as "Verified · 4". */
  const group = (mark: Node[], title: string, description: (Node | string)[], list: HTMLElement) => {
    const count = el("span", { className: "start-count" });
    const head = el("h3", { className: "start-label" }, ...mark, el("span", {}, title, " ", count));
    const root = el("section", { className: "start-group" }, el("div", { className: "start-group-head" }, head, el("p", {}, ...description)), list);
    return { root, count };
  };
  const simulatorMark = playIcon();
  simulatorMark.removeAttribute("aria-hidden");
  simulatorMark.setAttribute("role", "img");
  simulatorMark.setAttribute("aria-label", "Try simulator");
  simulatorMark.classList.add("start-inline-play");
  const verified = group(
    [seal()],
    "Verified",
    ["Tested on a real device."],
    el("ul", { className: "start-cards" }, ...cards.map((c) => c.li)),
  );
  const unverified = group(
    [],
    "Unverified",
    [
      "Built from the maker's official app, not yet tested on real hardware. Click one to connect it; ",
      simulatorMark,
      " opens its simulator.",
    ],
    el("ul", { className: "start-tiles" }, ...tiles.map((t) => t.li)),
  );

  const reset = el("button", { type: "button" }, "Reset filters");
  const empty = el("p", { className: "start-empty" }, "No model matches. ", reset);
  // Says how many models match, a moment after the filters change, for screen readers.
  const status = el("p", { className: "visually-hidden" });
  status.setAttribute("role", "status");
  let statusTimer: ReturnType<typeof setTimeout> | undefined;

  const showUnsupported = el("button", { type: "button", className: "start-inline-link" }, "Unsupported");
  showUnsupported.addEventListener("click", onShowUnsupported);
  const footnote = el(
    "p",
    { className: "start-footnote", hidden: unsupported.length === 0 },
    `Not on the list? ${unsupported.length} model${unsupported.length === 1 ? " is" : "s are"} known not to work yet; `,
    showUnsupported,
    " in the sidebar says why.",
  );

  const devicesTitle = el("h2", { id: "start-devices-title" }, "Devices");
  const devices = el(
    "section",
    { className: "start-devices" },
    el("div", { className: "start-devices-head" }, devicesTitle, searchBox),
    brandGroup,
    verified.root,
    unverified.root,
    empty,
    status,
    footnote,
  );
  devices.setAttribute("aria-labelledby", devicesTitle.id);

  function render(): void {
    const show = (items: { model: ModelInfo; li: HTMLElement }[]) =>
      items.reduce((shown, { model, li }) => {
        li.hidden = !matchesFilter(model, filter);
        return shown + (li.hidden ? 0 : 1);
      }, 0);
    const verifiedShown = show(cards);
    const unverifiedShown = show(tiles);
    verified.root.hidden = verifiedShown === 0;
    unverified.root.hidden = unverifiedShown === 0;
    verified.count.textContent = String(verifiedShown);
    unverified.count.textContent = String(unverifiedShown);
    const shown = verifiedShown + unverifiedShown;
    empty.hidden = shown > 0;
    for (const { brand, button } of brandButtons) button.setAttribute("aria-pressed", String(brand === filter.brand));
    clearTimeout(statusTimer);
    statusTimer = setTimeout(() => {
      status.textContent = shown === 0 ? "No model matches." : `${shown} model${shown === 1 ? "" : "s"} shown.`;
    }, 500);
  }
  search.addEventListener("input", () => {
    filter.query = search.value;
    render();
  });
  reset.addEventListener("click", () => {
    filter.brand = null;
    filter.query = search.value = "";
    render();
    // The button hides with the message; the search box is where the user goes on from.
    search.focus();
  });
  render();
  clearTimeout(statusTimer);

  const root = el("div", { className: "start" }, hero, settingChips(), devices);
  return { root };
}
