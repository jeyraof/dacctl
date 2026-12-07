import { beforeAll, describe, expect, it } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { warningText } from "../src/core-text.ts";
import { type FosiC1SimOptions, type FosiSimOptions, MockFosiC1Link, MockFosiLink } from "../src/mocks/fosi.ts";
import { hex, type LogEntry, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// Expected frames are those the official Fosi Audio Control Center web app sends (docs/protocols/fosi/hid.md,
// docs/protocols/fosi/ds3.md). The simulator follows the same documents; no real device has been tried.

function connect(options: FosiSimOptions = {}) {
  const link = new MockFosiLink(options);
  const updates: Update[] = [];
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver("fosi.ds3"), { onUpdates: (u) => updates.push(...u), onLog: (e) => log.push(e) });
  return { link, session, updates, log };
}

/** The first bytes of a frame, the rest of the 63 being zero. */
function head(frame: Uint8Array, length: number): string {
  expect(frame.length).toBe(63);
  expect(frame.slice(length).every((b) => b === 0)).toBe(true);
  return hex(frame.slice(0, length));
}

const range = (n: number) => [...Array(n).keys()];
const byte = (n: number) => n.toString(16).toUpperCase().padStart(2, "0");

describe("Session with a Fosi Audio DS3", () => {
  it("reads like the official app, with every reply from the feature report", async () => {
    const { link, session, log } = connect();
    expect(await session.init()).toBe(0);
    expect(link.sent.map((f) => head(f, 4))).toEqual([
      "77 A6 00 00",
      "77 91 00 00",
      "77 9E 00 00",
      ...range(10).map((m) => `77 8B ${byte(m)} 00`),
      "77 8B FF 00",
      // Firmware 1.5.8: Custom1 has 32 bands.
      ...range(32).map((b) => `77 8E 07 ${byte(b)}`),
      ...["9C", "97", "98", "94", "9F", "A1", "A5", "A3", "81"].map((c) => `77 ${c} 00 00`),
    ]);
    expect(link.featureReads).toBe(link.sent.length);
    const d = session.driver;
    expect(d.firmware).toBe("1.5.8");
    expect(d.model.settings.map((s) => d.value(s.key))).toEqual([30, 1, 0, 0, 1, 1, 7]);
    const eq = d.eq()!;
    expect(eq.preset).toBe(7);
    expect(eq.preampDb).toBe(-6);
    expect(eq.bands.map((b) => b.freqHz)).toEqual([20, 88, 300, 390, 580, 980, 1700, 3500]);
    expect(eq.bands[0]).toMatchObject({ freqHz: 20, q: 1, filter: "peaking" });
    // Feature reads are logged without the report id that WebHID puts first, marked as such.
    const rx = log.filter((e) => e.kind === "rx");
    expect(rx[0].text).toBe(`01: 77 A6 01 05 08${" 00".repeat(58)} (feature report)`);
  });

  it("also takes feature reports without the report id first", async () => {
    const { session } = connect({ prefixed: false });
    expect(await session.init()).toBe(0);
    expect(session.driver.value("volume")).toBe(30);
  });

  it("reads the feature report again until the reply is there", async () => {
    const { link, session } = connect({ emptyReads: 1 });
    expect(await session.init()).toBe(0);
    expect(link.featureReads).toBe(2 * link.sent.length);
    expect(session.driver.firmware).toBe("1.5.8");
  });

  it("writes settings with the official app's frames and reads back what it reads", async () => {
    const { link, session } = connect();
    await session.init();
    const before = link.sent.length;
    await session.set("volume", 42);
    await session.set("gain", 0);
    await session.set("digital_filter", 7);
    await session.set("led", 0);
    expect(link.sent.slice(before).map((f) => head(f, 4))).toEqual([
      "77 93 2A 00",
      "77 A0 00 00",
      "77 98 00 00",
      "77 A1 00 00",
      "77 A2 07 00",
      "77 A3 00 00",
      "77 96 00 00",
      "77 97 00 00",
    ]);
    expect([link.volume, link.gain, link.filter, link.led]).toEqual([42, 0, 7, 0]);
    expect(["volume", "gain", "digital_filter", "led"].map((k) => session.driver.value(k))).toEqual([42, 0, 7, 0]);
  });

  it("warns as the official app does when the volume goes above 50", async () => {
    const { session, updates } = connect();
    await session.init();
    updates.length = 0;
    await session.set("volume", 55);
    const warning = updates.find((u) => u.type === "warning");
    if (warning?.type !== "warning") throw new Error("no warning");
    expect(warningText(warning.text, "ko")).toBe("볼륨이 너무 크면 청력이 손상될 수 있어요. 귀를 보호해 주세요.");
    await expect(session.set("volume", 61)).rejects.toThrow(/not a valid value/);
  });

  it("follows the volume the device reports by itself", async () => {
    const { link, session, updates } = connect();
    await session.init();
    updates.length = 0;
    link.turnVolume(12);
    expect(updates).toEqual([{ type: "setting", key: "volume", value: 12 }]);
  });

  it("never turns the EQ and upsampling on together", async () => {
    const { link, session } = connect();
    await session.init();
    await expect(session.set("upsampling", 1)).rejects.toThrow(/turn the EQ off first/);
    await session.set("eq_enabled", 0);
    const before = link.sent.length;
    await session.set("upsampling", 1);
    expect(link.sent.slice(before).map((f) => head(f, 3))).toEqual(["77 80 01", "77 9E 00", "77 81 00"]);
    await expect(session.set("eq_enabled", 1)).rejects.toThrow(/turn upsampling off first/);
    expect([link.eqOn, link.upsample]).toEqual([0, 1]);
  });

  it("hides the filter and upsampling in UAC 1.0 mode, as the official app does", async () => {
    const { session } = connect({ uacMode: 1 });
    await session.init();
    expect(session.driver.value("digital_filter")).toBeUndefined();
    expect(session.driver.value("upsampling")).toBeUndefined();
    await expect(session.set("digital_filter", 1)).rejects.toThrow(/current USB mode/);
  });

  it("chooses an EQ mode, saves the choice and reads its bands", async () => {
    const { link, session } = connect();
    await session.init();
    const before = link.sent.length;
    await session.set("eq_preset", 3);
    expect(link.sent.slice(before).map((f) => head(f, 4))).toEqual([
      "77 8A 03 00",
      "77 92 03 00",
      ...range(8).map((b) => `77 8E 03 ${byte(b)}`),
    ]);
    expect(link.saved).toEqual([3]);
    const eq = session.driver.eq()!;
    expect(eq.preset).toBe(3);
    expect(eq.bands.map((b) => b.gainDb)).toEqual([3, 2, 1, 0, 0, 1, 2, 3]);
    // Built-in modes are read only.
    await expect(session.setEq(eq)).rejects.toThrow(/built-in presets cannot be changed/);
  });

  it("applies an EQ to a custom mode: changed bands, then the gain, then reads every band", async () => {
    const { link, session } = connect();
    await session.init();
    await session.set("eq_preset", 8);
    const eq = session.driver.eq()!;
    // Custom2 holds the official app's 32-band reset; its first eight bands are shown.
    expect(eq.bands.map((b) => b.freqHz)).toEqual([20, 25, 31.5, 40, 50, 63, 80, 100]);
    eq.bands[2] = { freqHz: 1000, q: 2, gainDb: -3.5, filter: "peaking" };
    eq.preampDb = -5;
    const before = link.sent.length;
    await session.setEq(eq);
    const sent = link.sent.slice(before);
    expect(head(sent[0], 21)).toBe("77 8D 08 02 02 00 00 7A 44 00 00 00 40 00 00 80 3F 00 00 60 C0");
    expect(head(sent[1], 4)).toBe("77 8E 08 02");
    expect(head(sent[2], 14)).toBe("77 8C 08 FB FF FF FF 43 75 73 74 6F 6D 32");
    expect(head(sent[3], 3)).toBe("77 8B 08");
    expect(sent.slice(4).map((f) => head(f, 4))).toEqual(range(32).map((b) => `77 8E 08 ${byte(b)}`));
    expect(link.bands[8][2]).toEqual({ type: 2, freq: 1000, q: 2, bandwidth: 1, gain: -3.5 });
    expect(link.gains[8]).toBe(-5);
    expect(link.saved).toEqual([8]);
    const back = session.driver.eq()!;
    expect(back.preampDb).toBe(-5);
    expect(back.bands[2]).toEqual({ freqHz: 1000, q: 2, gainDb: -3.5, filter: "peaking" });
  });

  it("checks EQ values before sending anything", async () => {
    const { link, session } = connect();
    await session.init();
    const eq = session.driver.eq()!;
    const before = link.sent.length;
    await expect(session.setEq({ ...eq, preampDb: 2 })).rejects.toThrow(/preamp/);
    eq.bands[0].gainDb = 31;
    await expect(session.setEq(eq)).rejects.toThrow(/gain/);
    expect(link.sent.length).toBe(before);
  });
});

