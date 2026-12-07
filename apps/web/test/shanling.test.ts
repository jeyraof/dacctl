import { beforeAll, describe, expect, it } from "vitest";
import { Driver, identify, identifyUnsupported, type Update } from "../wasm/dacctl_wasm.js";
import { warningText } from "../src/core-text.ts";
import { type Aa55Model, checksum, MockAa55Link, UPDATE_MODE_VERSION } from "../src/mocks/shanling.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// Expected frames are those the official Eddict Player app sends from its UA6 screen
// (docs/protocols/shanling/aa55.md). The simulator follows the same document; no real device has been
// tried. Reading the pages takes about two seconds: the official app waits 500 ms after each reply.

const SLOW = 15_000;

function connect(model: Aa55Model) {
  const link = new MockAa55Link(model);
  const updates: Update[] = [];
  const logs: string[] = [];
  const session = new Session(link, new Driver(`shanling.${model}`), {
    onUpdates: (u) => updates.push(...u),
    onLog: (e) => logs.push(`${e.kind} ${e.text}`),
  });
  return { link, session, updates, logs };
}

/** The first bytes of a 40-byte frame, the bytes up to the checksum being zero, and its checksum. */
function head(frame: Uint8Array, length = 6): string {
  expect(frame.length).toBe(40);
  expect(frame.slice(length, 39).every((b) => b === 0)).toBe(true);
  expect(frame[39]).toBe(checksum(frame.subarray(0, 39)));
  return `${hex(frame.slice(0, length))} … ${hex(frame.slice(39))}`;
}

