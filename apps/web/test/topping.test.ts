import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Driver, hidFilters, identify, type Update } from "../wasm/dacctl_wasm.js";
import { findSimulator } from "../src/mocks/index.ts";
import { MockDx5IiLink, MockE50IiLink, parseToppingFrame, SIMULATORS } from "../src/mocks/topping.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// The official app's waits (700 ms before the version read, 1.2 s for configs the device sends by itself,
// the 5 s heartbeat) run on fake timers.
beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** Runs a session call while time advances. */
async function settle<T>(work: Promise<T>): Promise<T> {
  await vi.advanceTimersByTimeAsync(5000);
  return work;
}

const HEARTBEAT = 0x7134;

function connectDx5Ii(setup: (link: MockDx5IiLink) => void = () => undefined) {
  const link = new MockDx5IiLink();
  setup(link);
  const updates: Update[] = [];
  const session = new Session(link, new Driver("topping.dx5-ii"), { onUpdates: (u) => updates.push(...u) });
  const commands = () => link.sent.map((data) => parseToppingFrame(data)?.cmd);
  /** What was sent, without the heartbeats that go out while time advances. */
  const sent = () => link.sent.filter((data) => parseToppingFrame(data)?.cmd !== HEARTBEAT);
  return { link, session, updates, commands, sent };
}

describe("Session with a TOPPING DX5 II", () => {
  it("connects in the official order and reads the settings and the PEQ configs", async () => {
    const { link, session, commands } = connectDx5Ii();
    expect(await settle(session.init())).toBe(0);
    expect(commands()).toEqual([0x1101, 0x1202, 0x710c, 0x710f, 0x7137, 0x1120]);
    expect(hex(link.sent[0])).toBe("22 33 20 01 01 11 01 00 00 00 02 00 00 66 77 00");
    const d = session.driver;
    expect(d.firmware).toBe("2.40");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("digital_filter"), d.value("gain"), d.value("balance"), d.value("screen_timeout")]).toEqual([0, 0, 0, 60]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([1, 1]);
    const eq = d.eq()!;
    expect(eq.preset).toBe(1);
    expect(eq.preampDb).toBe(-4);
    expect(eq.bands).toHaveLength(11);
    expect(eq.bands[0]).toEqual({ freqHz: 105, q: 0.707, gainDb: 4, filter: "low_shelf" });
  });

  it("does not ask for PEQ configs the device sends by itself", async () => {
    const { session, commands } = connectDx5Ii((link) => (link.passiveUpload = true));
    await settle(session.init());
    expect(commands()).not.toContain(0x1120);
    expect(session.driver.eq()?.preset).toBe(1);
  });

  it("keeps a heartbeat every 5 s once connected, and stops it on close", async () => {
    const { link, session } = connectDx5Ii();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(15_000);
    expect(link.heartbeats - before).toBe(3);
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 71 34 00 00 00 01 00 00 66 77 00");
    await session.close();
    await vi.advanceTimersByTimeAsync(15_000);
    expect(link.heartbeats - before).toBe(3);
  });

  it("writes a setting with its own command, as the official app does", async () => {
    const { link, session, sent } = connectDx5Ii();
    await settle(session.init());
    await settle(session.set("digital_filter", 5));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 0D 00 00 00 05 00 00 66 77 00");
    expect(link.words[18]).toBe(5);
    await settle(session.set("balance", -25));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 16 FF FF FF E7 00 00 66 77 00");
    expect(link.words[17] | 0).toBe(-25);
  });

  it("applies an EQ to the selected config the way the official app saves one", async () => {
    const { link, session, sent } = connectDx5Ii();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 800, q: 2, gainDb: -3.5 };
    eq.preampDb = -6;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent().slice(sentBefore).map((data) => parseToppingFrame(data)!);
    expect(frames).toHaveLength(1 + 4 + 110);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x110e, 1]);
    const stored = link.configs[1];
    expect(stored.bandsL[2]).toEqual({ enabled: true, type: 1, gain: -35, freq: 800, q: 20000 });
    expect(stored.bandsR[2]).toEqual(stored.bandsL[2]);
    // The low shelf read from the device is written back as it was.
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 4, gain: 40, freq: 105, q: 7070 });
    expect(stored.preampL).toBe(0x1009b95);
    expect(stored.name).toBe("Bass Boost");
  });

  it("refuses to set a filter type other than peaking", async () => {
    const { session } = connectDx5Ii();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[3] = { ...eq.bands[3], filter: "high_shelf" };
    await expect(settle(session.setEq(eq))).rejects.toThrow("peaking");
  });

  it("switches the PEQ config and shows its EQ", async () => {
    const { link, session } = connectDx5Ii();
    await settle(session.init());
    await settle(session.set("eq_preset", 2));
    expect(link.current).toBe(2);
    expect(session.driver.eq()).toMatchObject({ preset: 2, preampDb: -2.5 });
    await expect(settle(session.set("eq_preset", 5))).rejects.toThrow("no PEQ config");
  });
});

const E50II_HEARTBEAT = 0x7136;

function connectE50Ii(setup: (link: MockE50IiLink) => void = () => undefined) {
  const link = new MockE50IiLink();
  setup(link);
  const updates: Update[] = [];
  const session = new Session(link, new Driver("topping.e50-ii"), { onUpdates: (u) => updates.push(...u) });
  const commands = () => link.sent.map((data) => parseToppingFrame(data)?.cmd).filter((cmd) => cmd !== E50II_HEARTBEAT);
  /** What was sent, without the heartbeats that go out while time advances. */
  const sent = () => link.sent.filter((data) => parseToppingFrame(data)?.cmd !== E50II_HEARTBEAT);
  return { link, session, updates, commands, sent };
}

