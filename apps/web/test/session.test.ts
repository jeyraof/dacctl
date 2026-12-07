import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { type DeviceRequest, Driver, type Update } from "../wasm/dacctl_wasm.js";
import type { HidLink, InputListener } from "../src/link.ts";
import { MockHid8Link } from "../src/mocks/ibasso.ts";
import { hex, type LogEntry, Session, SessionError } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

// The runner, driven through simulated iBasso HID8 devices, and through stand-in drivers for rules no
// current model's frames show. Other brands' devices are in <brand>.test.ts.

beforeAll(initWasm);

function connect(model: "tonfa" | "elite") {
  const link = new MockHid8Link(model);
  const updates: Update[] = [];
  const session = new Session(link, new Driver(`ibasso.dc-${model}`), {
    onUpdates: (u) => updates.push(...u),
  });
  const sent = () => link.sent.map(hex);
  return { link, session, updates, sent };
}

describe("Session", () => {
  it("runs the Tonfa init queries in order and learns every setting", async () => {
    const { session, sent } = connect("tonfa");
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([
      "58 F1 0E 00 00 00 00 00",
      "59 21 DE 00 00 00 00 00",
      "42 11 EE 00 00 00 00 00",
      "60 31 CE 00 00 00 00 00",
      "61 41 BE 00 00 00 00 00",
    ]);
    const d = session.driver;
    expect(d.firmware).toBe("1.3.0A");
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("volume"), d.value("balance"), d.value("screen_timeout")]).toEqual([40, 0, 2]);
  });

  it("runs the Elite init queries", async () => {
    const { session, sent } = connect("elite");
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual(["58 F1 0E 00 00 00 00 00", "59 21 DE 00 00 00 00 00", "62 31 CE 00 00 00 00 00"]);
    expect(session.driver.value("dsd_filter")).toBe(1);
    expect(session.driver.value("pcm_dsd_volume_match")).toBe(1);
  });

  it("writes a group with the other fields preserved", async () => {
    const { link, session, sent } = connect("tonfa");
    await session.init();
    await session.set("gain", 1);
    expect(sent().at(-1)).toBe("19 30 CF 00 00 0A 01 00");
    await new Promise((r) => setTimeout(r, 10));
    expect(link.groups[0x30]).toEqual([0, 10, 1, 0]);
  });

  it("queues writes behind init and collapses repeated writes to the last value", async () => {
    const { link, session, sent } = connect("tonfa");
    const init = session.init();
    const writes = [10, 20, 30].map((v) => session.set("volume", v));
    await Promise.all([init, ...writes]);
    expect(sent().slice(5)).toEqual(["01 10 EF 1E 1E 00 00 00"]);
    await new Promise((r) => setTimeout(r, 10));
    expect(link.volume).toBe(30);
  });

  it("resends an unanswered query once", async () => {
    const { link, session, sent } = connect("elite");
    link.dropReplies = 1;
    expect(await session.init()).toBe(0);
    expect(sent().slice(0, 2)).toEqual(["58 F1 0E 00 00 00 00 00", "58 F1 0E 00 00 00 00 00"]);
  });

  it("moves on when a query never gets a reply, and refuses writes to that group", async () => {
    const { link, session, sent } = connect("elite");
    link.ignoredCommands.add(0x62);
    expect(await session.init()).toBe(1);
    expect(sent().filter((f) => f.startsWith("62 "))).toHaveLength(2);
    expect(session.driver.value("digital_filter")).toBe(0);
    expect(session.driver.value("pcm_trim")).toBeUndefined();
    await expect(session.set("pcm_trim", 1)).rejects.toThrow(/not known yet/);
    expect(sent()).toHaveLength(4);
  });

  it("applies unsolicited reports from the device", async () => {
    const { link, session, updates } = connect("tonfa");
    await session.init();
    updates.length = 0;
    link.turnKnob(55);
    expect(updates).toEqual([{ type: "setting", key: "volume", value: 55 }]);
    expect(session.driver.value("volume")).toBe(55);
  });

  it("rejects invalid values without sending anything", async () => {
    const { session, sent } = connect("tonfa");
    await session.init();
    await expect(session.set("balance", 11)).rejects.toThrow(/not a valid value/);
    await expect(session.set("dsd_filter", 0)).rejects.toThrow(/no `dsd_filter` setting/);
    expect(sent()).toHaveLength(5);
  });

  it("stops after close", async () => {
    const { session } = connect("tonfa");
    await session.init();
    await session.close();
    await expect(session.set("volume", 10)).rejects.toThrow(/disconnected/);
  });

  it("fails with a SessionError the UI can word in its language, keeping the log's English", async () => {
    const { session } = connect("tonfa");
    await session.close();
    const error = await session.set("volume", 10).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(SessionError);
    expect(error).toMatchObject({ code: "disconnected", message: "device is disconnected" });
    expect(new SessionError("noReply", "42 11 EE")).toMatchObject({ code: "noReply", bytes: "42 11 EE", message: "no reply to 42 11 EE" });
  });
});

