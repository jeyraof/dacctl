import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { reasonSentence, sharedReason } from "../src/controls.ts";
import { coreText } from "../src/core-text.ts";
import { findSimulator } from "../src/mocks/index.ts";
import { MockD900Link, parseD900Frame } from "../src/mocks/topping-d900.ts";
import { ExpectedReconnect } from "../src/reconnect.ts";
import { hex, type LogEntry, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// The official app's waits (1.2 s for the serial number, 200 ms between announcements, the 5 s heartbeat) run on
// fake timers.
beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** Runs a session call while time advances. */
async function settle<T>(work: Promise<T>, ms = 5000): Promise<T> {
  await vi.advanceTimersByTimeAsync(ms);
  return work;
}

const HEARTBEAT = 0x7134;

function connectD900(setup: (link: MockD900Link) => void = () => undefined) {
  const link = new MockD900Link();
  setup(link);
  const updates: Update[] = [];
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver("topping.d900"), { onUpdates: (u) => updates.push(...u), onLog: (e) => log.push(e) });
  const frames = () => link.sent.map((data) => parseD900Frame(data)!);
  /** What was sent, without the heartbeats that go out while time advances. */
  const sent = () => link.sent.filter((data) => parseD900Frame(data)?.cmd !== HEARTBEAT);
  return { link, session, updates, log, frames, sent };
}

