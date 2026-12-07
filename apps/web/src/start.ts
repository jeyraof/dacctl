import {
  type Eq,
  type EqSpec,
  eqResponse,
  type FilterType,
  type Limits,
  type ModelInfo,
  type UnsupportedModelInfo,
} from "../wasm/dacctl_wasm.js";
import { choiceLabel, settingLabel } from "./core-text.ts";
import { hasGlobalGain } from "./eq.ts";
import { type Html, h, html } from "./html.ts";
import { translateHtml } from "./i18n.ts";
import { iconHtml } from "./icons.ts";
import { routePath } from "./routes.ts";
import type { HidBlockerText } from "./support.ts";
import { CHECK, hydrateConnects, modelGroups, playIconHtml, plugIconHtml, say, simulatorHref, type ViewContext } from "./view.ts";

export { controlSummary } from "./view.ts";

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

// The screen, rendered as markup (in the browser and by the build's pre-render) and then wired up.

/** The model whose EQ page the hero shows, and whose simulator it offers. */
const HERO_MODEL = "fiio.btr25";
const SEARCH = ["M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14Z", "m20 20-4-4"];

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
function eqReplica(ctx: ViewContext, model: ModelInfo): Html | null {
  const spec = model.eq;
  if (!spec) return null;
  const { device, draft } = replicaEqs(spec);
  const view: CurveView = { width: 600, height: 170, fMin: spec.freqHz.min, fMax: spec.freqHz.max, dbRange: 18 };
  const apply = say(ctx, "eq.apply");

  const grid: Html[] = [];
  for (const db of [-12, -6, 0, 6, 12]) {
    const [, y] = curvePoint(view, view.fMin, db);
    grid.push(h("line", { x1: 0, x2: view.width, y1: y, y2: y, class: db === 0 ? "grid zero" : "grid" }));
    grid.push(h("text", { x: 4, y: y - 3, class: "axis" }, `${db > 0 ? "+" : ""}${db}`));
  }
  for (const f of [100, 1000, 10000]) {
    const [x] = curvePoint(view, f, 0);
    grid.push(h("line", { x1: x, x2: x, y1: 0, y2: view.height, class: "grid" }));
    grid.push(h("text", { x: x + 3, y: view.height - 4, class: "axis" }, formatFreq(f)));
  }
  const freqs = logSpaced(view.fMin, view.fMax, 160);
  const curves = (
    [
      [device, "curve device"],
      [draft, "curve draft"],
    ] as const
  ).map(([eq, className]) => h("path", { class: className, d: curvePath(view, freqs, eqResponse(eq, spec.sampleRateHz, freqs)) }));
  // A dot on the edit at each band it boosts or cuts.
  const shaped = draft.bands.filter((b) => b.gainDb !== 0);
  const atBands = eqResponse(draft, spec.sampleRateHz, shaped.map((b) => b.freqHz));
  const dots = shaped.map((band, i) => {
    const [cx, cy] = curvePoint(view, band.freqHz, atBands[i]);
    return h("circle", { class: "dot", cx: cx.toFixed(1), cy: cy.toFixed(1), r: 3.5 });
  });
  const chart = h("svg", { viewBox: `0 0 ${view.width} ${view.height}`, class: "eq-curve edited" }, grid, curves, dots);

  const toggle = (labels: string[]) =>
    h("div", { class: "toggle" }, ...labels.map((label, i) => h("button", { type: "button", class: i === 0 ? "on" : null }, label)));
  const enabled = model.settings.find((s) => s.key === "eq_enabled");
  const presets = model.settings.find((s) => s.key === "eq_preset");
  const firstUser = spec.devicePresets?.editable[0];
  const preset = presets?.kind.type === "choice" ? presets.kind.choices.find((c) => c.value === firstUser) : undefined;
  const presetName = preset && choiceLabel("eq_preset", preset, ctx.lang);
  const toolbar = h(
    "div",
    { class: "eq-toolbar" },
    enabled
      ? h("label", { class: "eq-switch" }, h("input", { type: "checkbox", class: "switch", checked: true }), settingLabel(enabled, ctx.lang))
      : null,
    presetName ? h("select", { class: "eq-preset" }, h("option", {}, presetName)) : null,
    h("span", { class: "spacer" }),
    toggle([say(ctx, "eq.sliders"), say(ctx, "eq.table")]),
    toggle([say(ctx, "eq.gain"), say(ctx, "eq.q")]),
  );

  const columns = draft.bands.map((band, i) => {
    const changed = band.gainDb !== device.bands[i].gainDb;
    return h(
      "div",
      { class: changed ? "eq-column changed" : "eq-column" },
      h("span", { class: "muted" }, String(i + 1)),
      h("span", { class: "box" }, formatFreq(band.freqHz)),
      h("input", {
        type: "range",
        class: "vertical",
        min: spec.gainDb.min,
        max: spec.gainDb.max,
        step: "0.1",
        value: band.gainDb,
        style: `--fill: ${sliderFill(band.gainDb, spec.gainDb)};`,
      }),
      h("span", { class: "box value" }, formatGain(band.gainDb)),
    );
  });
  const preamp = h(
    "div",
    { class: "eq-preamp", hidden: !hasGlobalGain(spec) },
    h("span", { class: "setting-label" }, say(ctx, "eq.globalGain")),
    h("input", { type: "range", min: spec.preampDb.min, max: spec.preampDb.max, step: "0.1", value: draft.preampDb }),
    h("output", { class: "range-value" }, String(draft.preampDb)),
  );
  const panel = h(
    "div",
    { class: "card eq start-eq", inert: true },
    h("div", { class: "device-head" }, h("span", { class: "start-eq-title" }, say(ctx, "eq.title")), h("span", { class: "muted" }, say(ctx, "eq.statusEdited"))),
    toolbar,
    chart,
    h("div", { class: "eq-sliders", style: `--bands: ${columns.length};` }, columns),
    preamp,
    h(
      "div",
      { class: "eq-actions" },
      h("button", { type: "button", class: "primary" }, apply),
      h("button", { type: "button" }, say(ctx, "eq.revert")),
      h("button", { type: "button" }, say(ctx, "eq.flat")),
    ),
  );
  return h(
    "figure",
    { class: "start-preview", role: "img", "aria-label": say(ctx, "start.previewAlt", { name: model.name, apply }) },
    h("span", { class: "start-preview-label" }, say(ctx, "start.previewLabel", { name: model.name })),
    panel,
    h(
      "figcaption",
      {},
      h("span", { class: "start-key start-key-device" }, say(ctx, "start.keyDevice")),
      h("span", { class: "start-key" }, say(ctx, "start.keyEdit", { apply })),
    ),
  );
}

