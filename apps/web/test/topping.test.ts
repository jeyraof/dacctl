import { readFileSync } from "node:fs";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Driver, hidFilters, identify, type Update } from "../wasm/dacctl_wasm.js";
import { findSimulator } from "../src/mocks/index.ts";
import { MockD900Link, MockDx1IiLink, MockDx5IiLink, MockDx9DiscreteLink, MockE50IiLink, parseToppingFrame, SIMULATORS } from "../src/mocks/topping.ts";
import { reasonSentence, sharedReason } from "../src/controls.ts";
import { coreText } from "../src/core-text.ts";
import { ExpectedReconnect } from "../src/reconnect.ts";
import { hex, type LogEntry, Session } from "../src/session.ts";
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

function connectD900(setup: (link: MockD900Link) => void = () => undefined) {
  const link = new MockD900Link();
  setup(link);
  const updates: Update[] = [];
  const session = new Session(link, new Driver("topping.d900"), { onUpdates: (u) => updates.push(...u) });
  const frames = () => link.sent.map((data) => parseToppingFrame(data)!);
  /** What was sent, without the heartbeats that go out while time advances. */
  const sent = () => link.sent.filter((data) => parseToppingFrame(data)?.cmd !== HEARTBEAT);
  return { link, session, updates, frames, sent };
}

describe("Session with a TOPPING D900", () => {
  it("connects in the official controller's order and reads the settings and the PEQ configs", async () => {
    const { link, session, frames } = connectD900((l) => (l.busyConnects = 1));
    expect(await settle(session.init())).toBe(0);
    expect(frames().map((f) => f.cmd)).toEqual([0x7144, 0x1101, 0x1101, 0x1120, 0x710c, 0x1106]);
    // The controller's frames are frame 0 of 1; the PEQ read keeps the shared path's 01 01.
    expect(hex(link.sent[0])).toBe("22 33 20 01 00 71 44 00 00 00 00 00 00 66 77 00");
    expect(hex(link.sent[1])).toBe("22 33 20 01 00 11 01 00 00 00 02 00 00 66 77 00");
    expect(hex(link.sent[5])).toBe("22 33 20 01 01 11 06 00 00 00 00 00 00 66 77 00");
    const d = session.driver;
    expect(d.firmware).toBe("1.52");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("input"), d.value("gain"), d.value("balance"), d.value("eq_preset")]).toEqual([0, 1, 0, 1]);
    const eq = d.eq()!;
    expect(eq.bands).toHaveLength(10);
    expect([eq.preset, eq.preampDb]).toEqual([1, -3]);
    expect(eq.bands[0]).toEqual({ freqHz: 105, q: 0.707, gainDb: 3, filter: "low_shelf" });
  });

  it("keeps a heartbeat every 5 s as frame 0 of 1", async () => {
    const { link, session } = connectD900();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(link.heartbeats - before).toBe(2);
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 00 71 34 00 00 00 01 00 00 66 77 00");
    await session.close();
  });

  it("writes a setting and takes the device's result frame", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    await settle(session.set("balance", -25));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 71 16 FF FF FF E7 00 00 66 77 00");
    expect(link.words[17] | 0).toBe(-25);
    expect(session.driver.value("balance")).toBe(-25);
  });

  it("keeps the device's value when it refuses a write", async () => {
    const { link, session, updates } = connectD900((l) => (l.resultStatus = 1));
    await settle(session.init());
    await settle(session.set("home_screen", 2));
    expect(link.words[14]).toBe(0);
    expect(session.driver.value("home_screen")).toBe(0);
    expect(updates.some((u) => u.type === "warning" && u.text.includes("refused"))).toBe(true);
  });

  it("does not change the input while the device switches inputs by itself", async () => {
    const { link, session } = connectD900((l) => (l.words[27] = 0));
    await settle(session.init());
    await expect(settle(session.set("input", 3))).rejects.toThrow("auto");
    expect(link.words[11]).toBe(0);
  });

  it("saves an EQ into the selected config the way the official app does", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 21_000, q: 12, gainDb: -3.5 };
    eq.preampDb = 3;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent().slice(sentBefore).map((data) => parseToppingFrame(data)!);
    expect(frames).toHaveLength(114);
    expect(frames.every((f) => f.total === 1 && f.cur === 0)).toBe(true);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x9c01, Math.round(10 ** (3 / 20) * 0x2000000)]);
    const stored = link.configs[1];
    expect(stored.bandsL[2]).toEqual({ enabled: true, type: 1, gain: -35, freq: 21_000, q: 120_000 });
    expect(stored.bandsR[2]).toEqual(stored.bandsL[2]);
    // The low shelf and the hidden 11th band are written back as they were.
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 4, gain: 30, freq: 105, q: 7070 });
    expect(stored.bandsL[10]).toEqual({ enabled: false, type: 1, gain: 0, freq: 632, q: 7070 });
    expect(stored.name).toBe("Warm");
  });

  it("switches the PEQ config and shows its EQ", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    await settle(session.set("eq_preset", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 11 0E 00 00 00 00 00 00 66 77 00");
    expect(link.words[48]).toBe(0);
    expect(session.driver.eq()).toMatchObject({ preset: 0, preampDb: 0 });
    await expect(settle(session.set("eq_preset", 2))).rejects.toThrow("no PEQ config");
  });

  it("controls nothing when the capability block is not the official one", async () => {
    const { session, frames, updates } = connectD900((l) => (l.capabilities[0] = 1));
    await settle(session.init());
    expect(frames().map((f) => f.cmd)).toEqual([0x7144]);
    expect(updates.some((u) => u.type === "warning" && u.text.includes("V1.52"))).toBe(true);
    await expect(settle(session.set("mute", 1))).rejects.toThrow("firmware");
  });
});

