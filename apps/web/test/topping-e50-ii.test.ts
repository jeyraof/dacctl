import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { reasonSentence, sharedReason } from "../src/controls.ts";
import { coreText } from "../src/core-text.ts";
import { findSimulator } from "../src/mocks/index.ts";
import { E50II, MockE50IiLink, parseE50IiFrame } from "../src/mocks/topping-e50-ii.ts";
import { ExpectedReconnect } from "../src/reconnect.ts";
import { hex, type LogEntry, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// The official app's waits (the heartbeat, the reads queued once the device is synced) run on fake timers.
beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** Runs a session call while time advances. */
async function settle<T>(work: Promise<T>): Promise<T> {
  await vi.advanceTimersByTimeAsync(5000);
  return work;
}

function connect(setup: (link: MockE50IiLink) => void = () => undefined) {
  const link = new MockE50IiLink();
  setup(link);
  const updates: Update[] = [];
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver("topping.e50-ii"), { onUpdates: (u) => updates.push(...u), onLog: (e) => log.push(e) });
  /** What was sent, without the heartbeats that go out while time advances. */
  const sent = () => link.sent.filter((data) => parseE50IiFrame(data)?.cmd !== E50II.heartbeat);
  const commands = () => sent().map((data) => parseE50IiFrame(data)?.cmd);
  return { link, session, updates, log, sent, commands };
}