/** A sparkline of an EQ curve for the "Parametric EQ" chip. */
function sparkline(): Html {
  const points = Array.from({ length: 40 }, (_, i) => {
    const at = i / 39;
    const v = Math.sin(at * Math.PI * 2.2) * 0.6 + Math.sin(at * Math.PI * 5) * 0.25;
    return `${i === 0 ? "M" : "L"}${(at * 64).toFixed(1)},${(11 - v * 7).toFixed(1)}`;
  });
  return h("svg", { viewBox: "0 0 64 22", class: "start-spark" }, h("line", { x1: 0, x2: 64, y1: 11, y2: 11 }), h("path", { d: points.join("") }));
}

/**
 * The kinds of settings, each with a still miniature of its control. The names are read out as a list; the
 * miniatures are hidden from assistive tech.
 */
function settingChips(ctx: ViewContext): Html {
  const mini = (className: string, ...children: (Html | string)[]) => h("span", { class: className, "aria-hidden": "true" }, ...children);
  const segmented = (labels: string[], on: string) =>
    mini("start-mini-segmented", ...labels.map((label) => h("span", { class: label === on ? "on" : null }, label)));
  const select = (value: string) => mini("start-mini-select", value);
  const range = (at: number) => h("span", { class: "start-mini-range", "aria-hidden": "true", style: `--at: ${at};` });
  const value = (text: string) => mini("start-mini-value", text);
  const t = (key: Parameters<typeof say>[1]) => say(ctx, key);
  // The filter and preset names are names, the same in every language.
  const chips: [string, ...Html[]][] = [
    [t("start.chipGain"), segmented([t("start.low"), t("start.high")], t("start.high"))],
    [t("start.chipFilter"), select("FAST-LL")],
    [t("start.chipBalance"), range(0.5), value(t("setting.centre"))],
    [t("start.chipPeq"), mini("start-mini-spark", sparkline())],
    [t("start.chipPresets"), select("USER1")],
    [t("start.chipGlobalGain"), value("-3 dB")],
    [t("start.chipCoaxial"), mini("start-mini-switch")],
    [t("start.chipVolume"), range(0.4), value("40")],
  ];
  return html`<section class="start-settings" aria-labelledby="start-settings-title"><h2 class="start-label" id="start-settings-title">${t(
    "start.settingsTitle",
  )}</h2><ul class="start-chips">${chips.map(
    ([name, ...control]) => html`<li class="start-chip"><span class="start-chip-name">${name}</span>${control}</li>`,
  )}</ul><p class="start-note">${t("start.settingsNote")}</p></section>`;
}

