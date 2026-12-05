import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { Driver, initSync, type Update } from "../wasm/dacctl_wasm.js";
import { MOCK_MODEL_IDS, MockFiioLink, MockHid8Link, MockWalkplayLink } from "../src/mock.ts";
import { hex, Session } from "../src/session.ts";

beforeAll(() => {
  initSync({ module: readFileSync(new URL("../wasm/dacctl_wasm_bg.wasm", import.meta.url)) });
});

function connect(model: "tonfa" | "elite") {
  const link = new MockHid8Link(model);
  const updates: Update[] = [];
  const session = new Session(link, new Driver(MOCK_MODEL_IDS[model]), {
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
});

describe("Session with a WalkPlay device (Octave)", () => {
  function connectOctave() {
    const link = new MockWalkplayLink();
    const updates: Update[] = [];
    const logs: string[] = [];
    const session = new Session(link, new Driver(MOCK_MODEL_IDS.octave), {
      onUpdates: (u) => updates.push(...u),
      onLog: (e) => logs.push(`${e.kind} ${e.text}`),
    });
    return { link, session, updates, logs, sent: () => link.sent.map(hex) };
  }

  it("sends the official init queries on report 0x4B and matches each reply", async () => {
    const { session, sent, logs } = connectOctave();
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([
      "80 0C",
      ...Array.from({ length: 10 }, (_, i) => `80 09 00 00 0${i}`),
      "80 03",
      "80 11",
      "80 02",
      "80 16 04 00",
      "80 16 04 01",
    ]);
    expect(logs[0]).toBe("tx 4B: 80 0C");
    expect(logs[1]).toMatch(/^rx 4B: 80 0C 04 31 2E 36 00/);
    expect(session.driver.firmware).toBe("1.6");
    expect(session.driver.value("digital_filter")).toBe(2);
  });

  it("writes the digital filter and waits out the settle time", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    const started = Date.now();
    await session.set("digital_filter", 5);
    await session.set("digital_filter", 1);
    expect(sent().slice(-2)).toEqual(["01 11 01 05", "01 11 01 01"]);
    // The second write waited for the first one's 700 ms settle time.
    expect(Date.now() - started).toBeGreaterThanOrEqual(700);
    expect(link.digitalFilter).toBe(1);
  });

  it("writes the balance as two channel gains and reads it back", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    expect(session.driver.value("balance")).toBe(0);
    await session.set("balance", 25);
    expect(sent().slice(-2)).toEqual(["01 16 04 00 00 E7", "01 16 04 01 00 00"]);
    expect(link.channelGain).toEqual([
      [0x00, 0xe7],
      [0x00, 0x00],
    ]);
    await session.init();
    expect(session.driver.value("balance")).toBe(25);
  });

  it("applies an EQ with the vendor commit sequence and reads it back", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([20, 50, 100, 200, 4500, 7000, 8000, 12500, 15000, 18000]);
    eq.bands[4].gainDb = 2.5;
    eq.preampDb = -3;
    await session.setEq(eq);
    const frames = sent().slice(-14);
    expect(frames[4]).toMatch(/^01 09 21 00 04 00 00 /);
    // An edited "Balanced" keeps its preset number (1), as in the official tool.
    expect(frames[4]).toMatch(/ 94 11 C0 00 80 02 02 FD 01$/);
    expect(frames.slice(10)).toEqual(["01 0A 04 00 00 FF FF", "01 01", "01 03 02 00 FD", "01 04"]);
    expect(link.commits).toHaveLength(3);
    await session.init();
    expect(session.driver.eq()!.bands[4].gainDb).toBe(2.5);
    expect(session.driver.eq()!.preampDb).toBe(-3);
  });

  it("writes and reads back a user preset number", async () => {
    const { session, sent } = connectOctave();
    await session.init();
    await session.setEq({ ...session.driver.eq()!, preset: 33 });
    expect(sent().at(-5)).toMatch(/ 21$/);
    await session.init();
    expect(session.driver.eq()!.preset).toBe(33);
  });

  it("rejects an EQ whose filter the device cannot represent", async () => {
    const { session, sent } = connectOctave();
    await session.init();
    const before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[9] = { freqHz: 20000, q: 0.2, gainDb: 12 };
    await expect(session.setEq(eq)).rejects.toThrow(/too strong/);
    expect(sent()).toHaveLength(before);
  });

  it("writes the mic gain with a DAC commit and reads it back", async () => {
    const { link, session, sent } = connectOctave();
    await session.init();
    expect(session.driver.value("mic_gain")).toBe(0);
    // Tenths of a dB, on the device's 1.5 dB grid.
    await session.set("mic_gain", -105);
    expect(sent().slice(-2)).toEqual(["01 02 02 80 F5", "01 04"]);
    expect(link.micGain).toEqual([0x80, 0xf5]);
    await session.init();
    expect(session.driver.value("mic_gain")).toBe(-105);
  });

  it("ignores the media key report", async () => {
    const { link, session, updates } = connectOctave();
    await session.init();
    updates.length = 0;
    link.pressVolumeUp();
    expect(updates).toEqual([]);
  });
});

describe("Session with a FiiO device (BTR25)", () => {
  function connectFiio() {
    const link = new MockFiioLink();
    const session = new Session(link, new Driver(MOCK_MODEL_IDS.btr25));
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

/** CRC-8/MAXIM, to spell out expected frames. */
function crc(bytes: number[]): number {
  let c = 0;
  for (const byte of bytes) {
    c ^= byte;
    for (let i = 0; i < 8; i++) c = c & 1 ? (c >> 1) ^ 0x8c : c >> 1;
  }
  return c;
}