/** A fire-and-forget request, as a driver builds it. */
function stubRequest(data: number[], padToReportSize = false): DeviceRequest {
  return {
    reportId: 7,
    data: Uint8Array.from(data),
    padToReportSize,
    expectsReply: false,
    timeoutMs: 0,
    retries: 0,
    settleMs: 0,
    isReply: () => false,
  } as unknown as DeviceRequest;
}

/**
 * A request whose reply is feature report `reportId` starting with `first`, as a driver builds it: it drops
 * the report id WebHID puts first, as the core's `featureData` does.
 */
function featureRequest(data: number[], reportId: number, first: number, { timeoutMs = 100, retries = 0 } = {}): DeviceRequest {
  return {
    reportId: 7,
    data: Uint8Array.from(data),
    padToReportSize: false,
    expectsReply: true,
    timeoutMs,
    retries,
    settleMs: 0,
    featureReportId: reportId,
    featureData: (id: number, raw: Uint8Array) => (raw[0] === id ? raw.slice(1) : raw),
    isReply: (id: number, report: Uint8Array) => id === reportId && report[0] === first,
  } as unknown as DeviceRequest;
}

/** A link that records what it sends and declares a 16-byte output report 7. */
function stubLink() {
  const sent: number[][] = [];
  const link: HidLink = {
    sendReport: async (_reportId, data) => void sent.push(Array.from(data)),
    onInput: () => () => undefined,
    outputReportLength: (reportId) => (reportId === 7 ? 16 : null),
    close: async () => undefined,
  };
  return { link, sent };
}

