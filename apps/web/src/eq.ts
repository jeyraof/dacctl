import { type Eq, type EqBand, type EqSpec, eqResponse, type Limits } from "../wasm/dacctl_wasm.js";
import { exportPresets, loadPresets, mergePresets, readPresetFile, savePresets, type UserPreset } from "./presets.ts";

/** Parametric EQ editor. Edits stay local until "Apply", because applying writes the device's flash. */
export interface EqPanel {
  readonly root: HTMLElement;
  /** Shows the device's EQ. `undefined` while it is not known yet. */
  show(eq: Eq | undefined): void;
}

export interface EqActions {
  apply(eq: Eq): Promise<void>;
}

type View = "sliders" | "table";
type SliderMode = "gain" | "q";

const SVG_NS = "http://www.w3.org/2000/svg";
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

function clone(eq: Eq): Eq {
  return { preampDb: eq.preampDb, bands: eq.bands.map((b) => ({ ...b })) };
}

/** Equal at the device's resolution (half a step of 1/256 for Q and gain). */
function sameEq(a: Eq, b: Eq): boolean {
  const near = (x: number, y: number, tolerance: number) => Math.abs(x - y) <= tolerance;
  return (
    near(a.preampDb, b.preampDb, 0.5) &&
    a.bands.length === b.bands.length &&
    a.bands.every(
      (x, i) =>
        near(x.freqHz, b.bands[i].freqHz, 0.5) &&
        near(x.q, b.bands[i].q, 0.5 / 256) &&
        near(x.gainDb, b.bands[i].gainDb, 0.5 / 256),
    )
  );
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

export function createEqPanel(spec: EqSpec, modelId: string, actions: EqActions): EqPanel {
  const fMin = spec.freqHz.min;
  const fMax = spec.freqHz.max;
  const x = (f: number) => (Math.log10(f / fMin) / Math.log10(fMax / fMin)) * WIDTH;
  const y = (db: number) => HEIGHT / 2 - (db / DB_RANGE) * (HEIGHT / 2);
  const freqs = Float64Array.from({ length: CURVE_POINTS }, (_, i) => fMin * (fMax / fMin) ** (i / (CURVE_POINTS - 1)));
  const qToSlider = (q: number) => (Math.log(q / spec.q.min) / Math.log(spec.q.max / spec.q.min)) * Q_STEPS;
  const sliderToQ = (v: number) => round(spec.q.min * (spec.q.max / spec.q.min) ** (v / Q_STEPS), 2);
  const flat = (): Eq => ({ preampDb: 0, bands: spec.defaultBands.map((b) => ({ ...b })) });

  let device: Eq | undefined;
  let draft = flat();
  let busy = false;
  let userPresets = loadPresets(modelId, spec.bands);
  /** The user preset last loaded or saved, which "Save" overwrites. */
  let current: number | null = null;
  let view: View = localStorage.getItem(VIEW_KEY) === "table" ? "table" : "sliders";
  let mode: SliderMode = "gain";

  // Curve
  const chart = svg("svg", { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, class: "eq-curve", role: "img" });
  chart.setAttribute("aria-label", "EQ response");
  for (const db of [-12, -6, 0, 6, 12]) {
    chart.append(svg("line", { x1: 0, x2: WIDTH, y1: y(db), y2: y(db), class: db === 0 ? "grid zero" : "grid" }));
    chart.append(Object.assign(svg("text", { x: 4, y: y(db) - 3, class: "axis" }), { textContent: `${db > 0 ? "+" : ""}${db}` }));
  }
  for (const f of [100, 1000, 10000]) {
    chart.append(svg("line", { x1: x(f), x2: x(f), y1: 0, y2: HEIGHT, class: "grid" }));
    chart.append(Object.assign(svg("text", { x: x(f) + 3, y: HEIGHT - 4, class: "axis" }), { textContent: formatFreq(f) }));
  }
  const devicePath = svg("path", { class: "curve device" });
  const draftPath = svg("path", { class: "curve draft" });
  chart.append(devicePath, draftPath);
  const pathFor = (eq: Eq) => {
    const db = eqResponse(eq, spec.sampleRateHz, freqs);
    return Array.from(db, (v, i) => `${i === 0 ? "M" : "L"}${x(freqs[i]).toFixed(1)},${y(Math.max(-DB_RANGE, Math.min(DB_RANGE, v))).toFixed(1)}`).join("");
  };

  // Preset bar
  const presetSelect = el("select", { className: "eq-preset" });
  presetSelect.addEventListener("change", () => {
    const [kind, id] = presetSelect.value.split(":");
    if (kind === "official") {
      const preset = spec.presets.find((p) => p.key === id);
      if (preset) draft = clone(preset.eq);
      current = null;
    } else if (kind === "user") {
      draft = clone(userPresets[Number(id)].eq);
      current = Number(id);
    }
    message.textContent = "";
    render(true);
  });
  const saveButton = el("button", { type: "button", textContent: "Save" });
  const saveAsButton = el("button", { type: "button", textContent: "Save as…" });
  const deleteButton = el("button", { type: "button", textContent: "Delete" });
  const exportButton = el("button", { type: "button", textContent: "Export" });
  const importButton = el("button", { type: "button", textContent: "Import" });
  const importInput = el("input", { type: "file", accept: "application/json,.json", hidden: true });

  const storeUser = (presets: UserPreset[]) => {
    userPresets = presets;
    savePresets(modelId, presets);
  };
  saveButton.addEventListener("click", () => {
    if (current === null) return;
    const next = userPresets.slice();
    next[current] = { name: next[current].name, eq: clone(draft) };
    storeUser(next);
    message.textContent = `Saved "${next[current].name}" in this browser.`;
    render(false);
  });
  saveAsButton.addEventListener("click", () => {
    const suggested = current !== null ? userPresets[current].name : "My EQ";
    const name = prompt("Preset name", suggested)?.trim();
    if (!name) return;
    const existing = userPresets.findIndex((p) => p.name === name);
    if (existing >= 0 && !confirm(`Replace the preset "${name}"?`)) return;
    storeUser(mergePresets(userPresets, [{ name, eq: clone(draft) }]));
    current = userPresets.findIndex((p) => p.name === name);
    message.textContent = `Saved "${name}" in this browser.`;
    render(false);
  });
  deleteButton.addEventListener("click", () => {
    if (current === null || !confirm(`Delete the preset "${userPresets[current].name}"?`)) return;
    const name = userPresets[current].name;
    storeUser(userPresets.filter((_, i) => i !== current));
    current = null;
    message.textContent = `Deleted "${name}".`;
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
      message.textContent = `Imported ${incoming.length} preset${incoming.length === 1 ? "" : "s"}.`;
    } catch (error) {
      message.textContent = error instanceof Error ? error.message : String(error);
    }
    render(false);
  });

  // Sliders view
  const viewToggle = segmented<View>(
    [
      ["sliders", "Sliders"],
      ["table", "Table"],
    ],
    (v) => {
      view = v;
      localStorage.setItem(VIEW_KEY, v);
      render(true);
    },
  );
  const modeToggle = segmented<SliderMode>(
    [
      ["gain", "Gain"],
      ["q", "Q"],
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
    const root = el("div", { className: "eq-column" }, el("span", { className: "muted" }, String(i + 1)), freq, unit, slider, value);
    return { root, freq, slider, value, unit };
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
    const tr = el(
      "tr",
      {},
      el("td", { className: "muted" }, String(i + 1)),
      el("td", {}, freq),
      el("td", { className: "gain" }, gainSlider, gain),
      el("td", {}, q),
    );
    return { tr, freq, gain, gainSlider, q };
  });
  const table = el(
    "table",
    { className: "eq-bands" },
    el("thead", {}, el("tr", {}, el("th", {}, "#"), el("th", {}, "Freq (Hz)"), el("th", {}, "Gain (dB)"), el("th", {}, "Q"))),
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
  const preamp = el("div", { className: "eq-preamp" }, el("span", { className: "setting-label" }, "Global Gain (dB)"), preampSlider, preampValue);

  // Actions
  const applyButton = el("button", { type: "button", className: "primary", textContent: "Apply to device" });
  const revertButton = el("button", { type: "button", textContent: "Revert" });
  const flatButton = el("button", { type: "button", textContent: "Flat" });
  const message = el("span", { className: "eq-message muted" });
  const status = el("span", { className: "muted" });

  applyButton.addEventListener("click", async () => {
    busy = true;
    render(true);
    message.textContent = "Applying…";
    try {
      const applied = clone(draft);
      await actions.apply(applied);
      device = applied;
      message.textContent = "Applied and saved on the device.";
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
    draft = flat();
    message.textContent = "";
    render(true);
  });

  const root = el(
    "section",
    { className: "card eq" },
    el("div", { className: "device-head" }, el("h2", {}, "Parametric EQ"), status),
    el(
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
    if (!inLimits(draft.preampDb, spec.preampDb)) return `Global gain must be ${spec.preampDb.min} to ${spec.preampDb.max} dB.`;
    for (const [i, b] of draft.bands.entries()) {
      if (!inLimits(b.freqHz, spec.freqHz)) return `Band ${i + 1}: frequency must be ${fMin} to ${fMax} Hz.`;
      if (!inLimits(b.gainDb, spec.gainDb)) return `Band ${i + 1}: gain must be ${spec.gainDb.min} to ${spec.gainDb.max} dB.`;
      if (!inLimits(b.q, spec.q)) return `Band ${i + 1}: Q must be ${spec.q.min} to ${spec.q.max}.`;
    }
    return null;
  }

  /** Name of the preset whose values equal `eq`, if any. */
  function presetName(eq: Eq): string | null {
    const user = userPresets.find((p) => sameEq(p.eq, eq));
    if (user) return user.name;
    return spec.presets.find((p) => sameEq(p.eq, eq))?.name ?? null;
  }

  function renderPresets(): void {
    const userIndex = userPresets.findIndex((p) => sameEq(p.eq, draft));
    const official = spec.presets.find((p) => sameEq(p.eq, draft));
    const selected = userIndex >= 0 ? `user:${userIndex}` : official ? `official:${official.key}` : "";
    const option = (value: string, label: string) => el("option", { value, textContent: label, selected: value === selected });
    presetSelect.replaceChildren(
      el("option", { value: "", textContent: "Unsaved EQ", disabled: true, hidden: selected !== "", selected: selected === "" }),
      el("optgroup", { label: "Official" }, ...spec.presets.map((p) => option(`official:${p.key}`, p.name))),
      el("optgroup", { label: "My presets" }, ...userPresets.map((p, i) => option(`user:${i}`, p.name))),
    );
  }

  /** Redraws. `inputs` also rewrites every input field (skipped while the user is typing). */
  function render(inputs: boolean): void {
    const known = device !== undefined;
    const edited = known && !sameEq(draft, device!);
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
      if (!typing(c.freq)) c.freq.value = String(b.freqHz);
      c.unit.textContent = mode === "gain" ? "Gain (dB)" : "Q value";
    });
    rows.forEach((r, i) => {
      const b = draft.bands[i];
      if (!typing(r.freq)) r.freq.value = String(b.freqHz);
      if (!typing(r.gain)) r.gain.value = String(round(b.gainDb, 2));
      if (!typing(r.gainSlider)) r.gainSlider.value = String(b.gainDb);
      if (!typing(r.q)) r.q.value = String(round(b.q, 2));
    });
    preampSlider.value = String(draft.preampDb);
    preampValue.value = String(draft.preampDb);

    viewToggle.select(view);
    modeToggle.select(mode);
    root.classList.toggle("q-mode", mode === "q");
    modeToggle.root.hidden = view !== "sliders";
    slidersView.hidden = view !== "sliders";
    table.hidden = view !== "table";
    renderPresets();

    for (const input of root.querySelectorAll<HTMLInputElement | HTMLSelectElement>("input, select")) {
      input.disabled = !known || busy;
    }
    importInput.disabled = false;
    const currentPreset = current !== null ? userPresets[current] : undefined;
    saveButton.disabled = !known || busy || !currentPreset || sameEq(currentPreset.eq, draft) || invalid !== null;
    saveAsButton.disabled = !known || busy || invalid !== null;
    deleteButton.disabled = !known || busy || !currentPreset;
    exportButton.disabled = userPresets.length === 0;
    applyButton.disabled = !edited || invalid !== null || busy;
    revertButton.disabled = !edited || busy;
    flatButton.disabled = !known || busy;
    status.textContent = !known
      ? "Reading…"
      : edited
        ? "Edited, not applied"
        : `On the device: ${presetName(device!) ?? "custom EQ"}`;
    if (invalid) message.textContent = invalid;
    else if (message.textContent?.match(/must be/)) message.textContent = "";
    chart.classList.toggle("edited", edited && !invalid);
    devicePath.setAttribute("d", known ? pathFor(device!) : "");
    draftPath.setAttribute("d", !invalid && edited ? pathFor(draft) : "");
  }

  render(true);
  return {
    root,
    show(eq) {
      const editing = device !== undefined && !sameEq(draft, device);
      device = eq ? clone(eq) : undefined;
      if (eq && !editing) draft = clone(eq);
      render(true);
    },
  };
}
