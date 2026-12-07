import { beforeAll, describe, expect, it } from "vitest";
import { Driver, hidFilters, identify, models, type Update } from "../wasm/dacctl_wasm.js";
import { warningText } from "../src/core-text.ts";
import { hasGlobalGain } from "../src/eq.ts";
import { controlSummary } from "../src/start.ts";
import { BUNNY_SIM, FISSION_SIM, MockKtMicroLink, ONE_DSP_SIM, type KtMicroSimOptions } from "../src/mocks/tanchjim-ktmicro.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

/** The official app's EQ read order: every Q and filter type register, then every gain and frequency register. */
const EQ_READS = ["27", "29", "2B", "2D", "2F", "26", "28", "2A", "2C", "2E"].map((r) => `${r} 00 00 00 52 00 00 00 00 00`);
const COMMIT = "00 00 00 00 53 00 00 00 00 00";

/** Every frame is 10 bytes: an EQ band or microphone register read or write, or the commit. */
function onlyAllowedFrames(sent: Uint8Array[]): boolean {
  return sent.every((f) => {
    if (f.length !== 10 || f[1] || f[2] || f[3] || f[5]) return false;
    const register = f[0];
    if (f[4] === 0x52 || f[4] === 0x57) return (register >= 0x26 && register <= 0x2f) || register === 0x65;
    return hex(f) === COMMIT;
  });
}

function connect(modelId: string, options: KtMicroSimOptions) {
  const link = new MockKtMicroLink(options);
  const updates: Update[] = [];
  const logs: string[] = [];
  const session = new Session(link, new Driver(modelId), {
    onUpdates: (u) => updates.push(...u),
    onLog: (e) => logs.push(`${e.kind} ${e.text}`),
  });
  const sent = () => link.sent.map(hex);
  return { link, session, updates, logs, sent };
}

describe("KT Micro: ONE DSP", () => {
  const connectOne = () => connect("tanchjim.one-dsp", ONE_DSP_SIM);

  it("reads the EQ registers in the official app's order, then the microphone gain", async () => {
    const { session, sent, logs, link } = connectOne();
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([...EQ_READS, "65 00 00 00 52 00 00 00 00 00"]);
    expect(logs[0]).toBe("tx 4B: 27 00 00 00 52 00 00 00 00 00");
    expect(logs[1]).toBe("rx 4B: 27 00 00 00 52 00 B8 0B 03 00");
    expect(session.driver.firmware).toBeUndefined();
    expect(session.driver.value("mic_gain")).toBe(0);
    expect(onlyAllowedFrames(link.sent)).toBe(true);
  });

  it("reads the real device's EQ: half the frequency stored, band 0 a low shelf", async () => {
    const { session } = connectOne();
    await session.init();
    const eq = session.driver.eq()!;
    expect(eq.bands.map((b) => b.freqHz)).toEqual([60, 400, 1600, 3400, 9000]);
    expect(eq.bands.map((b) => b.gainDb)).toEqual([-4, -3, -0.3, -4, -5]);
    expect(eq.bands.map((b) => b.q)).toEqual([3, 8, 0.5, 0.6, 6]);
    expect(eq.bands.map((b) => b.filter)).toEqual(["low_shelf", "peaking", "peaking", "peaking", "peaking"]);
    expect(eq.preampDb).toBe(0);
  });

  it(
    "applies an EQ with ten register writes and the commit, 400 ms apart, accepting counter replies",
    async () => {
      const { link, session, sent, logs } = connectOne();
      await session.init();
      const before = link.sent.length;
      const eq = session.driver.eq()!;
      eq.bands[1] = { freqHz: 1001, q: 0.7, gainDb: 2.5, filter: "high_shelf" };
      const started = Date.now();
      await session.setEq(eq);
      expect(Date.now() - started).toBeGreaterThanOrEqual(10 * 400);
      expect(sent().slice(before)).toEqual([
        "26 00 00 00 57 00 D8 FF 1E 00",
        "27 00 00 00 57 00 B8 0B 03 00",
        // +2.5 dB, 1001 Hz halved as integers (500), Q 0.7, high shelf (4).
        "28 00 00 00 57 00 19 00 F4 01",
        "29 00 00 00 57 00 BC 02 04 00",
        "2A 00 00 00 57 00 FD FF 20 03",
        "2B 00 00 00 57 00 F4 01 00 00",
        "2C 00 00 00 57 00 D8 FF A4 06",
        "2D 00 00 00 57 00 58 02 00 00",
        "2E 00 00 00 57 00 CE FF 94 11",
        "2F 00 00 00 57 00 70 17 00 00",
        COMMIT,
      ]);
      // The device answered each write with a counter, not the register.
      expect(logs).toContain("rx 4B: 02 00 00 00 57 00 03 00 00 00");
      expect(logs.some((l) => l.startsWith("warn"))).toBe(false);
      expect(link.commits).toBe(1);
      expect(link.bands[1]).toEqual({ gain: 25, freq: 500, q: 700, type: 4 });
      expect(onlyAllowedFrames(link.sent)).toBe(true);
      await session.init();
      expect(session.driver.eq()!.bands[1]).toEqual({ freqHz: 1000, q: 0.7, gainDb: 2.5, filter: "high_shelf" });
    },
    20_000,
  );

  it("writes the microphone gain with the commit and reads it back", async () => {
    const { link, session, sent } = connectOne();
    await session.init();
    await session.set("mic_gain", -12);
    expect(sent().slice(-2)).toEqual(["65 00 00 00 57 00 E8 00 00 00", COMMIT]);
    expect(link.micGain).toBe(-12);
    expect(link.commits).toBe(1);
    await session.init();
    expect(session.driver.value("mic_gain")).toBe(-12);
    await expect(session.set("mic_gain", 13)).rejects.toThrow(/not a valid value/);
  });

  it("writes nothing before the device has been read", async () => {
    const { session, sent } = connectOne();
    await expect(session.set("mic_gain", 3)).rejects.toThrow(/not known yet/);
    const spec = models().find((m) => m.id === "tanchjim.one-dsp")!.eq!;
    await expect(session.setEq({ preampDb: 0, bands: spec.defaultBands })).rejects.toThrow(/not known yet/);
    expect(sent()).toEqual([]);
  });
});

