import { beforeAll, describe, expect, it } from "vitest";
import { Driver, models, type Update } from "../wasm/dacctl_wasm.js";
import { findSimulator } from "../src/mocks/index.ts";
import { MockMoondropLink, MockMoondropParamLink, type MoondropParamSimOptions, type MoondropSimOptions } from "../src/mocks/moondrop.ts";
import { warningText } from "../src/core-text.ts";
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
      "moondrop.mm3a",
      "moondrop.gm01-pro",
      "moondrop.gaming-maestro",
    ]);
    for (const id of ids) {
      const simulator = findSimulator(id)!;
      const session = new Session(simulator.create(), new Driver(id));
      expect(await session.init(), id).toBe(0);
      expect(session.driver.eq(), id).toBeDefined();
    }
  });
});

/** Frames as listed in docs/protocols/moondrop/param-hid.md. */
const PING = "80 31 00";
const bandReads = (count: number) => Array.from({ length: count }, (_, i) => `80 09 02 00 ${i.toString(16).toUpperCase().padStart(2, "0")}`);

function connectParam(modelId: string, options: MoondropParamSimOptions) {
  const link = new MockMoondropParamLink(options);
  const updates: Update[] = [];
  const session = new Session(link, new Driver(modelId), { onUpdates: (u) => updates.push(...u) });
  return { link, session, updates, sent: () => link.sent.map(hex) };
}

const speaker = (options: Partial<MoondropParamSimOptions> = {}) =>
  connectParam("moondrop.mm3a", { kind: "speaker", bands: 8, index: 0, indexes: [0, 1, 2, 3, 63], ...options });
const headset = (options: Partial<MoondropParamSimOptions> = {}) =>
  connectParam("moondrop.gm01-pro", { kind: "headset", bands: 10, ...options });

describe("Session with a MOONDROP parameter HID device", () => {
  it("reads an MM3A like the official app once its firmware is 1.2.3 or later", async () => {
    const { session, sent } = speaker();
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual(["80 0C 00", "80 0F 00", ...bandReads(8), "80 23 00"].map(padded));
    expect(session.driver.firmware).toBe("1.2.3");
    expect(session.driver.value("eq_preset")).toBe(0);
    const eq = session.driver.eq()!;
    expect(eq.preset).toBe(0);
    expect(eq.bands.map((b) => b.freqHz)).toEqual([20, 54, 144, 386, 1036, 2779, 7455, 20000]);
  });

  it("leaves an MM3A's EQ alone below firmware 1.2.3, and says why", async () => {
    const { session, sent, updates, link } = speaker({ firmware: "1.2.2" });
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([padded("80 0C 00")]);
    const warning = updates.find((u) => u.type === "warning");
    if (warning?.type !== "warning") throw new Error("no warning");
    expect(warning.text).toMatch(/^The MM3A's firmware 1\.2\.2 is older than 1\.2\.3\./);
    expect(warningText(warning.text, "ko")).toBe(
      "MM3A의 펌웨어 버전(1.2.2)이 1.2.3보다 낮아요. 공식 앱은 EQ를 바꾸기 전에 MOONDROP 앱으로 업데이트하라고 안내해서 dacctl도 EQ를 건드리지 않아요.",
    );
    expect(session.driver.eq()).toBeUndefined();
    await expect(session.set("eq_preset", 1)).rejects.toThrow(/firmware/);
    expect(link.sent).toHaveLength(1);
  });

  it("chooses an MM3A preset and Custom with the official selection, then applies", async () => {
    const { link, session, sent } = speaker();
    await session.init();
    let before = sent().length;
    await session.set("eq_preset", 2);
    expect(sent().slice(before)).toEqual(["01 0F 01 02", "01 01 00", ...bandReads(8), "80 23 00", "80 0F 00"].map(padded));
    expect(link.index).toBe(2);

    before = sent().length;
    await session.set("eq_preset", 63);
    expect(sent().slice(before, before + 2)).toEqual(["01 0F 01 3F", "01 01 00"].map(padded));
    expect(session.driver.eq()!.preset).toBe(63);

    before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[4] = { freqHz: 1000, q: 1, gainDb: 6, filter: "peaking" };
    await session.setEq(eq);
    const frames = sent().slice(before);
    // The PEQ slot, the pre-gain lowered to −128 dB, the bands (values only), the automatic pre-gain, one flash save.
    expect(frames.slice(0, 2)).toEqual(["01 0F 01 3F", "01 23 02 00 80"].map(padded));
    expect(frames[6]).toBe(padded("01 09 0B 00 04 00 00 E8 03 00 01 00 06 02"));
    expect(frames.slice(10, 12)).toEqual(["01 23 02 80 F9", "01 01 00"].map(padded));
    expect(frames.slice(12)).toEqual([...bandReads(8), "80 23 00", "80 0F 00"].map(padded));
    expect(link.saves).toEqual([
      [0x01, 0x01, 0x00],
      [0x01, 0x01, 0x00],
      [0x01, 0x01, 0x00],
    ]);
    expect(link.preGain).toBe(-6.5 * 256);
    expect(session.driver.eq()!.bands[4]).toEqual({ freqHz: 1000, q: 1, gainDb: 6, filter: "peaking" });
  });

  it("reads the GM01 Pro's link status before every call", async () => {
    const { session, sent } = headset();
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([PING, "80 0C 00", PING, ...bandReads(10), PING, "80 23 00", PING, "80 0F 00"].map(padded));
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([20, 43, 93, 200, 431, 928, 2000, 4309, 9283, 20000]);
    expect(eq.preampDb).toBe(0);
  });

  it("applies a GM01 Pro EQ call by call, saving with 01 01 then 01 04", async () => {
    const { link, session, sent } = headset();
    await session.init();
    const before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[5] = { freqHz: 1000, q: 1, gainDb: 6, filter: "peaking" };
    await session.setEq(eq);
    const frames = sent().slice(before);
    expect(frames.slice(0, 3)).toEqual([PING, "01 0F 01 63", PING].map(padded));
    expect(frames[8]).toBe(padded("01 09 0B 00 05 00 00 E8 03 00 01 00 06 02"));
    expect(frames.slice(13)).toEqual(
      [PING, "01 23 02 80 F9", PING, "01 01 00", "01 04 00", PING, ...bandReads(10), PING, "80 23 00", PING, "80 0F 00"].map(padded),
    );
    expect(link.saves).toEqual([
      [0x01, 0x01, 0x00],
      [0x01, 0x04, 0x00],
    ]);
    expect(link.index).toBe(99);
  });

  it("sends nothing but the link status read while the headset is away", async () => {
    const { link, session, sent, updates } = headset({ linked: false });
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([padded(PING)]);
    const warning = updates.find((u) => u.type === "warning");
    if (warning?.type !== "warning") throw new Error("no warning");
    expect(warning.text).toBe(
      "The GM01 Pro headset is not connected to its receiver. Turn it on, wait until it connects, then re-read the settings.",
    );
    expect(warningText(warning.text, "ko")).toBe(
      "GM01 Pro 헤드셋이 수신기에 연결되어 있지 않아요. 헤드셋을 켜고 연결될 때까지 기다린 뒤 설정을 다시 읽어 주세요.",
    );
    expect(session.driver.eq()).toBeUndefined();
    // Once it is back, reading again reads everything.
    link.setLinked(true);
    expect(await session.init()).toBe(0);
    expect(sent()).toHaveLength(18);
    expect(session.driver.eq()).toBeDefined();
  });
});
