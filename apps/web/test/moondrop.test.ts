import { beforeAll, describe, expect, it } from "vitest";
import { Driver, models, type Update } from "../wasm/dacctl_wasm.js";
import { findSimulator } from "../src/mocks/index.ts";
import { MockMoondropLink, type MoondropSimOptions } from "../src/mocks/moondrop.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

/** A frame as listed in docs/protocols/moondrop/hid.md, zero-padded to the 63-byte output report. */
function padded(frame: string): string {
  const bytes = frame.split(" ");
  return [...bytes, ...Array<string>(63 - bytes.length).fill("00")].join(" ");
}

const BAND_READS = Array.from({ length: 8 }, (_, i) => `80 09 02 00 0${i}`);

function connect(modelId: string, options: MoondropSimOptions = {}) {
  const link = new MockMoondropLink(options);
  const updates: Update[] = [];
  const logs: string[] = [];
  const session = new Session(link, new Driver(modelId), {
    onUpdates: (u) => updates.push(...u),
    onLog: (e) => logs.push(`${e.kind} ${e.text}`),
  });
  return { link, session, updates, logs, sent: () => link.sent.map(hex) };
}

describe("Session with a MOONDROP HID device", () => {
  it("reads like the official app, every frame padded to the output report", async () => {
    const { session, sent, logs } = connect("moondrop.moonriver-3");
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual(["80 0C 00", "80 0F 00", ...BAND_READS, "80 23 00", "80 03 00"].map(padded));
    expect(logs[0]).toBe(`tx 4B: ${padded("80 0C 00")}`);
    expect(logs[1]).toMatch(/^rx 4B: 80 0C 03 30 2E 36 00/);
    expect(session.driver.firmware).toBe("0.6");
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([20, 54, 144, 386, 1036, 2779, 7455, 20000]);
    expect(eq.bands.every((b) => b.q === 182 / 256 && b.gainDb === 0 && b.filter === "peaking")).toBe(true);
    expect(eq.preampDb).toBe(0);
  });

  it("applies an EQ with the official sequence and reads it back", async () => {
    const { link, session, sent } = connect("moondrop.dawn-pro-2");
    await session.init();
    const before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 1000, q: 2, gainDb: 2.5, filter: "peaking" };
    eq.bands[0] = { freqHz: 105, q: 0.7, gainDb: 4.5, filter: "low_shelf" };
    eq.preampDb = -2.5;
    await session.setEq(eq);
    const frames = sent().slice(before);
    expect(frames[0]).toBe(padded("01 0F 01 07"));
    expect(frames.slice(1, 9).map((f) => f.slice(0, 14))).toEqual(Array.from({ length: 8 }, (_, i) => `01 09 21 00 0${i}`));
    // Low shelf 105 Hz, Q 0.7 (179/256), +4.5 dB, in PEQ slot 7: the official app's bytes.
    expect(frames[1]).toBe(
      padded("01 09 21 00 00 00 00 68 D1 18 40 0E FB A7 80 E3 32 40 3F 92 38 58 7F 54 2F A7 C0 69 00 B3 00 80 04 01 00 07"),
    );
    // Band commit, automatic pre-gain (-4.5 dB: highest boost 4.49 dB), global gain -2.5 dB, one flash save.
    expect(frames.slice(9, 13)).toEqual(["01 0A 04 00 00 FF FF", "01 23 02 80 FB", "01 03 02 80 FD", "01 01 00"].map(padded));
    expect(frames.slice(13)).toEqual([...BAND_READS, "80 23 00", "80 03 00", "80 0F 00"].map(padded));
    expect(link.commits).toEqual([
      [0x01, 0x0a, 0x04, 0x00, 0x00, 0xff, 0xff],
      [0x01, 0x01, 0x00],
    ]);
    expect(link.preGain).toBe(-4.5 * 256);
    const read = session.driver.eq()!;
    expect(read.bands[0]).toEqual({ freqHz: 105, q: 179 / 256, gainDb: 4.5, filter: "low_shelf" });
    expect(read.bands[2]).toEqual({ freqHz: 1000, q: 2, gainDb: 2.5, filter: "peaking" });
    expect(read.preampDb).toBe(-2.5);
  });

  it("chooses an on-device preset with the official selection, and Custom by applying", async () => {
    const { link, session, sent, updates } = connect("moondrop.freedsp-pro", { index: 0, indexes: [0, 1, 2, 3, 4, 7] });
    await session.init();
    expect(session.driver.value("eq_preset")).toBe(0);
    expect(session.driver.eq()!.preset).toBe(0);
    let before = sent().length;
    await session.set("eq_preset", 3);
    expect(sent().slice(before, before + 4)).toEqual(["01 0F 01 03", "01 23 02 00 00", "01 03 02 00 00", "01 01 00"].map(padded));
    expect(link.index).toBe(3);
    expect(updates).toContainEqual({ type: "setting", key: "eq_preset", value: 3 });

    before = sent().length;
    await session.set("eq_preset", 7);
    const frames = sent().slice(before);
    expect(frames[0]).toBe(padded("01 0F 01 07"));
    expect(frames.slice(9, 13)).toEqual(["01 0A 04 00 00 FF FF", "01 23 02 00 00", "01 03 02 00 00", "01 01 00"].map(padded));
    expect(link.index).toBe(7);
    expect(session.driver.eq()!.preset).toBe(7);
  });

  it("leaves the pre-gain alone on a FREEDSP PRO before firmware 0.6", async () => {
    const { session, sent } = connect("moondrop.freedsp-pro", { firmware: "0.5", indexes: [0, 1, 2, 3, 4, 7] });
    await session.init();
    await session.setEq(session.driver.eq()!);
    await session.set("eq_preset", 1);
    expect(sent().filter((f) => f.startsWith("80 23") || f.startsWith("01 23"))).toEqual([]);
  });

  it("writes the DHA15's pre-gain without reading it, and no EQ index", async () => {
    const { link, session, sent } = connect("moondrop.dha15", { eqIndex: false });
    await session.init();
    expect(sent()).toEqual(["80 0C 00", ...BAND_READS, "80 03 00"].map(padded));
    const eq = session.driver.eq()!;
    eq.bands[4].gainDb = 6;
    eq.bands[4].q = 1;
    await session.setEq(eq);
    const frames = sent();
    expect(frames.some((f) => f.startsWith("01 0F") || f.startsWith("80 0F") || f.startsWith("80 23"))).toBe(false);
    expect(frames).toContain(padded("01 23 02 80 F9"));
    expect(link.preGain).toBe(-6.5 * 256);
  });

  it("rejects an EQ whose filter the device cannot represent, sending nothing", async () => {
    const { session, sent } = connect("moondrop.moonriver-3");
    await session.init();
    const before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[7] = { freqHz: 20000, q: 0.1, gainDb: 12, filter: "peaking" };
    await expect(session.setEq(eq)).rejects.toThrow(/too strong/);
    eq.bands[7] = { freqHz: 100, q: 10, gainDb: 12, filter: "low_shelf" };
    await expect(session.setEq(eq)).rejects.toThrow(/too high for a shelf/);
    expect(sent()).toHaveLength(before);
  });

  it("ignores the volume the device reports unasked", async () => {
    const { link, session, updates } = connect("moondrop.freedsp-mini", { indexes: [0, 1, 2, 3, 4, 7] });
    await session.init();
    updates.length = 0;
    link.turnVolume(30);
    expect(updates).toEqual([]);
  });

  it("has a simulator for every MOONDROP model, each of which connects", async () => {
    const ids = models()
      .filter((m) => m.vendor === "MOONDROP")
      .map((m) => m.id);
    expect(ids).toEqual([
      "moondrop.moonriver-3",
      "moondrop.dawn-pro-2",
      "moondrop.freedsp-pro",
      "moondrop.freedsp-mini",
      "moondrop.dha15",
      "moondrop.rays",
      "moondrop.marigold",
      "moondrop.position",
      "moondrop.es-combo",
    ]);
    for (const id of ids) {
      const simulator = findSimulator(id)!;
      const session = new Session(simulator.create(), new Driver(id));
      expect(await session.init(), id).toBe(0);
      expect(session.driver.eq(), id).toBeDefined();
    }
  });
});