describe("Session with a SHANLING AA 55 device", () => {
  it(
    "reads the version, then pages 1 to 3 of a UA6, one after another",
    async () => {
      const { link, session, logs } = connect("ua6");
      expect(await session.init()).toBe(0);
      expect(link.sent.map((f) => head(f))).toEqual([
        "AA 55 10 FF 00 01 … F0",
        "AA 55 10 FF 01 01 … EF",
        "AA 55 10 FF 02 01 … EE",
        "AA 55 10 FF 03 01 … ED",
      ]);
      expect(logs[0]).toMatch(/^tx 01: AA 55 10 FF 00 01 00/);
      expect(logs[1]).toBe("rx 01: AA 55 20 01 01 00 00 00");
      const d = session.driver;
      expect(d.firmware).toBe("01.01.00");
      const keys = ["volume", "gain", "dac_mode", "digital_filter", "balance", "coaxial_output", "button_function"];
      expect(keys.map((k) => d.value(k))).toEqual([58, 0, 0, 3, 0, 0, 0]);
      expect(["screen_rotation", "screen_timeout", "screen_brightness", "theme_mode"].map((k) => d.value(k))).toEqual([0, 30, 6, 0]);
    },
    SLOW,
  );

  it(
    "writes each setting as the official app does, and the device keeps it",
    async () => {
      const { link, session } = connect("ua6");
      await session.init();
      const before = link.sent.length;
      await session.set("volume", 60);
      await session.set("balance", -3);
      await session.set("digital_filter", 4);
      await session.set("screen_timeout", 0);
      await session.set("screen_rotation", 2);
      expect(link.sent.slice(before).map((f) => head(f))).toEqual([
        "AA 55 10 01 3C 01 … B2",
        "AA 55 10 04 FD 01 … EE",
        "AA 55 10 03 04 01 … E8",
        "AA 55 10 09 00 01 … E6",
        "AA 55 10 07 02 01 … E6",
      ]);
      // Writes are fire-and-forget; the simulator takes them a moment later and echoes them.
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect([link.values[1], link.values[4], link.values[3], link.values[9], link.values[7]]).toEqual([60, -3, 4, 0, 2]);
      // The echoes confirm the writes; nothing rolls back.
      expect(session.driver.value("volume")).toBe(60);
      expect(session.driver.value("balance")).toBe(-3);
    },
    SLOW,
  );

  it(
    "refuses audio settings while S/PDIF output is on, as the official app does",
    async () => {
      const { link, session } = connect("ua6");
      await session.init();
      await session.set("coaxial_output", 1);
      expect(head(link.sent.at(-1)!)).toBe("AA 55 10 0B 01 01 … E3");
      const before = link.sent.length;
      await expect(session.set("gain", 1)).rejects.toThrow("turn the coaxial (S/PDIF) output off first");
      expect(link.sent.length).toBe(before);
      await session.set("screen_brightness", 9);
      expect(head(link.sent.at(-1)!)).toBe("AA 55 10 06 09 01 … E0");
    },
    SLOW,
  );

  it(
    "reads the UA6 II's own page layout and writes 180° as 1",
    async () => {
      const { link, session } = connect("ua6-ii");
      expect(await session.init()).toBe(0);
      expect(link.sent).toHaveLength(4);
      const d = session.driver;
      expect(d.firmware).toBe("01.00.02");
      expect(["screen_brightness", "screen_timeout", "screen_rotation", "button_function"].map((k) => d.value(k))).toEqual([8, 15, 0, 0]);
      expect(["dac_mode", "theme_mode", "balance", "gain"].map((k) => d.value(k))).toEqual([1, 4, -2, 1]);
      expect(d.value("coaxial_output")).toBeUndefined();
      await session.set("screen_rotation", 1);
      expect(head(link.sent.at(-1)!)).toBe("AA 55 10 07 01 01 … E7");
    },
    SLOW,
  );

  it(
    "shows changes made on the device",
    async () => {
      const { link, session, updates } = connect("ua6");
      await session.init();
      updates.length = 0;
      link.changeOnDevice(1, 45);
      expect(updates).toContainEqual({ type: "setting", key: "volume", value: 45 });
      expect(session.driver.value("volume")).toBe(45);
    },
    SLOW,
  );

  it("stops after the version when the device waits for a firmware update", async () => {
    const { link, session, updates } = connect("ua6");
    link.version = [...UPDATE_MODE_VERSION];
    expect(await session.init()).toBe(0);
    expect(link.sent.map((f) => head(f))).toEqual(["AA 55 10 FF 00 01 … F0"]);
    const warning = updates.find((u) => u.type === "warning");
    expect(warning?.type === "warning" && warningText(warning.text, "ko")).toMatch(/펌웨어 업데이트를 기다리는/);
    await expect(session.set("volume", 10)).rejects.toThrow("waiting for a firmware update");
    expect(await session.init()).toBe(0);
    expect(link.sent).toHaveLength(1);
  });

  it("reads nothing more when a page does not reply", async () => {
    const { link, session } = connect("ua6");
    link.dropReplies = 3;
    expect(await session.init()).toBe(1);
    // The version read and its one resend; then nothing, as the official app would wait for ever.
    expect(link.sent.map((f) => head(f))).toEqual(["AA 55 10 FF 00 01 … F0", "AA 55 10 FF 00 01 … F0"]);
    await expect(session.set("volume", 10)).rejects.toThrow("not known yet");
  }, SLOW);
});

describe("SHANLING identification", () => {
  it("tells the UA6 from the UA6 II by product string under either PID", () => {
    for (const pid of [0x3039, 0x303a]) {
      expect(identify(0x20b1, pid, "Shanling UA6")).toBe("shanling.ua6");
      expect(identify(0x20b1, pid, "Shanling UA6 II")).toBe("shanling.ua6-ii");
    }
    expect(identify(0x20b1, 0x1234, "Shanling UA6")).toBeUndefined();
  });

  it("names the unsupported models by product string", () => {
    expect(identifyUnsupported(0x20b1, 0x302b, "Shanling UA3")).toBe("shanling.ua3");
    expect(identifyUnsupported(0x20b1, 0x3024, "Shanling UA Mini")).toBe("shanling.ua-mini");
    expect(identifyUnsupported(0x20b1, 0x3039, "Shanling UA6")).toBeUndefined();
  });
});
