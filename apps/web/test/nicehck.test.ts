import { beforeAll, describe, expect, it } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { MockWalkplayLink } from "../src/mocks/walkplay.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

describe("Session with a WalkPlay device (Octave)", () => {
  function connectOctave() {
    const link = new MockWalkplayLink();
    const updates: Update[] = [];
    const logs: string[] = [];
    const session = new Session(link, new Driver("nicehck.octave"), {
      onUpdates: (u) => updates.push(...u),
      onLog: (e) => logs.push(`${e.kind} ${e.text}`),
    });
    return { link, session, updates, logs, sent: () => link.sent.map(hex) };
  }

  it("sends the official init queries on report 0x4B and matches each reply", async () => {
    const { session, sent, logs } = connectOctave();
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([
      "80 0C",
      ...Array.from({ length: 10 }, (_, i) => `80 09 00 00 0${i}`),
      "80 03",
      "80 11",
      "80 02",
      "80 16 04 00",
      "80 16 04 01",
    ]);
    expect(logs[0]).toBe("tx 4B: 80 0C");
    expect(logs[1]).toMatch(/^rx 4B: 80 0C 04 31 2E 36 00/);
    expect(session.driver.firmware).toBe("1.6");
    expect(session.driver.value("digital_filter")).toBe(2);
  });

  it("writes the digital filter and waits out the settle time", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    const started = Date.now();
    await session.set("digital_filter", 5);
    await session.set("digital_filter", 1);
    expect(sent().slice(-2)).toEqual(["01 11 01 05", "01 11 01 01"]);
    // The second write waited for the first one's 700 ms settle time.
    expect(Date.now() - started).toBeGreaterThanOrEqual(700);
    expect(link.digitalFilter).toBe(1);
  });

  it("writes the balance as two channel gains and reads it back", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    expect(session.driver.value("balance")).toBe(0);
    await session.set("balance", 25);
    expect(sent().slice(-2)).toEqual(["01 16 04 00 00 E7", "01 16 04 01 00 00"]);
    expect(link.channelGain).toEqual([
      [0x00, 0xe7],
      [0x00, 0x00],
    ]);
    await session.init();
    expect(session.driver.value("balance")).toBe(25);
  });

  it("applies an EQ with the vendor commit sequence and reads it back", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([20, 50, 100, 200, 4500, 7000, 8000, 12500, 15000, 18000]);
    eq.bands[4].gainDb = 2.5;
    eq.preampDb = -3;
    await session.setEq(eq);
    const frames = sent().slice(-14);
    expect(frames[4]).toMatch(/^01 09 21 00 04 00 00 /);
    // An edited "Balanced" keeps its preset number (1), as in the official tool.
    expect(frames[4]).toMatch(/ 94 11 C0 00 80 02 02 FD 01$/);
    expect(frames.slice(10)).toEqual(["01 0A 04 00 00 FF FF", "01 01", "01 03 02 00 FD", "01 04"]);
    expect(link.commits).toHaveLength(3);
    await session.init();
    expect(session.driver.eq()!.bands[4].gainDb).toBe(2.5);
    expect(session.driver.eq()!.preampDb).toBe(-3);
  });

  it("writes and reads back a user preset number", async () => {
    const { session, sent } = connectOctave();
    await session.init();
    await session.setEq({ ...session.driver.eq()!, preset: 33 });
    expect(sent().at(-5)).toMatch(/ 21$/);
    await session.init();
    expect(session.driver.eq()!.preset).toBe(33);
  });

  it("rejects an EQ whose filter the device cannot represent", async () => {
    const { session, sent } = connectOctave();
    await session.init();
    const before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[9] = { freqHz: 20000, q: 0.2, gainDb: 12 };
    await expect(session.setEq(eq)).rejects.toThrow(/too strong/);
    expect(sent()).toHaveLength(before);
  });

  it("writes the mic gain with a DAC commit and reads it back", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    expect(session.driver.value("mic_gain")).toBe(0);
    // Tenths of a dB, on the device's 1.5 dB grid.
    await session.set("mic_gain", -105);
    expect(sent().slice(-2)).toEqual(["01 02 02 80 F5", "01 04"]);
    expect(link.micGain).toEqual([0x80, 0xf5]);
    await session.init();
    expect(session.driver.value("mic_gain")).toBe(-105);
  });

  it("ignores the media key report", async () => {
    const { link, session, updates } = connectOctave();
    await session.init();
    updates.length = 0;
    link.pressVolumeUp();
    expect(updates).toEqual([]);
  });
});
