import { beforeAll, describe, expect, it } from "vitest";
import { Driver, identify, type Update } from "../wasm/dacctl_wasm.js";
import { type Aa55Model, checksum, MockAa55Link } from "../src/mocks/shanling.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// Expected frames are those the official Eddict Player app sends from its UA7 screen (`Xi2Activity`) and
// UA1 II screen (`UA1SecActivity`) (docs/protocols/shanling/ua7.md, ua1-ii.md). The simulator follows the
// same documents; no real device has been tried. Reading the pages takes a second or two: the official app
// waits 500 ms after each reply.

const SLOW = 15_000;

function connect(model: Aa55Model) {
  const link = new MockAa55Link(model);
  const updates: Update[] = [];
  const session = new Session(link, new Driver(`shanling.${model}`), { onUpdates: (u) => updates.push(...u) });
  return { link, session, updates };
}

/** The first bytes of a 40-byte frame, the bytes up to the checksum being zero, and its checksum. */
function head(frame: Uint8Array): string {
  expect(frame.length).toBe(40);
  expect(frame.slice(6, 39).every((b) => b === 0)).toBe(true);
  expect(frame[39]).toBe(checksum(frame.subarray(0, 39)));
  return `${hex(frame.slice(0, 6))} … ${hex(frame.slice(39))}`;
}

describe("Session with a SHANLING UA7", () => {
  it(
    "reads the version and pages 1 to 3, then writes as the official app does",
    async () => {
      const { link, session } = connect("ua7");
      expect(await session.init()).toBe(0);
      expect(link.sent.map(head)).toEqual([
        "AA 55 10 FF 00 01 … F0",
        "AA 55 10 FF 01 01 … EF",
        "AA 55 10 FF 02 01 … EE",
        "AA 55 10 FF 03 01 … ED",
      ]);
      const d = session.driver;
      expect(d.firmware).toBe("01.00.05");
      const keys = ["volume", "gain", "amp_mode", "digital_filter", "balance", "button_function"];
      expect(keys.map((k) => d.value(k))).toEqual([35, 0, 1, 6, 0, 0]);
      expect(["screen_rotation", "screen_timeout", "screen_brightness"].map((k) => d.value(k))).toEqual([0, 30, 6]);

      const before = link.sent.length;
      await session.set("amp_mode", 0);
      await session.set("digital_filter", 7);
      await session.set("screen_timeout", 50);
      await session.set("screen_rotation", 1);
      expect(link.sent.slice(before).map(head)).toEqual([
        "AA 55 10 0B 00 01 … E4",
        "AA 55 10 03 07 01 … E5",
        "AA 55 10 09 32 01 … B4",
        "AA 55 10 07 01 01 … E7",
      ]);
      // Writes are fire-and-forget; the simulator takes them a moment later and echoes them.
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect([link.values[11], link.values[3], link.values[9], link.values[7]]).toEqual([0, 7, 50, 1]);
      expect(d.value("amp_mode")).toBe(0);
      // The DRE switch, which the app hides, is never written.
      expect(link.sent.some((f) => f[3] === 0x15)).toBe(false);
    },
    SLOW,
  );

  it(
    "shows the tube switch changed on the device",
    async () => {
      const { link, session, updates } = connect("ua7");
      await session.init();
      updates.length = 0;
      link.changeOnDevice(11, 0);
      expect(updates).toContainEqual({ type: "setting", key: "amp_mode", value: 0 });
    },
    SLOW,
  );
});

describe("Session with a SHANLING UA1 II", () => {
  it(
    "reads the version and pages 1 and 2, then writes as the official app does",
    async () => {
      const { link, session } = connect("ua1-ii");
      expect(await session.init()).toBe(0);
      expect(link.sent.map(head)).toEqual(["AA 55 10 FF 00 01 … F0", "AA 55 10 FF 01 01 … EF", "AA 55 10 FF 02 01 … EE"]);
      const d = session.driver;
      expect(d.firmware).toBe("01.00.02");
      const keys = ["volume", "gain", "digital_filter", "balance", "screen_rotation", "screen_timeout", "screen_brightness"];
      expect(keys.map((k) => d.value(k))).toEqual([30, 0, 0, 0, 0, 20, 5]);
      expect(d.value("button_function")).toBeUndefined();

      const before = link.sent.length;
      await session.set("screen_rotation", 3);
      await session.set("balance", -5);
      await session.set("screen_timeout", 0);
      expect(link.sent.slice(before).map(head)).toEqual([
        "AA 55 10 07 03 01 … E5",
        "AA 55 10 04 FB 01 … F0",
        "AA 55 10 09 00 01 … E6",
      ]);
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect([link.values[7], link.values[4], link.values[9]]).toEqual([3, -5, 0]);
      // The screen offset is left alone.
      expect(link.values[21]).toBe(55);
    },
    SLOW,
  );
});

describe("SHANLING UA7 and UA1 II identification", () => {
  it("finds each by the PID its official app opens and its product string", () => {
    expect(identify(0x20b1, 0x3021, "Shanling UA7")).toBe("shanling.ua7");
    expect(identify(0x20b1, 0x3033, "Shanling UA1 II")).toBe("shanling.ua1-ii");
    expect(identify(0x20b1, 0x3039, "Shanling UA7")).toBeUndefined();
    expect(identify(0x20b1, 0x3021, "Shanling UA1 II")).toBeUndefined();
  });
});
