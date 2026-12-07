import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Driver, type EqEdit, type StereoEq } from "../wasm/dacctl_wasm.js";
import { actionLabel, choiceLabel, confirmText, coreText } from "../src/core-text.ts";
import { applyEdit, audible, channelsDiffer, clips, eqPanelActions, type LiveEqIo, LiveEqWriter } from "../src/eq.ts";
import { MockDx1IiLink, parseToppingFrame } from "../src/mocks/topping.ts";
import { hex, type LogEntry, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

// TOPPING PEQ: the shared PEQ features (two channels, band switches, writes as the user edits, delete) on the DX1 II,
// against the official PEQ editor (docs/protocols/topping/dx1-ii.md "PEQ 편집기").

beforeAll(initWasm);
beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** The official editor's timing (`EDITOR_LIVE` of the core). */
const TIMING = { dragMs: 30, settleMs: 80, saveMs: 1200, refreshMs: 150 };

const gain = (gainDb: number, channel: "both" | "left" | "right" = "both", band = 1): EqEdit => ({ type: "band", channel, band, gainDb });

/** A writer whose device answers at once, recording when each call came (ms from the start). */
function recordingWriter() {
  const start = Date.now();
  const calls: [number, string, unknown][] = [];
  const io: LiveEqIo = {
    send: async (edits) => void calls.push([Date.now() - start, "send", edits]),
    refresh: async () => void calls.push([Date.now() - start, "refresh", null]),
    save: async (select) => void calls.push([Date.now() - start, "save", select]),
    failed: (error) => {
      throw error;
    },
    saved: () => undefined,
  };
  return { writer: new LiveEqWriter(TIMING, io), calls };
}

describe("LiveEqWriter (the official editor's timing)", () => {
  it("sends a drag's latest value every 30 ms, the queued change 80 ms after, the read 150 ms after, the save 1.2 s after", async () => {
    const { writer, calls } = recordingWriter();
    writer.change(gain(1), true);
    await vi.advanceTimersByTimeAsync(10);
    writer.change(gain(2), true);
    await vi.advanceTimersByTimeAsync(10);
    writer.change(gain(3), true);
    await vi.advanceTimersByTimeAsync(20);
    writer.endDrag();
    expect(writer.idle()).toBe(false);
    await vi.advanceTimersByTimeAsync(2000);
    expect(calls).toEqual([
      // `oG`/`oO`: the first value at once, the latest 30 ms after the last flow started (the 2 dB one is dropped).
      [0, "send", [gain(1)]],
      [30, "send", [gain(3)]],
      // `oV`/`o$`: 80 ms after the last change, the change queued with the band switched on (`o1`).
      [100, "send", [{ ...gain(3), on: true }]],
      // `scheduleEqEnableStateRefresh`: 150 ms after the last value.
      [250, "refresh", null],
      // `oX`: 1.2 s after the last change, without selecting the preset.
      [1220, "save", false],
    ]);
    expect(writer.idle()).toBe(true);
  });

  it("waits with the queued changes while a drag goes on, and merges them by channel and band", async () => {
    const { writer, calls } = recordingWriter();
    for (const db of [1, 2, 3, 4]) {
      writer.change(gain(db), true);
      await vi.advanceTimersByTimeAsync(50);
    }
    writer.change({ type: "band", channel: "left", band: 4, freqHz: 800 });
    writer.change({ type: "band", channel: "left", band: 4, q: 2 });
    writer.endDrag();
    await vi.advanceTimersByTimeAsync(400);
    const sends = calls.filter(([, kind]) => kind === "send");
    expect(sends.map(([at]) => at)).toEqual([0, 50, 100, 150, 280]);
    expect(sends.at(-1)![2]).toEqual([
      { ...gain(4), on: true },
      { type: "band", channel: "left", band: 4, freqHz: 800, q: 2, on: true },
    ]);
  });

  it("sends a band switch as it is, the preamp at once, and stores on leaving with the preset selected", async () => {
    const { writer, calls } = recordingWriter();
    writer.change({ type: "band", channel: "right", band: 2, on: false });
    writer.change({ type: "preamp", channel: "both", db: 3 });
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toEqual([[0, "send", [{ type: "preamp", channel: "both", db: 3 }]]]);
    // `oY`: what waits goes out, then the save with the preset selected first.
    await writer.finish();
    expect(calls.slice(1)).toEqual([
      [0, "send", [{ type: "band", channel: "right", band: 2, on: false }]],
      [0, "save", true],
    ]);
    await vi.advanceTimersByTimeAsync(2000);
    expect(calls.slice(3).map(([, kind]) => kind)).toEqual(["refresh"]);
  });

  it("stores again when a change came while a save was going out", async () => {
    let release = () => undefined as void;
    const saves: boolean[] = [];
    const writer = new LiveEqWriter(TIMING, {
      send: async () => undefined,
      refresh: async () => undefined,
      save: (select) => {
        saves.push(select);
        return new Promise<void>((resolve) => (release = resolve));
      },
      failed: () => undefined,
      saved: () => undefined,
    });
    writer.change(gain(1));
    await vi.advanceTimersByTimeAsync(1200);
    expect(saves).toEqual([false]);
    writer.change(gain(2));
    await vi.advanceTimersByTimeAsync(1300);
    // The second save waits for the first.
    expect(saves).toEqual([false]);
    release();
    await vi.advanceTimersByTimeAsync(1300);
    expect(saves).toEqual([false, false]);
    release();
  });
});

describe("Two-channel EQ helpers (core StereoEq)", () => {
  const flat = { freqHz: 632, q: 0.707, gainDb: 0, filter: "peaking" as const };
  const stereo = (): StereoEq => ({
    left: { preampDb: -3, bands: [{ ...flat }, { ...flat, gainDb: 2 }], preset: 0 },
    right: { preampDb: -3, bands: [{ ...flat }, { ...flat, gainDb: 2 }], preset: 0 },
    leftOn: [true, false],
    rightOn: [true, false],
    separate: false,
  });

  it("applies edits as the official editor: a value switches its band on, L+R copies the left channel", () => {
    let s = applyEdit(stereo(), gain(-4, "right", 0));
    expect([s.right.bands[0].gainDb, s.left.bands[0].gainDb]).toEqual([-4, 0]);
    expect(channelsDiffer(s)).toBe(true);
    s = applyEdit(s, { type: "band", channel: "left", band: 1, q: 2 });
    expect(s.leftOn).toEqual([true, true]);
    s = applyEdit(s, gain(1, "both", 0));
    expect(s.right).toEqual({ ...s.left, preset: 0 });
    expect(channelsDiffer(s)).toBe(false);
    s = applyEdit(s, { type: "preamp", channel: "left", db: 6 });
    expect([s.left.preampDb, s.right.preampDb]).toEqual([6, -3]);
  });

  it("warns of clipping when the curve of the bands that are on goes above 0 dB (positive preamp included)", () => {
    const freqs = Float64Array.from({ length: 64 }, (_, i) => 20 * 1000 ** (i / 63));
    const s = stereo();
    // −3 dB preamp, the +2 dB band off: below 0 dB.
    expect(clips(audible(s.left, s.leftOn), 48000, freqs)).toBe(false);
    expect(clips(audible({ ...s.left, preampDb: 3 }, s.leftOn), 48000, freqs)).toBe(true);
    expect(clips(audible({ ...s.left, preampDb: -1 }, [true, true]), 48000, freqs)).toBe(true);
  });
});

/** Runs a session call while time advances (the session waits between frames on timers). */
async function settle<T>(work: Promise<T>, ms = 500): Promise<T> {
  await vi.advanceTimersByTimeAsync(ms);
  return work;
}

/** "Bass 1" selected and the PEQ on, connected and done with the connect traffic. */
async function editing() {
  const link = new MockDx1IiLink();
  link.peqOn = true;
  link.current = 0;
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver("topping.dx1-ii"), { onLog: (e) => log.push(e) });
  const done = session.init();
  await vi.advanceTimersByTimeAsync(5000);
  await done;
  const mark = link.sent.length;
  /** Command and value of each frame sent since, without the heartbeats and microphone reads. */
  const sent = (from = mark) =>
    link.sent
      .slice(from)
      .map((data) => parseToppingFrame(data)!)
      .filter((f) => f.cmd !== 0x111a && f.cmd !== 0x8112)
      .map((f) => [f.cmd, f.data >>> 0]);
  return { link, session, log, sent, actions: eqPanelActions(session) };
}

