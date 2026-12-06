import { beforeAll, describe, expect, it } from "vitest";
import { Driver, identify, identifyUnsupported, type Update, unsupportedModels } from "../wasm/dacctl_wasm.js";
import { ADAPTER_HID, MockFiioLink, SIMULATORS } from "../src/mocks/fiio.ts";
import { findSimulator } from "../src/mocks/index.ts";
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

/**
 * The official app's legacy path (KA17, KA15, BTR13, BTR17): unpadded frames, no EQ switch, writes not
 * awaited, "Save to device" (0x19) at the end of an apply. Expected frames are the official app's (FiiO
 * Control 4.5.2); nothing here was checked on a device.
 */
describe("Session with a FiiO legacy dongle", () => {
  function connect(modelId: string) {
    const link = findSimulator(modelId)!.create() as MockFiioLink;
    const session = new Session(link, new Driver(modelId));
    return { link, session };
  }

  /** A read or write frame as the official app builds it. */
  function official(head: [number, number], seq: number, cmd: number, payload: number[] = []): string {
    const body = [...head, seq >> 8, seq & 0xff, cmd, payload.length, ...payload];
    return hex(Uint8Array.from([...body, crc(body), 0xee]));
  }

  /** Command bytes sent, as `w15` for a band write and `r15` for a band read. */
  const commands = (frames: Uint8Array[]) => frames.map((f) => `${f[0] === 0xaa ? "w" : "r"}${f[4].toString(16)}`);
  const reads = (cmd: string, n: number) => Array<string>(n).fill(`r${cmd}`);

  it("KA17: reads in unpadded frames, changes preset, applies to USER2 and saves it last", async () => {
    const { link, session } = connect("fiio.ka17");
    expect(await session.init()).toBe(0);
    expect(commands(link.sent)).toEqual(["r18", ...reads("15", 10), "r16", "r17"]);
    expect(link.sent.every((f) => f.length === 8 + f[5])).toBe(true);
    expect(hex(link.sent[0])).toBe("BB 0B 00 00 18 00 15 EE");
    expect([session.driver.value("eq_preset"), session.driver.value("eq_enabled")]).toEqual([4, undefined]);

    let before = link.sent.length;
    await session.set("eq_preset", 8);
    expect(hex(link.sent[before])).toBe(official([0xaa, 0x0a], 13, 0x16, [8]));
    expect(commands(link.sent.slice(before))).toEqual(["w16", "r16", ...reads("15", 10), "r17"]);

    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 1000, q: 1.41, gainDb: -3.5, filter: "low_shelf" };
    eq.preampDb = -6;
    before = link.sent.length;
    await session.setEq(eq);
    const sent = link.sent.slice(before);
    expect(commands(sent)).toEqual([...Array<string>(10).fill("w15"), "w17", ...reads("15", 10), "r17", "w19"]);
    const seq = link.sent.length - sent.length;
    expect(hex(sent[2])).toBe(official([0xaa, 0x0a], seq + 2, 0x15, [2, 0xff, 0xdd, 0x03, 0xe8, 0x00, 0x8d, 0x01]));
    expect(hex(sent[10])).toBe(official([0xaa, 0x0a], seq + 10, 0x17, [0xff, 0xc4]));
    expect(hex(sent[22])).toBe(official([0xaa, 0x0a], seq + 22, 0x19, [8]));
    expect(link.saved).toEqual([8]);
    expect(link.bands[2]).toEqual({ gain: -35, freq: 1000, q: 141, type: 1 });
    expect(session.driver.eq()!.bands[2]).toEqual(eq.bands[2]);
  }, 25_000);

  it("KA15: ignores its write echoes and saves the selected user preset", async () => {
    const { link, session } = connect("fiio.ka15");
    expect(await session.init()).toBe(0);
    expect(session.driver.value("eq_preset")).toBe(9);
    const eq = session.driver.eq()!;
    eq.bands[0] = { ...eq.bands[0], gainDb: 4.2 };
    eq.preampDb = 3;
    await session.setEq(eq);
    expect(link.saved).toEqual([9]);
    expect(link.globalGain).toBe(30);
    expect(session.driver.eq()!.bands[0].gainDb).toBe(4.2);
    await session.set("eq_preset", 10);
    await expect(session.setEq(session.driver.eq()!)).rejects.toThrow("built-in");
    expect(link.saved).toEqual([9]);
  }, 15_000);

  it("BTR13: takes peaking filters only", async () => {
    const { link, session } = connect("fiio.btr13");
    await session.init();
    const eq = session.driver.eq()!;
    await expect(session.setEq({ ...eq, bands: eq.bands.map((b, i) => (i === 3 ? { ...b, filter: "low_shelf" } : b)) })).rejects.toThrow(
      "no low shelf filter",
    );
    eq.bands[3] = { ...eq.bands[3], gainDb: -2 };
    await session.setEq(eq);
    expect([link.bands[3].type, link.bands[3].gain, link.saved]).toEqual([0, -20, [7]]);
  }, 15_000);

  it("BTR17: reads the EQ switch once and never writes it", async () => {
    const { link, session } = connect("fiio.btr17");
    expect(await session.init()).toBe(0);
    expect(commands(link.sent)).toEqual(["r1a", "r18", ...reads("15", 10), "r16", "r17"]);
    expect(session.driver.value("eq_enabled")).toBeUndefined();
    await expect(session.set("eq_enabled", 0)).rejects.toThrow();
    await session.set("eq_preset", 0xa9);
    const eq = session.driver.eq()!;
    eq.bands[9] = { freqHz: 8000, q: 0.71, gainDb: -24, filter: "high_shelf" };
    await session.setEq(eq);
    expect(link.saved).toEqual([0xa9]);
    expect(link.sent.filter((f) => f[4] === 0x1a).map((f) => f[0])).toEqual([0xbb]);
    expect(link.eqOn).toBe(1);
  }, 15_000);
});

