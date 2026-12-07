import { beforeAll, describe, expect, it } from "vitest";
import { type EqSpec, eqResponse, type ModelInfo, models, type SettingSpec } from "../wasm/dacctl_wasm.js";
import { demoName } from "../src/mocks/index.ts";
import {
  brandsOf,
  controlSummary,
  curvePath,
  curvePoint,
  type CurveView,
  logSpaced,
  matchesFilter,
  replicaEqs,
  sliderFill,
} from "../src/start.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

const model = (id: string): ModelInfo => {
  const found = models().find((m) => m.id === id);
  if (!found) throw new Error(`no model ${id}`);
  return found;
};

const setting = (key: string, label = key): SettingSpec => ({
  key,
  label,
  kind: { type: "toggle" },
  unit: { symbol: "", decimals: 0 },
});

describe("brandsOf", () => {
  it("lists each brand once, in the core's order", () => {
    expect(brandsOf(models())).toEqual(["iBasso", "NiceHCK", "FiiO", "TOPPING", "TANCHJIM", "MOONDROP", "Fosi Audio", "SHANLING"]);
    expect(brandsOf([{ vendor: "B" }, { vendor: "A" }, { vendor: "B" }])).toEqual(["B", "A"]);
  });
});

describe("matchesFilter", () => {
  const tonfa = { vendor: "iBasso", name: "DC-Tonfa" };
  const btr25 = { vendor: "FiiO", name: "BTR25" };
  const tinyA = { vendor: "FiiO", name: "SNOWSKY TINY A" };
  const all = (query: string) => ({ brand: null, query });

  it("passes everything with no brand and no query", () => {
    expect(matchesFilter(tonfa, all(""))).toBe(true);
    expect(matchesFilter(tonfa, all("   "))).toBe(true);
  });

  it("keeps only the chosen brand", () => {
    expect(matchesFilter(tonfa, { brand: "iBasso", query: "" })).toBe(true);
    expect(matchesFilter(btr25, { brand: "iBasso", query: "" })).toBe(false);
    expect(matchesFilter(btr25, { brand: "iBasso", query: "btr25" })).toBe(false);
  });

  it("ignores case, spaces and punctuation", () => {
    for (const query of ["dc-tonfa", "DC Tonfa", "dctonfa", "tonfa", "TONFA "]) expect(matchesFilter(tonfa, all(query))).toBe(true);
    for (const query of ["btr25", "BTR-25", "btr 25", "fiio btr25", "25 btr"]) expect(matchesFilter(btr25, all(query))).toBe(true);
  });

  it("needs every word, in the brand or the name", () => {
    expect(matchesFilter(tinyA, all("fiio tiny"))).toBe(true);
    expect(matchesFilter(tinyA, all("ibasso tiny"))).toBe(false);
    expect(matchesFilter(btr25, all("btr15"))).toBe(false);
  });

  it("finds supported models by name and brand", () => {
    const found = (query: string) => models().filter((m) => matchesFilter(m, all(query))).map((m) => m.name);
    expect(found("btr")).toEqual(["BTR25", "BTR13", "BTR17", "BTR19", "BTR15"]);
    expect(found("nicehck")).toEqual(["Octave"]);
    expect(found("k17")).toEqual([]);
  });
});

describe("controlSummary", () => {
  it("names what the verified models offer, most telling first", () => {
    expect(controlSummary(model("ibasso.dc-tonfa"))).toEqual(["Gain", "Digital filter", "Balance", "Volume"]);
    expect(controlSummary(model("ibasso.dc-elite"))).toEqual(["Digital & DSD filter", "PCM trim", "Coaxial out", "PCM/DSD volume match"]);
    expect(controlSummary(model("nicehck.octave"))).toEqual(["10-band PEQ", "Digital filter", "Balance", "Presets"]);
    expect(controlSummary(model("fiio.btr25"))).toEqual(["10-band PEQ", "Presets", "Global gain"]);
    expect(controlSummary(model("topping.dx1-ii"))).toEqual(["10-band PEQ", "Gain", "Digital filter", "Balance"]);
  });

  it("gives every verified model something to show", () => {
    for (const m of models().filter((m) => m.verified)) expect(controlSummary(m).length).toBeGreaterThan(0);
  });

  it("names the EQ by its band count and keeps its switch out", () => {
    const eq = { ...model("fiio.btr25").eq!, bands: 8, presets: [] };
    expect(controlSummary({ settings: [setting("eq_enabled", "EQ")], eq })).toEqual(["8-band PEQ", "Global gain"]);
  });

  it("names other settings by their label, after the short names, in sentence case", () => {
    const settings = [setting("screen_off_key_lock", "Lock Volume Knob When Screen Off"), setting("dre", "DRE Dynamic Range"), setting("gain", "AMP Gain")];
    expect(controlSummary({ settings, eq: null }, 9)).toEqual(["Gain", "Lock volume knob when screen off", "DRE dynamic range"]);
  });

  it("names a DSD filter alone by its label", () => {
    expect(controlSummary({ settings: [setting("dsd_filter", "DSD Filter")], eq: null })).toEqual(["DSD filter"]);
  });

  it("stops at the limit", () => {
    expect(controlSummary(model("ibasso.dc04-ultra"), 2)).toEqual(["10-band PEQ", "Gain"]);
    expect(controlSummary(model("ibasso.dc04-ultra"))).toHaveLength(4);
  });
});