describe("DX1 II PEQ written as the official editor writes it", () => {
  it("offers the official editor's features: two channels, band switches, live writes, the clipping warning", async () => {
    const { session, actions } = await editing();
    expect(actions.editing).toEqual({ channels: true, bandSwitches: true, live: TIMING, clippingWarning: true, presetTurnsOn: true });
    expect(actions.unavailable!()).toBeUndefined();
    const stereo = actions.stereo!()!;
    expect(stereo.separate).toBe(false);
    expect(stereo.left.bands).toHaveLength(10);
    expect(stereo.leftOn.slice(0, 3)).toEqual([true, true, false]);
    expect(stereo.left.bands[0]).toEqual({ freqHz: 150, q: 0.707, gainDb: 3, filter: "low_shelf" });
    // The official editor's ranges: Q to 15, the preamp to +12 dB.
    expect([session.driver.model.eq!.q.max, session.driver.model.eq!.preampDb.max]).toEqual([15, 12]);
    await session.close();
  });

  it("sends a drag, its release and the save a while later byte for byte", async () => {
    const { link, session, log, sent, actions } = await editing();
    const writer = new LiveEqWriter(actions.editing!.live!, {
      ...actions.live!,
      failed: (error) => {
        throw error;
      },
      saved: () => undefined,
    });
    const mark = link.sent.length;
    writer.change(gain(2), true);
    await vi.advanceTimersByTimeAsync(5);
    // The drag's value with the band's switch, left then right, then the end of the flow.
    expect(link.sent.slice(mark).map((d) => hex(d))).toEqual([
      "22 33 20 01 01 92 03 00 00 00 14 00 00 66 77 00",
      "22 33 20 01 01 92 05 00 00 00 01 00 00 66 77 00",
      "22 33 20 01 01 92 08 00 00 00 14 00 00 66 77 00",
      "22 33 20 01 01 92 0A 00 00 00 01 00 00 66 77 00",
      "22 33 20 01 01 9E 01 00 00 00 00 00 00 66 77 00",
    ]);
    writer.endDrag();
    await vi.advanceTimersByTimeAsync(300);
    expect(sent(mark).slice(5)).toEqual([
      [0x9203, 20],
      [0x9205, 1],
      [0x9208, 20],
      [0x920a, 1],
      [0x9205, 1],
      [0x920a, 1],
      [0x9e01, 0],
      [0x1204, 0],
    ]);
    // Echoed twice, as a single value (assumed for these frames).
    const rx = log.filter((e) => e.kind === "rx").map((e) => e.text);
    expect(rx.filter((t) => t.startsWith("22 33 20 01 01 92 03 00 00 00 14 "))).toHaveLength(4);
    // The save: no slot selection, the preamps and the 11 bands, and the device holds the change.
    await vi.advanceTimersByTimeAsync(1500);
    const save = sent(mark).slice(13);
    expect(save).toHaveLength(4 + 110);
    expect(save.slice(0, 4)).toEqual([
      [0x9c01, 0x016a77c4],
      [0x9c02, 1],
      [0x9c03, 0x016a77c4],
      [0x9c04, 1],
    ]);
    expect(link.configs[0].bandsL[1]).toEqual({ enabled: true, type: 1, gain: 20, freq: 632, q: 7070 });
    expect(link.configs[0].bandsR[10]).toEqual({ enabled: false, type: 1, gain: 0, freq: 632, q: 7070 });
    expect(writer.idle()).toBe(true);
    await session.close();
  });

  it("writes a preamp above 0 dB with the official table, and switches bands on and off", async () => {
    const { link, session, sent, actions } = await editing();
    const mark = link.sent.length;
    await settle(actions.live!.send([{ type: "preamp", channel: "both", db: 6 }]));
    expect(sent(mark)).toEqual([
      [0x9c01, 0x03fd92fb],
      [0x9c02, 1],
      [0x9c03, 0x03fd92fb],
      [0x9c04, 1],
    ]);
    await settle(actions.live!.send([{ type: "band", channel: "both", band: 0, on: false }]));
    expect(sent(mark).slice(4)).toEqual([
      [0x9105, 0],
      [0x910a, 0],
      [0x9e01, 0],
    ]);
    expect([link.configs[0].preampL, link.configs[0].bandsL[0].enabled]).toEqual([0x03fd92fb, false]);
    expect(actions.stereo!()!.left.preampDb).toBe(6);
    // Out of the official editor's range: refused, nothing sent.
    await expect(actions.live!.send([{ type: "preamp", channel: "both", db: 12.5 }])).rejects.toThrow(/preamp/);
    expect(sent(mark)).toHaveLength(7);
    await session.close();
  });

  it("switches between L+R and L/R with the mask, and asks before making different channels one", async () => {
    const { link, session, sent, actions } = await editing();
    const mark = link.sent.length;
    await settle(actions.setSeparate!(true));
    expect(sent(mark)).toEqual([[0x1112, 1]]);
    await vi.advanceTimersByTimeAsync(100);
    expect([link.eqUi, actions.stereo!()!.separate]).toEqual([1, true]);
    await settle(actions.live!.send([gain(-2, "left", 0)]));
    expect(sent(mark).slice(1)).toEqual([
      [0x9103, 0xffffffec],
      [0x9105, 1],
      [0x9e01, 0],
    ]);
    expect(channelsDiffer(actions.stereo!()!)).toBe(true);
    // Back to L+R while they differ (the panel asks first, `devicePeqModeSwitchConfirm*`): the left over the right,
    // stored with the slot selected, the mask in the save and once more.
    const before = link.sent.length;
    await settle(actions.setSeparate!(false));
    const merge = sent(before);
    expect(merge[0]).toEqual([0x110e, 0]);
    expect(merge.slice(-2)).toEqual([
      [0x1112, 0],
      [0x1112, 0],
    ]);
    await vi.advanceTimersByTimeAsync(2000);
    expect(link.eqUi).toBe(0);
    expect(link.configs[0].bandsR[0]).toEqual(link.configs[0].bandsL[0]);
    expect(actions.stereo!()!.separate).toBe(false);
    await session.close();
  });

  it("turns the PEQ on when a config is chosen while it is off, as the official selector does", async () => {
    const { link, session, sent, actions } = await editing();
    expect(actions.editing!.presetTurnsOn).toBe(true);
    await settle(session.set("eq_enabled", 0));
    expect([link.peqOn, actions.unavailable!()]).toEqual([false, "turn the PEQ on first"]);
    const mark = link.sent.length;
    await settle(session.set("eq_preset", 1), 3000);
    // The official Next selector (`t_`): the slot with `0x1206`, then the PEQ state and the slot read back.
    expect(sent(mark)).toEqual([
      [0x1206, 1],
      [0x1204, 0],
      [0x1206, 0],
    ]);
    expect([link.peqOn, link.current, session.driver.value("eq_enabled"), session.driver.value("eq_preset")]).toEqual([true, 1, 1, 1]);
    expect(actions.unavailable!()).toBeUndefined();
    await session.close();
  });

  it("does not delete a config, as the official app does not on this model", async () => {
    const { session, actions } = await editing();
    expect(actions.deletePreset).toBeUndefined();
    expect(session.driver.deletesEqPresets()).toBe(false);
    const reason = session.driver.deleteEqPresetUnavailable(0)!;
    expect(reason).toBe("Current device does not support deleting configs on Web");
    expect(coreText(reason, "ko")).toBe("현재 장치는 Web에서 설정 삭제를 지원하지 않습니다");
    expect(() => session.driver.deleteEqPreset(0)).toThrow(/deleting configs/);
    await session.close();
  });

  it("writes nothing at a sample rate its PEQ does not run at, or with the PEQ off", async () => {
    const { link, session, actions } = await editing();
    link.settings.set(0x1107, 384000);
    session.driver.handleInput(0, Uint8Array.from([0x22, 0x33, 0x20, 1, 1, 0x11, 0x07, 0x00, 0x05, 0xdc, 0x00, 0, 0, 0x66, 0x77, 0]));
    expect(actions.unavailable!()).toBe("Device PEQ is unavailable at this sample rate");
    expect(coreText(actions.unavailable!()!, "ko")).toBe("이 샘플 레이트에서는 장치 PEQ를 사용할 수 없습니다");
    await expect(actions.live!.send([gain(1)])).rejects.toThrow(/sample rate/);
    await session.close();
  });
});