function connectDx9Discrete() {
  const link = new MockDx9DiscreteLink();
  const updates: Update[] = [];
  const session = new Session(link, new Driver("topping.dx9-discrete"), { onUpdates: (u) => updates.push(...u) });
  const commands = () => link.sent.map((data) => parseToppingFrame(data)?.cmd);
  const sent = () => link.sent.filter((data) => parseToppingFrame(data)?.cmd !== HEARTBEAT);
  return { link, session, updates, commands, sent };
}

describe("Session with a TOPPING DX9 Discrete", () => {
  it("connects in the official order and reads the settings block and the PEQ configs", async () => {
    const { link, session, commands, updates } = connectDx9Discrete();
    expect(await settle(session.init())).toBe(0);
    expect(commands().filter((c) => c !== HEARTBEAT)).toEqual([0x1101, 0x1120, 0x710c, 0x710f]);
    expect(hex(link.sent[1])).toBe("22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00");
    expect(hex(link.sent[2])).toBe("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00");
    const d = session.driver;
    expect(d.firmware).toBe("0.46");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("input"), d.value("crossfeed"), d.value("ambient_light")]).toEqual([0, 0, 1]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([1, 1]);
    expect(d.eq()).toMatchObject({ preset: 1, preampDb: -4 });
    expect(updates.some((u) => u.type === "warning")).toBe(false);
  });

  it("keeps a heartbeat every 5 s", async () => {
    const { link, session } = connectDx9Discrete();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(link.heartbeats - before).toBe(2);
    await session.close();
  });

  it("writes settings and the crossfeed as the official app does", async () => {
    const { link, session, sent } = connectDx9Discrete();
    await settle(session.init());
    await settle(session.set("ambient_light", 3));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 27 00 00 00 03 00 00 66 77 00");
    expect(link.words[51]).toBe(3);
    await settle(session.set("crossfeed", 5));
    expect(sent().slice(-2).map(hex)).toEqual(["22 33 20 01 01 71 2B 00 00 00 01 00 00 66 77 00", "22 33 20 01 01 71 2D 00 00 00 02 00 00 66 77 00"]);
    expect([link.words[42], link.words[44]]).toEqual([1, 2]);
    await settle(session.set("input", 6));
    expect(link.words[11]).toBe(6);
  });

  it("applies an EQ to the selected config with the official writer's frames", async () => {
    const { link, session, sent } = connectDx9Discrete();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 800, q: 2, gainDb: -3.5 };
    eq.preampDb = -6;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent().slice(sentBefore).map((data) => parseToppingFrame(data)!);
    // No config switch first: the selected config is written.
    expect(frames).toHaveLength(4 + 110);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x9c01, 0x1009b95]);
    const stored = link.configs[1];
    expect(stored.bandsL[2]).toEqual({ enabled: true, type: 1, gain: -35, freq: 800, q: 20000 });
    expect(stored.bandsR[2]).toEqual(stored.bandsL[2]);
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 4, gain: 40, freq: 105, q: 7070 });
  });

  it("switches the PEQ config and reads it back as the official app does", async () => {
    const { link, session, sent } = connectDx9Discrete();
    await settle(session.init());
    await settle(session.set("eq_preset", 2));
    expect(sent().slice(-3).map((data) => parseToppingFrame(data)!.cmd)).toEqual([0x110e, 0x1206, 0x1204]);
    expect(link.current).toBe(2);
    expect(session.driver.eq()).toMatchObject({ preset: 2, preampDb: -2.5 });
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
    expect(identify(0x152a, 0x8750, "TOPPING D900")).toBe("topping.d900");
    expect(identify(0x152a, 0x8750, "D900")).toBe("topping.d900");
    expect(identify(0x152a, 0x8750, "D900 Pro")).toBeUndefined();
    expect(identify(0x152a, 0x8750, "TOPPING DX9 Discrete")).toBe("topping.dx9-discrete");
    expect(hidFilters()).toContainEqual({ vendorId: 0x152a, productId: 0x8750 });
    expect(hidFilters()).not.toContainEqual({ vendorId: 0x152a });
  });

  it("identifies the DX1 II by the official model code rule", () => {
    for (const name of ["DX1 II", "TOPPING DX1Ⅱ", "dx1-ii", "DX12"]) expect(identify(0x152a, 0x8750, name), name).toBe("topping.dx1-ii");
    expect(identify(0x152a, 0x8750, "DX1")).toBeUndefined();
  });

  it("has a simulator for every TOPPING model", () => {
    for (const id of Object.keys(SIMULATORS)) expect(findSimulator(id)?.modelId).toBe(id);
  });
});