describe("simulators", () => {
  // The start screen says every model opens in a simulator; it hides "Try simulator" for any that doesn't.
  it("exist for every supported model", () => {
    expect(models().filter((m) => demoName(m.id) === undefined).map((m) => m.id)).toEqual([]);
  });
});

describe("EQ replica", () => {
  const view: CurveView = { width: 600, height: 170, fMin: 20, fMax: 20000, dbRange: 18 };

  it("spaces frequencies on a log scale from end to end", () => {
    const freqs = logSpaced(20, 20000, 4);
    expect(Array.from(freqs, (f) => Math.round(f))).toEqual([20, 200, 2000, 20000]);
  });

  it("maps frequency and gain as the EQ panel's chart does", () => {
    expect(curvePoint(view, 20, 0)).toEqual([0, 85]);
    expect(curvePoint(view, 20000, 18)).toEqual([600, 0]);
    const [x, y] = curvePoint(view, 632.46, -9);
    expect(x).toBeCloseTo(300, 1);
    expect(y).toBeCloseTo(127.5, 5);
  });

  it("keeps gains beyond the range on the chart's edge", () => {
    expect(curvePoint(view, 1000, 30)[1]).toBe(0);
    expect(curvePoint(view, 1000, -30)[1]).toBe(170);
  });

  it("draws a path through every point", () => {
    expect(curvePath(view, [20, 20000], [0, 18])).toBe("M0.0,85.0L600.0,0.0");
    expect(curvePath(view, [], [])).toBe("");
  });

  it("fills sliders by their value's place in the range", () => {
    expect(sliderFill(-24, { min: -24, max: 12 })).toBe(0);
    expect(sliderFill(0, { min: -24, max: 12 })).toBeCloseTo(2 / 3, 10);
    expect(sliderFill(40, { min: -24, max: 12 })).toBe(1);
    expect(sliderFill(1, { min: 0, max: 0 })).toBe(0);
  });

  it("shows an edit of the device's EQ that only changes gains, within the BTR25's limits", () => {
    const spec = model("fiio.btr25").eq!;
    const { device, draft } = replicaEqs(spec);
    expect(draft.bands.map((b) => b.freqHz)).toEqual(spec.defaultBands.map((b) => b.freqHz));
    expect(device.bands.map((b) => [b.freqHz, b.q, b.filter])).toEqual(draft.bands.map((b) => [b.freqHz, b.q, b.filter]));
    expect(draft.bands.some((b, i) => b.gainDb !== device.bands[i].gainDb)).toBe(true);
    const within = (v: number, l: { min: number; max: number }) => v >= l.min && v <= l.max;
    for (const eq of [device, draft]) {
      expect(within(eq.preampDb, spec.preampDb)).toBe(true);
      for (const b of eq.bands) {
        expect(within(b.gainDb, spec.gainDb) && within(b.q, spec.q) && within(b.freqHz, spec.freqHz)).toBe(true);
        expect(spec.filterTypes).toContain(b.filter);
      }
      // The curve stays inside the chart's ±18 dB.
      const db = eqResponse(eq, spec.sampleRateHz, logSpaced(20, 20000, 160));
      expect(Math.max(...db.map(Math.abs))).toBeLessThan(18);
    }
  });

  it("leaves bands beyond the example's flat", () => {
    const spec = model("fiio.btr25").eq!;
    const wide: EqSpec = { ...spec, defaultBands: [...spec.defaultBands, { freqHz: 18000, q: 0.71, gainDb: 0, filter: "peaking" }] };
    const { draft } = replicaEqs(wide);
    expect(draft.bands).toHaveLength(11);
    expect(draft.bands[10]).toEqual({ freqHz: 18000, q: 0.71, gainDb: 0, filter: "peaking" });
  });
});
