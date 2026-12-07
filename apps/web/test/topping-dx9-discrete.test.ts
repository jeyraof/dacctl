import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Driver, identify, type Update } from "../wasm/dacctl_wasm.js";
import { findSimulator } from "../src/mocks/index.ts";
import { DX9D, MockDx9DiscreteLink, parseDx9dFrame } from "../src/mocks/topping-dx9-discrete.ts";
import { ExpectedReconnect } from "../src/reconnect.ts";
import { hex, type LogEntry, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// The official app's waits (the 5 s heartbeat, the reads after waking) run on fake timers.
beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** Runs a session call while time advances. */
async function settle<T>(work: Promise<T>): Promise<T> {
  await vi.advanceTimersByTimeAsync(5000);
  return work;
}

function connect(setup: (link: MockDx9DiscreteLink) => void = () => undefined) {
  const link = new MockDx9DiscreteLink();
  setup(link);
  const updates: Update[] = [];
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver("topping.dx9-discrete"), { onUpdates: (u) => updates.push(...u), onLog: (e) => log.push(e) });
  const frames = () => link.sent.map((data) => parseDx9dFrame(data)!);
  /** What was sent, without the heartbeats that go out while time advances. */
  const sent = () => link.sent.filter((data) => parseDx9dFrame(data)?.cmd !== DX9D.heartbeat);
  const commands = () => sent().map((data) => parseDx9dFrame(data)!.cmd);
  return { link, session, updates, log, frames, sent, commands };
}

