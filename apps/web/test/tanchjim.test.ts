import { beforeAll, describe, expect, it } from "vitest";
import { Driver, models, type Update } from "../wasm/dacctl_wasm.js";
import { SPACE_PRO_SIM, SPACE_RESET_SIM, STARGATE_II_SIM } from "../src/mocks/tanchjim.ts";
import { MockSpaceLink, MockTtgkLink, type SpaceSimOptions, type TtgkSimOptions } from "../src/mocks/tanchjim-ttgk.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";
import { identify } from "../wasm/dacctl_wasm.js";
import { DSP_M_SIM, OLA_II_DSP_SIM, TTGK_EARPHONE_SIM } from "../src/mocks/tanchjim.ts";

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

// TTGK: SPACE series (SPACE II, SPACE PRO, SPACE PRO AT)

/**
 * Commands the official app sends to the SPACE series outside its firmware update screen, without its
 * volume frames (`80 85`, `01 85`, `01 04`): dacctl does not offer the volume.
 */
const SPACE_COMMANDS = [...KNOWN_COMMANDS, ...["80 11", "80 19", "80 1D", "80 32", "80 16"], ...["01 11", "01 19", "01 1D", "01 32", "01 16"]];

/** The official app's device screen reads (without its volume read), then the EQ. */
const SPACE_QUERIES = [
  "80 0C /63",
  "80 02 /63",
  "80 11 /63",
  "80 19 /63",
  "80 1D /63",
  "80 32 /63",
  // The left channel's query ends in its zero channel number, which the padding hides.
  "80 16 02 /63",
  "80 16 02 01 /63",
  "80 09 1F /63",
  ...Array.from({ length: 9 }, (_, i) => `80 09 1F 00 0${i + 1} /63`),
  "80 03 02 /63",
];

function connectSpace(modelId: string, options: SpaceSimOptions) {
  const link = new MockSpaceLink(options);
  const session = new Session(link, new Driver(modelId), {});
  const sent = () => link.sent.map(trimmed);
  const onlyKnownCommands = () => link.sent.every((f) => SPACE_COMMANDS.includes(hex(f.subarray(0, 2))));
  return { link, session, sent, onlyKnownCommands };
}