describe("KT Micro: BUNNY and FISSION", () => {
  it(
    "writes back the real BUNNY's register bytes unchanged",
    async () => {
      const { link, session, sent } = connect("tanchjim.bunny", BUNNY_SIM);
      const original = link.bands.map((b) => ({ ...b }));
      await session.init();
      const before = link.sent.length;
      await session.setEq(session.driver.eq()!);
      expect(link.bands).toEqual(original);
      expect(sent().slice(before, before + 2)).toEqual(["26 00 00 00 57 00 D8 FF 32 00", "27 00 00 00 57 00 70 17 00 00"]);
    },
    20_000,
  );

  it("reads no microphone gain on the FISSION, whose official app shows none", async () => {
    const { session, sent } = connect("tanchjim.fission", FISSION_SIM);
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual(EQ_READS);
    expect(session.driver.value("mic_gain")).toBeUndefined();
    expect(session.driver.eq()!.bands.map((b) => b.freqHz)).toEqual([30, 200, 1300, 3000, 9000]);
    const model = models().find((m) => m.id === "tanchjim.fission")!;
    expect(model.settings).toEqual([]);
    await expect(session.set("mic_gain", 0)).rejects.toThrow(/no `mic_gain` setting/);
  });

  it("leaves an EQ with an unknown filter type alone, and says so in both languages", async () => {
    const options = { ...BUNNY_SIM, bands: BUNNY_SIM.bands.map((b, i) => (i === 2 ? { ...b, type: 7 } : b)) };
    const { session, updates, sent } = connect("tanchjim.bunny", options);
    await session.init();
    expect(session.driver.eq()).toBeUndefined();
    const warning = updates.find((u) => u.type === "warning");
    if (warning?.type !== "warning") throw new Error("no warning");
    expect(warning.text).toBe(
      "The device reports filter type 7 on EQ band 3, which dacctl does not know, so it leaves the EQ alone. Please report this.",
    );
    expect(warningText(warning.text, "ko")).toBe(
      "장치가 EQ 밴드 3의 필터 종류를 dacctl이 모르는 값 7(으)로 알려 와서 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.",
    );
    const before = sent().length;
    const spec = models().find((m) => m.id === "tanchjim.bunny")!.eq!;
    await expect(session.setEq({ preampDb: 0, bands: spec.defaultBands })).rejects.toThrow(/filter type 7/);
    expect(sent()).toHaveLength(before);
  });
});

