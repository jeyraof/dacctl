import { beforeAll, describe, expect, it } from "vitest";
import { Driver, models, type Update } from "../wasm/dacctl_wasm.js";
import { STARGATE_II_SIM } from "../src/mocks/tanchjim.ts";
import { MockTtgkLink, type TtgkSimOptions } from "../src/mocks/tanchjim-ttgk.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

/** A frame as hex without its zero padding, and its length. */
function trimmed(frame: Uint8Array): string {
  let end = frame.length;
  while (end > 2 && frame[end - 1] === 0) end--;
  return `${hex(frame.subarray(0, end))} /${frame.length}`;
}

/** Commands the official app sends to TTGK devices outside its firmware update screen. */
const KNOWN_COMMANDS = ["80 0C", "80 09", "80 03", "80 02", "01 09", "01 03", "01 0A", "01 01", "01 02"];

function connect(modelId: string, options: TtgkSimOptions) {
  const link = new MockTtgkLink(options);
  const updates: Update[] = [];
  const logs: string[] = [];
  const session = new Session(link, new Driver(modelId), {
    onUpdates: (u) => updates.push(...u),
    onLog: (e) => logs.push(`${e.kind} ${e.text}`),
  });
  const sent = () => link.sent.map(trimmed);
  const onlyKnownCommands = () => link.sent.every((f) => KNOWN_COMMANDS.includes(hex(f.subarray(0, 2))));
  return { link, session, updates, logs, sent, onlyKnownCommands };
}

describe("TTGK: STARGATE II", () => {
  const connectStargate = () => connect("tanchjim.stargate-ii", STARGATE_II_SIM);

  it("sends the official app's queries in 63-byte frames and matches each reply", async () => {
    const { session, sent, logs, onlyKnownCommands } = connectStargate();
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([
      "80 0C /63",
      // Band 0's query ends in its zero band number, which the padding hides.
      "80 09 1F /63",
      ...Array.from({ length: 7 }, (_, i) => `80 09 1F 00 0${i + 1} /63`),
      "80 03 02 /63",
      "80 02 /63",
    ]);
    expect(logs[0]).toMatch(/^tx 4B: 80 0C 00 00/);
    expect(logs[1]).toMatch(/^rx 4B: 80 0C 00 30 2E 33 00/);
    expect(session.driver.firmware).toBe("0.3");
    expect(session.driver.value("mic_gain")).toBe(0);
    expect(onlyKnownCommands()).toBe(true);
  });

  it("reads the real device's EQ, rounded as the official app shows it", async () => {
    const { session } = connectStargate();
    await session.init();
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([100, 180, 220, 500, 1080, 2180, 100, 100]);
    expect(eq.bands.map((b) => b.q)).toEqual([0.18, 1, 2, 1.3, 0.8, 2, 1, 1]);
    expect(eq.bands.map((b) => b.gainDb)).toEqual([0, -6.2, -0.8, -2.5, 8.9, -7.5, 0, 0]);
    expect(eq.preampDb).toBe(-8);
    expect(eq.preset).toBe(0x65);
  });

  it(
    "applies an EQ with the official app's frames, 400 ms apart, and reads it back",
    async () => {
      const { link, session, sent, onlyKnownCommands } = connectStargate();
      await session.init();
      const before = link.sent.length;
      const eq = session.driver.eq()!;
      eq.bands[4].gainDb = 2.5;
      eq.preampDb = -3;
      eq.preset = undefined;
      const started = Date.now();
      await session.setEq(eq);
      expect(Date.now() - started).toBeGreaterThanOrEqual(10 * 400);
      const frames = sent().slice(before);
      expect(frames).toHaveLength(11);
      // Band 4 with the custom EQ's preset number 20.
      expect(frames[4]).toMatch(/^01 09 18 00 04 00 00 .* 38 04 CD 00 80 02 02 00 14 \/63$/);
      expect(frames.slice(8)).toEqual(["01 03 02 00 FD /34", "01 0A 04 00 00 FF FF /63", "01 01 /63"]);
      expect(link.commits).toHaveLength(2);
      expect(onlyKnownCommands()).toBe(true);
      await session.init();
      expect(session.driver.eq()!.bands[4].gainDb).toBe(2.5);
      expect(session.driver.eq()!.preampDb).toBe(-3);
      expect(session.driver.eq()!.preset).toBe(20);
    },
    20_000,
  );

  it(
    "writes back the real device's band bytes unchanged",
    async () => {
      const { link, session } = connectStargate();
      const original = link.bands.map((b) => ({ ...b }));
      await session.init();
      await session.setEq(session.driver.eq()!);
      expect(link.bands).toEqual(original);
      expect(link.preset).toBe(0x65);
    },
    20_000,
  );

  it("rejects an EQ whose filter the device cannot represent, sending nothing", async () => {
    const { session, sent } = connectStargate();
    await session.init();
    const before = sent().length;
    const eq = session.driver.eq()!;
    eq.bands[7] = { freqHz: 20000, q: 0.1, gainDb: 10 };
    await expect(session.setEq(eq)).rejects.toThrow(/too strong/);
    expect(sent()).toHaveLength(before);
  });

  it("writes the microphone gain with the save sequence and reads it back", async () => {
    const { link, session, sent } = connectStargate();
    await session.init();
    await session.set("mic_gain", -3);
    expect(sent().slice(-3)).toEqual(["01 02 02 00 FD /63", "01 0A 04 00 00 FF FF /63", "01 01 /63"]);
    expect(link.micGain).toBe(-3);
    await session.init();
    expect(session.driver.value("mic_gain")).toBe(-3);
  });

  it("writes nothing before the device has been read", async () => {
    const { session, sent } = connectStargate();
    await expect(session.set("mic_gain", 3)).rejects.toThrow(/not known yet/);
    const spec = models().find((m) => m.id === "tanchjim.stargate-ii")!.eq!;
    await expect(session.setEq({ preampDb: 0, bands: spec.defaultBands })).rejects.toThrow(/not known yet/);
    expect(sent()).toEqual([]);
  });

  it("ignores the media key report", async () => {
    const { link, session, updates } = connectStargate();
    await session.init();
    updates.length = 0;
    link.pressVolumeUp();
    expect(updates).toEqual([]);
  });
});
