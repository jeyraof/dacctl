import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { MockDx5IiLink } from "../src/mocks/topping-dx5-ii.ts";
import { parseToppingFrame } from "../src/mocks/topping.ts";
import { ExpectedReconnect } from "../src/reconnect.ts";
import { hex, type LogEntry, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// The official app's waits (700 ms before the version read, 1.2 s for configs the device sends by itself, the
// 5 s heartbeat) run on fake timers.
beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** Runs a session call while time advances. */
async function settle<T>(work: Promise<T>): Promise<T> {
  await vi.advanceTimersByTimeAsync(5000);
  return work;
}

const HEARTBEAT = 0x7134;

function connect(setup: (link: MockDx5IiLink) => void = () => undefined) {
  const link = new MockDx5IiLink();
  setup(link);
  const updates: Update[] = [];
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver("topping.dx5-ii"), { onUpdates: (u) => updates.push(...u), onLog: (e) => log.push(e) });
  const commands = () => link.sent.map((data) => parseToppingFrame(data)?.cmd);
  /** What was sent, without the heartbeats that go out while time advances. */
  const sent = () => link.sent.filter((data) => parseToppingFrame(data)?.cmd !== HEARTBEAT);
  const frames = () => sent().map((data) => parseToppingFrame(data)!);
  return { link, session, updates, log, commands, sent, frames };
}