describe("Session rules", () => {
  it("pads requests marked padToReportSize to the output report length, and logs what it sent", async () => {
    const { link, sent } = stubLink();
    const driver = {
      initRequests: () => [stubRequest([1, 2, 3], true), stubRequest([4, 5])],
      takeRequests: () => [],
      keepalive: () => undefined,
    } as unknown as Driver;
    const log: LogEntry[] = [];
    await new Session(link, driver, { onLog: (e) => log.push(e) }).init();
    expect(sent).toEqual([[1, 2, 3, ...Array<number>(13).fill(0)], [4, 5]]);
    expect(log.filter((e) => e.kind === "tx").map((e) => e.text)).toEqual([`07: 01 02 03${" 00".repeat(13)}`, "07: 04 05"]);
  });

  it("reads a feature report for the reply, without its report id, and gives every read to the driver and the log", async () => {
    // The reply to frame [0x0a] is a feature report 5 starting with 0xaa; the device has it on the second read.
    const reads = [Uint8Array.of(5, 0x00, 0x00), Uint8Array.of(5, 0xaa, 0x01)];
    const { link, sent } = stubLink();
    const featureReads: number[] = [];
    link.receiveFeatureReport = async (reportId) => {
      featureReads.push(reportId);
      return reads.shift() ?? Uint8Array.of(5, 0x00);
    };
    const inputs: string[] = [];
    const driver = {
      initRequests: () => [featureRequest([0x0a], 5, 0xaa)],
      takeRequests: () => [],
      handleInput: (reportId: number, data: Uint8Array) => (inputs.push(`${reportId}: ${hex(data)}`), []),
      keepalive: () => undefined,
    } as unknown as Driver;
    const log: LogEntry[] = [];
    expect(await new Session(link, driver, { onLog: (e) => log.push(e) }).init()).toBe(0);
    expect(sent).toEqual([[0x0a]]);
    expect(featureReads).toEqual([5, 5]);
    expect(inputs).toEqual(["5: 00 00", "5: AA 01"]);
    expect(log.filter((e) => e.kind === "rx").map((e) => e.text)).toEqual(["05: 00 00 (feature report)", "05: AA 01 (feature report)"]);
  });

  it("resends a request whose feature report never becomes the reply, then gives up", async () => {
    const { link, sent } = stubLink();
    link.receiveFeatureReport = async () => Uint8Array.of(5, 0x00);
    const driver = {
      initRequests: () => [featureRequest([0x0a], 5, 0xaa, { timeoutMs: 30, retries: 1 })],
      takeRequests: () => [],
      handleInput: () => [],
      keepalive: () => undefined,
    } as unknown as Driver;
    expect(await new Session(link, driver).init()).toBe(1);
    expect(sent).toEqual([[0x0a], [0x0a]]);
  });

  it("fails a feature reply on a link that cannot read feature reports", async () => {
    const { link } = stubLink();
    const driver = {
      initRequests: () => [featureRequest([0x0a], 5, 0xaa)],
      takeRequests: () => [],
      handleInput: () => [],
      keepalive: () => undefined,
    } as unknown as Driver;
    await expect(new Session(link, driver).init()).rejects.toThrow(/cannot read feature reports/);
  });

  describe("routine traffic in the log", () => {
    afterEach(() => void vi.useRealTimers());

    /** A session whose input is fed by hand, logging and recording what the driver gets. */
    function fed() {
      let input: InputListener = () => undefined;
      const link: HidLink = { ...stubLink().link, onInput: (listener) => ((input = listener), () => undefined) };
      const inputs: string[] = [];
      const driver = { handleInput: (reportId: number, data: Uint8Array) => (inputs.push(`${reportId}: ${hex(data)}`), []) } as unknown as Driver;
      const log: LogEntry[] = [];
      const session = new Session(link, driver, { onLog: (e) => log.push(e) });
      return { session, inputs, log, feed: (reportId: number, ...bytes: number[]) => input(reportId, Uint8Array.from(bytes)) };
    }

    it("logs the first of identical all-zero reports in a row and counts the rest, and gives every one to the driver", async () => {
      const { session, inputs, log, feed } = fed();
      for (let i = 0; i < 5; i++) feed(0, 0, 0, 0, 0);
      feed(0, 1, 2);
      feed(0, 0, 0, 0, 0);
      feed(0, 0, 0, 0, 0);
      // Another report id, or another length: another run.
      feed(1, 0, 0, 0, 0);
      feed(0, 0, 0, 0);
      feed(0, 0, 0, 0);
      await session.close();
      expect(log.map((e) => `${e.kind} ${e.text}`)).toEqual([
        "rx 00 00 00 00",
        "rx (4 more all-zero reports)",
        "rx 01 02",
        "rx 00 00 00 00",
        "rx (1 more all-zero report)",
        "rx 01: 00 00 00 00",
        "rx 00 00 00",
        "rx (1 more all-zero report)",
      ]);
      expect(inputs).toHaveLength(11);
    });

    it("sums up a run that goes on every 30 s", async () => {
      vi.useFakeTimers();
      const { session, log, feed } = fed();
      feed(0, 0, 0);
      feed(0, 0, 0);
      await vi.advanceTimersByTimeAsync(29_999);
      feed(0, 0, 0);
      expect(log.map((e) => e.text)).toEqual(["00 00"]);
      await vi.advanceTimersByTimeAsync(1);
      feed(0, 0, 0);
      expect(log.map((e) => e.text)).toEqual(["00 00", "(3 more all-zero reports)"]);
      feed(0, 0, 0);
      await session.close();
      expect(log.map((e) => e.text).at(-1)).toBe("(1 more all-zero report)");
    });

    /**
     * A device that sends an all-zero report every 16 ms and answers each keepalive (`09`) 20 ms later with the
     * next of `replies` (`null`: no answer; the last one repeats). The driver's keepalive goes out every second.
     */
    function idle(replies: (number[] | null)[]) {
      vi.useFakeTimers();
      const { link, sent } = stubLink();
      let input: InputListener = () => undefined;
      link.onInput = (listener) => ((input = listener), () => undefined);
      const emit = (bytes: number[]) => input(0, Uint8Array.from(bytes));
      const filler = setInterval(() => emit([0, 0]), 16);
      link.sendReport = async (_reportId, data) => {
        sent.push(Array.from(data));
        if (data[0] !== 9) return;
        const reply = replies.length > 1 ? replies.shift()! : replies[0];
        if (reply) setTimeout(() => emit(reply), 20);
      };
      link.close = async () => clearInterval(filler);
      const inputs: string[] = [];
      const driver = {
        initRequests: () => [],
        takeRequests: () => [],
        keepalive: () => ({ intervalMs: 1000, requests: () => [stubRequest([9])], free: () => undefined }),
        set: () => [stubRequest([0xb])],
        handleInput: (_reportId: number, data: Uint8Array) => (inputs.push(hex(data)), []),
      } as unknown as Driver;
      const log: LogEntry[] = [];
      const session = new Session(link, driver, { onLog: (e) => log.push(e) });
      const lines = () => log.map((e) => `${e.kind} ${e.text}`);
      return { session, sent, inputs, log, lines, emit };
    }

    it("logs the first keepalive exchange and counts the ones that repeat it, without breaking the zero run", async () => {
      const { session, sent, inputs, lines } = idle([[0x19]]);
      await session.init();
      await vi.advanceTimersByTimeAsync(3_500);
      // The first exchange in full; the next two counted, with the zero reports around them.
      expect(lines()).toEqual(["rx 00 00", "rx (61 more all-zero reports)", "tx 07: 09", "rx 00 00", "rx 19", "rx 00 00"]);
      expect(sent).toHaveLength(3);
      await vi.advanceTimersByTimeAsync(30_000);
      // About 30 s after the last line: the keepalives at 2–31 s and the zero reports since.
      expect(lines().slice(6)).toEqual([expect.stringMatching(/^rx \(30 keepalives with the same reply, \d+ more all-zero reports\)$/)]);
      await session.close();
      expect(lines().at(-1)).toMatch(/^rx \(2 keepalives with the same reply, \d+ more all-zero reports\)$/);
      // Every report went to the driver: the 33 keepalive replies (1 logged, 32 counted), and every zero report.
      const counted = lines().flatMap((l) => [...l.matchAll(/(\d+) more all-zero reports?/g)].map((m) => Number(m[1])));
      const logged = lines().filter((l) => l === "rx 00 00").length;
      expect(inputs.filter((i) => i === "00 00")).toHaveLength(logged + counted.reduce((a, b) => a + b, 0));
      expect(inputs.filter((i) => i === "19")).toHaveLength(33);
    });

    it("logs in full a keepalive whose reply differs, at the time it was sent, then counts repeats of the new one", async () => {
      const { session, log, lines } = idle([[0x19], [0x19], [0x29]]);
      await session.init();
      await vi.advanceTimersByTimeAsync(4_100);
      const from = lines().indexOf("rx 19") + 1;
      expect(lines().slice(from)).toEqual([
        "rx 00 00",
        expect.stringMatching(/^rx \(1 keepalive with the same reply, \d+ more all-zero reports\)$/),
        "tx 07: 09",
        "rx 29",
        "rx 00 00",
      ]);
      const tx = log.filter((e) => e.kind === "tx");
      expect(tx.at(-1)!.time).toBe(log.find((e) => e.text === "29")!.time - 20);
      await session.close();
    });

    it("logs in full a keepalive that gets no reply within the interval, and the next exchange that differs from that", async () => {
      const { session, lines } = idle([[0x19], [0x19], null, [0x19]]);
      await session.init();
      await vi.advanceTimersByTimeAsync(4_100);
      const from = lines().indexOf("rx 19") + 1;
      expect(lines().slice(from)).toEqual([
        "rx 00 00",
        expect.stringMatching(/^rx \(1 keepalive with the same reply, \d+ more all-zero reports\)$/),
        "tx 07: 09",
        "info no reply to the keepalive within 1000 ms",
        "rx 00 00",
        expect.stringMatching(/^rx \(\d+ more all-zero reports?\)$/),
        "tx 07: 09",
        "rx 19",
        "rx 00 00",
      ]);
      await session.close();
    });

    /**
     * A device whose keepalive is two requests (`09`, then `0A`): it echoes the first (`19`) and answers the
     * second with a two-report state (`21 <sequence>`, `22 <level>`), its sequence counting up on every answer,
     * as a TOPPING DX1 II answers its microphone read. The driver tells the log to compare `21` reports without
     * the sequence (`logKey`).
     */
    function polled() {
      vi.useFakeTimers();
      const { link, sent } = stubLink();
      let input: InputListener = () => undefined;
      link.onInput = (listener) => ((input = listener), () => undefined);
      const emit = (bytes: number[]) => input(0, Uint8Array.from(bytes));
      const filler = setInterval(() => emit([0, 0]), 16);
      const device = { sequence: 1, level: 30 };
      link.sendReport = async (_reportId, data) => {
        sent.push(Array.from(data));
        if (data[0] === 9) setTimeout(() => emit([0x19]), 20);
        if (data[0] === 0x0a) {
          const state = [
            [0x21, device.sequence++],
            [0x22, device.level],
          ];
          state.forEach((report, i) => setTimeout(() => emit(report), 40 + 16 * i));
        }
      };
      link.close = async () => clearInterval(filler);
      const driver = {
        initRequests: () => [],
        takeRequests: () => [],
        keepalive: () => ({ intervalMs: 1000, requests: () => [stubRequest([9]), stubRequest([0x0a])], free: () => undefined }),
        handleInput: () => [],
        logKey: (_reportId: number, data: Uint8Array) => (data[0] === 0x21 ? Uint8Array.of(0x21, 0) : undefined),
      } as unknown as Driver;
      const log: LogEntry[] = [];
      const session = new Session(link, driver, { onLog: (e) => log.push(e) });
      const lines = () => log.map((e) => `${e.kind} ${e.text}`);
      return { session, device, lines };
    }

    it("counts keepalive ticks of several requests and replies that repeat, without what changes on its own", async () => {
      const { session, device, lines } = polled();
      await session.init();
      await vi.advanceTimersByTimeAsync(1_500);
      // The first tick in full: both requests, the echo and the two-report state.
      const first = lines().filter((l) => l !== "rx 00 00" && !l.includes("all-zero"));
      expect(first).toEqual(["tx 07: 09", "tx 07: 0A", "rx 19", "rx 21 01", "rx 22 1E"]);
      // A minute of ticks whose state differs only in its sequence: the log stays still but for the summaries.
      const before = lines().length;
      await vi.advanceTimersByTimeAsync(60_000);
      const idle = lines().slice(before);
      expect(idle.length).toBeLessThanOrEqual(3);
      expect(idle.every((l) => /^rx \(\d+ keepalives with the same reply(, \d+ more all-zero reports)?\)$/.test(l))).toBe(true);
      // A real change (the level) is logged in full, held lines at their own times, then counted again.
      device.level = 31;
      await vi.advanceTimersByTimeAsync(1_000);
      const changed = lines().filter((l) => !l.includes("all-zero") && !l.includes("keepalives with") && l !== "rx 00 00");
      expect(changed.slice(-5)).toEqual(["tx 07: 09", "tx 07: 0A", "rx 19", expect.stringMatching(/^rx 21 [0-9A-F]{2}$/), "rx 22 1F"]);
      const after = lines().length;
      await vi.advanceTimersByTimeAsync(5_000);
      expect(lines().slice(after).filter((l) => l.startsWith("tx"))).toEqual([]);
      await session.close();
    });

    it("logs any other request and any other report in full", async () => {
      const { session, lines, emit } = idle([[0x19]]);
      await session.init();
      await vi.advanceTimersByTimeAsync(2_500);
      const before = lines().length;
      await session.set("volume", 1);
      emit([0x33, 0x01]);
      await vi.advanceTimersByTimeAsync(1_000);
      expect(lines().slice(before)).toEqual([
        expect.stringMatching(/^rx \(1 keepalive with the same reply, \d+ more all-zero reports\)$/),
        "info set volume = 1",
        "tx 07: 0B",
        "rx 33 01",
        "rx 00 00",
      ]);
      await session.close();
    });
  });

  it("sends what the driver asks for after each request of a change, before the rest", async () => {
    const { link, sent } = stubLink();
    const followUps = [[stubRequest([0xc])]];
    const driver = {
      set: () => [stubRequest([0xa]), stubRequest([0xb])],
      takeRequests: () => followUps.shift() ?? [],
    } as unknown as Driver;
    await new Session(link, driver).set("eq_enabled", 1);
    expect(sent).toEqual([[0xa], [0xc], [0xb]]);
  });

  describe("keepalive", () => {
    afterEach(() => void vi.useRealTimers());

    /** A keepalive as the wasm driver returns it. */
    const keepalive = (data: number[]) => ({ intervalMs: 1000, requests: () => [stubRequest(data)], free: () => undefined });

    it("sends the driver's keepalive at its interval once init is done, asking again each time", async () => {
      vi.useFakeTimers();
      const { link, sent } = stubLink();
      let ticks = 2;
      const driver = {
        initRequests: () => [stubRequest([1])],
        takeRequests: () => [],
        // Asked once after init, then at each tick; nothing after the second ask.
        keepalive: () => (ticks-- > 0 ? keepalive([9]) : undefined),
      } as unknown as Driver;
      await new Session(link, driver).init();
      expect(sent).toEqual([[1]]);
      await vi.advanceTimersByTimeAsync(999);
      expect(sent).toEqual([[1]]);
      await vi.advanceTimersByTimeAsync(1);
      expect(sent).toEqual([[1], [9]]);
      await vi.advanceTimersByTimeAsync(5000);
      expect(sent).toEqual([[1], [9]]);
    });

    it("sends what the driver queued after a keepalive, and stops when closed", async () => {
      vi.useFakeTimers();
      const { link, sent } = stubLink();
      const queued = [[stubRequest([7])]];
      const driver = {
        initRequests: () => [],
        takeRequests: () => queued.shift() ?? [],
        keepalive: () => keepalive([9]),
      } as unknown as Driver;
      const session = new Session(link, driver);
      await session.init();
      await vi.advanceTimersByTimeAsync(2000);
      expect(sent).toEqual([[9], [7], [9]]);
      await session.close();
      await vi.advanceTimersByTimeAsync(5000);
      expect(sent).toHaveLength(3);
    });

    it("reads a keepalive's feature-report reply in the queue, before a change queued behind it", async () => {
      vi.useFakeTimers();
      const { link, sent } = stubLink();
      const featureReads: number[] = [];
      link.receiveFeatureReport = async (reportId) => {
        featureReads.push(reportId);
        return Uint8Array.of(5, 0xaa);
      };
      const driver = {
        initRequests: () => [],
        takeRequests: () => [],
        handleInput: () => [],
        set: () => [stubRequest([0xb])],
        keepalive: () => ({ intervalMs: 1000, requests: () => [featureRequest([0x0a], 5, 0xaa)], free: () => undefined }),
      } as unknown as Driver;
      const session = new Session(link, driver);
      await session.init();
      await vi.advanceTimersByTimeAsync(1000);
      await session.set("volume", 1);
      expect(sent).toEqual([[0x0a], [0x0b]]);
      expect(featureReads).toEqual([5]);
      await session.close();
    });
  });
});