/**
 * The start screen, the home page: a hero says what DACctl does, with Connect, the BTR25 simulator and a
 * still copy of its EQ page; chips show the kinds of settings; then every supported model: Verified ones as
 * large photo cards (what each controls, Connect, Try simulator), Unverified ones as compact tiles (a link to
 * the model's page, ▸ for its simulator). Brand chips and a search box filter both (`hydrateStartScreen`);
 * a section left empty hides. A footnote counts the models known not to work and points to "Unsupported"
 * in the sidebar, and the brand pages are linked at the end.
 */
export function renderStartScreen(ctx: ViewContext): Html {
  const { site } = ctx;
  const models = site.models;
  const brands = brandsOf(models);

  // Hero
  const heroModel = models.find((m) => m.id === HERO_MODEL);
  const heroDemo = heroModel && simulatorHref(ctx, heroModel.id);
  const everySimulated = models.every((m) => simulatorHref(ctx, m.id) !== undefined);
  const facts: Html[] = [
    html`${say(ctx, "start.factRead")}`,
    translateHtml(ctx.lang, "start.factApply", { apply: h("strong", {}, say(ctx, "eq.apply")) }),
    html`${say(ctx, everySimulated ? "start.factSimulatorsAll" : "start.factSimulatorsSome")}`,
  ];
  const hero = html`<section class="start-hero"><div class="start-hero-text"><p class="start-eyebrow">${say(ctx, "start.eyebrow", {
    brands: brands.join(", "),
  })}</p><h1 tabindex="-1">${say(ctx, "start.title")}</h1><p class="start-lead" id="start-lead">${say(ctx, "start.lead", {
    count: models.length,
  })}</p><div class="start-actions"><button type="button" class="primary" data-connect="">${plugIconHtml()}${say(ctx, "connect.device")}</button>${
    heroModel && heroDemo
      ? html`<a class="start-button" href="${heroDemo}" rel="nofollow">${playIconHtml()}${say(ctx, "start.tryHeroSimulator", { name: heroModel.name })}</a>`
      : null
  }</div><ul class="start-facts">${facts.map((fact) => html`<li>${iconHtml(CHECK)}<span>${fact}</span></li>`)}</ul></div>${
    heroModel ? eqReplica(ctx, heroModel) : null
  }</section>`;

  // Filters
  const findModel = say(ctx, "start.findModel");
  const search = html`<label class="start-search">${iconHtml(...SEARCH)}<span class="visually-hidden">${findModel}</span><input type="search" placeholder="${findModel}" autocomplete="off" spellcheck="false"></label>`;
  const brandButtons = [null, ...brands].map((brand) =>
    brand === null
      ? h("button", { type: "button", "data-brand": "", "aria-pressed": "true" }, say(ctx, "start.allBrands"))
      : h(
          "button",
          { type: "button", "data-brand": brand, "aria-pressed": "false" },
          brand,
          h("span", { class: "start-count" }, String(models.filter((m) => m.vendor === brand).length)),
        ),
  );
  const unsupportedButton = h("button", { type: "button", class: "start-inline-link", "data-show-unsupported": "" }, say(ctx, "status.unsupported"));
  const footnote = h(
    "p",
    { class: "start-footnote", hidden: site.unsupported.length === 0 },
    translateHtml(ctx.lang, "start.footnote", { count: site.unsupported.length, unsupported: unsupportedButton }),
  );
  const devices = html`<section class="start-devices" aria-labelledby="start-devices-title"><div class="start-devices-head"><h2 id="start-devices-title">${say(
    ctx,
    "start.devices",
  )}</h2>${search}</div><div class="start-brands" role="group" aria-label="${say(ctx, "start.brand")}">${brandButtons}</div>${modelGroups(
    ctx,
    models,
  )}<p class="start-empty" hidden>${say(ctx, "start.noMatch")} <button type="button" data-reset="">${say(
    ctx,
    "start.resetFilters",
  )}</button></p><p class="visually-hidden" role="status"></p>${footnote}</section>`;

  // Every brand's page, also those whose models don't work yet.
  const brandLinks = html`<nav class="start-brand-links" aria-labelledby="start-brand-links-title"><h2 class="start-label" id="start-brand-links-title">${say(
    ctx,
    "start.brandLinks",
  )}</h2><ul>${site.brands.map(
    (brand) =>
      html`<li><a href="${routePath({ kind: "brand", brand }, ctx.lang)}">${brand.name}${
        brand.models.length > 0 ? html` <span class="start-count">${brand.models.length}</span>` : null
      }</a></li>`,
  )}</ul></nav>`;

  return html`<div class="start">${hero}${settingChips(ctx)}${devices}${brandLinks}</div>`;
}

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
  /** A Connect button was pressed: on a model's card, or the hero's (any supported device). */
  onConnect(model?: ModelInfo): void;
  /** The footnote's "Unsupported" was pressed. */
  onShowUnsupported(): void;
  /** The page's words, as `say` needs them. */
  ctx: Pick<ViewContext, "lang">;
}