const DX1_HEARTBEAT = 0x111a;
/** The microphone state read, which goes out with the heartbeats once the device has answered one. */
const DX1_MIC_STATE = 0x8112;

/**
 * What the user's DX1 II (firmware 16.19.23.19) sent after dacctl's `0x1101`, from its Protocol log of 2026-12-07
 * (the core's test data): the connect dump.
 */
const DX1_CONNECT_LOG = readFileSync(new URL("../../../crates/dacctl-core/src/devices/topping/testdata/dx1-ii-connect-2026-12-07.log", import.meta.url), "utf8");

function connectDx1Ii(setup: (link: MockDx1IiLink) => void = () => undefined) {
  const link = new MockDx1IiLink();
  setup(link);
  const updates: Update[] = [];
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver("topping.dx1-ii"), { onUpdates: (u) => updates.push(...u), onLog: (e) => log.push(e) });
  /** What was sent, without the heartbeats (and microphone reads) that go out while time advances. */
  const sent = () => link.sent.filter((data) => ![DX1_HEARTBEAT, DX1_MIC_STATE].includes(parseToppingFrame(data)?.cmd ?? 0));
  const commands = () => sent().map((data) => parseToppingFrame(data)?.cmd);
  return { link, session, updates, log, commands, sent };
}

describe("Session with a TOPPING DX1 II", () => {
  it("simulates the real device's connect dump byte for byte", () => {
    const logged = DX1_CONNECT_LOG.split("\n")
      .filter((line) => /^[\d:.]+ +RX /.test(line) && !/^[\d:.]+ +RX +(00 ?)+$/.test(line))
      .map((line) => line.split(/ RX +/)[1].trim());
    expect(logged).toHaveLength(286);
    const echo = "22 33 20 01 01 11 01 00 00 00 01 7C BD 66 77 00";
    expect([echo, ...new MockDx1IiLink().dump().map((f) => hex(Uint8Array.from(f)))]).toEqual(logged);
  });

  it("connects in the official order without waiting, and reads the Next settings and the PEQ configs", async () => {
    const { link, session, commands, log, updates } = connectDx1Ii();
    expect(await settle(session.init())).toBe(0);
    expect(commands()).toEqual([
      0x1101, 0x1120, 0x1204, 0x1106, 0x1201, 0x1202, 0x7100, 0x8105, 0x8107, 0x8103, 0x8104, 0x8400, 0x1203, 0x1204, 0x810a, 0x810d,
      0x7100, 0x810e, 0x810f, 0x8200, 0x8300, 0x1204, 0x1206,
    ]);
    expect(hex(link.sent[0])).toBe("22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00");
    expect(log.filter((e) => e.kind === "warn")).toEqual([]);
    expect(updates.filter((u) => u.type === "warning")).toEqual([]);
    const d = session.driver;
    expect(d.firmware).toBe("16.19.23.19");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    // As the official app showed the user's DX1 II.
    expect([d.value("input"), d.value("digital_filter"), d.value("gain"), d.value("screen_brightness"), d.value("screen_timeout")]).toEqual([0, 4, 1, 0, 10]);
    expect([d.value("resident_display"), d.value("auto_standby"), d.value("remote_control"), d.value("balance"), d.value("mute")]).toEqual([0, 0, 1, 0, 0]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([0, 2]);
    const eq = d.eq()!;
    expect(eq.preset).toBe(2);
    expect(eq.preampDb).toBe(-3);
    expect(eq.bands).toHaveLength(10);
    expect(eq.bands[0]).toEqual({ freqHz: 150, q: 0.707, gainDb: 3, filter: "low_shelf" });
    expect(eq.bands[1]).toEqual({ freqHz: 4000, q: 0.5, gainDb: 2, filter: "high_shelf" });
  });

  it("logs the device's all-zero filler once per run, with a count", async () => {
    const { session, log } = connectDx1Ii();
    await settle(session.init());
    const rx = log.filter((e) => e.kind === "rx").map((e) => e.text);
    const zero = Array<string>(16).fill("00").join(" ");
    expect(rx.filter((t) => t === zero).length).toBeGreaterThan(0);
    expect(rx.some((t) => /^\(.*\d+ more all-zero reports?\)$/.test(t))).toBe(true);
    // Never two in a row: the second of a run is counted, not logged.
    expect(rx.some((t, i) => t === zero && rx[i + 1] === zero)).toBe(false);
  });

  it("keeps the log still while idle: heartbeats with the same echo and the zero filler are summed up every 30 s", async () => {
    const { link, session, log } = connectDx1Ii();
    await settle(session.init());
    const connect = log.length;
    const heartbeats = link.heartbeats;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(link.heartbeats - heartbeats).toBe(60);
    const idle = log.slice(connect).map((e) => `${e.kind} ${e.text}`);
    expect(idle).toEqual([
      expect.stringMatching(/^rx \(\d+ keepalives with the same reply, \d+ more all-zero reports\)$/),
      expect.stringMatching(/^rx \(\d+ keepalives with the same reply, \d+ more all-zero reports\)$/),
    ]);
    // The first heartbeat exchange after the connect is in the log in full, echo included.
    expect(log.map((e) => e.text)).toContain("22 33 20 01 01 11 1A 00 00 00 01 7E D9 66 77 00");
    await session.close();
  });

  it("keeps a heartbeat every second once connected, and stops it on close", async () => {
    const { link, session } = connectDx1Ii();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(3_000);
    expect(link.heartbeats - before).toBe(3);
    // Each heartbeat, then the microphone state read (with its CRC), as the official microphone session reads it.
    expect(link.sent.slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 11 1A 00 00 00 01 00 00 66 77 00",
      "22 33 10 01 01 81 12 00 00 00 00 2E B0 66 77 00",
    ]);
    await session.close();
    await vi.advanceTimersByTimeAsync(3_000);
    expect(link.heartbeats - before).toBe(3);
  });

  it("writes Next settings with their own commands", async () => {
    const { link, session, sent } = connectDx1Ii();
    await settle(session.init());
    await settle(session.set("screen_timeout", 30));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 7D 00 00 00 00 02 00 00 66 77 00");
    expect(link.settings.get(0x7d00)).toBe(2);
    await settle(session.set("balance", -25));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 81 0B 00 00 00 05 00 00 66 77 00");
    await settle(session.set("mute", 1));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 0C 07 81 0A 00 00 00 01 00 00 66 77 00");
    expect(link.output[6]).toBe(1);
    expect(session.driver.value("mute")).toBe(1);
  });

  it("applies an EQ to the selected slot the way the official app saves one", async () => {
    const { link, session, sent } = connectDx1Ii((link) => {
      link.peqOn = true;
      link.current = 0;
    });
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[1] = { freqHz: 800, q: 2, gainDb: -3.5 };
    eq.preampDb = -6;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent()
      .slice(sentBefore)
      .map((data) => parseToppingFrame(data)!);
    expect(frames).toHaveLength(1 + 4 + 110);
    expect(frames.every((f) => f.cmd === 0x110e || f.cmd >= 0x9101)).toBe(true);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x110e, 0]);
    const stored = link.configs[0];
    expect(stored.bandsL[1]).toEqual({ enabled: true, type: 1, gain: -35, freq: 800, q: 20000 });
    expect(stored.bandsR[1]).toEqual(stored.bandsL[1]);
    // The low shelf read from the device is written back as it was, and so is the 11th band.
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 4, gain: 30, freq: 150, q: 7070 });
    expect(stored.bandsL[10]).toEqual({ enabled: false, type: 1, gain: 0, freq: 632, q: 7070 });
    expect(stored.preampL).toBe(0x1009b95);
  });

  it("sets the volume, outputs, fixed 0 dB, cycle ranges, power, scenes and microphone as the official app does", async () => {
    const { link, session, sent } = connectDx1Ii();
    await settle(session.init());
    const d = session.driver;
    const last = () => hex(sent().at(-1)!);
    // The volume of the control target (LO + HP, −40 dB), 1 dB steps below −10 dB.
    expect(d.value("volume")).toBe(-400);
    expect([d.step("volume", -400, true), d.step("volume", -100, true)]).toEqual([-390, -95]);
    await settle(session.set("volume", -355));
    expect(last()).toBe("22 33 20 0C 05 81 0A 00 00 02 80 00 00 66 77 00");
    expect(link.output[4]).toBe(640);
    // Output selection: the state word, then the official read of the 12 frames.
    await settle(session.set("output", 6));
    expect(sent().slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 0C 02 81 0A 00 00 00 86 00 00 66 77 00",
      "22 33 10 01 01 81 0A 00 00 00 00 00 00 66 77 00",
    ]);
    expect(d.value("output")).toBe(6);
    // Fixed 0 dB, with the official warning; HP is then off, and so is the volume.
    expect(d.confirmation("line_out_mode", 1)?.title).toBe("Enable fixed 0 dB?");
    await settle(session.set("line_out_mode", 1));
    expect(link.output[1]).toBe(0x8d);
    expect([d.value("line_out_mode"), d.value("output"), d.value("volume")]).toEqual([1, 5, 0]);
    expect(d.unavailable("volume")).toMatch(/fixed at 0 dB/);
    expect(d.choiceUnavailable("output", 2)).toBe(true);
    await settle(session.set("line_out_mode", 0));
    expect(link.output[1]).toBe(0x86);
    expect(d.value("volume")).toBe(-320);
    // A cycle range: one of the 7 frames.
    await settle(session.set("output_options", 0x71));
    expect(last()).toBe("22 33 20 07 02 81 0D 00 00 00 71 00 00 66 77 00");
    expect(link.cycle[1]).toBe(0x71);
    await expect(settle(session.set("output_options", 0))).rejects.toThrow();
    // Scenes: save C2 (asked first in the UI), recall it.
    expect(d.actions().map((a) => a.key)).toEqual(["scene_recall", "scene_save", "knob_press"]);
    expect(d.actionConfirmation("scene_save", 1)?.title).toBe("Save to {choice}");
    await settle(session.act("scene_save", 1));
    expect(last()).toBe("22 33 20 01 01 77 00 00 00 00 02 00 00 66 77 00");
    await settle(session.act("scene_recall", 1));
    expect(sent().slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 78 00 00 00 00 02 00 00 66 77 00",
      "22 33 10 01 01 81 0A 00 00 00 00 00 00 66 77 00",
    ]);
    // The microphone: CRC frames, then its state read back.
    expect([d.value("mic_volume"), d.value("mic_mute")]).toEqual([30, 0]);
    await settle(session.set("mic_volume", 45));
    expect(sent().slice(-1).map((data) => hex(data))).toEqual(["22 33 20 01 01 81 10 00 00 00 2D F2 5D 66 77 00"]);
    expect(d.value("mic_volume")).toBe(45);
    // Standby: everything but the power button is locked.
    await settle(session.set("power", 0));
    expect(last()).toBe("22 33 20 01 01 71 00 00 00 00 02 00 00 66 77 00");
    expect(d.unavailable("digital_filter")).toMatch(/standby/);
    expect(d.actionUnavailable("scene_recall")).toMatch(/standby/);
    expect(d.unavailable("power")).toBeUndefined();
    await expect(settle(session.set("digital_filter", 1))).rejects.toThrow(/standby/);
    await settle(session.set("power", 1));
    expect(link.state).toBe(1);
    // The sample rate shows while the selected input is locked.
    expect(d.value("sample_rate")).toBe(0);
  });

  it("answers writes as the real one did: single values echoed twice, groups again as type 21, standby with the outputs", async () => {
    const { session, log } = connectDx1Ii();
    await settle(session.init());
    const rx = () => log.filter((e) => e.kind === "rx").map((e) => e.text);
    let before = rx().length;
    await settle(session.set("screen_timeout", 30));
    expect(rx().slice(before).filter((t) => t.startsWith("22 33 20 01 01 7D 00 00 00 00 02 "))).toHaveLength(2);
    before = rx().length;
    await settle(session.set("mute", 1));
    expect(rx().slice(before).filter((t) => t.startsWith("22 33 21 0C "))).toHaveLength(12);
    before = rx().length;
    await settle(session.set("power", 0));
    const standby = rx().slice(before);
    expect(standby.filter((t) => t === "22 33 20 01 01 71 00 00 00 00 02 1D C9 66 77 00")).toHaveLength(3);
    expect(standby.filter((t) => t.startsWith("22 33 20 0C "))).toHaveLength(12);
    expect(session.driver.value("power")).toBe(0);
    await session.close();
  });

  it("gives most controls one reason while connecting and in standby, and the gain its own with HP off", async () => {
    const { session } = connectDx1Ii();
    const d = session.driver;
    // As the page asks (main.ts `refreshLocks`): every setting and action.
    const reasons = () => [...d.model.settings.map((s) => d.unavailable(s.key)), ...d.actions().map((a) => d.actionUnavailable(a.key))];
    const init = session.init();
    // While the device still sends its state after the connect: one line above the settings.
    let settling: string | undefined;
    for (let i = 0; i < 100 && settling === undefined; i++) {
      await vi.advanceTimersByTimeAsync(50);
      settling = [sharedReason(reasons())].find((r) => r?.includes("still sending"));
    }
    expect(settling).toBe("the DX1 II is still sending its state after connecting; wait a few seconds");
    expect(reasonSentence(coreText(settling!, "ko"))).toBe("DX1 II가 연결 직후 상태를 보내는 중이에요. 몇 초 뒤에 바꿀 수 있어요.");
    await settle(init);
    expect(sharedReason(reasons())).toBeUndefined();
    // HP off (LO + OPT): only the gain is locked, and says why in its card.
    await settle(session.set("output", 5));
    expect(d.unavailable("gain")).toBe("Gain cannot be changed while HP output is off");
    expect(reasons().filter((r) => r !== undefined)).toEqual(["Gain cannot be changed while HP output is off"]);
    expect(sharedReason(reasons())).toBeUndefined();
    // Standby: all but the power switch.
    await settle(session.set("power", 0));
    expect(sharedReason(reasons())).toBe("the DX1 II is in standby; power it on first");
    expect(d.unavailable("power")).toBeUndefined();
    await session.close();
  });

  it("wakes from standby without waiting for an answer: the device drops off USB and is read again once it is back", async () => {
    const { link, session, log } = connectDx1Ii();
    await settle(session.init());
    await settle(session.set("power", 0));
    expect(session.driver.reconnectAfter("power", 0)).toBeUndefined();
    const reconnect = session.driver.reconnectAfter("power", 1)!;
    expect(reconnect).toEqual({ watchMs: 3000, timeoutMs: 30000 });
    // As the page follows it (main.ts `expectReconnect`), with a new session on the same simulated device.
    const events: string[] = [];
    let next: Session | null = null;
    const watch = new ExpectedReconnect<MockDx1IiLink>(link, reconnect, {
      same: (a, b) => a === b,
      dropped: () => {
        events.push("dropped");
        void session.close();
      },
      open: async (device) => {
        events.push("open");
        next = new Session(device, new Driver("topping.dx1-ii"));
        void next.init();
      },
      back: () => events.push("back"),
      failed: () => events.push("failed"),
      log: () => undefined,
    });
    link.onPresence((present) => (present ? watch.connected(link) : watch.disconnected(link)));
    const woken = log.length;
    const wake = session.set("power", 1);
    await vi.advanceTimersByTimeAsync(10);
    await wake;
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 71 00 00 00 00 01 00 00 66 77 00");
    // Off USB 37 ms later, as the real one; nothing was waited for, so there is no "no reply".
    await vi.advanceTimersByTimeAsync(40);
    expect([link.present, events]).toEqual([false, ["dropped"]]);
    await vi.advanceTimersByTimeAsync(link.backAfterMs + 300);
    expect([link.present, events]).toEqual([true, ["dropped", "open", "back"]]);
    await vi.advanceTimersByTimeAsync(5000);
    expect(log.slice(woken).filter((e) => /no reply/.test(e.text))).toEqual([]);
    const driver = (next as Session | null)!.driver;
    expect([driver.value("power"), driver.unavailable("digital_filter")]).toEqual([1, undefined]);
    await (next as Session | null)!.close();
  });

  it("shows, renames and (with fewer than three) creates PEQ configs as the official app does", async () => {
    const { link, session, sent } = connectDx1Ii();
    await settle(session.init());
    const d = session.driver;
    expect([0, 1, 2].map((n) => d.eqPresetName(n))).toEqual(["Bass 1", "Airy", "Dynamic"]);
    expect(d.eqPresetNameMax()).toBe(14);
    await settle(session.renameEqPreset(1, "  Airy Wide  "));
    expect(sent().slice(-5).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 11 0C 00 00 00 01 00 00 66 77 00",
      "22 33 20 04 00 11 0D 79 72 69 41 00 00 66 77 00",
      "22 33 20 04 01 11 0D 64 69 57 20 00 00 66 77 00",
      "22 33 20 04 02 11 0D 00 00 00 65 00 00 66 77 00",
      "22 33 20 04 03 11 0D 00 00 00 00 00 00 66 77 00",
    ]);
    expect([d.eqPresetName(1), link.configs[1].name]).toEqual(["Airy Wide", "Airy Wide"]);
    expect(d.createsEqPresets()).toBe(true);
    expect(d.createEqPresetUnavailable()).toMatch(/up to 3/);
  });

  it("keeps the Protocol log still while it sits idle with the microphone polled, and logs a real change", async () => {
    const { link, session, log } = connectDx1Ii();
    await settle(session.init());
    // The microphone is polled with every heartbeat (four state frames each time).
    await vi.advanceTimersByTimeAsync(3_000);
    expect(session.driver.value("mic_volume")).toBe(30);
    const before = log.length;
    await vi.advanceTimersByTimeAsync(60_000);
    const idle = log.slice(before).map((e) => e.text);
    expect(link.heartbeats).toBeGreaterThan(60);
    // A summary line or two a minute, nothing else.
    expect(idle.length).toBeLessThanOrEqual(3);
    expect(idle.every((t) => /^\(\d+ keepalives with the same reply(, \d+ more all-zero reports)?\)$/.test(t))).toBe(true);
    // A change on the device (its microphone volume, set from its menu) shows in full with the next poll.
    link.mic![1] = (link.mic![1] & ~0xff) | 40;
    await vi.advanceTimersByTimeAsync(1_000);
    expect(log.slice(-12).map((e) => e.text)).toContain("22 33 10 04 02 81 12 00 01 02 28 AF 13 66 77 00");
    expect(session.driver.value("mic_volume")).toBe(40);
    await session.close();
  });

  it("groups the settings as the official Next screen does", () => {
    const d = new Driver("topping.dx1-ii");
    const sections = d.sections();
    expect(sections.map((s) => s.key)).toEqual([
      "volume",
      "input_settings",
      "output_settings",
      "display_settings",
      "advanced_settings",
      "cycle_range",
      "scenes",
      "microphone",
    ]);
    const named = new Set(sections.flatMap((s) => s.items.filter((i) => i.type === "setting").map((i) => i.key)));
    // Every setting is in a section but the PEQ switch and slot, which are in the EQ panel.
    expect(d.model.settings.map((s) => s.key).filter((k) => !named.has(k))).toEqual(["eq_enabled", "eq_preset"]);
    const kinds = Object.fromEntries(d.model.settings.map((s) => [s.key, s.kind.type]));
    expect([kinds.output_options, kinds.sample_rate, kinds.volume]).toEqual(["mask", "status", "range"]);
  });

  it("switches the PEQ slot with the Next selector and turns the PEQ off", async () => {
    const { link, session, sent } = connectDx1Ii();
    await settle(session.init());
    await settle(session.set("eq_preset", 1));
    expect([link.current, link.peqOn]).toEqual([1, true]);
    expect(session.driver.eq()).toMatchObject({ preset: 1, preampDb: -2 });
    await settle(session.set("eq_enabled", 0));
    expect(sent().map((data) => hex(data))).toContain("22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00");
    expect(link.peqOn).toBe(false);
    await expect(settle(session.setEq(session.driver.eq()!))).rejects.toThrow("turn the PEQ on first");
  });

  it("changes only the shared settings when the device does not report the Next set", async () => {
    const { session, updates } = connectDx1Ii((link) => (link.flag = null));
    // Nothing waits for an answer, so nothing is unanswered; the answer to the 0x8400 read shows none is coming.
    expect(await settle(session.init())).toBe(0);
    expect(updates.filter((u) => u.type === "warning").map((u) => u.text)).toEqual([expect.stringContaining("older command set")]);
    await expect(settle(session.set("screen_brightness", 2))).rejects.toThrow("older command set");
    await settle(session.set("digital_filter", 2));
    expect(session.driver.value("digital_filter")).toBe(2);
  });
});