describe("DX1 II knob press", () => {
  it("asks first, naming the function the knob is set to, then presses it as the official product picture", async () => {
    const { link, session, sent } = await editing();
    const d = session.driver;
    const spec = d.actions().find((a) => a.key === "knob_press")!;
    expect(spec.choices.map((c) => [c.value, c.key])).toEqual([
      [1, "single"],
      [2, "double"],
    ]);
    expect(d.actionUnavailable("knob_press")).toBeUndefined();
    // The user's DX1 II: a single press mutes, a double press does nothing.
    const ask = d.actionConfirmation("knob_press", 1)!;
    expect(confirmText(ask, choiceLabel("knob_press", spec.choices[0], "en"), "en").title).toBe("Single press: Mute");
    expect(confirmText(ask, choiceLabel("knob_press", spec.choices[0], "ko"), "ko").title).toBe("한 번 누르기: 음소거");
    expect(confirmText(d.actionConfirmation("knob_press", 2)!, "Double press", "en").title).toBe("Double press: No Function");
    expect(actionLabel(spec, "ko")).toBe("노브 누르기");
    const mark = link.sent.length;
    const press = session.act("knob_press", 1);
    await vi.advanceTimersByTimeAsync(1000);
    await press;
    // `0x8400` = 1, then 140 ms later the output state read.
    expect(sent(mark)).toEqual([
      [0x8400, 1],
      [0x810a, 0],
    ]);
    expect(hex(link.sent[mark])).toBe("22 33 20 01 01 84 00 00 00 00 01 00 00 66 77 00");
    expect(link.knobPresses).toEqual([1]);
    expect(d.value("mute")).toBe(1);
    await session.close();
  });
});