/** Wires up a rendered start screen (`renderStartScreen`, maybe pre-rendered): Connect, the filters, the footnote. */
export function hydrateStartScreen(root: HTMLElement, { models, blocker, onConnect, onShowUnsupported, ctx }: StartScreenOptions): void {
  const lead = root.querySelector<HTMLElement>("#start-lead");
  if (blocker && lead) lead.textContent = blocker.intro;
  hydrateConnects(root, models, onConnect, blocker ? "start-lead" : null);
  root.querySelector("[data-show-unsupported]")?.addEventListener("click", onShowUnsupported);

  const items = [...root.querySelectorAll<HTMLElement>(".start-devices li[data-model]")].flatMap((li) => {
    const model = models.find((m) => m.id === li.dataset.model);
    return model ? [{ model, li }] : [];
  });
  const groups = [...root.querySelectorAll<HTMLElement>(".start-devices [data-group]")].map((section) => ({
    section,
    count: section.querySelector<HTMLElement>(".start-count"),
    items: items.filter(({ li }) => section.contains(li)),
  }));
  const brandButtons = [...root.querySelectorAll<HTMLButtonElement>("button[data-brand]")];
  const search = root.querySelector<HTMLInputElement>(".start-search input");
  const empty = root.querySelector<HTMLElement>(".start-empty");
  const reset = root.querySelector<HTMLButtonElement>("button[data-reset]");
  const status = root.querySelector<HTMLElement>(".start-devices [role=status]");

  const filter: ModelFilter = { brand: null, query: "" };
  // Says how many models match, a moment after the filters change, for screen readers.
  let statusTimer: ReturnType<typeof setTimeout> | undefined;
  function render(): void {
    let shown = 0;
    for (const group of groups) {
      let inGroup = 0;
      for (const { model, li } of group.items) {
        li.hidden = !matchesFilter(model, filter);
        if (!li.hidden) inGroup++;
      }
      group.section.hidden = inGroup === 0;
      if (group.count) group.count.textContent = String(inGroup);
      shown += inGroup;
    }
    if (empty) empty.hidden = shown > 0;
    for (const button of brandButtons) button.setAttribute("aria-pressed", String((button.dataset.brand || null) === filter.brand));
    clearTimeout(statusTimer);
    statusTimer = setTimeout(() => {
      if (status) status.textContent = shown === 0 ? say(ctx, "start.noMatch") : say(ctx, "start.shown", { count: shown });
    }, 500);
  }
  for (const button of brandButtons) {
    button.addEventListener("click", () => {
      filter.brand = button.dataset.brand || null;
      render();
    });
  }
  search?.addEventListener("input", () => {
    filter.query = search.value;
    render();
  });
  reset?.addEventListener("click", () => {
    filter.brand = null;
    filter.query = "";
    if (search) search.value = "";
    render();
    // The button hides with the message; the search box is where the user goes on from.
    search?.focus();
  });
  // A search typed before the page was ready (the box is in the pre-rendered page) still applies.
  if (search && search.value !== "") {
    filter.query = search.value;
    render();
  }
}