describe("KT Micro models", () => {
  /** The TANCHJIM models found by product string under KT Micro's vendor id (other brands', such as MOONDROP's, share it). */
  const ktmicroIds = () =>
    models()
      .filter((m) => m.vendor === "TANCHJIM" && m.productNames.length > 0 && m.nameFilters.some((f) => f.vendorId === 0x31b2))
      .map((m) => m.id);

  it("are the eleven DSP devices of the official app, found by product string", () => {
    expect(ktmicroIds()).toEqual([
      "tanchjim.one-dsp",
      "tanchjim.zero-dsp",
      "tanchjim.tanya-dsp",
      "tanchjim.zero-ultima",
      "tanchjim.bunny",
      "tanchjim.fission",
      "tanchjim.fission-rational",
      "tanchjim.ea-force",
      "tanchjim.fola",
      "tanchjim.origin-lost-manor",
      "tanchjim.dsp-s",
    ]);
    expect(identify(0x31b2, 0x0111, "TANCHJIM-ONE DSP")).toBe("tanchjim.one-dsp");
    expect(identify(0x31b2, 0x1119, "TANCHJIM-FISSION  DSP")).toBe("tanchjim.fission");
    expect(identify(0x31b2, 0x0111, "Kiwi Ears-Allegro PRO")).toBeUndefined();
    for (const pid of [0x0111, 0x1112, 0x1119]) {
      expect(hidFilters()).toContainEqual(expect.objectContaining({ vendorId: 0x31b2, productId: pid }));
    }
    expect(hidFilters().some((f) => f.vendorId === 0x31b2 && f.productId === undefined)).toBe(false);
  });

  it("have a microphone gain exactly where the official app shows it, and no global gain", () => {
    const ids = ktmicroIds();
    const withMic = models()
      .filter((m) => ids.includes(m.id) && m.settings.some((s) => s.key === "mic_gain"))
      .map((m) => m.id);
    expect(withMic).toEqual(["tanchjim.one-dsp", "tanchjim.zero-dsp", "tanchjim.tanya-dsp", "tanchjim.zero-ultima", "tanchjim.bunny"]);
    for (const model of models().filter((m) => ids.includes(m.id))) {
      expect(model.eq!.bands).toBe(5);
      expect(model.eq!.preampDb).toMatchObject({ min: 0, max: 0 });
      expect(model.eq!.filterTypes).toEqual(["peaking", "low_shelf", "high_shelf", "low_pass", "high_pass"]);
    }
  });

  /** The EQ panel hides the global gain row, and the start page's summary leaves it out, exactly when the spec's range is one value. */
  it("have no global gain to show, while every other TANCHJIM model with an EQ keeps it", () => {
    const model = (id: string) => models().find((m) => m.id === id)!;
    const ids = ktmicroIds();
    // Other brands' EQs without a global gain (MOONDROP's KT Micro and parameter HID models) hide it the same way.
    for (const m of models().filter((m) => m.eq && m.vendor === "TANCHJIM")) {
      expect(hasGlobalGain(m.eq!), m.id).toBe(!ids.includes(m.id));
    }
    expect(hasGlobalGain(model("nicehck.octave").eq!)).toBe(true);
    expect(hasGlobalGain(model("tanchjim.one-dsp").eq!)).toBe(false);
    expect(controlSummary(model("tanchjim.one-dsp"))).toEqual(["5-band PEQ", "Microphone gain"]);
    expect(controlSummary(model("tanchjim.fission"))).toEqual(["5-band PEQ"]);
    expect(controlSummary(model("fiio.btr25"))).toEqual(["10-band PEQ", "Presets", "Global gain"]);
    expect(controlSummary(model("nicehck.octave"), 9)).toContain("Global gain");
  });

  it.each(["tanchjim.zero-dsp", "tanchjim.tanya-dsp", "tanchjim.zero-ultima", "tanchjim.ea-force", "tanchjim.fola", "tanchjim.dsp-s"])(
    "%s opens in its simulator with the app's default EQ",
    async (id) => {
      const { findSimulator } = await import("../src/mocks/index.ts");
      const link = findSimulator(id)!.create();
      const session = new Session(link, new Driver(id));
      expect(await session.init()).toBe(0);
      const eq = session.driver.eq()!;
      expect(eq.bands.map((b) => b.freqHz)).toEqual([30, 200, 1300, 1800, 7700]);
      expect(eq.bands.map((b) => b.gainDb)).toEqual([-3.2, -5.8, -0.5, -3.8, -3.5]);
    },
  );
});
