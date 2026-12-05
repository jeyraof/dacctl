import { beforeAll, describe, expect, it } from "vitest";
import { Driver } from "../wasm/dacctl_wasm.js";
import { MockFiioLink, SIMULATORS } from "../src/mocks/fiio.ts";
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

// fiio-desktop-legacy
// Frames as the official app 4.5.2 sends them to these models (not checked on any of them); the simulators'
// replies are assumed (src/mocks/fiio.ts). They wait 200 ms after every frame, so the tests run concurrently.
describe.concurrent("Session with a FiiO desktop model (K13, K13 R2R, BR15 R2R, AIR AMP; unverified)", () => {
  const MODELS = ["fiio.k13", "fiio.k13-r2r", "fiio.br15-r2r", "fiio.air-amp"];

  /** The model's registered simulator (`?demo=<model id>`) and a session with it. */
  function connect(modelId: string) {
    const link = SIMULATORS[modelId].create() as MockFiioLink;
    const session = new Session(link, new Driver(modelId));
    return { link, session };
  }

  /** A frame as the official app builds it, unpadded. */
  function official(head: [number, number], seq: number, cmd: number, payload: number[] = []): string {
    const body = [...head, seq >> 8, seq & 0xff, cmd, payload.length, ...payload];
    return hex(Uint8Array.from([...body, crc(body), 0xee]));
  }

  /** Command of each frame, `w` for writes, with the band for band frames. */
  const commands = (frames: Uint8Array[]) => frames.map((f) => `${f[0] === 0xaa ? "w" : "r"}${f[4].toString(16)}${f[4] === 0x15 ? `.${f[6]}` : ""}`);
  const bands = (head: "r" | "w") => [...Array(10).keys()].map((i) => `${head}15.${i}`);
  const eqReads = ["r18", ...bands("r"), "r16", "r17"];

  it.each(MODELS)("%s: reads the switch, then the EQ, in frames of their own length", async (modelId) => {
    const { link, session } = connect(modelId);
    expect(await session.init()).toBe(0);
    expect(commands(link.sent)).toEqual(["r1a", ...eqReads]);
    expect(link.sent.map((f) => f.length)).toEqual([8, 8, ...Array<number>(10).fill(9), 8, 8]);
    expect(link.sent.map((f) => hex(f))).toEqual([
      "BB 0B 00 00 1A 00 84 EE",
      official([0xbb, 0x0b], 1, 0x18),
      ...[...Array(10).keys()].map((i) => official([0xbb, 0x0b], 2 + i, 0x15, [i])),
      official([0xbb, 0x0b], 12, 0x16),
      official([0xbb, 0x0b], 13, 0x17),
    ]);
    expect([session.driver.value("eq_enabled"), session.driver.value("eq_preset")]).toEqual([1, 0xa0]);
    expect(session.driver.eq()!.bands.map((b) => [b.freqHz, b.q, b.gainDb, b.filter])[0]).toEqual([32, 1, 0, "peaking"]);
  });

  it.each(MODELS)("%s: switches the EQ, chooses presets, applies and saves last", async (modelId) => {
    const { link, session } = connect(modelId);
    await session.init();
    let before = link.sent.length;
    await session.set("eq_enabled", 0);
    expect(link.sent.slice(before).map((f) => hex(f))).toEqual([official([0xaa, 0x0a], 14, 0x1a, [0]), official([0xbb, 0x0b], 15, 0x1a)]);
    expect(link.eqOn).toBe(0);
    await expect(session.set("eq_preset", 0xa1)).rejects.toThrow("turn the EQ on");

    // Turning the EQ on reads the whole EQ again, as the official app does.
    before = link.sent.length;
    await session.set("eq_enabled", 1);
    expect(commands(link.sent.slice(before))).toEqual(["w1a", "r1a", ...eqReads]);
    expect(hex(link.sent[before])).toBe(official([0xaa, 0x0a], 16, 0x1a, [1]));

    before = link.sent.length;
    await session.set("eq_preset", 0xf0);
    expect(commands(link.sent.slice(before))).toEqual(["w16", "r16", ...bands("r"), "r17"]);
    expect(hex(link.sent[before])).toBe(official([0xaa, 0x0a], before, 0x16, [0xf0]));
    expect([link.preset, session.driver.value("eq_preset")]).toEqual([0xf0, 0xf0]);
    await expect(session.setEq(session.driver.eq()!)).rejects.toThrow("built-in");

    await session.set("eq_preset", 0xa1);
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 1000, q: 1.41, gainDb: -3.5, filter: "low_shelf" };
    eq.preampDb = -6;
    before = link.sent.length;
    await session.setEq(eq);
    const applied = link.sent.slice(before);
    expect(commands(applied)).toEqual([...bands("w"), "w17", ...bands("r"), "r17", "w19"]);
    expect(hex(applied[2])).toBe(official([0xaa, 0x0a], before + 2, 0x15, [2, 0xff, 0xdd, 0x03, 0xe8, 0x00, 0x8d, 0x01]));
    expect(hex(applied[10])).toBe(official([0xaa, 0x0a], before + 10, 0x17, [0xff, 0xc4]));
    expect(hex(applied[22])).toBe(official([0xaa, 0x0a], before + 22, 0x19, [0xa1]));
    expect(link.saved).toEqual([0xa1]);
    expect(link.bands[2]).toEqual({ gain: -35, freq: 1000, q: 141, type: 1 });
    expect(session.driver.eq()!.bands[2]).toEqual(eq.bands[2]);
    // Nothing but the EQ commands, never a band count write, always report 7 and unpadded.
    expect(link.sent.every((f) => [0x1a, 0x18, 0x15, 0x16, 0x17, 0x19].includes(f[4]) && f.length === 8 + f[5])).toBe(true);
    expect(link.sent.some((f) => f[0] === 0xaa && f[4] === 0x18)).toBe(false);
  }, 40_000);

  it("refuses a band pass filter on the BR15 R2R before sending anything", async () => {
    const { link, session } = connect("fiio.br15-r2r");
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[4] = { ...eq.bands[4], filter: "band_pass" };
    const before = link.sent.length;
    await expect(session.setEq(eq)).rejects.toThrow("band pass");
    expect(link.sent.length).toBe(before);
  });

  it("refuses the AIR AMP a preset its official table does not have", async () => {
    const { link, session } = connect("fiio.air-amp");
    await session.init();
    const before = link.sent.length;
    await expect(session.set("eq_preset", 7)).rejects.toThrow("not a valid value");
    expect(link.sent.length).toBe(before);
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