describe("Session with a TOPPING DX9 Discrete", () => {
  it("has its own simulator, registered under its model id", () => {
    expect(findSimulator("topping.dx9-discrete")?.create()).toBeInstanceOf(MockDx9DiscreteLink);
    expect(identify(0x152a, 0x8750, "TOPPING DX9 Discrete")).toBe("topping.dx9-discrete");
    expect(identify(0x152a, 0x8750, "DX9D")).toBe("topping.dx9-discrete");
    expect(identify(0x152a, 0x8750, "TOPPING DX9")).toBeUndefined();
  });

  it("connects in the official order without waiting, and reads the settings block and the PEQ configs", async () => {
    const { link, session, commands, updates } = connect();
    expect(await settle(session.init())).toBe(0);
    expect(commands()).toEqual([0x1101, 0x1120, 0x710c, 0x710f]);
    expect(link.sent.slice(0, 4).map(hex)).toEqual([
      "22 33 20 01 01 11 01 00 00 00 02 00 00 66 77 00",
      "22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00",
      "22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00",
      "22 33 20 01 01 71 0F 00 00 00 00 00 00 66 77 00",
    ]);
    const d = session.driver;
    expect(d.firmware).toBe("0.46");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("power"), d.value("volume"), d.value("sample_rate"), d.value("output"), d.value("input_options")]).toEqual([1, -300, 48000, 3, 0xff]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([1, 1]);
    expect(d.eq()).toMatchObject({ preset: 1, preampDb: -4 });
    expect(d.eq()!.bands).toHaveLength(10);
    expect(d.eq()!.bands[0]).toMatchObject({ freqHz: 105, gainDb: 4, filter: "low_shelf" });
    expect([0, 1, 2, 3].map((n) => d.eqPresetName(n))).toEqual(["devconfig1", "Bass Boost", "Vocal", undefined]);
    expect(updates.some((u) => u.type === "warning")).toBe(false);
  });

  it("shows the official screen's sections in its order", async () => {
    const { session } = connect();
    await settle(session.init());
    const d = session.driver;
    expect(d.sections().map((s) => s.key)).toEqual(["volume", "scenes", "input_settings", "output_settings", "display_settings", "advanced_settings"]);
    expect(d.sections()[0].items.map((i) => i.key)).toEqual(["power", "mute", "volume", "sample_rate", "crossfeed", "gain"]);
    expect(d.actions().map((a) => [a.key, a.after, a.reconnect])).toEqual([
      ["scene_recall", "reconnect", { watchMs: 5000, timeoutMs: 45000 }],
      ["scene_save", "nothing", undefined],
    ]);
  });

  it("keeps a heartbeat every 5 s, and ends the session with shutdownState when it closes", async () => {
    const { link, session } = connect();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(link.heartbeats - before).toBe(2);
    await session.close();
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00");
    await vi.advanceTimersByTimeAsync(10);
    expect(link.sessionEnded).toBe(true);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(link.heartbeats - before).toBe(2);
  });

  it("closes in time when the device does not take the end of the session", async () => {
    const { link, session } = connect();
    await settle(session.init());
    link.sendReport = () => new Promise(() => undefined);
    const closed = session.close();
    await vi.advanceTimersByTimeAsync(500);
    await closed;
  });

  it("writes settings, masks and the crossfeed as the official app does", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    await settle(session.set("ambient_light", 3));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 27 00 00 00 03 00 00 66 77 00");
    expect(link.words[51]).toBe(3);
    await settle(session.set("crossfeed", 5));
    expect(sent().slice(-2).map(hex)).toEqual(["22 33 20 01 01 71 2B 00 00 00 01 00 00 66 77 00", "22 33 20 01 01 71 2D 00 00 00 02 00 00 66 77 00"]);
    expect([link.words[42], link.words[44]]).toEqual([1, 2]);
    await settle(session.set("input_options", 0b1000_0011));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 1B 00 00 00 83 00 00 66 77 00");
    // Inputs outside the options can still be chosen, as in the official settings tab.
    expect(session.driver.choiceUnavailable("input", 6)).toBe(false);
    await settle(session.set("input", 6));
    expect(link.words[11]).toBe(6);
    await settle(session.set("balance", -30));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 16 FF FF FF E2 00 00 66 77 00");
    await settle(session.set("bluetooth_mode", 0));
    expect(session.driver.unavailable("bluetooth_aptx")).toMatch(/Bluetooth mode/);
  });

  it("sets the volume in the device's steps, and fixes it in DAC mode on a line output", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const d = session.driver;
    await settle(session.set("volume", -205));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 02 00 00 00 29 00 00 66 77 00");
    expect([d.step("volume", -205, true), d.step("volume", -205, false)]).toEqual([-200, -210]);
    await settle(session.set("volume_step", 1));
    expect([d.step("volume", -200, true), d.step("volume", -205, false)]).toEqual([-190, -210]);
    await settle(session.set("volume", -205));
    expect([hex(sent().at(-1)!), link.words[9], d.value("volume")]).toEqual(["22 33 20 01 01 71 02 00 00 00 14 00 00 66 77 00", 20, -200]);
    expect(d.confirmation("line_out_mode", 1)?.title).toBe("Conversion mode: DAC");
    await settle(session.set("line_out_mode", 1));
    expect(d.confirmation("output", 1)?.title).toBe("{choice} at full level");
    await settle(session.set("output", 1));
    expect(d.unavailable("volume")).toMatch(/fixed/);
    await expect(settle(session.set("volume", -300))).rejects.toThrow("fixed");
  });

  it("puts the device in standby and wakes it, reading the settings again as the official app does", async () => {
    const { session, commands } = connect();
    await settle(session.init());
    await settle(session.set("power", 0));
    expect(commands().at(-1)).toBe(0x7101);
    expect(session.driver.unavailable("gain")).toBe("Wake the device before changing settings");
    expect(session.driver.unavailable("power")).toBeUndefined();
    // dacctl's precaution for waking (a real DX1 II re-enumerates then); this simulated device stays connected.
    expect(session.driver.reconnectAfter("power", 1)).toEqual({ watchMs: 3000, timeoutMs: 30000 });
    const before = commands().length;
    await settle(session.set("power", 1));
    // The simulated device says it is on at the first read.
    expect(commands().slice(before)).toEqual([0x7101, 0x710c]);
    expect([session.driver.value("power"), session.driver.unavailable("gain")]).toEqual([1, undefined]);
  });

  it("asks before a UAC switch and follows the device as it drops off USB and comes back", async () => {
    const { link, session } = connect();
    await settle(session.init());
    const d = session.driver;
    expect(d.confirmation("uac_mode", 1)).toBeUndefined();
    expect(d.confirmation("uac_mode", 0)?.body).toMatch(/^Switching to \{choice\} will re-enumerate USB/);
    const reconnect = d.reconnectAfter("uac_mode", 0)!;
    expect(reconnect).toEqual({ watchMs: 10000, timeoutMs: 60000 });
    const events: string[] = [];
    let next: Session | null = null;
    const watch = new ExpectedReconnect<MockDx9DiscreteLink>(link, reconnect, {
      same: (a, b) => a === b,
      dropped: () => {
        events.push("dropped");
        void session.close();
      },
      open: async (device) => {
        events.push("open");
        next = new Session(device, new Driver("topping.dx9-discrete"));
        void next.init();
      },
      back: () => events.push("back"),
      failed: () => events.push("failed"),
      log: () => undefined,
    });
    link.onPresence((present) => (present ? watch.connected(link) : watch.disconnected(link)));
    const switching = session.set("uac_mode", 0);
    await vi.advanceTimersByTimeAsync(400);
    await switching;
    expect(events).toEqual(["dropped"]);
    await vi.advanceTimersByTimeAsync(link.backAfterMs + 1000);
    expect(events).toEqual(["dropped", "open", "back"]);
    await vi.advanceTimersByTimeAsync(5000);
    expect((next as Session | null)!.driver.value("uac_mode")).toBe(0);
    await (next as Session | null)!.close();
  });

  it("saves and recalls scenes with the official frames", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const d = session.driver;
    expect(d.actionConfirmation("scene_save", 1)?.title).toBe("Save to {choice}");
    await settle(session.set("theme_color", 4));
    await settle(session.act("scene_save", 1));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 36 00 00 00 00 00 00 66 77 00");
    await settle(session.set("theme_color", 2));
    const recall = session.act("scene_recall", 1);
    expect(d.actionUnavailable("scene_recall")).toBeUndefined();
    await vi.advanceTimersByTimeAsync(10);
    await recall;
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 12 00 00 00 00 00 00 66 77 00");
    // Until the device sends its settings, the scenes and the PEQ wait (official "Loading…").
    expect([d.actionUnavailable("scene_save"), d.unavailable("eq_preset"), d.unavailable("gain")]).toEqual(["Loading...", "Loading...", undefined]);
    await vi.advanceTimersByTimeAsync(link.recallSettleMs + 10);
    // The settings block the simulated device sends after the recall shows the scene and ends the wait.
    expect([link.words[15], d.value("theme_color"), d.actionUnavailable("scene_recall")]).toEqual([4, 4, undefined]);
  });

  it("applies an EQ to the selected config with the official writer's frames, any filter type", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 800, q: 2, gainDb: -3.5, filter: "peaking" };
    eq.bands[3] = { freqHz: 6000, q: 0.7, gainDb: 3, filter: "high_shelf" };
    eq.preampDb = -6;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent().slice(sentBefore).map((data) => parseDx9dFrame(data)!);
    // No config switch first: the selected config is written, all 11 bands.
    expect(frames).toHaveLength(4 + 110);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x9c01, 0x1009b95]);
    const stored = link.configs[1];
    expect(stored.bandsL[2]).toEqual({ enabled: true, type: 1, gain: -35, freq: 800, q: 20000 });
    expect(stored.bandsL[3]).toEqual({ enabled: true, type: 5, gain: 30, freq: 6000, q: 7000 });
    expect(stored.bandsR[3]).toEqual(stored.bandsL[3]);
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 4, gain: 40, freq: 105, q: 7070 });
  });

  it("edits a config with fewer bands than 11", async () => {
    const { link, session } = connect();
    await settle(session.init());
    await settle(session.set("eq_preset", 2));
    const eq = session.driver.eq()!;
    expect(eq).toMatchObject({ preset: 2, preampDb: -2.5 });
    expect(eq.bands[3]).toMatchObject({ freqHz: 2500, gainDb: 2.5 });
    eq.bands[3].gainDb = 1;
    await settle(session.setEq(eq));
    expect(link.configs[2].bandsL[3].gain).toBe(10);
    expect(link.configs[2].bandCount).toBe(6);
  });

  it("switches the PEQ config and reads it back as the official app does", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    await settle(session.set("eq_preset", 2));
    expect(sent().slice(-3).map((data) => parseDx9dFrame(data)!.cmd)).toEqual([0x110e, 0x1206, 0x1204]);
    expect(link.words[55]).toBe(2);
    expect(session.driver.eq()).toMatchObject({ preset: 2, preampDb: -2.5 });
    expect(session.driver.choiceUnavailable("eq_preset", 3)).toBe(true);
  });

  it("renames and creates PEQ configs as the official app does", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const d = session.driver;
    expect(d.eqPresetNameMax()).toBe(14);
    await settle(session.renameEqPreset(2, "Vocal"));
    await settle(session.renameEqPreset(0, " vocal "));
    expect(sent().slice(-6).map(hex)).toEqual([
      "22 33 20 01 01 11 0C 00 00 00 00 00 00 66 77 00",
      "22 33 20 04 00 11 0D 61 63 6F 76 00 00 66 77 00",
      "22 33 20 04 01 11 0D 29 31 28 6C 00 00 66 77 00",
      "22 33 20 04 02 11 0D 00 00 00 00 00 00 66 77 00",
      "22 33 20 04 03 11 0D 00 00 00 00 00 00 66 77 00",
      "22 33 20 01 01 11 20 00 00 00 01 00 00 66 77 00",
    ]);
    expect([d.eqPresetName(0), link.configs[0].name]).toEqual(["vocal(1)", "vocal(1)"]);
    expect(d.createsEqPresets()).toBe(true);
    expect(d.createEqPresetUnavailable()).toBeUndefined();
    await settle(session.createEqPreset());
    // The new config shows in the configs read back, and is selected then (after the next request: a heartbeat).
    await vi.advanceTimersByTimeAsync(5000);
    expect(link.configs.map((c) => c.name)).toEqual(["vocal(1)", "Bass Boost", "Vocal", "devconfig4"]);
    expect([link.configs[3].bandCount, link.words[55], d.value("eq_preset"), d.eqPresetName(3)]).toEqual([11, 3, 3, "devconfig4"]);
  });
});