describe("Session with a TOPPING D900", () => {
  it("connects in the official controller's order and reads every setting and the PEQ configs", async () => {
    const { link, session, frames } = connectD900((l) => (l.busyConnects = 1));
    expect(await settle(session.init())).toBe(0);
    expect(frames().map((f) => f.cmd)).toEqual([0x7133, 0x7144, 0x1101, 0x1101, 0x1120, 0x710c, 0x1106, 0x7140]);
    // The controller's frames are frame 0 of 1; the PEQ read keeps the shared path's 01 01.
    expect(hex(link.sent[0])).toBe("22 33 20 01 00 71 33 00 00 00 00 00 00 66 77 00");
    expect(hex(link.sent[2])).toBe("22 33 20 01 00 11 01 00 00 00 02 00 00 66 77 00");
    expect(hex(link.sent[6])).toBe("22 33 20 01 01 11 06 00 00 00 00 00 00 66 77 00");
    const d = session.driver;
    expect(d.firmware).toBe("1.52");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("input"), d.value("gain"), d.value("balance"), d.value("eq_preset"), d.value("volume")]).toEqual([0, 1, 0, 1, -300]);
    expect([d.value("sample_rate"), d.value("screen_awake"), d.value("crossfeed")]).toEqual([48_000, 1, 0]);
    const eq = d.eq()!;
    expect(eq.bands).toHaveLength(10);
    expect([eq.preset, eq.preampDb]).toEqual([1, -3]);
    expect(eq.bands[0]).toEqual({ freqHz: 105, q: 0.707, gainDb: 3, filter: "low_shelf" });
    expect([d.eqPresetName(0), d.eqPresetName(1)]).toEqual(["devconfig1", "Warm"]);
    // The official home screen's groups, in its order.
    expect(d.sections().map((s) => s.key)).toEqual([
      "volume",
      "input",
      "output",
      "scenes",
      "input_settings",
      "output_settings",
      "display_settings",
      "advanced_settings",
    ]);
  });

  it("answers a device that first sends its state for seconds, with nothing unanswered", async () => {
    // A simulated connect dump (assumed, as a real DX1 II sends one): 286 frames, 16 ms apart.
    const { session, sent } = connectD900((l) => {
      l.dump = 286;
      l.pollMs = 16;
    });
    expect(await settle(session.init(), 12_000)).toBe(0);
    expect(sent().map((data) => parseD900Frame(data)?.cmd)).toEqual([0x7133, 0x7144, 0x1101, 0x1120, 0x710c, 0x1106, 0x7140]);
    expect(session.driver.value("volume")).toBe(-300);
  });

  it("hides the serial number in the Protocol log, and still gives the driver the report", async () => {
    const link = new MockD900Link();
    const log: LogEntry[] = [];
    const driver = new Driver("topping.d900");
    const delivered: string[] = [];
    const handleInput = driver.handleInput.bind(driver);
    driver.handleInput = (reportId: number, data: Uint8Array) => {
      delivered.push(hex(data));
      return handleInput(reportId, data);
    };
    const session = new Session(link, driver, { onLog: (e) => log.push(e) });
    await settle(session.init());
    const serial = /^22 33 .. .. .. 71 33 /;
    const logged = log.filter((e) => e.kind === "rx" && serial.test(e.text)).map((e) => e.text);
    expect(logged).toHaveLength(12);
    for (const text of logged) expect(text).toMatch(/^22 33 11 0C [0-9A-F]{2} 71 33 00 00 00 00 00 00 66 77 00 \(private data hidden\)$/);
    // The driver got the serial number's bytes.
    const raw = delivered.filter((text) => serial.test(text));
    expect(raw).toHaveLength(12);
    expect(raw[0]).toBe("22 33 11 0C 00 71 33 35 30 2D 41 00 00 66 77 00");
    // Nothing else is hidden.
    expect(log.some((e) => e.text.includes("71 0C") && e.text.includes("hidden"))).toBe(false);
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

  it("sends the official end-session command when it closes", async () => {
    const { link, session } = connectD900();
    await settle(session.init());
    await settle(session.close(), 10);
    expect(hex(link.sent.at(-1)!)).toBe("22 33 20 01 00 11 11 00 00 00 01 00 00 66 77 00");
    expect(link.shutdowns).toBe(1);
    // A device already gone does not hold the close up.
    const gone = connectD900();
    await settle(gone.session.init());
    gone.link.present = false;
    await settle(gone.session.close(), 10);
    expect(gone.link.shutdowns).toBe(0);
  });

  it("writes a setting and takes the device's result frame", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    await settle(session.set("balance", -25));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 71 16 FF FF FF E7 00 00 66 77 00");
    expect(link.words[17] | 0).toBe(-25);
    expect(session.driver.value("balance")).toBe(-25);
    await settle(session.set("volume", 40));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 71 02 00 00 00 CE 00 00 66 77 00");
    expect(session.driver.value("volume")).toBe(40);
    await settle(session.set("input_options", 0x0f));
    expect([link.words[28], session.driver.choiceUnavailable("input", 5)]).toEqual([0x0f, true]);
    await settle(session.set("crossfeed", 4));
    expect(sent().slice(-2).map((data) => hex(data))).toEqual([
      "22 33 20 01 00 71 2D 00 00 00 01 00 00 66 77 00",
      "22 33 20 01 00 71 2B 00 00 00 01 00 00 66 77 00",
    ]);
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
    expect(session.driver.unavailable("input")).toContain("auto-detect");
    await expect(settle(session.set("input", 3))).rejects.toThrow("auto-detect");
    expect(link.words[11]).toBe(0);
  });

  it("says why controls are locked: once above them for busy and standby, in the card for Line Out and UAC 1.0", async () => {
    const { link, session } = connectD900();
    await settle(session.init());
    const d = session.driver;
    // As the page asks (main.ts `refreshLocks`): the settings outside the EQ panel, and the actions.
    const keys = d.model.settings.map((s) => s.key).filter((k) => k !== "eq_enabled" && k !== "eq_preset");
    const reasons = () => [...keys.map((k) => d.unavailable(k)), ...d.actions().map((a) => d.actionUnavailable(a.key))];
    // A scene save locks every control until its result (`controlsLocked`).
    link.latencyMs = 200;
    const save = session.act("scene_save", 0);
    await vi.advanceTimersByTimeAsync(50);
    expect(sharedReason(reasons())).toBe("Device is busy, controls are temporarily locked");
    await settle(save, 500);
    expect(sharedReason(reasons())).toBeUndefined();
    link.latencyMs = 1;
    // Line Out: the volume card alone.
    await settle(session.set("output", 0));
    expect(sharedReason(reasons())).toBeUndefined();
    expect(coreText(d.unavailable("volume")!, "ko")).toBe("DAC 모드는 0 dB로 고정됩니다. 볼륨은 조절할 수 없지만 음소거는 사용할 수 있습니다.");
    await settle(session.set("output", 2));
    // UAC 1.0, read again: the crossfeed card alone.
    link.words[19] = 0;
    await settle(session.init());
    expect(sharedReason(reasons())).toBeUndefined();
    expect(coreText(d.unavailable("crossfeed")!, "ko")).toBe("UAC1.0 모드에서는 Crossfeed 기능을 사용할 수 없습니다");
    // Standby: everything but power, said once.
    await settle(session.set("power", 0));
    const standby = sharedReason(reasons())!;
    expect(reasonSentence(standby)).toBe("The D900 is in standby; power it on first.");
    expect(reasonSentence(coreText(standby, "ko"))).toBe("D900이 대기 중이에요. 먼저 전원을 켜 주세요.");
    expect(d.unavailable("power")).toBeUndefined();
  });

  it("locks the volume at Line Out and asks first", async () => {
    const { session } = connectD900();
    await settle(session.init());
    const d = session.driver;
    expect(d.confirmation("output", 0)?.title).toBe("Switch to Line Out?");
    await settle(session.set("output", 0));
    expect([d.value("volume"), d.unavailable("volume")]).toEqual([0, "DAC mode is fixed at 0 dB. Volume is locked, but mute remains available."]);
    expect(d.unavailable("mute")).toBeUndefined();
  });

  it("saves an EQ into the selected config the way the official app does", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 21_000, q: 12, gainDb: -3.5 };
    eq.bands[5] = { freqHz: 8000, q: 0.7, gainDb: 2, filter: "high_shelf" };
    eq.preampDb = 3;
    const sentBefore = sent().length;
    await settle(session.setEq(eq));
    const frames = sent().slice(sentBefore).map((data) => parseD900Frame(data)!);
    expect(frames).toHaveLength(114);
    expect(frames.every((f) => f.total === 1 && f.cur === 0)).toBe(true);
    expect([frames[0].cmd, frames[0].data]).toEqual([0x9c01, Math.round(10 ** (3 / 20) * 0x2000000)]);
    const stored = link.configs[1];
    expect(stored.bandsL[2]).toEqual({ enabled: true, type: 1, gain: -35, freq: 21_000, q: 120_000 });
    expect(stored.bandsR[2]).toEqual(stored.bandsL[2]);
    expect(stored.bandsL[5]).toEqual({ enabled: true, type: 5, gain: 20, freq: 8000, q: 7000 });
    // The low shelf and the hidden 11th band are written back as they were.
    expect(stored.bandsL[0]).toEqual({ enabled: true, type: 4, gain: 30, freq: 105, q: 7070 });
    expect(stored.bandsL[10]).toEqual({ enabled: false, type: 1, gain: 0, freq: 632, q: 7070 });
    expect(stored.name).toBe("Warm");
  });

  it("switches the PEQ config, waiting for the device's report, and shows its EQ", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    await settle(session.set("eq_preset", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 11 0E 00 00 00 00 00 00 66 77 00");
    expect(link.words[48]).toBe(0);
    expect(session.driver.eq()).toMatchObject({ preset: 0, preampDb: 0 });
    await expect(settle(session.set("eq_preset", 2))).rejects.toThrow("no PEQ config");
  });

  it("renames and creates PEQ configs as the official app does", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    const d = session.driver;
    expect(d.eqPresetNameMax()).toBe(14);
    await settle(session.renameEqPreset(1, "  Warm Wide  "));
    expect(sent().slice(-6).map((data) => hex(data))[0]).toBe("22 33 20 01 01 11 0C 00 00 00 01 00 00 66 77 00");
    expect([link.configs[1].name, d.eqPresetName(1)]).toEqual(["Warm Wide", "Warm Wide"]);
    expect(d.createEqPresetUnavailable()).toBeUndefined();
    await settle(session.createEqPreset());
    // The new config is selected once the device has sent the configs again, with the next request.
    await vi.advanceTimersByTimeAsync(6000);
    expect(link.configs.map((c) => c.name)).toEqual(["devconfig1", "Warm Wide", "devconfig3"]);
    expect(link.configs[2].bandsL[0]).toEqual(link.configs[1].bandsL[0]);
    expect([link.words[48], d.value("eq_preset"), d.eqPresetName(2)]).toEqual([2, 2, "devconfig3"]);
  });

  it("saves and recalls scenes, locking the controls meanwhile", async () => {
    const { link, session, sent } = connectD900();
    await settle(session.init());
    const d = session.driver;
    expect(d.actionConfirmation("scene_save", 0)?.body).toBe(
      "Current D900 settings will be saved to the selected scene. Power and mute states are not saved.",
    );
    await settle(session.act("scene_save", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 71 35 00 00 00 00 00 00 66 77 00");
    await settle(session.set("theme_color", 6));
    await settle(session.act("scene_recall", 0));
    expect(hex(sent().at(-1)!)).toBe("22 33 20 01 00 71 11 00 00 00 00 00 00 66 77 00");
    expect([link.words[15], d.value("theme_color")]).toEqual([0, 0]);
    expect(d.actions().find((a) => a.key === "scene_recall")).toMatchObject({ after: "reconnect", reconnect: { watchMs: 10_000, timeoutMs: 60_000 } });
  });

  it("switches the UAC mode: the device drops off USB, comes back and is read again", async () => {
    const { link, session, log } = connectD900();
    await settle(session.init());
    const reconnect = session.driver.reconnectAfter("uac_mode", 0)!;
    expect(reconnect).toEqual({ watchMs: 10_000, timeoutMs: 60_000 });
    expect(session.driver.confirmation("uac_mode", 0)?.button).toBe("Switch");
    // As the page follows it (main.ts `expectReconnect`), with a new session on the same simulated device.
    const events: string[] = [];
    let next: Session | null = null;
    const watch = new ExpectedReconnect<MockD900Link>(link, reconnect, {
      same: (a, b) => a === b,
      dropped: () => {
        events.push("dropped");
        void session.close();
      },
      open: async (device) => {
        events.push("open");
        next = new Session(device, new Driver("topping.d900"));
        void next.init();
      },
      back: () => events.push("back"),
      failed: () => events.push("failed"),
      log: () => undefined,
    });
    link.onPresence((present) => (present ? watch.connected(link) : watch.disconnected(link)));
    await settle(session.set("uac_mode", 0), 20);
    expect(link.words[19]).toBe(0);
    await vi.advanceTimersByTimeAsync(100);
    expect([link.present, events]).toEqual([false, ["dropped"]]);
    // Gone: the end-session command did not go out.
    expect(link.shutdowns).toBe(0);
    await vi.advanceTimersByTimeAsync(link.backAfterMs + 300 + 5000);
    expect([link.present, events]).toEqual([true, ["dropped", "open", "back"]]);
    expect(log.filter((e) => /no reply/.test(e.text))).toEqual([]);
    const driver = (next as Session | null)!.driver;
    expect([driver.value("uac_mode"), driver.unavailable("crossfeed")]).toEqual([0, "Crossfeed is unavailable in UAC1.0 mode"]);
    await (next as Session | null)!.close();
  });

  it("never offers the USB port the PC is not on while the other is selected", async () => {
    const { session } = connectD900((l) => (l.words[18] = 0));
    await settle(session.init());
    const d = session.driver;
    expect([d.choiceUnavailable("usb_select", 1), d.choiceUnavailable("usb_select", 2)]).toEqual([true, false]);
    await expect(settle(session.set("usb_select", 1))).rejects.toThrow("USB port");
    expect(d.confirmation("usb_select", 1)?.title).toBe("Use only {choice}?");
  });

  it("controls nothing when the capability block is not the official one", async () => {
    const { session, frames, updates } = connectD900((l) => (l.capabilities[0] = 1));
    await settle(session.init());
    expect(frames().map((f) => f.cmd)).toEqual([0x7133, 0x7144]);
    expect(updates.some((u) => u.type === "warning" && u.text.includes("V1.52"))).toBe(true);
    await expect(settle(session.set("mute", 1))).rejects.toThrow("firmware");
  });

  it("opens as a simulator", () => {
    expect(findSimulator("topping.d900")?.modelId).toBe("topping.d900");
  });
});