describe("Session with a TOPPING E50 II", () => {
  it("connects in the official order without waiting, and reads the settings, the status and the PEQ configs", async () => {
    const { link, session, commands, updates } = connect();
    expect(await settle(session.init())).toBe(0);
    // The reads queued once synced go out with the next heartbeat.
    expect(commands()).toEqual([0x1101, 0x1120, 0x1204, 0x710c, 0x7133, 0x1106]);
    expect(hex(link.sent[0])).toBe("22 33 20 01 01 11 01 00 00 00 01 00 00 66 77 00");
    expect(hex(link.sent[3])).toBe("22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00");
    const d = session.driver;
    expect(d.firmware).toBe("1.56");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("input"), d.value("gain"), d.value("screen_timeout"), d.value("auto_standby")]).toEqual([0, 0, 10, 10]);
    expect([d.value("volume"), d.value("sample_rate"), d.value("bluetooth_connected"), d.value("input_options")]).toEqual([-300, 192000, 0, 15]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([1, 1]);
    expect(d.unavailable("mute")).toBeUndefined();
    const eq = d.eq()!;
    expect(eq.preset).toBe(1);
    expect(eq.preampDb).toBe(-4);
    expect(eq.bands).toHaveLength(10);
    expect(eq.bands[0]).toEqual({ freqHz: 60, q: 0.707, gainDb: 4, filter: "peaking" });
    expect([0, 1, 2].map((n) => d.eqPresetName(n))).toEqual(["devconfig1", "Speakers", "Headphones"]);
    expect(updates.filter((u) => u.type === "warning")).toEqual([]);
  });

  it("locks every control until the device has sent its status after the settings, as the official app waits", async () => {
    const { link, session } = connect((link) => (link.status = false));
    expect(await settle(session.init())).toBe(0);
    expect(session.driver.value("input")).toBe(0);
    expect(session.driver.unavailable("input")).toBe("Syncing device state...");
    await expect(settle(session.set("mute", 1))).rejects.toThrow("Syncing device state");
    // Reading again with the status frames: synced.
    link.status = true;
    expect(await settle(session.init())).toBe(0);
    expect(session.driver.unavailable("input")).toBeUndefined();
  });

  it("keeps a heartbeat every second once connected; closing ends the session with 0x1111 and stops it", async () => {
    const { link, session, log } = connect();
    await settle(session.init());
    const before = link.heartbeats;
    await vi.advanceTimersByTimeAsync(5_000);
    expect(link.heartbeats - before).toBe(5);
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 71 36 00 00 00 01 00 00 66 77 00");
    await session.close();
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00");
    expect(log.at(-1)?.text).toBe("22 33 20 01 01 11 11 00 00 00 01 00 00 66 77 00");
    await vi.advanceTimersByTimeAsync(5_000);
    expect(link.heartbeats - before).toBe(5);
  });

  it("gives up the closing frame after 500 ms when the device is gone", async () => {
    const { link, session } = connect();
    await settle(session.init());
    link.sendReport = () => new Promise(() => undefined);
    const closed = session.close();
    await vi.advanceTimersByTimeAsync(500);
    await expect(closed).resolves.toBeUndefined();
  });

  it("writes a setting with its own command and waits for the device's echo, as the official controller does", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    await settle(session.set("digital_filter", 4));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 0D 00 00 00 04 00 00 66 77 00");
    expect(link.words[23]).toBe(4);
    await settle(session.set("balance", -35));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 18 FF FF FF DD 00 00 66 77 00");
    expect(link.words[33] | 0).toBe(-35);
    await settle(session.set("key_double_action", 12));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 25 00 00 00 0C 00 00 66 77 00");
    await settle(session.set("input_options", 9));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 28 00 00 00 09 00 00 66 77 00");
    expect([session.driver.value("balance"), session.driver.value("key_double_action"), session.driver.value("input_options")]).toEqual([-35, 12, 9]);
  });

  it("reads the settings again, quietly, when a write is not echoed; and fails only when that read is not answered", async () => {
    const { link, session, sent, log } = connect();
    await settle(session.init());
    link.silent.add(0x710d);
    const before = log.length;
    const change = session.set("digital_filter", 3);
    await vi.advanceTimersByTimeAsync(7000);
    await change;
    expect(sent().slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 71 0D 00 00 00 03 00 00 66 77 00",
      "22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00",
    ]);
    // One line in the log, no error; the value read back.
    expect(log.slice(before).filter((e) => e.kind === "warn").map((e) => e.text)).toEqual(["no reply within 5000 ms"]);
    expect(log.slice(before).filter((e) => e.kind === "error")).toEqual([]);
    expect([link.words[23], session.driver.value("digital_filter")]).toEqual([3, 3]);
    // Neither the echo nor the settings: the write fails after the read's three tries (10 s each).
    link.answersSettings = false;
    const failed = session.set("digital_filter", 1).catch((error: unknown) => error);
    await vi.advanceTimersByTimeAsync(40_000);
    expect(String(await failed)).toMatch(/no reply to 22 33 10 01 01 71 0C/);
  });

  it("gives most controls one reason while syncing, in standby and while the device menu is open", async () => {
    const { link, session } = connect();
    const d = session.driver;
    // As the page asks (main.ts `refreshLocks`): every setting and action.
    const reasons = () => [...d.model.settings.map((s) => d.unavailable(s.key)), ...d.actions().map((a) => d.actionUnavailable(a.key))];
    expect(sharedReason(reasons())).toBe("Syncing device state...");
    expect(reasonSentence(coreText(sharedReason(reasons())!, "ko"))).toBe("장치 상태 동기화 중...");
    await settle(session.init());
    expect(sharedReason(reasons())).toBeUndefined();
    // DAC mode: only the volume, which says why in its card.
    await settle(session.set("line_out_mode", 1));
    expect(reasons().filter((r) => r !== undefined)).toEqual(["DAC mode is fixed at 0 dB. Volume is locked, but mute remains available."]);
    expect(sharedReason(reasons())).toBeUndefined();
    await settle(session.set("line_out_mode", 0));
    // Standby: all but the power switch.
    await settle(session.set("power", 0));
    expect(sharedReason(reasons())).toBe("Wake the device before changing settings");
    expect(reasonSentence(coreText("Wake the device before changing settings", "ko"))).toBe("기기가 대기 모드 상태입니다. 먼저 기기를 켜고(전원을 켜고) 다시 시도해 주세요.");
    expect(d.unavailable("power")).toBeUndefined();
    await settle(session.set("power", 1));
    // The device's own menu.
    link.menuOpen = true;
    await settle(session.init());
    expect(sharedReason(reasons())).toBe("Exit the device system settings before making changes");
    await session.close();
  });

  it("sets the volume in the official steps and locks it in DAC mode", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const d = session.driver;
    expect([d.step("volume", -300, true), d.step("volume", -500, false)]).toEqual([-295, -510]);
    await settle(session.set("volume", -505));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 02 00 00 00 65 00 00 66 77 00");
    expect([link.words[9], d.value("volume")]).toEqual([101, -510]);
    expect(d.confirmation("line_out_mode", 1)?.title).toBe("Switch to DAC mode (fixed 0 dB)?");
    await settle(session.set("line_out_mode", 1));
    expect([d.value("volume"), d.unavailable("volume")]).toEqual([0, "DAC mode is fixed at 0 dB. Volume is locked, but mute remains available."]);
    expect(d.unavailable("mute")).toBeUndefined();
  });

  it("turns the PEQ off and on, and picks a config, as the official selector does", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    await settle(session.set("eq_enabled", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 11 0E FF FF FF FF 00 00 66 77 00");
    expect([link.words[28], session.driver.value("eq_preset")]).toEqual([0, 1]);
    await settle(session.set("eq_enabled", 1));
    expect(sent().slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 11 0E 00 00 00 01 00 00 66 77 00",
      "22 33 10 01 01 12 04 00 00 00 00 00 00 66 77 00",
    ]);
    await settle(session.set("eq_preset", 2));
    expect(link.current).toBe(2);
    expect(session.driver.eq()).toMatchObject({ preset: 2, preampDb: -2.5 });
  });

  it("applies an EQ to the config in use the way the official app saves one", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 800, q: 2, gainDb: -3.5 };
    eq.preampDb = -6;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent().slice(sentBefore).map((data) => parseE50IiFrame(data)!);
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

  it("writes nothing while the device's own menu is open, and only the power button in standby", async () => {
    const { link, session } = connect();
    await settle(session.init());
    link.menuOpen = true;
    await settle(session.init());
    await expect(settle(session.set("mute", 1))).rejects.toThrow("Exit the device system settings before making changes");
    link.menuOpen = false;
    await settle(session.init());
    await settle(session.set("mute", 1));
    expect(link.words[10]).toBe(1);
    await settle(session.set("power", 0));
    expect(session.driver.unavailable("input")).toBe("Wake the device before changing settings");
    expect(session.driver.unavailable("power")).toBeUndefined();
    expect(session.driver.actionUnavailable("scene_recall")).toBe("Wake the device before changing settings");
    await settle(session.set("power", 1));
    expect(link.words[0]).toBe(1);
  });

  it("switches the UAC mode after a question: the device drops off USB and is read again once it is back", async () => {
    const { link, session, log } = connect();
    await settle(session.init());
    const d = session.driver;
    expect(d.confirmation("uac_mode", 1)?.title).toBe("Switch the USB audio mode?");
    const reconnect = d.reconnectAfter("uac_mode", 1)!;
    expect(reconnect).toEqual({ watchMs: 5000, timeoutMs: 45000 });
    // As the page follows it (main.ts `expectReconnect`), with a new session on the same simulated device.
    const events: string[] = [];
    let next: Session | null = null;
    const watch = new ExpectedReconnect<MockE50IiLink>(link, reconnect, {
      same: (a, b) => a === b,
      dropped: () => {
        events.push("dropped");
        void session.close();
      },
      open: async (device) => {
        events.push("open");
        next = new Session(device, new Driver("topping.e50-ii"));
        void next.init();
      },
      back: () => events.push("back"),
      failed: () => events.push("failed"),
      log: () => undefined,
    });
    link.onPresence((present) => (present ? watch.connected(link) : watch.disconnected(link)));
    const switched = log.length;
    const change = session.set("uac_mode", 1);
    await vi.advanceTimersByTimeAsync(10);
    await change;
    expect(link.writes.at(-1)).toEqual([0x7109, 1]);
    await vi.advanceTimersByTimeAsync(40);
    expect([link.present, events]).toEqual([false, ["dropped"]]);
    await vi.advanceTimersByTimeAsync(link.backAfterMs + 300);
    expect([link.present, events]).toEqual([true, ["dropped", "open", "back"]]);
    await vi.advanceTimersByTimeAsync(5000);
    // Nothing waited for an answer, so there is no "no reply".
    expect(log.slice(switched).filter((e) => /no reply/.test(e.text))).toEqual([]);
    const driver = (next as Session | null)!.driver;
    expect([driver.value("uac_mode"), driver.unavailable("input")]).toEqual([1, undefined]);
    await (next as Session | null)!.close();
  });

  it("touches SEL, clears the Bluetooth pairings and saves and recalls scenes as the official app does", async () => {
    const { link, session, sent } = connect();
    await settle(session.init());
    const d = session.driver;
    expect(d.actions().map((a) => [a.key, a.after, a.confirm !== undefined])).toEqual([
      ["sel_press", "reconnect", false],
      ["bt_pairing_clear", "nothing", true],
      ["scene_recall", "reconnect", false],
      ["scene_save", "nothing", true],
    ]);
    // SEL once (switch input): USB to Bluetooth, then the settings read again.
    await settle(session.act("sel_press", 0));
    expect(sent().slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 71 26 00 00 00 01 00 00 66 77 00",
      "22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00",
    ]);
    expect(d.value("input")).toBe(3);
    await settle(session.act("bt_pairing_clear", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 01 71 14 00 00 00 01 00 00 66 77 00");
    expect(d.value("bluetooth_connected")).toBe(0);
    // Save the state with Bluetooth input to C2, change the input, recall C2.
    expect(d.actionConfirmation("scene_save", 1)?.title).toBe("Save to {choice}");
    await settle(session.act("scene_save", 1));
    expect(sent().slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 71 2F 00 00 00 01 00 00 66 77 00",
      "22 33 10 01 01 71 0C 00 00 00 00 00 00 66 77 00",
    ]);
    await settle(session.set("input", 1));
    await settle(session.act("scene_recall", 1));
    expect(hex(sent().at(-2)!)).toBe("22 33 20 01 01 71 12 00 00 00 01 00 00 66 77 00");
    expect([link.words[11], d.value("input")]).toEqual([3, 3]);
  });

  it("renames and creates PEQ configs as the official app does", async () => {
    const { link, session, sent } = connect((link) => link.configs.pop());
    await settle(session.init());
    const d = session.driver;
    expect(d.eqPresetNameMax()).toBe(14);
    await settle(session.renameEqPreset(1, "  Near field  "));
    expect(sent().slice(-5).map((data) => hex(data))).toEqual([
      "22 33 20 01 01 11 0C 00 00 00 01 00 00 66 77 00",
      "22 33 20 04 00 11 0D 72 61 65 4E 00 00 66 77 00",
      "22 33 20 04 01 11 0D 65 69 66 20 00 00 66 77 00",
      "22 33 20 04 02 11 0D 00 00 64 6C 00 00 66 77 00",
      "22 33 20 04 03 11 0D 00 00 00 00 00 00 66 77 00",
    ]);
    expect([d.eqPresetName(1), link.configs[1].name]).toEqual(["Near field", "Near field"]);
    expect(d.createsEqPresets()).toBe(true);
    expect(d.createEqPresetUnavailable()).toBeUndefined();
    await settle(session.createEqPreset());
    expect(link.configs).toHaveLength(3);
    expect(link.configs[2]).toMatchObject({ name: "devconfig3", bandsL: link.configs[1].bandsL });
    expect([d.value("eq_preset"), link.current]).toEqual([2, 2]);
    expect(d.createEqPresetUnavailable()).toMatch(/max 3/);
  });

  it("groups the settings as the official home screen does", () => {
    const d = new Driver("topping.e50-ii");
    const sections = d.sections();
    expect(sections.map((s) => s.key)).toEqual([
      "sel_control",
      "volume",
      "input_settings",
      "bluetooth",
      "optical_input",
      "output_settings",
      "display_settings",
      "advanced_settings",
      "cycle_range",
      "scenes",
    ]);
    const named = new Set(sections.flatMap((s) => s.items.filter((i) => i.type === "setting").map((i) => i.key)));
    // Every setting is in a section but the PEQ switch and config, which are in the EQ panel.
    expect(d.model.settings.map((s) => s.key).filter((k) => !named.has(k))).toEqual(["eq_enabled", "eq_preset"]);
    const kinds = Object.fromEntries(d.model.settings.map((s) => [s.key, s.kind.type]));
    expect([kinds.input_options, kinds.sample_rate, kinds.bluetooth_connected, kinds.volume, kinds.uac_mode]).toEqual([
      "mask",
      "status",
      "status",
      "range",
      "choice",
    ]);
    d.free();
  });

  it("has a simulator", () => {
    expect(findSimulator("topping.e50-ii")?.modelId).toBe("topping.e50-ii");
  });
});