describe("TTGK: SPACE series", () => {
  const connectSpacePro = () => connectSpace("tanchjim.space-pro", SPACE_PRO_SIM);

  it("sends the official app's queries and reads every setting", async () => {
    const { session, sent, onlyKnownCommands } = connectSpacePro();
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual(SPACE_QUERIES);
    expect(onlyKnownCommands()).toBe(true);
    const d = session.driver;
    expect(d.firmware).toBe("1.0");
    expect([d.value("gain"), d.value("digital_filter"), d.value("mic_gain")]).toEqual([0, 1, 0]);
    expect([d.value("amp_mode"), d.value("dre"), d.value("balance")]).toEqual([0, 1, 0]);
    // No volume: the official app saves every volume change to flash (docs/protocols/tanchjim/space-ii.md).
    expect(models().find((m) => m.id === "tanchjim.space-pro")!.settings.map((s) => s.key)).not.toContain("volume");
    expect(d.value("volume")).toBeUndefined();
  });

  it("reads the real SPACE PRO's EQ", async () => {
    const { session } = connectSpacePro();
    await session.init();
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000, 1000]);
    expect(eq.bands.every((b) => b.q === 0.71 && b.gainDb === 0)).toBe(true);
    expect(eq.preampDb).toBe(0);
    expect(eq.preset).toBe(0x65);
  });

  it("opens the other models of the series in their simulator", async () => {
    for (const modelId of ["tanchjim.space-ii", "tanchjim.space-pro-at"]) {
      const { session, sent } = connectSpace(modelId, SPACE_RESET_SIM);
      expect(await session.init()).toBe(0);
      expect(sent()).toEqual(SPACE_QUERIES);
      expect(session.driver.eq()!.bands.map((b) => b.freqHz)).toEqual([31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]);
      // Right channel 2 dB down: leans left. DRE off.
      expect([session.driver.value("balance"), session.driver.value("dre")]).toEqual([-2, 0]);
    }
  });

  it(
    "writes the DAC settings one frame each, without saving, and reads them back",
    async () => {
      const { link, session, sent, onlyKnownCommands } = connectSpacePro();
      await session.init();
      const before = link.sent.length;
      await session.set("digital_filter", 5);
      await session.set("gain", 1);
      await session.set("amp_mode", 1);
      await session.set("dre", 0);
      expect(sent().slice(before)).toEqual(["01 11 01 05 /63", "01 19 01 01 /63", "01 1D 01 01 /63", "01 32 01 01 /63"]);
      expect([link.filter, link.gain, link.dacMode, link.dre]).toEqual([5, 1, 1, false]);
      expect(link.commits).toHaveLength(0);
      expect(onlyKnownCommands()).toBe(true);
      await session.init();
      const d = session.driver;
      expect([d.value("digital_filter"), d.value("gain"), d.value("amp_mode"), d.value("dre")]).toEqual([5, 1, 1, 0]);
    },
    20_000,
  );

  it("writes the balance to both channels and reads it back", async () => {
    const { link, session, sent } = connectSpacePro();
    await session.init();
    await session.set("balance", 6);
    expect(sent().slice(-2)).toEqual(["01 16 04 00 00 FA /63", "01 16 04 01 /63"]);
    expect(link.channelGain).toEqual([-6, 0]);
    await session.set("balance", 0);
    // Centring: right first, as the official app sends it.
    expect(sent().slice(-2)).toEqual(["01 16 04 01 /63", "01 16 04 /63"]);
    await session.set("balance", -12);
    expect(link.channelGain).toEqual([0, -12]);
    await session.init();
    expect(session.driver.value("balance")).toBe(-12);
  });

  it(
    "applies an EQ with the TTGK frames and reads it back",
    async () => {
      const { link, session, sent, onlyKnownCommands } = connectSpacePro();
      await session.init();
      const before = link.sent.length;
      const eq = session.driver.eq()!;
      eq.bands[0] = { freqHz: 31, q: 0.71, gainDb: 3 };
      eq.preampDb = -2;
      eq.preset = undefined;
      await session.setEq(eq);
      const frames = sent().slice(before);
      expect(frames).toHaveLength(13);
      // Band 0: 31 Hz, Q 0.71, +3 dB, peaking, the custom EQ's preset number 20.
      expect(frames[0]).toMatch(/^01 09 18 .* 1F 00 B6 00 00 03 02 00 14 \/63$/);
      expect(frames.slice(10)).toEqual(["01 03 02 00 FE /34", "01 0A 04 00 00 FF FF /63", "01 01 /63"]);
      expect(onlyKnownCommands()).toBe(true);
      await session.init();
      expect(session.driver.eq()!.bands[0]).toMatchObject({ freqHz: 31, q: 0.71, gainDb: 3 });
      expect(session.driver.eq()!.preampDb).toBe(-2);
    },
    20_000,
  );

  it("writes nothing before the device has been read", async () => {
    const { session, sent } = connectSpacePro();
    const writes = [
      ["gain", 1],
      ["digital_filter", 2],
      ["amp_mode", 1],
      ["dre", 1],
      ["balance", 3],
      ["mic_gain", 1],
    ] as const;
    for (const [key, value] of writes) {
      await expect(session.set(key, value)).rejects.toThrow(/not known yet/);
    }
    expect(sent()).toEqual([]);
  });
});

// TTGK: wired earphones and DSP M