// Each test waits out the official 100 ms between frames, so these run side by side (with their own `expect`).
describe.concurrent("Session with the SNOWSKY and JadeAudio models (official legacy path, no EQ switch)", () => {
  /** Each model's registered simulator and what the official app (4.5.2) has for it. Not checked on a device. */
  const MODELS = [
    { id: "fiio.snowsky-melody", reportId: 0x07, bands: 10, user: [0xa0, 0xa1, 0xa2], builtIn: 0x02, closeEq: 0xf0 },
    { id: "fiio.snowsky-tiny-a", reportId: 0x07, bands: 10, user: [0xa0, 0xa1, 0xa2], builtIn: 0x02, closeEq: 0xf0 },
    { id: "fiio.snowsky-tiny-b", reportId: 0x07, bands: 10, user: [0xa0, 0xa1, 0xa2], builtIn: 0x02, closeEq: 0xf0 },
    { id: "fiio.snowsky-retro-nano", reportId: 0x07, bands: 10, user: [0xa0, 0xa1, 0xa2], builtIn: 0x08, closeEq: 11 },
    { id: "fiio.jadeaudio-jiezi", reportId: 0x07, bands: 10, user: [0xa0, 0xa1, 0xa2], builtIn: 0x02, closeEq: 0xf0 },
    { id: "fiio.jadeaudio-ja11", reportId: 0x02, bands: 5, user: [3], builtIn: 0x00, closeEq: 4 },
  ];

  function connect(id: string, link = SIMULATORS[id].create() as MockFiioLink) {
    const updates: Update[] = [];
    const logs: string[] = [];
    const session = new Session(link, new Driver(id), {
      onUpdates: (u) => updates.push(...u),
      onLog: (e) => logs.push(`${e.kind} ${e.text}`),
    });
    return { link, session, updates, logs };
  }

  /** A frame as the official app builds it, unpadded, as hex. */
  function official(head: [number, number], seq: number, cmd: number, payload: number[] = []): string {
    const body = [...head, seq >> 8, seq & 0xff, cmd, payload.length, ...payload];
    return hex(Uint8Array.from([...body, crc(body), 0xee]));
  }
  const seqOf = (f: Uint8Array) => (f[2] << 8) | f[3];

  describe.each(MODELS)("$id", ({ id, reportId, bands, user, builtIn, closeEq }) => {
    it("reads the band count, every band, the preset and the global gain, never the switch", async ({ expect }) => {
      const { link, session } = connect(id);
      expect(await session.init()).toBe(0);
      const expected = [
        official([0xbb, 0x0b], 0, 0x18),
        ...Array.from({ length: bands }, (_, i) => official([0xbb, 0x0b], 1 + i, 0x15, [i])),
        official([0xbb, 0x0b], bands + 1, 0x16),
        official([0xbb, 0x0b], bands + 2, 0x17),
      ];
      // Unpadded, on the model's report (the simulator takes no other).
      expect(link.sent.map((f) => hex(f))).toEqual(expected);
      expect(session.driver.value("eq_enabled")).toBeUndefined();
      expect(session.driver.value("eq_preset")).toBe(user[0]);
      expect(session.driver.eq()!.bands).toHaveLength(bands);
    });

    it("logs the official frame when the preset changes, Close EQ included", async ({ expect }) => {
      const { link, session, logs } = connect(id);
      await session.init();
      for (const preset of [user[1] ?? builtIn, closeEq]) {
        const before = link.sent.length;
        await session.set("eq_preset", preset);
        const write = link.sent[before];
        expect(hex(write)).toBe(official([0xaa, 0x0a], seqOf(write), 0x16, [preset]));
        expect(logs).toContain(`tx ${hex(Uint8Array.of(reportId))}: ${hex(write)}`);
        expect(link.sent.slice(before + 1).map((f) => f[4])).toEqual([0x16, ...Array<number>(bands).fill(0x15), 0x17]);
        expect([link.preset, session.driver.value("eq_preset")]).toEqual([preset, preset]);
      }
    }, 15_000);

    it("applies an EQ to the user preset, reads it back and saves it as the last frame", async ({ expect }) => {
      const { link, session } = connect(id);
      await session.init();
      const eq = session.driver.eq()!;
      eq.bands[1] = { freqHz: 100, q: 0.7, gainDb: -3.5, filter: "low_shelf" };
      eq.preampDb = -2.5;
      const before = link.sent.length;
      await session.setEq(eq);
      const sent = link.sent.slice(before);
      expect(sent.map((f) => [f[0], f[4]])).toEqual([
        ...Array.from({ length: bands }, () => [0xaa, 0x15]),
        [0xaa, 0x17],
        ...Array.from({ length: bands }, () => [0xbb, 0x15]),
        [0xbb, 0x17],
        [0xaa, 0x19],
      ]);
      const save = sent.at(-1)!;
      expect(hex(save)).toBe(official([0xaa, 0x0a], seqOf(save), 0x19, [user[0]]));
      expect(link.saved).toEqual([user[0]]);
      expect(link.bands[1]).toEqual({ gain: -35, freq: 100, q: 70, type: 1 });
      expect(link.globalGain).toBe(-25);
      expect(session.driver.eq()!.bands[1]).toEqual({ freqHz: 100, q: 0.7, gainDb: -3.5, filter: "low_shelf" });
    }, 15_000);

    it("refuses to edit a built-in preset or Close EQ, and has no EQ switch", async ({ expect }) => {
      const { link, session } = connect(id);
      await session.init();
      expect(() => session.driver.set("eq_enabled", 1)).toThrow();
      for (const preset of [builtIn, closeEq]) {
        await session.set("eq_preset", preset);
        const before = link.sent.length;
        await expect(session.setEq(session.driver.eq()!)).rejects.toThrow("built-in");
        expect(link.sent.length).toBe(before);
      }
      expect(link.sent.some((f) => f[4] === 0x1a)).toBe(false);
      expect(link.saved).toEqual([]);
    }, 15_000);
  });

  it("leaves the EQ alone when the device reports another band count", async ({ expect }) => {
    const link = new MockFiioLink({ padded: false, replyStyle: "echoSeq", hasSwitch: false, eqOn: 1, bands: 8, bandQ: 100, preset: 0xa0 });
    const { session, updates } = connect("fiio.snowsky-retro-nano", link);
    expect(await session.init()).toBe(0);
    expect(link.sent.map((f) => f[4])).toEqual([0x18, 0x16, 0x17]);
    expect(updates).toContainEqual({ type: "warning", text: expect.stringContaining("reports 8 EQ bands") });
    expect(session.driver.eq()).toBeUndefined();
    await expect(session.setEq({ preampDb: 0, bands: [] })).rejects.toThrow();
    expect(link.sent.every((f) => f[0] === 0xbb)).toBe(true);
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

describe("Session with FiiO IEMs and DSP cables (FX17, FP3, LS-TC2, OAK NANO, FX25)", () => {
  // Expected writes are the official app's frames (FiiO Control web app 4.5.2), unpadded as on its legacy
  // path. The simulators' replies are assumed (no device of these models has been seen).
  const READS_NEED_ON = ["fiio.fx17", "fiio.fp3", "fiio.ls-tc2", "fiio.oak-nano"];
  const ALL = [...READS_NEED_ON, "fiio.fx25"];

  /** The registered simulator of the model (`?demo=<model id>`), with a session. */
  function connectModel(id: string, link = findSimulator(id)!.create() as MockFiioLink) {
    const updates: Update[] = [];
    const session = new Session(link, new Driver(id), { onUpdates: (u) => updates.push(...u) });
    return { link, session, updates };
  }

  const frames = (sent: Uint8Array[]) => sent.map((f) => hex(f));
  const commands = (sent: Uint8Array[]) => sent.map((f) => `${f[0] === 0xaa ? "W" : "R"}${f[4].toString(16)}`);
  const unpadded = (sent: Uint8Array[]) => sent.every((f) => f.length === 8 + f[5]);
  const eqReads = ["R18", ...Array<string>(8).fill("R15"), "R16", "R17"];

  it.each(READS_NEED_ON)("%s: reads only the switch while the EQ is off, then the rest once the user turns it on", async (id) => {
    const { link, session } = connectModel(id);
    expect(await session.init()).toBe(0);
    expect(frames(link.sent)).toEqual(["BB 0B 00 00 1A 00 84 EE"]);
    expect([session.driver.value("eq_enabled"), session.driver.eq()]).toEqual([0, undefined]);
    await expect(session.set("eq_preset", 0)).rejects.toThrow("turn the EQ on");
    expect(link.eqOn).toBe(0);

    await session.set("eq_enabled", 1);
    const sent = link.sent.slice(1);
    expect(frames(sent).slice(0, 2)).toEqual(["AA 0A 00 01 1A 01 01 09 EE", "BB 0B 00 02 1A 00 CB EE"]);
    expect(commands(sent)).toEqual(["W1a", "R1a", ...eqReads]);
    expect(unpadded(link.sent)).toBe(true);
    expect(link.eqOn).toBe(1);
    const eq = session.driver.eq()!;
    expect([eq.bands.length, eq.preset, session.driver.value("eq_preset")]).toEqual([8, 0xa0, 0xa0]);
  }, 15_000);

  it("fiio.fx25: reads the whole EQ with the EQ off too, as the official app does", async () => {
    const { link, session } = connectModel("fiio.fx25");
    expect(await session.init()).toBe(0);
    expect(commands(link.sent)).toEqual(["R1a", ...eqReads]);
    expect(session.driver.value("eq_enabled")).toBe(0);
    await expect(session.setEq(session.driver.eq()!)).rejects.toThrow("turn the EQ on");
    await session.set("eq_enabled", 1);
    expect(commands(link.sent.slice(12))).toEqual(["W1a", "R1a", ...eqReads]);
  }, 15_000);

  it.each(ALL)("%s: applies an EQ to USER1, reads it back and saves USER1 as the last frame", async (id) => {
    const { link, session } = connectModel(id);
    link.eqOn = 1;
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[2] = { freqHz: 1000, q: 1.41, gainDb: -3.5, filter: "low_shelf" };
    eq.preampDb = 3;
    const before = link.sent.length;
    await session.setEq(eq);
    const sent = link.sent.slice(before);
    expect(commands(sent)).toEqual([...Array<string>(8).fill("W15"), "W17", ...Array<string>(8).fill("R15"), "R17", "W19"]);
    expect(frames(sent)[2]).toBe("AA 0A 00 0E 15 08 02 FF DD 03 E8 00 8D 01 02 EE");
    expect(frames(sent)[8]).toBe("AA 0A 00 14 17 02 00 1E 0D EE");
    expect(frames(sent).at(-1)).toBe("AA 0A 00 1E 19 01 A0 BE EE");
    expect(unpadded(link.sent)).toBe(true);
    expect([link.bands[2], link.globalGain, link.saved]).toEqual([{ gain: -35, freq: 1000, q: 141, type: 1 }, 30, [0xa0]]);
    expect(session.driver.eq()!.bands[2]).toEqual({ freqHz: 1000, q: 1.41, gainDb: -3.5, filter: "low_shelf" });
  }, 15_000);

  it("refuses built-in presets and filter types the official app does not offer", async () => {
    const { link, session } = connectModel("fiio.fx17");
    link.eqOn = 1;
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[0] = { ...eq.bands[0], filter: "band_pass" };
    await expect(session.setEq(eq)).rejects.toThrow("no band pass filter");
    await session.set("eq_preset", 0x02);
    await expect(session.setEq(session.driver.eq()!)).rejects.toThrow("built-in");
    expect(link.sent.filter((f) => f[0] === 0xaa).map((f) => f[4])).toEqual([0x16]);
  }, 15_000);

  it("leaves the EQ alone on a device that reports another band count", async () => {
    const link = new MockFiioLink({ padded: false, echoWrites: false, bands: 10, eqOn: 1, preset: 0xa0, readsNeedOn: true });
    const { session, updates } = connectModel("fiio.oak-nano", link);
    expect(await session.init()).toBe(0);
    expect(commands(link.sent)).toEqual(["R1a", "R18", "R16", "R17"]);
    expect(updates).toContainEqual({ type: "warning", text: expect.stringContaining("reports 10 EQ bands, but dacctl expects 8 for the OAK NANO") });
    expect(session.driver.eq()).toBeUndefined();
  });

  it("also reads replies that carry a sequence number and CRC, and ignores write echoes", async () => {
    // KA15-style replies (devicePEQ capture): in case these models answer that way.
    const link = new MockFiioLink({ padded: false, replyStyle: "echoSeq", echoWrites: true, bands: 8, bandQ: 100, eqOn: 1, preset: 0xa0, readsNeedOn: true });
    const { session } = connectModel("fiio.ls-tc2", link);
    expect(await session.init()).toBe(0);
    const eq = session.driver.eq()!;
    eq.bands[7] = { freqHz: 8000, q: 0.7, gainDb: -12, filter: "high_shelf" };
    await session.setEq(eq);
    expect(link.bands[7]).toEqual({ gain: -120, freq: 8000, q: 70, type: 2 });
    expect(session.driver.eq()!.bands[7]).toEqual({ freqHz: 8000, q: 0.7, gainDb: -12, filter: "high_shelf" });
  }, 15_000);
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

// fiio-adapter-hid. Expected frames are the official FiiO Control web app's (4.5.2); the simulators' replies
// are assumed (only the BTR19's follow a real BTR25). Nothing here is checked on these devices.
describe("Session with FiiO adapter-path models (BTR19, BTR15, QX13, QX11)", () => {
  function connect(modelId: string, link = SIMULATORS[modelId].create() as MockFiioLink) {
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

/** The "Unsupported" list, and the picker's reason for a device on it (main.ts). */
describe("FiiO models dacctl does not support", () => {
  it("are listed with a reason, in the official app's groups", () => {
    const fiio = unsupportedModels().filter((m) => m.vendor === "FiiO");
    expect(fiio.map((m) => m.name)).toEqual([
      "K15",
      "K17",
      "K17 R2R",
      "K19",
      "BT11",
      "Air Link",
      "FG3",
      "JD1 GAMING",
      "GAME ENGINE",
      "GAME ENGINE MINI",
      "SNOWSKY MAGE",
      "KG13",
      "QX11 (game mode)",
    ]);
    expect(new Set(fiio.map((m) => m.reason)).size).toBe(3);
    expect(new Set(fiio.map((m) => m.summary))).toEqual(
      new Set(["Web Serial, not USB HID", "Bluetooth settings only", "Gaming EQ unsupported"]),
    );
    for (const m of fiio) expect(m.id).toMatch(/^fiio\.[a-z0-9-]+$/);
  });

  it("are found by the official product string, never opened", () => {
    // A QX11 in game mode; in hi-fi mode (PID 0x0130) it is the supported model.
    expect(identify(0x2972, 0x4014, "FIIO QX11")).toBeUndefined();
    expect(identifyUnsupported(0x2972, 0x4014, "FIIO QX11")).toBe("fiio.qx11-game");
    expect(identify(0x2972, 0x0130, "FIIO QX11")).toBe("fiio.qx11");
    expect(identifyUnsupported(0x2972, 0x0130, "FIIO QX11")).toBeUndefined();
    expect(identify(0x2972, 0x1234, "FIIO K17")).toBeUndefined();
    expect(identifyUnsupported(0x2972, 0x1234, "FIIO K17")).toBe("fiio.k17");
    expect(identifyUnsupported(0x2972, 0x1234, "FIIO K99")).toBeUndefined();
    expect(() => new Driver("fiio.k17")).toThrow("unknown model");
  });
});
