import { beforeAll, describe, expect, it } from "vitest";
import { Driver } from "../wasm/dacctl_wasm.js";
import { MockFiioLink } from "../src/mocks/fiio.ts";
import { ADAPTER_HID, SIMULATORS as FIIO_SIMULATORS } from "../src/mocks/fiio.ts";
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

// fiio-adapter-hid. Expected frames are the official FiiO Control web app's (4.5.2); the simulators' replies
// are assumed (only the BTR19's follow a real BTR25). Nothing here is checked on these devices.
describe("Session with FiiO adapter-path models (BTR19, BTR15, QX13, QX11)", () => {
  function connect(modelId: string, link = FIIO_SIMULATORS[modelId].create() as MockFiioLink) {
    return { link, session: new Session(link, new Driver(modelId)) };
  }

  /** The frame inside a padded report. */
  const trimmed = (data: Uint8Array) => hex(data.slice(0, 8 + data[5]));
  const commands = (frames: Uint8Array[]) => frames.map((f) => [f[0] === 0xaa, f[4]]);
  const initReads = [[false, 0x1a], [false, 0x18], ...Array.from({ length: 10 }, () => [false, 0x15]), [false, 0x16], [false, 0x17]];

  it.each(["fiio.btr19", "fiio.btr15", "fiio.qx13", "fiio.qx11"])("%s: reads the EQ in frames padded to the output report length", async (modelId) => {
    const { link, session } = connect(modelId);
    expect(await session.init()).toBe(0);
    expect(link.sent.every((f) => f.length === 63)).toBe(true);
    expect(commands(link.sent)).toEqual(initReads);
    expect(hex(link.sent[0])).toBe(hex(Uint8Array.from([0xbb, 0x0b, 0x00, 0x00, 0x1a, 0x00, 0x84, 0xee, ...Array<number>(55).fill(0)])));
    expect(trimmed(link.sent[12])).toBe("BB 0B 00 0C 16 00 72 EE");
    expect(session.driver.eq()?.bands.length).toBe(10);
  });

  it("pads to whatever output report length the device's descriptor declares", async () => {
    const { link, session } = connect("fiio.qx11", new MockFiioLink({ ...ADAPTER_HID, outputReportLength: 64 }));
    await session.init();
    expect(link.sent.map((f) => f.length)).toEqual(link.sent.map(() => 64));
  });

  it("BTR19: confirms writes by their echo, resends a dropped one, and does not save", async () => {
    const { link, session } = connect("fiio.btr19");
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[5] = { ...eq.bands[5], gainDb: -6 };
    const before = link.sent.length;
    link.dropWrites = 1;
    await session.setEq(eq);
    const writes = link.sent.slice(before).filter((f) => f[0] === 0xaa);
    expect(writes.map((f) => [f[4], f[6]])).toEqual([[0x15, 0], ...Array.from({ length: 10 }, (_, i) => [0x15, i]), [0x17, 0]]);
    expect(writes.every((f) => f.length === 63)).toBe(true);
    expect(link.bands[5].gain).toBe(-60);
    expect(link.saved).toEqual([]);
  }, 15_000);

  it("BTR19: turning the EQ on reads the EQ again, as the official app does", async () => {
    const { link, session } = connect("fiio.btr19");
    link.eqOn = 0;
    await session.init();
    const before = link.sent.length;
    await session.set("eq_enabled", 1);
    const sent = link.sent.slice(before);
    expect(trimmed(sent[0])).toBe(`AA 0A 00 0E 1A 01 01 ${hex(Uint8Array.of(crc([0xaa, 0x0a, 0x00, 0x0e, 0x1a, 0x01, 0x01])))} EE`);
    expect(commands(sent)).toEqual([[true, 0x1a], ...initReads]);
    expect(session.driver.value("eq_enabled")).toBe(1);
  }, 15_000);

  it.each(["fiio.btr15", "fiio.qx13"])("%s: stops after an EQ switch that reads off, and never writes it", async (modelId) => {
    const { link, session } = connect(modelId);
    link.eqOn = 0;
    expect(await session.init()).toBe(0);
    expect(link.sent.map(trimmed)).toEqual(["BB 0B 00 00 1A 00 84 EE"]);
    expect(session.driver.value("eq_enabled")).toBe(0);
    expect(session.driver.eq()).toBeUndefined();
    await expect(session.set("eq_preset", 0)).rejects.toThrow("the EQ is off on the device");
    await expect(session.set("eq_enabled", 1)).rejects.toThrow();
    expect(link.sent.length).toBe(1);
    expect(link.eqOn).toBe(0);
  });

  it.each([
    ["fiio.btr15", 0x07],
    ["fiio.qx13", 0xa0],
    ["fiio.qx11", 0xa0],
  ])("%s: an apply writes without waiting, reads back and saves the user preset last", async (modelId, preset) => {
    const { link, session } = connect(modelId);
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[0] = { freqHz: 100, q: 0.7, gainDb: 3.5, filter: "low_shelf" };
    eq.preampDb = -2.5;
    const before = link.sent.length;
    await session.setEq(eq);
    const sent = link.sent.slice(before);
    const writes = (cmd: number, n: number) => Array.from({ length: n }, () => [true, cmd]);
    expect(commands(sent)).toEqual([...writes(0x15, 10), [true, 0x17], ...Array.from({ length: 10 }, () => [false, 0x15]), [false, 0x17], [true, 0x19]]);
    const seq = before + 22;
    const save = [0xaa, 0x0a, seq >> 8, seq & 0xff, 0x19, 0x01, preset];
    expect(trimmed(sent[22])).toBe(hex(Uint8Array.from([...save, crc(save), 0xee])));
    expect(sent.every((f) => f.length === 63)).toBe(true);
    expect(link.saved).toEqual([preset]);
    expect(link.bands[0]).toEqual({ gain: 35, freq: 100, q: 70, type: 1 });
    expect(session.driver.eq()!.preampDb).toBe(-2.5);
  }, 15_000);

  it("BTR15: offers only peaking and shelf filters", async () => {
    const { session } = connect("fiio.btr15");
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[0] = { ...eq.bands[0], filter: "band_pass" };
    await expect(session.setEq(eq)).rejects.toThrow("band pass");
  });

  it("QX11: chooses a preset, then reads it back", async () => {
    const { link, session } = connect("fiio.qx11");
    await session.init();
    await session.set("eq_preset", 0x0a);
    expect(link.preset).toBe(0x0a);
    expect(session.driver.value("eq_preset")).toBe(0x0a);
    await expect(session.setEq(session.driver.eq()!)).rejects.toThrow("built-in");
  }, 15_000);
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
