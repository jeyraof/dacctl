import { beforeAll, describe, expect, it } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { warningText } from "../src/core-text.ts";
import { type FosiC1SimOptions, type FosiSimOptions, type FosiZhSimOptions, MockFosiC1Link, MockFosiLink, MockFosiZhLink } from "../src/mocks/fosi.ts";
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

// The ZH3 and ZH1: frames of the official ZH pages (docs/protocols/fosi/zh3.md, zh1.md), simulated replies with
// invented values. No real device has been tried.

function connectZh(options: FosiZhSimOptions) {
  const link = new MockFosiZhLink(options);
  const updates: Update[] = [];
  const log: LogEntry[] = [];
  const session = new Session(link, new Driver(`fosi.${options.model}`), {
    onUpdates: (u) => updates.push(...u),
    onLog: (e) => log.push(e),
  });
  return { link, session, updates, log };
}

/** A PARAMETER frame by its first ten bytes and its checksum; a `77` frame by its first four bytes. */
function listed(frame: Uint8Array): string {
  expect(frame.length).toBe(63);
  if (frame[0] !== 0x55) return head(frame, 4);
  expect(frame.slice(10, 62).every((b) => b === 0)).toBe(true);
  return `${hex(frame.slice(0, 10))} … ${byte(frame[62])}`;
}

/** PARAMETER GET (sub 0) or SET (sub 1) of one value, as listed. */
function param(sub: number, address: number, value = 0): string {
  const bytes = [0x55, 0xaa, 0x00, 0xee, 0x39, 0x10, sub, address, 0x01, value];
  return `${hex(Uint8Array.from(bytes))} … ${byte(bytes.reduce((s, b) => (s + b) & 0xff, 0))}`;
}

describe("Session with a Fosi Audio ZH3", () => {
  it("reads like the official page, every reply from the feature report", async () => {
    const { link, session } = connectZh({ model: "zh3" });
    expect(await session.init()).toBe(0);
    expect(link.sent.map((f) => listed(f))).toEqual([
      "77 8F 00 00",
      "77 A6 00 00",
      "77 91 00 00",
      "77 9E 00 00",
      ...range(7).map((m) => `77 8B ${byte(m)} 00`),
      "77 8B FF 00",
      ...range(8).map((b) => `77 8E 06 ${byte(b)}`),
      "77 94 00 00",
      "77 9F 00 00",
      "77 A3 00 00",
    ]);
    expect(link.featureReads).toBe(link.sent.length);
    const d = session.driver;
    expect(d.firmware).toBe("1.0.5");
    expect(d.model.settings.map((s) => [s.key, d.value(s.key)])).toEqual([
      ["eq_enabled", 1],
      ["eq_preset", 6],
    ]);
    const eq = d.eq()!;
    expect([eq.preset, eq.preampDb, eq.bands.map((b) => b.freqHz)]).toEqual([6, 0, [32, 64, 125, 250, 500, 1000, 4000, 16000]]);
  });

  it("chooses a preset without saving it, and reads it back with its bands", async () => {
    const { link, session } = connectZh({ model: "zh3" });
    await session.init();
    const before = link.sent.length;
    await session.set("eq_preset", 2);
    expect(link.sent.slice(before).map((f) => listed(f))).toEqual(["77 8A 02 00", "77 8B FF 00", ...range(8).map((b) => `77 8E 02 ${byte(b)}`)]);
    expect(link.saved).toEqual([]);
    expect(session.driver.eq()!.preset).toBe(2);
    // Built-in presets are read only.
    await expect(session.setEq(session.driver.eq()!)).rejects.toThrow(/built-in presets cannot be changed/);
  });

  it("switches the EQ: on reads the selected preset and its bands", async () => {
    const { link, session } = connectZh({ model: "zh3", eqOn: false });
    await session.init();
    const before = link.sent.length;
    await session.set("eq_enabled", 1);
    expect(link.sent.slice(before).map((f) => listed(f))).toEqual(["77 9D 01 00", "77 8B FF 00", ...range(8).map((b) => `77 8E 06 ${byte(b)}`)]);
    expect(link.eqOn).toBe(1);
  });

  it("applies an EQ to the custom slot as the official page saves it", async () => {
    const { link, session, updates } = connectZh({ model: "zh3" });
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 1000, q: 2, gainDb: -3.5, filter: "peaking" };
    eq.preampDb = -6;
    const before = link.sent.length;
    updates.length = 0;
    await session.setEq(eq);
    const sent = link.sent.slice(before);
    // The gain with the device's name for the mode, then its read-back.
    expect(head(sent[0], 14)).toBe("77 8C 06 FA FF FF FF 43 75 73 74 6F 6D 31");
    expect(listed(sent[1])).toBe("77 8B 06 00");
    expect(sent.slice(2, 18).map((f) => hex(f.slice(0, 4)))).toEqual(range(8).flatMap((b) => [`77 8D 06 ${byte(b)}`, `77 8E 06 ${byte(b)}`]));
    expect(head(sent[6], 21)).toBe("77 8D 06 02 02 00 00 7A 44 00 00 00 40 00 00 80 3F 00 00 60 C0");
    expect(sent.slice(18).map((f) => listed(f))).toEqual([...range(8).map((b) => `77 8E 06 ${byte(b)}`), "77 92 06 00", "77 8B FF 00"]);
    expect(link.saved).toEqual([6]);
    expect(updates.some((u) => u.type === "warning")).toBe(false);
    const back = session.driver.eq()!;
    expect([back.preampDb, back.bands[2]]).toEqual([-6, { freqHz: 1000, q: 2, gainDb: -3.5, filter: "peaking" }]);
  });

  it("stops when the device does not take the preset, and says so in Korean", async () => {
    const { link, session, updates } = connectZh({ model: "zh3", stuckMode: true });
    await session.init();
    const before = link.sent.length;
    await session.set("eq_preset", 3);
    expect(link.sent.slice(before).map((f) => listed(f))).toEqual(["77 8A 03 00", "77 8B FF 00"]);
    const warning = updates.find((u) => u.type === "warning");
    if (warning?.type !== "warning") throw new Error("no warning");
    expect(warningText(warning.text, "ko")).toBe("ZH3에서 다시 읽은 값이 dacctl이 쓴 값과 달라서 변경을 멈췄어요. 이 내용을 보고해 주세요.");
  });
});