// The C1's frames are those the official app's C1 page sends (docs/protocols/fosi/c1.md).
function connectC1(options: FosiC1SimOptions = {}) {
  const link = new MockFosiC1Link(options);
  const updates: Update[] = [];
  const session = new Session(link, new Driver("fosi.c1"), { onUpdates: (u) => updates.push(...u) });
  return { link, session, updates };
}

describe("Session with a Fosi Audio C1", () => {
  it("reads the official page's settings, with every reply from the feature report", async () => {
    const { link, session } = connectC1();
    expect(await session.init()).toBe(0);
    expect(link.sent.map((f) => head(f, 3))).toEqual(["A6", "94", "A1", "9B", "C2", "B2", "B4"].map((c) => `77 ${c} 00`));
    const d = session.driver;
    expect(d.firmware).toBe("1.3.2");
    expect(d.model.settings.map((s) => s.key)).toEqual(["volume", "gain", "mic_input", "mic_volume", "mic_monitor", "mic_noise_reduction"]);
    expect(d.model.settings.map((s) => d.value(s.key))).toEqual([40, 1, 1, 20, 0, 1]);
    expect(d.eq()).toBeUndefined();
  });

  it("sends each write without waiting for its reply and reads the setting back, as the official page does", async () => {
    const { link, session } = connectC1({ answersWrites: false });
    await session.init();
    const before = link.sent.length;
    await session.set("volume", 67);
    await session.set("gain", 0);
    await session.set("mic_input", 0);
    await session.set("mic_volume", 12);
    await session.set("mic_monitor", 1);
    await session.set("mic_noise_reduction", 0);
    expect(link.sent.slice(before).map((f) => head(f, 3))).toEqual([
      "77 93 43",
      "77 94 00",
      "77 A0 00",
      "77 A1 00",
      "77 B1 00",
      "77 B2 00",
      "77 9A 0C",
      "77 9B 00",
      "77 B3 01",
      "77 B4 00",
      "77 B2 00",
      "77 C1 00",
      "77 C2 00",
    ]);
    expect([link.volume, link.gain, link.muteSwitch, link.micVolume, link.listen, link.noiseReduction]).toEqual([67, 0, 0, 12, 1, 0]);
    expect(session.driver.model.settings.map((s) => session.driver.value(s.key))).toEqual([67, 0, 0, 12, 1, 0]);
    await expect(session.set("volume", 68)).rejects.toThrow(/not a valid value/);
  });

  it("reads the microphone volume again until the device reports the new one", async () => {
    const { link, session } = connectC1({ staleMicReads: 2 });
    await session.init();
    const before = link.sent.length;
    await session.set("mic_volume", 5);
    expect(link.sent.slice(before).map((f) => head(f, 3))).toEqual(["77 9A 05", "77 9B 00", "77 9B 00", "77 9B 00"]);
    expect(session.driver.value("mic_volume")).toBe(5);
  });

  it("follows the microphone button on the device", async () => {
    const { link, session, updates } = connectC1();
    await session.init();
    updates.length = 0;
    link.pressMute();
    expect(updates).toEqual([{ type: "setting", key: "mic_input", value: 0 }]);
  });
});