describe("Session with a TOPPING E50 II", () => {
  it("connects in the official order and reads the settings and the PEQ configs", async () => {
    const { link, session, commands } = connectE50Ii();
    expect(await settle(session.init())).toBe(0);
    expect(commands()).toEqual([0x1101, 0x1120, 0x1204, 0x710c, 0x1106]);
    expect(hex(link.sent[0])).toBe("22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00");
    expect(hex(link.sent[3])).toBe("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00");
    const d = session.driver;
    expect(d.firmware).toBe("1.56");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("input"), d.value("gain"), d.value("screen_timeout"), d.value("auto_standby")]).toEqual([0, 0, 10, 10]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([1, 1]);
    const eq = d.eq()!;
    expect(eq.preset).toBe(1);
    expect(eq.preampDb).toBe(-4);
    expect(eq.bands).toHaveLength(10);
    expect(eq.bands[0]).toEqual({ freqHz: 60, q: 0.707, gainDb: 4, filter: "peaking" });
  });

  it("keeps a heartbeat every second once connected, and stops it on close", async () => {
    const { link, session } = connectE50Ii();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(5_000);
    expect(link.heartbeats - before).toBe(5);
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 71 36 00 00 00 01 00 00 66 77 00");
    await session.close();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(link.heartbeats - before).toBe(5);
  });

  it("writes a setting with its own command, as the official app does", async () => {
    const { link, session, sent } = connectE50Ii();
    await settle(session.init());
    await settle(session.set("digital_filter", 4));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 0D 00 00 00 04 00 00 66 77 00");
    expect(link.words[23]).toBe(4);
    await settle(session.set("balance", -35));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 18 FF FF FF DD 00 00 66 77 00");
    expect(link.words[33] | 0).toBe(-35);
    expect(session.driver.value("balance")).toBe(-35);
  });

  it("turns the PEQ off with config −1 and on with the config in use", async () => {
    const { link, session, sent } = connectE50Ii();
    await settle(session.init());
    await settle(session.set("eq_enabled", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00");
    expect([link.words[28], session.driver.value("eq_preset")]).toEqual([0, 1]);
    await expect(settle(session.set("eq_preset", 2))).rejects.toThrow("PEQ is off");
    await settle(session.set("eq_enabled", 1));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 11 0E 00 00 00 01 00 00 66 77 00");
    await settle(session.set("eq_preset", 2));
    expect(link.current).toBe(2);
    expect(session.driver.eq()).toMatchObject({ preset: 2, preampDb: -2.5 });
  });

  it("applies an EQ to the config in use the way the official app saves one", async () => {
    const { link, session, sent } = connectE50Ii();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 800, q: 2, gainDb: -3.5 };
    eq.preampDb = -6;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent().slice(sentBefore).map((data) => parseToppingFrame(data)!);
    expect(frames).toHaveLength(1 + 4 + 110);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x110e, 1]);
    const stored = link.configs[1];
    expect(stored.bandsL[2]).toEqual({ enabled: true, type: 1, gain: -35, freq: 800, q: 20000 });
    expect(stored.bandsR[2]).toEqual(stored.bandsL[2]);
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 1, gain: 40, freq: 60, q: 7070 });
    // The 11th band, which the E50 II does not show, is written back as read.
    expect(stored.bandsL[10]).toEqual({ enabled: false, type: 1, gain: 0, freq: 16000, q: 7070 });
    expect(stored.preampL).toBe(0x1009b95);
    expect(stored.name).toBe("Speakers");
  });

  it("writes nothing while the device's own menu is open", async () => {
    const { link, session } = connectE50Ii();
    await settle(session.init());
    (link as unknown as { reply(cmd: number, data: number): void }).reply(0x7134, 1);
    await expect(settle(session.set("mute", 1))).rejects.toThrow("menu");
    (link as unknown as { reply(cmd: number, data: number): void }).reply(0x7134, 0);
    await settle(session.set("mute", 1));
    expect(link.words[10]).toBe(1);
  });
});

describe("TOPPING identification", () => {
  it("identifies the DX5 II by product name on 152A:8750 only", () => {
    expect(identify(0x152a, 0x8750, "TOPPING DX5Ⅱ")).toBe("topping.dx5-ii");
    expect(identify(0x152a, 0x8750, "DX5 II")).toBe("topping.dx5-ii");
    expect(identify(0x152a, 0x8752, "DX5 II")).toBeUndefined();
    expect(identify(0x152a, 0x8750, "TOPPING D10 III")).toBeUndefined();
    expect(identify(0x152a, 0x8750, "TOPPING E50Ⅱ")).toBe("topping.e50-ii");
    expect(identify(0x152a, 0x8750, "E50 II")).toBe("topping.e50-ii");
    expect(identify(0x152a, 0x8750, "E50 II Pro")).toBeUndefined();
    expect(hidFilters()).toContainEqual({ vendorId: 0x152a, productId: 0x8750 });
    expect(hidFilters()).not.toContainEqual({ vendorId: 0x152a });
  });

  it("has a simulator for every TOPPING model", () => {
    for (const id of Object.keys(SIMULATORS)) expect(findSimulator(id)?.modelId).toBe(id);
  });
});