describe("TTGK: wired earphones and DSP M", () => {
  /** The official app's connect queries: version, 8 bands, global gain. */
  const EQ_QUERIES = [
    "80 0C /63",
    // Band 0's query ends in its zero band number, which the padding hides.
    "80 09 1F /63",
    ...Array.from({ length: 7 }, (_, i) => `80 09 1F 00 0${i + 1} /63`),
    "80 03 02 /63",
  ];
  const EARPHONES = [
    ["tanchjim.ola-ii-dsp", OLA_II_DSP_SIM],
    ["tanchjim.bunny-g", TTGK_EARPHONE_SIM],
  ] as const;

  it("finds each model by the official app's product strings, under WalkPlay's VID", () => {
    const names: [string, string][] = [
      ["TANCHJIM-OLA II DSP", "tanchjim.ola-ii-dsp"],
      ["BUNNY FOR GAMING", "tanchjim.bunny-g"],
      ["TANCHJIM-DSP M", "tanchjim.dsp-m"],
    ];
    for (const [name, id] of names) {
      expect(identify(0x3302, 0x7777, name)).toBe(id);
      expect(identify(0x1234, 0x7777, name)).toBeUndefined();
      // The firmware update and recovery device is never opened.
      expect(identify(0x0666, 0x0888, name)).toBeUndefined();
    }
    expect(identify(0x3302, 0x129d, "")).toBe("tanchjim.dsp-m");
    // The official app's USB entries for the RITA headphones are left out.
    for (const name of ["TANCHJIM-RITA", "TANCHJIM-RITA DSP", "TANCHJIM-RITA AT", "TANCHJIM-RITA AT DSP"]) {
      expect(identify(0x3302, 0x7777, name)).toBeUndefined();
    }
  });

  it.each(EARPHONES)("%s: reads the version, the EQ and the microphone gain in 63-byte frames", async (id, sim) => {
    const { session, sent, onlyKnownCommands } = connect(id, sim);
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([...EQ_QUERIES, "80 02 /63"]);
    expect(session.driver.eq()!.bands).toHaveLength(8);
    expect(session.driver.value("mic_gain")).toBe(0);
    expect(onlyKnownCommands()).toBe(true);
  });

  it("DSP M: reads no microphone gain and has no microphone setting", async () => {
    const { session, sent } = connect("tanchjim.dsp-m", DSP_M_SIM);
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual(EQ_QUERIES);
    expect(session.driver.eq()!.bands.map((b) => b.freqHz)).toEqual([31, 62, 125, 250, 500, 1000, 4000, 16000]);
    expect(models().find((m) => m.id === "tanchjim.dsp-m")!.settings).toEqual([]);
    await expect(session.set("mic_gain", 0)).rejects.toThrow(/no `mic_gain` setting/);
  });

  it("OLA II DSP: reads the simulated default EQ as the official app rounds it", async () => {
    const { session } = connect("tanchjim.ola-ii-dsp", OLA_II_DSP_SIM);
    await session.init();
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([50, 551, 738, 1433, 2943, 3461, 5749, 12400]);
    expect(eq.bands.map((b) => b.q)).toEqual([0.5, 2.3, 3.6, 1.1, 3.7, 0.7, 4, 3]);
    expect(eq.bands.map((b) => b.gainDb)).toEqual([2, 2, 1.2, -2.5, 3, -2, 1.9, -5]);
    expect(eq.preampDb).toBe(-2);
  });

  it(
    "OLA II DSP: applies an EQ with the STARGATE II's frames, 400 ms apart, and reads it back",
    async () => {
      const { link, session, sent, onlyKnownCommands } = connect("tanchjim.ola-ii-dsp", OLA_II_DSP_SIM);
      await session.init();
      const before = link.sent.length;
      const eq = session.driver.eq()!;
      eq.bands[0].gainDb = 4.5;
      eq.preampDb = -4;
      eq.preset = undefined;
      const started = Date.now();
      await session.setEq(eq);
      expect(Date.now() - started).toBeGreaterThanOrEqual(10 * 400);
      const frames = sent().slice(before);
      expect(frames).toHaveLength(11);
      // Band 0: 50 Hz, Q 0.5, +4.5 dB, peaking, the custom EQ's preset number 20.
      expect(frames[0]).toMatch(/^01 09 18 00 .* 32 00 80 00 80 04 02 00 14 \/63$/);
      expect(frames.slice(8)).toEqual(["01 03 02 00 FC /34", "01 0A 04 00 00 FF FF /63", "01 01 /63"]);
      expect(link.commits).toHaveLength(2);
      expect(onlyKnownCommands()).toBe(true);
      await session.init();
      expect(session.driver.eq()!.bands[0].gainDb).toBe(4.5);
      expect(session.driver.eq()!.preampDb).toBe(-4);
    },
    20_000,
  );

  it("BUNNY G: writes the microphone gain with the save sequence and reads it back", async () => {
    const { link, session, sent } = connect("tanchjim.bunny-g", TTGK_EARPHONE_SIM);
    await session.init();
    await session.set("mic_gain", 7);
    expect(sent().slice(-3)).toEqual(["01 02 02 00 07 /63", "01 0A 04 00 00 FF FF /63", "01 01 /63"]);
    expect(link.micGain).toBe(7);
    await session.init();
    expect(session.driver.value("mic_gain")).toBe(7);
  });

  it("BUNNY G: writes nothing before the device has been read", async () => {
    const { session, sent } = connect("tanchjim.bunny-g", TTGK_EARPHONE_SIM);
    await expect(session.set("mic_gain", 3)).rejects.toThrow(/not known yet/);
    const spec = models().find((m) => m.id === "tanchjim.bunny-g")!.eq!;
    await expect(session.setEq({ preampDb: 0, bands: spec.defaultBands })).rejects.toThrow(/not known yet/);
    expect(sent()).toEqual([]);
  });
});