describe("Session with a MOONDROP gaming IEM (RAYS, Marigold, POSITION, E.S. combo)", () => {
  const GAMING = ["moondrop.rays", "moondrop.marigold", "moondrop.position", "moondrop.es-combo"];

  it("offers no shelves, as the official editor, and the official presets plus the PEQ slot", () => {
    const byId = new Map(models().map((m) => [m.id, m]));
    for (const id of GAMING) expect(byId.get(id)!.eq!.filterTypes, id).toEqual(["peaking", "low_pass", "high_pass"]);
    expect(byId.get("moondrop.rays")!.eq!.devicePresets).toEqual({ editable: [7] });
    expect(byId.get("moondrop.es-combo")!.eq!.devicePresets).toEqual({ editable: [4] });
    const presets = (id: string) => {
      const kind = byId.get(id)!.settings.find((s) => s.key === "eq_preset")!.kind;
      return kind.type === "choice" ? kind.choices.map((c) => [c.value, c.label]) : [];
    };
    expect(presets("moondrop.rays")).toEqual([
      [0, "Default"],
      [3, "FPS1"],
      [4, "FPS2"],
      [1, "Music game"],
      [2, "Triple A game"],
      [7, "Custom"],
    ]);
    expect(presets("moondrop.marigold")).toEqual([
      [0, "Default"],
      [1, "Triple A game"],
      [2, "FPS"],
      [7, "Custom"],
    ]);
    expect(presets("moondrop.position")).toEqual([
      [0, "Default"],
      [7, "Custom"],
    ]);
    expect(presets("moondrop.es-combo")).toEqual([
      [0, "FPS1"],
      [1, "FPS2"],
      [2, "Movie and 3A game"],
      [3, "Music game"],
      [4, "Custom"],
    ]);
  });

  it("reads a RAYS like the official app and chooses its presets", async () => {
    const { link, session, sent } = connect("moondrop.rays", { index: 0, indexes: [0, 1, 2, 3, 4, 7] });
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual(["80 0C 00", "80 0F 00", ...BAND_READS, "80 23 00", "80 03 00"].map(padded));
    expect(session.driver.value("eq_preset")).toBe(0);
    const before = sent().length;
    await session.set("eq_preset", 3);
    expect(sent().slice(before, before + 4)).toEqual(["01 0F 01 03", "01 23 02 00 00", "01 03 02 00 00", "01 01 00"].map(padded));
    expect(link.index).toBe(3);
  });

  it("leaves the pre-gain alone on a RAYS before firmware 0.2", async () => {
    const { session, sent } = connect("moondrop.rays", { firmware: "0.1", indexes: [0, 1, 2, 3, 4, 7] });
    await session.init();
    await session.setEq(session.driver.eq()!);
    await session.set("eq_preset", 4);
    expect(sent().filter((f) => f.startsWith("80 23") || f.startsWith("01 23"))).toEqual([]);
  });

  it("applies an E.S. combo EQ into PEQ slot 4, and chooses its presets and Custom", async () => {
    const { link, session, sent } = connect("moondrop.es-combo", { peqIndex: 4, index: 0, indexes: [0, 1, 2, 3, 4] });
    await session.init();
    expect(session.driver.eq()!.preset).toBe(0);
    let before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[0] = { freqHz: 25, q: 0.5, gainDb: 0, filter: "high_pass" };
    eq.bands[1] = { freqHz: 250, q: 1.41, gainDb: -3.2, filter: "peaking" };
    eq.preampDb = -2.5;
    await session.setEq(eq);
    const frames = sent().slice(before);
    expect(frames[0]).toBe(padded("01 0F 01 04"));
    // Every band frame names slot 4 in byte 35. High pass 25 Hz, Q 0.5; peaking 250 Hz, Q 1.41, -3.2 dB: the official app's bytes.
    expect(frames.slice(1, 9).every((f) => f.split(" ")[35] === "04")).toBe(true);
    expect(frames[1]).toBe(
      padded("01 09 21 00 00 00 00 7F 39 E5 3F 01 8D 35 80 7F 39 E5 3F 64 6D CA 7F 66 87 35 C0 19 00 80 00 00 00 05 00 04"),
    );
    expect(frames[2]).toBe(
      padded("01 09 21 00 01 00 00 25 06 DD 3F 2C 59 E7 80 D3 FB 3F 3F D4 A6 18 7F 08 FE E2 C0 FA 00 69 01 CD FC 02 00 04"),
    );
    // No band boosts: pre-gain 0.
    expect(frames.slice(9, 13)).toEqual(["01 0A 04 00 00 FF FF", "01 23 02 00 00", "01 03 02 80 FD", "01 01 00"].map(padded));
    expect(link.index).toBe(4);
    expect(session.driver.eq()!.preset).toBe(4);

    before = sent().length;
    await session.set("eq_preset", 2);
    expect(sent().slice(before, before + 4)).toEqual(["01 0F 01 02", "01 23 02 00 00", "01 03 02 00 00", "01 01 00"].map(padded));
    expect(link.index).toBe(2);
    before = sent().length;
    await session.set("eq_preset", 4);
    expect(sent()[before]).toBe(padded("01 0F 01 04"));
    expect(link.index).toBe(4);
  });

  it("refuses shelves, sending nothing", async () => {
    for (const id of GAMING) {
      const { session, sent } = connect(id, id === "moondrop.es-combo" ? { peqIndex: 4 } : {});
      await session.init();
      const before = sent().length;
      const eq = session.driver.eq()!;
      eq.bands[0] = { freqHz: 105, q: 0.7, gainDb: 4.5, filter: "low_shelf" };
      await expect(session.setEq(eq), id).rejects.toThrow(/no low shelf filter/);
      expect(sent(), id).toHaveLength(before);
    }
  });
});
