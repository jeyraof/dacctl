import { beforeAll, describe, expect, it } from "vitest";
import { Driver, hidFilters, identify, identifyUnsupported, type Update } from "../wasm/dacctl_wasm.js";
import { warningText } from "../src/core-text.ts";
import { MockEh50Link, OUTPUT } from "../src/mocks/shanling-eh50.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// Expected frames are those the official Eddict Player app sends from its EH50 screen (`P1Activity`,
// `P1UsbController.sendCommand`; docs/protocols/shanling/eh50.md). The simulator follows the same
// document; no real device has been tried. Reading the pages takes about two seconds: the official app
// waits 500 ms after each reply.

const SLOW = 15_000;

function connect(setup: (link: MockEh50Link) => void = () => {}) {
  const link = new MockEh50Link();
  setup(link);
  const updates: Update[] = [];
  const logs: string[] = [];
  const session = new Session(link, new Driver("shanling.eh50"), {
    onUpdates: (u) => updates.push(...u),
    onLog: (e) => logs.push(`${e.kind} ${e.text}`),
  });
  return { link, session, updates, logs };
}

/** The first bytes of a 40-byte frame, the bytes up to the checksum being zero, and its checksum. */
function head(frame: Uint8Array): string {
  expect(frame.length).toBe(40);
  expect(frame.slice(6, 39).every((b) => b === 0)).toBe(true);
  return `${hex(frame.slice(0, 6))} … ${hex(frame.slice(39))}`;
}

const PAGE_READS = ["AA 55 10 FF 00 00 … F1", "AA 55 10 FF 01 00 … F0", "AA 55 10 FF 02 00 … EF", "AA 55 10 FF 03 00 … EE"];

describe("Session with a SHANLING EH50", () => {
  it(
    "reads the version, then pages 1 to 3, on report 0x03",
    async () => {
      const { link, session, logs } = connect();
      expect(await session.init()).toBe(0);
      expect(link.sent.map(head)).toEqual(PAGE_READS);
      expect(logs[0]).toMatch(/^tx 03: AA 55 10 FF 00 00 00/);
      expect(logs[1]).toBe("rx 03: AA 55 20 01 02 00 01 00");
      const d = session.driver;
      expect(d.firmware).toBe("01.02.00");
      const keys = ["volume", "power_on_volume", "gain", "digital_filter", "balance", "screen_timeout", "screen_brightness", "led"];
      expect(keys.map((k) => d.value(k))).toEqual([30, 25, 0, 0, 0, 2, 6, 1]);
    },
    SLOW,
  );

  it(
    "writes each setting as the official app does, and the device keeps it",
    async () => {
      const { link, session } = connect();
      await session.init();
      const before = link.sent.length;
      await session.set("volume", 60);
      await session.set("power_on_volume", 80);
      await session.set("gain", 2);
      await session.set("digital_filter", 3);
      await session.set("balance", -3);
      await session.set("screen_timeout", 0);
      await session.set("screen_brightness", 5);
      await session.set("led", 0);
      expect(link.sent.slice(before).map(head)).toEqual([
        "AA 55 10 01 3C 00 … B3",
        "AA 55 10 14 50 00 … 8C",
        "AA 55 10 02 02 00 … EC",
        "AA 55 10 03 03 00 … EA",
        "AA 55 10 04 FD 00 … EF",
        "AA 55 10 09 00 00 … E7",
        "AA 55 10 06 05 00 … E5",
        "AA 55 10 15 00 00 … DB",
      ]);
      // Writes are fire-and-forget; the simulator takes them a moment later and echoes them.
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect([1, 20, 2, 3, 4, 9, 6, 21].map((s) => link.values[s])).toEqual([60, 80, 2, 3, -3, 0, 5, 0]);
      expect(session.driver.value("volume")).toBe(60);
      expect(session.driver.value("balance")).toBe(-3);
    },
    SLOW,
  );

  it(
    "refuses volume in line-out mode and gain outside the headphone output, as the official app does",
    async () => {
      const { link, session } = connect((l) => (l.values[OUTPUT] = 2));
      await session.init();
      const before = link.sent.length;
      await expect(session.set("volume", 10)).rejects.toThrow("Line Out");
      await expect(session.set("gain", 1)).rejects.toThrow("headphone output only");
      expect(link.sent.length).toBe(before);
      // The device reports a switch to pre-out: the volume works again, the gain still does not.
      link.changeOnDevice(OUTPUT, 1);
      await session.set("volume", 10);
      expect(head(link.sent.at(-1)!)).toBe("AA 55 10 01 0A 00 … E5");
      await expect(session.set("gain", 1)).rejects.toThrow("headphone output only");
      link.changeOnDevice(OUTPUT, 0);
      await session.set("gain", 1);
      expect(head(link.sent.at(-1)!)).toBe("AA 55 10 02 01 00 … ED");
    },
    SLOW,
  );

  it(
    "leaves the digital filter alone when the device reports another filter set",
    async () => {
      const { link, session, updates } = connect((l) => (l.filterSet = 0));
      await session.init();
      const warning = updates.find((u) => u.type === "warning");
      expect(warning?.type === "warning" && warningText(warning.text, "ko")).toMatch(/디지털 필터를 건드리지 않아요/);
      expect(session.driver.value("digital_filter")).toBeUndefined();
      const before = link.sent.length;
      await expect(session.set("digital_filter", 1)).rejects.toThrow("four digital filters");
      expect(link.sent.length).toBe(before);
    },
    SLOW,
  );

  it(
    "moves on to the next page when one does not reply, as the official app does",
    async () => {
      const { link, session } = connect((l) => (l.dropReplies = 3));
      expect(await session.init()).toBe(1);
      // The version read and its two resends, 800 ms apart, then pages 1 to 3.
      expect(link.sent.map(head)).toEqual([PAGE_READS[0], PAGE_READS[0], ...PAGE_READS]);
      expect(session.driver.firmware).toBeUndefined();
      expect(session.driver.value("volume")).toBe(30);
      await expect(session.set("digital_filter", 1)).rejects.toThrow("not known yet");
    },
    SLOW,
  );

  it(
    "shows changes made on the device",
    async () => {
      const { link, session, updates } = connect();
      await session.init();
      updates.length = 0;
      link.changeOnDevice(1, 45);
      expect(updates).toContainEqual({ type: "setting", key: "volume", value: 45 });
      expect(session.driver.value("volume")).toBe(45);
    },
    SLOW,
  );
});

describe("SHANLING EH50 identification", () => {
  it("tells the EH50 from the other models at its PID by product string", () => {
    expect(identify(0x20b1, 0x301f, "Shanling EH50")).toBe("shanling.eh50");
    expect(identify(0x20b1, 0x301f, "Shanling UA1s")).toBeUndefined();
    expect(identifyUnsupported(0x20b1, 0x301f, "Shanling UA1s")).toBe("shanling.ua1s");
    expect(identify(0x20b1, 0x3039, "Shanling EH50")).toBeUndefined();
  });

  it("never opens or offers the firmware updater", () => {
    expect(identify(0x2e3c, 0x5746, "Shanling EH50 Update")).toBeUndefined();
    expect(identifyUnsupported(0x2e3c, 0x5746, "Shanling EH50 Update")).toBeUndefined();
    const filters = hidFilters();
    expect(filters).toContainEqual({ vendorId: 0x20b1, productId: 0x301f });
    expect(filters.some((f) => f.vendorId === 0x2e3c)).toBe(false);
  });
});
