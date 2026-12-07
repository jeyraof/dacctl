import { beforeAll, describe, expect, it } from "vitest";
import { Driver, identify, identifyUnsupported, type Update } from "../wasm/dacctl_wasm.js";
import { type C7a3Model, MockC7a3Link } from "../src/mocks/shanling-c7a3.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// Expected frames are those the official Eddict Player app sends from its H7, H0 and EH3 screens
// (docs/protocols/shanling/c7a3.md). The simulator follows the same document; no real device has been
// tried.

function connect(model: C7a3Model) {
  const link = new MockC7a3Link(model);
  const updates: Update[] = [];
  const logs: string[] = [];
  const session = new Session(link, new Driver(`shanling.${model}`), {
    onUpdates: (u) => updates.push(...u),
    onLog: (e) => logs.push(`${e.kind} ${e.text}`),
  });
  return { link, session, updates, logs };
}

const sent = (link: MockC7a3Link) => link.sent.map((f) => hex(f));
const READS = ["C7 A3 05 00 00 00 00 00", "C7 A3 F0 00 00 00 00 00", "C7 A3 F1 00 00 00 00 00"];
const settle = () => new Promise((resolve) => setTimeout(resolve, 20));

describe("Session with a SHANLING C7 A3 device", () => {
  it("reads the version, F0 and F1 of an H7, as unnumbered reports", async () => {
    const { link, session, logs } = connect("h7");
    expect(await session.init()).toBe(0);
    expect(sent(link)).toEqual(READS);
    expect(logs[0]).toBe("tx C7 A3 05 00 00 00 00 00");
    expect(logs[1]).toBe("rx C7 A3 05 01 06 00 00 00");
    expect(logs[3]).toBe("rx C7 F0 28 00 01 00 00 03");
    const d = session.driver;
    expect(d.firmware).toBe("1.6");
    const keys = ["volume", "gain", "digital_filter", "balance", "auto_power_off", "screen_rotation", "screen_timeout", "screen_brightness"];
    expect(keys.map((k) => d.value(k))).toEqual([40, 1, 0, 0, 2, 0, 3, 6]);
  });

  it("writes each H7 setting as the official app does, and the device keeps it", async () => {
    const { link, session } = connect("h7");
    await session.init();
    const before = link.sent.length;
    await session.set("volume", 55);
    await session.set("balance", -5);
    await session.set("balance", 7);
    await session.set("digital_filter", 4);
    await session.set("auto_power_off", 0);
    await session.set("screen_timeout", 4);
    await session.set("screen_rotation", 1);
    expect(sent(link).slice(before)).toEqual([
      "C7 A3 01 37 00 00 00 00",
      "C7 A3 04 05 00 00 00 00",
      "C7 A3 04 00 07 00 00 00",
      "C7 A3 02 04 00 00 00 00",
      "C7 A3 08 00 00 00 00 00",
      "C7 A3 0B 04 00 00 00 00",
      "C7 A3 0A 01 00 00 00 00",
    ]);
    // Writes are fire-and-forget; the simulator takes them a moment later and echoes them.
    await settle();
    expect([1, 4, 2, 8, 11, 10].map((item) => link.values[item])).toEqual([55, 7, 4, 0, 4, 1]);
    // The echoes confirm the writes; nothing rolls back.
    expect(session.driver.value("volume")).toBe(55);
    expect(session.driver.value("balance")).toBe(7);
  });

  it("reads and writes the H5's DAC switch, packed with the battery level", async () => {
    const { link, session, logs } = connect("h5");
    await session.init();
    // Battery 4 in the high four bits, dual DAC (1) in the low four.
    expect(logs).toContain("rx C7 F1 00 00 00 08 00 41");
    expect(session.driver.value("dac_mode")).toBe(1);
    await session.set("dac_mode", 0);
    expect(hex(link.sent.at(-1)!)).toBe("C7 A3 0D 00 00 00 00 00");
    await settle();
    expect(link.values[13]).toBe(0);
  });

  it("offers the H2 two gains and four filters", async () => {
    const { link, session } = connect("h2");
    await session.init();
    expect(session.driver.value("gain")).toBe(0);
    expect(session.driver.value("digital_filter")).toBe(3);
    await session.set("gain", 1);
    expect(hex(link.sent.at(-1)!)).toBe("C7 A3 03 01 00 00 00 00");
    await expect(session.set("gain", 2)).rejects.toThrow("not a valid value");
  });

  it("uses the H0's own item numbers and screensaver seconds", async () => {
    const { link, session } = connect("h0");
    expect(await session.init()).toBe(0);
    const d = session.driver;
    expect(["volume", "gain", "digital_filter", "balance", "screen_timeout", "screen_brightness", "screen_rotation"].map((k) => d.value(k))).toEqual([
      30, 1, 4, 3, 30, 7, 0,
    ]);
    const before = link.sent.length;
    await session.set("screen_brightness", 2);
    await session.set("screen_timeout", 0);
    await session.set("screen_rotation", 1);
    expect(sent(link).slice(before)).toEqual(["C7 A3 06 02 00 00 00 00", "C7 A3 08 00 00 00 00 00", "C7 A3 07 01 00 00 00 00"]);
  });

  it("uses the EH3's own item numbers and leaves its inputs and outputs alone", async () => {
    const { link, session } = connect("eh3");
    expect(await session.init()).toBe(0);
    const d = session.driver;
    expect(["volume", "gain", "digital_filter", "balance", "screen_brightness"].map((k) => d.value(k))).toEqual([25, 1, 0, 0, 5]);
    await session.set("screen_brightness", 9);
    await session.set("balance", -10);
    expect(sent(link).slice(3)).toEqual(["C7 A3 09 09 00 00 00 00", "C7 A3 04 0A 00 00 00 00"]);
    // No frame touches SyncLink (6), play mode (7), SRC (8), output (10) or the I2S input mode (11).
    expect(link.sent.every((f) => ![6, 7, 8, 10, 11].includes(f[2]))).toBe(true);
    await expect(session.set("screen_brightness", 10)).rejects.toThrow("not a valid value");
  });

  it("shows changes made on the device, with or without echoes of writes", async () => {
    const { link, session, updates } = connect("h7");
    link.echoes = false;
    await session.init();
    await session.set("volume", 60);
    updates.length = 0;
    link.changeOnDevice(1, 45);
    expect(updates).toContainEqual({ type: "setting", key: "volume", value: 45 });
    expect(session.driver.value("volume")).toBe(45);
  });

  it("goes on reading when a reply is missing, and writes nothing it has not read", async () => {
    const { link, session } = connect("h7");
    link.dropReplies = 2;
    // The version read and its one resend go unanswered; F0 and F1 still come.
    expect(await session.init()).toBe(1);
    expect(sent(link)).toEqual([READS[0], ...READS]);
    expect(session.driver.firmware).toBeUndefined();
    expect(session.driver.value("volume")).toBe(40);
  });

  // Six reads time out after a second each.
  it("refuses writes before the device has reported the setting", async () => {
    const { link, session } = connect("h7");
    link.dropReplies = 6;
    expect(await session.init()).toBe(3);
    await expect(session.set("volume", 10)).rejects.toThrow("not known yet");
    expect(link.sent).toHaveLength(6);
  }, 15_000);
});

describe("SHANLING H-series identification", () => {
  it("tells the models apart by product string under PID 0x301F", () => {
    expect(identify(0x20b1, 0x301f, "Shanling H7")).toBe("shanling.h7");
    expect(identify(0x20b1, 0x301f, "Shanling H5")).toBe("shanling.h5");
    expect(identify(0x20b1, 0x301f, "Shanling H2")).toBe("shanling.h2");
    expect(identify(0x20b1, 0x301f, "Shanling H0")).toBe("shanling.h0");
    expect(identify(0x20b1, 0x301f, "Shanling EH3")).toBe("shanling.eh3");
    expect(identify(0x20b1, 0x3039, "Shanling H7")).toBeUndefined();
  });

  it("names the UA1s, which shares the PID, as unsupported", () => {
    expect(identify(0x20b1, 0x301f, "Shanling UA1s")).toBeUndefined();
    expect(identifyUnsupported(0x20b1, 0x301f, "Shanling UA1s")).toBe("shanling.ua1s");
    expect(identifyUnsupported(0x20b1, 0x301f, "Shanling H7")).toBeUndefined();
  });
});
