import { beforeAll, describe, expect, it } from "vitest";
import { Driver } from "../wasm/dacctl_wasm.js";
import { MockFiioLink } from "../src/mocks/fiio.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

describe("Session with a FiiO device (BTR25)", () => {
  function connectFiio() {
    const link = new MockFiioLink();
    const session = new Session(link, new Driver("fiio.btr25"));
    return { link, session };
  }

  it("reads each EQ band right after the band count, numbering frames in send order", async () => {
    const { link, session } = connectFiio();
    expect(await session.init()).toBe(0);
    const sent = link.sent.map((frame) => [frame[4], frame[5] === 1 ? frame[6] : undefined]);
    expect(sent).toEqual([[0x1a, undefined], [0x18, undefined], ...link.bands.map((_, i) => [0x15, i]), [0x16, undefined], [0x17, undefined]]);
    expect(link.sent.map((frame) => (frame[2] << 8) | frame[3])).toEqual(link.sent.map((_, i) => i));
    expect([session.driver.value("eq_enabled"), session.driver.value("eq_preset")]).toEqual([0, 0xa9]);
  });

  it("turns the EQ on and reads it back", async () => {
    const { link, session } = connectFiio();
    await session.init();
    const before = link.sent.length;
    await session.set("eq_enabled", 1);
    expect(link.sent.slice(before).map((f) => hex(f.slice(0, 8)))).toEqual([
      `AA 0A 00 0E 1A 01 01 ${hex(Uint8Array.of(crc([0xaa, 0x0a, 0x00, 0x0e, 0x1a, 0x01, 0x01])))}`,
      `BB 0B 00 0F 1A 00 ${hex(Uint8Array.of(crc([0xbb, 0x0b, 0x00, 0x0f, 0x1a, 0x00])))} EE`,
    ]);
    expect(link.eqOn).toBe(1);
    expect(session.driver.value("eq_enabled")).toBe(1);
  });

  it("applies an EQ to the selected user preset and reads it back", async () => {
    const { link, session } = connectFiio();
    await session.init();
    await session.set("eq_enabled", 1);
    const eq = session.driver.eq()!;
    eq.bands[0] = { freqHz: 100, q: 0.7, gainDb: 3.5, filter: "low_shelf" };
    eq.preampDb = -2.5;
    await session.setEq(eq);
    expect(link.bands[0]).toEqual({ gain: 35, freq: 100, q: 70, type: 1 });
    expect(link.globalGain).toBe(-25);
    const read = session.driver.eq()!;
    expect(read.bands[0]).toEqual({ freqHz: 100, q: 0.7, gainDb: 3.5, filter: "low_shelf" });
    expect(read.preampDb).toBe(-2.5);
  }, 15_000);

  it("resends a write the device dropped, as a real BTR25 once did", async () => {
    const { link, session } = connectFiio();
    await session.init();
    await session.set("eq_enabled", 1);
    const eq = session.driver.eq()!;
    eq.bands[5] = { ...eq.bands[5], gainDb: -6 };
    const sentBefore = link.sent.length;
    link.dropWrites = 1;
    await session.setEq(eq);
    // The first band write was dropped and went out twice.
    const writes = link.sent.slice(sentBefore).filter((f) => f[0] === 0xaa && f[4] === 0x15);
    expect(writes.map((f) => f[6])).toEqual([0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(link.bands[5].gain).toBe(-60);
    expect(session.driver.eq()!.bands[5].gainDb).toBe(-6);
  }, 15_000);

  it("refuses to edit a built-in preset", async () => {
    const { session } = connectFiio();
    await session.init();
    await session.set("eq_enabled", 1);
    await session.set("eq_preset", 0x02);
    expect(session.driver.eq()!.preampDb).toBe(-6);
    await expect(session.setEq(session.driver.eq()!)).rejects.toThrow("built-in");
  }, 15_000);

  it("refuses a preset change while the EQ is off, and changes it once on", async () => {
    const { link, session } = connectFiio();
    await session.init();
    await expect(session.set("eq_preset", 0xa0)).rejects.toThrow("turn the EQ on");
    await session.set("eq_enabled", 1);
    await session.set("eq_preset", 0xa0);
    expect(link.preset).toBe(0xa0);
    expect(session.driver.value("eq_preset")).toBe(0xa0);
  }, 15_000);
});

describe("FiiO simulator options", () => {
  /** A read or write frame as the official app builds it, unpadded. */
  function frame(head: [number, number], seq: number, cmd: number, payload: number[] = []): Uint8Array<ArrayBuffer> {
    const body = [...head, seq >> 8, seq & 0xff, cmd, payload.length, ...payload];
    return Uint8Array.from([...body, crc(body), 0xee]);
  }

  /** Sends one frame and returns the reports the simulator sends back. */
  async function exchange(link: MockFiioLink, reportId: number, data: Uint8Array<ArrayBuffer>) {
    const received: { reportId: number; data: Uint8Array }[] = [];
    const stop = link.onInput((id, d) => received.push({ reportId: id, data: d }));
    await link.sendReport(reportId, data);
    await new Promise((r) => setTimeout(r, 10));
    stop();
    return received;
  }

  const trimmed = (data: Uint8Array) => hex(data.slice(0, 8 + data[5]));

  it("answers like a KA15: the request's sequence number and a valid CRC, unpadded frames only", async () => {
    const link = new MockFiioLink({ padded: false, replyStyle: "echoSeq", hasSwitch: false, eqOn: 1, preset: 9, bandQ: 100 });
    const [reply] = await exchange(link, 7, frame([0xbb, 0x0b], 0x3f, 0x16));
    // A real KA15's reply to this read (devicePEQ capture, 2026-05-03).
    expect(trimmed(reply.data)).toBe("BB 0B 00 3F 16 01 09 DC EE");
    expect(reply.data.length).toBe(63);
    // The echo a real KA15 sent for this write (same capture), here at the request's sequence number.
    const [echo] = await exchange(link, 7, frame([0xaa, 0x0a], 0x5a, 0x17, [0, 0]));
    expect(trimmed(echo.data)).toBe("AA 0A 00 5A 17 02 00 00 C4 EE");
    await expect(link.sendReport(7, Uint8Array.from([...frame([0xbb, 0x0b], 1, 0x18), ...Array<number>(55).fill(0)]))).rejects.toThrow("unpadded");
  });

  it("answers like a KA17: report 1, 32-byte input reports, no write echo", async () => {
    const link = new MockFiioLink({ reportId: 0x01, inputLength: 32, padded: false, echoWrites: false, hasSwitch: false, eqOn: 1, preset: 4 });
    const [reply] = await exchange(link, 1, frame([0xbb, 0x0b], 0, 0x18));
    // A real KA17's band count reply (devicePEQ capture, 2026-05-03).
    expect([reply.reportId, reply.data.length, trimmed(reply.data)]).toEqual([1, 32, "BB 0B 00 00 18 01 0A 00 EE"]);
    expect(await exchange(link, 1, frame([0xaa, 0x0a], 1, 0x19, [4]))).toEqual([]);
    expect(link.saved).toEqual([4]);
    await expect(link.sendReport(7, frame([0xbb, 0x0b], 2, 0x18))).rejects.toThrow("report 0x1");
  });

  it("ignores switch writes without a switch, and presets it does not have", async () => {
    const link = new MockFiioLink({ hasSwitch: false, eqOn: 1, presetValues: [0, 0xa0] });
    const pad = (data: Uint8Array) => Uint8Array.from([...data, ...Array<number>(63 - data.length).fill(0)]);
    await exchange(link, 7, pad(frame([0xaa, 0x0a], 0, 0x1a, [0])));
    await exchange(link, 7, pad(frame([0xaa, 0x0a], 1, 0x16, [0x07])));
    expect([link.eqOn, link.preset]).toEqual([1, 0xa9]);
    await exchange(link, 7, pad(frame([0xaa, 0x0a], 2, 0x16, [0xa0])));
    expect(link.preset).toBe(0xa0);
  });

  it("answers only the switch while its EQ is off, if its reads need the EQ on", async () => {
    const link = new MockFiioLink({ padded: false, readsNeedOn: true, bands: 8 });
    expect(await exchange(link, 7, frame([0xbb, 0x0b], 0, 0x18))).toEqual([]);
    expect((await exchange(link, 7, frame([0xbb, 0x0b], 1, 0x1a))).map((r) => trimmed(r.data))).toEqual(["BB 0B 00 00 1A 01 00 00 EE"]);
    link.eqOn = 1;
    expect((await exchange(link, 7, frame([0xbb, 0x0b], 2, 0x18))).map((r) => trimmed(r.data))).toEqual(["BB 0B 00 00 18 01 08 00 EE"]);
    expect(link.outputReportLength(7)).toBe(63);
  });
});

/** CRC-8/MAXIM, to spell out expected frames. */
function crc(bytes: number[]): number {
  let c = 0;
  for (const byte of bytes) {
    c ^= byte;
    for (let i = 0; i < 8; i++) c = c & 1 ? (c >> 1) ^ 0x8c : c >> 1;
  }
  return c;
}
