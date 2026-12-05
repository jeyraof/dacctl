import { type Eq, type EqBand, type EqSpec, eqResponse, type Limits } from "../wasm/dacctl_wasm.js";

/** Parametric EQ editor. Edits stay local until "Apply", because applying writes the device's flash. */
export interface EqPanel {
  readonly root: HTMLElement;
  /** Shows the device's EQ. `undefined` while it is not known yet. */
  show(eq: Eq | undefined): void;
}

export interface EqActions {
  apply(eq: Eq): Promise<void>;
}

const SVG_NS = "http://www.w3.org/2000/svg";
const WIDTH = 600;
const HEIGHT = 200;
const DB_RANGE = 18;
const CURVE_POINTS = 160;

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

function sameEq(a: Eq, b: Eq): boolean {
  return (
    a.preampDb === b.preampDb &&
    a.bands.length === b.bands.length &&
    a.bands.every((x, i) => x.freqHz === b.bands[i].freqHz && x.q === b.bands[i].q && x.gainDb === b.bands[i].gainDb)
  );
}

function inLimits(value: number, l: Limits): boolean {
  return Number.isFinite(value) && value >= l.min && value <= l.max;
}

function round(value: number, digits: number): number {
  const f = 10 ** digits;
  return Math.round(value * f) / f;
}

export function createEqPanel(spec: EqSpec, actions: EqActions): EqPanel {
  const fMin = spec.freqHz.min;
  const fMax = spec.freqHz.max;
  const x = (f: number) => (Math.log10(f / fMin) / Math.log10(fMax / fMin)) * WIDTH;
  const y = (db: number) => HEIGHT / 2 - (db / DB_RANGE) * (HEIGHT / 2);
  const freqs = Float64Array.from({ length: CURVE_POINTS }, (_, i) => fMin * (fMax / fMin) ** (i / (CURVE_POINTS - 1)));

  let device: Eq | undefined;
  let draft: Eq = { preampDb: 0, bands: spec.defaultBands.map((b) => ({ ...b })) };
  let busy = false;

  // Curve
  const chart = svg("svg", { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, class: "eq-curve", role: "img" });
  chart.setAttribute("aria-label", "EQ response");
  for (const db of [-12, -6, 0, 6, 12]) {
    chart.append(svg("line", { x1: 0, x2: WIDTH, y1: y(db), y2: y(db), class: db === 0 ? "grid zero" : "grid" }));
    chart.append(Object.assign(svg("text", { x: 4, y: y(db) - 3, class: "axis" }), { textContent: `${db > 0 ? "+" : ""}${db}` }));
  }
  for (const f of [100, 1000, 10000]) {
    chart.append(svg("line", { x1: x(f), x2: x(f), y1: 0, y2: HEIGHT, class: "grid" }));
    chart.append(Object.assign(svg("text", { x: x(f) + 3, y: HEIGHT - 4, class: "axis" }), { textContent: f >= 1000 ? `${f / 1000}k` : `${f}` }));
  }
  const devicePath = svg("path", { class: "curve device" });
  const draftPath = svg("path", { class: "curve draft" });
  chart.append(devicePath, draftPath);

  const pathFor = (eq: Eq) => {
    const db = eqResponse(eq, spec.sampleRateHz, freqs);
    return Array.from(db, (v, i) => `${i === 0 ? "M" : "L"}${x(freqs[i]).toFixed(1)},${y(Math.max(-DB_RANGE, Math.min(DB_RANGE, v))).toFixed(1)}`).join("");
  };

  // Band table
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
  const preamp = el("div", { className: "eq-preamp" }, el("span", { className: "setting-label" }, "Preamp (dB)"), preampSlider, preampValue);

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
    draft = { preampDb: 0, bands: spec.defaultBands.map((b) => ({ ...b })) };
    message.textContent = "";
    render(true);
  });

  const root = el(
    "section",
    { className: "card eq" },
    el("div", { className: "device-head" }, el("h2", {}, "Parametric EQ"), status),
    chart,
    table,
    preamp,
    el("div", { className: "eq-actions" }, applyButton, revertButton, flatButton, message),
  );

  function edit(i: number, change: Partial<EqBand>): void {
    Object.assign(draft.bands[i], change);
    render(false);
  }

  function problem(): string | null {
    if (!inLimits(draft.preampDb, spec.preampDb)) return `Preamp must be ${spec.preampDb.min} to ${spec.preampDb.max} dB.`;
    for (const [i, b] of draft.bands.entries()) {
      if (!inLimits(b.freqHz, spec.freqHz)) return `Band ${i + 1}: frequency must be ${fMin} to ${fMax} Hz.`;
      if (!inLimits(b.gainDb, spec.gainDb)) return `Band ${i + 1}: gain must be ${spec.gainDb.min} to ${spec.gainDb.max} dB.`;
      if (!inLimits(b.q, spec.q)) return `Band ${i + 1}: Q must be ${spec.q.min} to ${spec.q.max}.`;
    }
    return null;
  }

  /** Redraws. `inputs` also rewrites the input fields (skipped while the user is typing). */
  function render(inputs: boolean): void {
    const known = device !== undefined;
    const edited = known && !sameEq(draft, device!);
    const invalid = problem();
    if (inputs) {
      rows.forEach((r, i) => {
        const b = draft.bands[i];
        r.freq.value = String(b.freqHz);
        r.gain.value = String(round(b.gainDb, 2));
        r.gainSlider.value = String(b.gainDb);
        r.q.value = String(round(b.q, 2));
      });
    } else {
      rows.forEach((r, i) => {
        const b = draft.bands[i];
        if (document.activeElement !== r.gain) r.gain.value = String(round(b.gainDb, 2));
        if (document.activeElement !== r.gainSlider) r.gainSlider.value = String(b.gainDb);
      });
    }
    preampSlider.value = String(draft.preampDb);
    preampValue.value = String(draft.preampDb);
    for (const input of root.querySelectorAll("input")) input.disabled = !known || busy;
    applyButton.disabled = !edited || invalid !== null || busy;
    revertButton.disabled = !edited || busy;
    flatButton.disabled = !known || busy;
    status.textContent = !known ? "Reading…" : edited ? "Edited, not applied" : "Matches the device";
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