describe("Session with a TOPPING DX5 II", () => {
  it("connects in the official order without waiting for answers, and reads every setting and the PEQ configs", async () => {
    const { link, session, commands, log } = connect();
    expect(await settle(session.init())).toBe(0);
    expect(commands()).toEqual([0x1101, 0x1202, 0x710c, 0x710f, 0x7137, 0x1120]);
    expect(hex(link.sent[0])).toBe("22 33 20 01 01 11 01 00 00 00 02 00 00 66 77 00");
    expect(hex(link.sent[1])).toBe("22 33 10 01 01 12 02 00 00 00 00 00 00 66 77 00");
    expect(log.filter((e) => /no reply/.test(e.text))).toEqual([]);
    const d = session.driver;
    expect(d.firmware).toBe("2.43");
    expect(d.deviceName).toBe("DX5 II");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("volume"), d.value("sample_rate"), d.value("crossfeed"), d.value("screen_timeout")]).toEqual([-590, 48000, 1, 60]);
    expect([d.value("bluetooth_connected"), d.value("peq_options"), d.value("crossfeed_options")]).toEqual([1, 0x3e, 0x7e]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([1, 1]);
    const eq = d.eq()!;
    expect(eq.preset).toBe(1);
    expect(eq.preampDb).toBe(-4);
    expect(eq.bands).toHaveLength(11);
    expect(eq.bands[0]).toEqual({ freqHz: 105, q: 0.707, gainDb: 4, filter: "low_shelf" });
    // The official screen's groups, in its order.
    expect(d.sections().map((s) => s.key)).toEqual([
      "volume",
      "input",
      "output",
      "scenes",
      "input_settings",
      "output_settings",
      "display_settings",
      "advanced_settings",
      "cycle_range",
    ]);
    expect(d.actions().map((a) => a.key)).toEqual(["scene_recall", "scene_save", "bt_pairing_clear"]);
  });

  it("does not ask for PEQ configs the device sends by itself", async () => {
    const { session, commands } = connect((link) => (link.passiveUpload = true));
    await settle(session.init());
    expect(commands()).not.toContain(0x1120);
    expect(session.driver.eq()?.preset).toBe(1);
  });

  it("keeps a heartbeat every 5 s, and ends the session on close as the official app does", async () => {
    const { link, session } = connect();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(15_000);
    expect(link.heartbeats - before).toBe(3);
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 71 34 00 00 00 01 00 00 66 77 00");
    await session.close();
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00");
    await vi.advanceTimersByTimeAsync(15_000);
    expect(link.sessionEnded).toBe(true);
    expect(link.heartbeats - before).toBe(3);
  });

  it("reads the version every 5 s until it comes, sending nothing else meanwhile", async () => {
    const { link, session, commands } = connect((l) => (l.version = 0));
    expect(await settle(session.init())).toBe(0);
    expect(commands()).toEqual([0x1101, 0x1202, 0x1202, 0x1202]);
    link.version = 0x0243;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(commands().slice(4, 9)).toEqual([0x1202, 0x710c, 0x710f, 0x7137, 0x1120]);
    expect(session.driver.firmware).toBe("2.43");
    await vi.advanceTimersByTimeAsync(5000);
    expect(commands().at(-1)).toBe(HEARTBEAT);
    await session.close();
  });

  it("writes settings with their own commands, as the official app does", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    await settle(session.set("digital_filter", 5));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 0D 00 00 00 05 00 00 66 77 00");
    expect(link.words[18]).toBe(5);
    await settle(session.set("balance", -25));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 16 FF FF FF E7 00 00 66 77 00");
    expect(link.words[17] | 0).toBe(-25);
    await settle(session.set("volume", -300));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 02 00 00 00 3C 00 00 66 77 00");
    expect(link.words[9]).toBe(60);
    await settle(session.set("crossfeed", 4));
    expect(sent().slice(-2).map(hex)).toEqual(["22 33 20 01 01 71 2B 00 00 00 01 00 00 66 77 00", "22 33 20 01 01 71 2D 00 00 00 01 00 00 66 77 00"]);
    expect([link.words[42], link.words[44]]).toEqual([1, 2]);
    // The PEQ cycle range keeps OFF (bit 0), which the firmware keeps on its own.
    await settle(session.set("peq_options", 0x06));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 3F 00 00 00 07 00 00 66 77 00");
    await settle(session.set("knob_function", 13));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 18 00 00 00 0D 00 00 66 77 00");
  });

  it("reads the sample rate 400 ms after an input change", async () => {
    const { session, sent } = connect();
    await settle(session.init());
    await settle(session.set("input", 2));
    expect(sent().slice(-2).map(hex)).toEqual(["22 33 20 01 01 71 04 00 00 00 02 00 00 66 77 00", "22 33 20 01 01 71 0F 00 00 00 00 00 00 66 77 00"]);
    expect(session.driver.value("sample_rate")).toBe(96000);
  });

  it("goes to standby and wakes with the official CRC frames, then reads the settings again", async () => {
    const { session, sent } = connect();
    await settle(session.init());
    await settle(session.set("power", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 71 01 00 00 00 00 DC 65 66 77 00");
    expect(session.driver.value("power")).toBe(0);
    expect(session.driver.unavailable("gain")).toBe("Wake the device before changing settings");
    await expect(settle(session.set("gain", 1))).rejects.toThrow("Wake the device");
    const before = sent().length;
    await settle(session.set("power", 1));
    expect(hex(sent()[before])).toBe("22 33 20 01 00 71 01 00 00 00 01 1C A4 66 77 00");
    await vi.advanceTimersByTimeAsync(10_000);
    expect(
      sent()
        .slice(before + 1, before + 5)
        .map((d) => parseToppingFrame(d)!.cmd),
    ).toEqual([0x1101, 0x710c, 0x710f, 0x7137]);
    expect(session.driver.value("power")).toBe(1);
    expect(session.driver.unavailable("gain")).toBeUndefined();
  });

  it("recalls a scene and reads the settings again when the device reports it", async () => {
    const { session, frames } = connect();
    await settle(session.init());
    const before = frames().length;
    await settle(session.act("scene_recall", 0));
    expect(
      frames()
        .slice(before)
        .map((f) => [f.cmd, f.data]),
    ).toEqual([
      [0x7111, 1],
      [0x710c, 0],
      [0x710f, 0],
      [0x7137, 0],
    ]);
    expect([session.driver.value("volume"), session.driver.value("output")]).toEqual([-400, 1]);
    expect(session.driver.actionConfirmation("scene_save", 1)?.title).toBe("Overwrite scene {choice}?");
  });

  it("switches UAC after asking, and expects the device to drop off USB and come back", async () => {
    const { link, session, log } = connect();
    await settle(session.init());
    expect(session.driver.confirmation("uac_mode", 0)?.title).toBe("Switch to UAC {choice}?");
    const reconnect = session.driver.reconnectAfter("uac_mode", 0)!;
    expect(reconnect).toEqual({ watchMs: 5000, timeoutMs: 45000 });
    // As the page follows it (main.ts `expectReconnect`), with a new session on the same simulated device.
    const events: string[] = [];
    let next: Session | null = null;
    const watch = new ExpectedReconnect<MockDx5IiLink>(link, reconnect, {
      same: (a, b) => a === b,
      dropped: () => {
        events.push("dropped");
        void session.close();
      },
      open: async (device) => {
        events.push("open");
        next = new Session(device, new Driver("topping.dx5-ii"));
        void next.init();
      },
      back: () => events.push("back"),
      failed: () => events.push("failed"),
      log: () => undefined,
    });
    link.onPresence((present) => (present ? watch.connected(link) : watch.disconnected(link)));
    const set = session.set("uac_mode", 0);
    await vi.advanceTimersByTimeAsync(10);
    await set;
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 71 09 00 00 00 00 00 00 66 77 00");
    await vi.advanceTimersByTimeAsync(100);
    expect([link.present, events]).toEqual([false, ["dropped"]]);
    await vi.advanceTimersByTimeAsync(link.backAfterMs + 300);
    expect([link.present, events]).toEqual([true, ["dropped", "open", "back"]]);
    await vi.advanceTimersByTimeAsync(5000);
    expect(log.filter((e) => /no reply/.test(e.text))).toEqual([]);
    const driver = (next as Session | null)!.driver;
    expect([driver.value("uac_mode"), driver.value("crossfeed"), driver.unavailable("crossfeed")]).toEqual([0, 0, "Crossfeed is unavailable in UAC1.0 mode"]);
    await (next as Session | null)!.close();
  });

  it("clears the Bluetooth pairing records with the official question", async () => {
    const { session, sent } = connect();
    await settle(session.init());
    const spec = session.driver.actions().find((a) => a.key === "bt_pairing_clear")!;
    expect(spec.confirm).toEqual({ title: "Clear Bluetooth pairing records?", body: "Paired devices will be removed and must be paired again.", button: "Confirm" });
    await settle(session.act("bt_pairing_clear", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 39 00 00 00 00 00 00 66 77 00");
    expect(session.driver.value("bluetooth_connected")).toBe(0);
  });

  it("applies an EQ to the selected config the way the official app saves one", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 800, q: 2, gainDb: -3.5 };
    eq.bands[3] = { freqHz: 60, q: 0.707, gainDb: 0, filter: "high_pass" };
    eq.preampDb = -6;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent()
      .slice(sentBefore)
      .map((data) => parseToppingFrame(data)!);
    expect(frames).toHaveLength(1 + 4 + 110);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x110e, 1]);
    const stored = link.configs[1];
    expect(stored.bandsL[2]).toEqual({ enabled: true, type: 1, gain: -35, freq: 800, q: 20000 });
    expect(stored.bandsL[3]).toEqual({ enabled: true, type: 3, gain: 0, freq: 60, q: 7070 });
    expect(stored.bandsR[2]).toEqual(stored.bandsL[2]);
    // The low shelf read from the device is written back as it was.
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 4, gain: 40, freq: 105, q: 7070 });
    expect(stored.preampL).toBe(0x1009b95);
    expect(stored.name).toBe("Bass Boost");
  });

  it("switches the PEQ config as the official selector does, and turns the PEQ on with it", async () => {
    const { link, session, frames } = connect();
    await settle(session.init());
    await settle(session.set("eq_preset", 2));
    expect(link.current).toBe(2);
    expect(session.driver.eq()).toMatchObject({ preset: 2, preampDb: -2.5 });
    await settle(session.set("eq_enabled", 0));
    expect(link.peqOn).toBe(0);
    const before = frames().length;
    await settle(session.set("eq_preset", 0));
    expect(
      frames()
        .slice(before)
        .map((f) => [f.cmd, f.data]),
    ).toEqual([
      [0x110e, 0],
      [0x7132, 1],
    ]);
    expect([link.current, link.peqOn]).toEqual([0, 1]);
    await expect(settle(session.set("eq_preset", 5))).rejects.toThrow("not available");
  });

  it("renames and creates PEQ configs as the official app does", async () => {
    const { link, session } = connect();
    await settle(session.init());
    await settle(session.renameEqPreset(2, "Vocal Warm"));
    expect(link.configs[2].name).toBe("Vocal Warm");
    expect(session.driver.eqPresetName(2)).toBe("Vocal Warm");
    expect(session.driver.createEqPresetUnavailable()).toBeUndefined();
    await settle(session.createEqPreset());
    // The new config's frames follow the fresh list, with the next heartbeat.
    await vi.advanceTimersByTimeAsync(10_000);
    expect(link.configs).toHaveLength(4);
    expect(link.configs[3].name).toBe("devconfig4");
    expect(link.configs[3].bandsL).toEqual(link.configs[1].bandsL);
    expect(session.driver.eqPresetName(3)).toBe("devconfig4");
    expect(session.driver.value("eq_preset")).toBe(3);
    // The official create selects nothing on the device.
    expect(link.writes.filter(([cmd, value]) => cmd === 0x110e && value === 3)).toEqual([]);
  });
});