describe("Session with a Fosi Audio ZH1", () => {
  it("reads like the official page: 77 frames from the feature report, PARAMETER replies as input reports", async () => {
    const { link, session, log } = connectZh({ model: "zh1" });
    expect(await session.init()).toBe(0);
    expect(link.sent.map((f) => listed(f))).toEqual([
      "77 8F 00 00",
      "77 A6 00 00",
      "77 91 00 00",
      "77 9E 00 00",
      ...range(9).map((m) => `77 8B ${byte(m)} 00`),
      param(0, 8),
      ...range(8).map((b) => `77 8E 06 ${byte(b)}`),
      param(0, 4),
      "77 9F 00 00",
      ...[5, 0, 1, 2, 3].map((a) => param(0, a)),
    ]);
    const d = session.driver;
    expect(d.model.settings.map((s) => [s.key, d.value(s.key)])).toEqual([
      ["volume", 30],
      ["gain", 0],
      ["output", 0],
      ["digital_filter", 0],
      ["screen_brightness", 75],
      ["screen_timeout", 2],
      ["eq_enabled", 1],
      ["eq_preset", 6],
    ]);
    expect(d.eq()!.bands.map((b) => b.freqHz)).toEqual([32, 125, 500, 1000, 2000, 4000, 8000, 16000]);
    // PARAMETER replies are logged as input reports.
    expect(log.some((e) => e.kind === "rx" && e.text.startsWith("01: 55 AA 00 EE 39 10 00 08 01 07"))).toBe(true);
  });

  it("writes settings with PARAMETER SET, then reads them back", async () => {
    const { link, session } = connectZh({ model: "zh1" });
    await session.init();
    const before = link.sent.length;
    await session.set("volume", 42);
    await session.set("screen_brightness", 100);
    await session.set("screen_timeout", 6);
    await session.set("digital_filter", 7);
    expect(link.sent.slice(before).map((f) => listed(f))).toEqual([
      param(1, 4, 42),
      param(0, 4),
      param(1, 2, 3),
      param(0, 2),
      param(1, 3, 6),
      param(0, 3),
      param(1, 5, 7),
      param(0, 5),
    ]);
    expect([link.params[4], link.params[2], link.params[3], link.params[5]]).toEqual([42, 3, 6, 7]);
    await expect(session.set("volume", 100)).rejects.toThrow(/not a valid value/);
  });

  it("warns in Korean when the output becomes LO", async () => {
    const { session, updates } = connectZh({ model: "zh1" });
    await session.init();
    updates.length = 0;
    await session.set("output", 3);
    const warning = updates.find((u) => u.type === "warning");
    if (warning?.type !== "warning") throw new Error("no warning");
    expect(warningText(warning.text, "ko")).toBe("LO 모드에서는 RCA 출력이 최대 볼륨이에요.");
  });

  it("switches the EQ and chooses presets with the PEQ mode parameter", async () => {
    const { link, session } = connectZh({ model: "zh1" });
    await session.init();
    let before = link.sent.length;
    await session.set("eq_enabled", 0);
    expect(link.sent.slice(before).map((f) => listed(f))).toEqual([param(1, 8, 0), param(0, 8)]);
    expect(session.driver.value("eq_preset")).toBeUndefined();
    before = link.sent.length;
    await session.set("eq_preset", 7);
    expect(link.sent.slice(before).map((f) => listed(f))).toEqual([param(1, 8, 8), param(0, 8), ...range(8).map((b) => `77 8E 07 ${byte(b)}`)]);
    expect([session.driver.value("eq_enabled"), session.driver.value("eq_preset")]).toEqual([1, 7]);
  });

  it("applies an EQ without a save, as the official page does", async () => {
    const { link, session } = connectZh({ model: "zh1" });
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[0] = { freqHz: 60, q: 0.5, gainDb: 4, filter: "low_shelf" };
    eq.preampDb = -4;
    const before = link.sent.length;
    await session.setEq(eq);
    const sent = link.sent.slice(before);
    expect(head(sent[0], 14)).toBe("77 8C 06 FC FF FF FF 43 75 73 74 6F 6D 31");
    expect(sent.slice(1).map((f) => hex(f.slice(0, 4)))).toEqual([
      "77 8B 06 00",
      ...range(8).flatMap((b) => [`77 8D 06 ${byte(b)}`, `77 8E 06 ${byte(b)}`]),
      ...range(8).map((b) => `77 8E 06 ${byte(b)}`),
    ]);
    expect(link.saved).toEqual([]);
    expect(session.driver.eq()!.bands[0]).toEqual({ freqHz: 60, q: 0.5, gainDb: 4, filter: "low_shelf" });
    // The gain stays at most 0 dB.
    await expect(session.setEq({ ...eq, preampDb: 2 })).rejects.toThrow(/preamp/);
  });

  it("follows values the device reports by itself", async () => {
    const { link, session, updates } = connectZh({ model: "zh1" });
    await session.init();
    updates.length = 0;
    link.report(4, 55);
    expect(updates).toEqual([{ type: "setting", key: "volume", value: 55 }]);
  });
});
