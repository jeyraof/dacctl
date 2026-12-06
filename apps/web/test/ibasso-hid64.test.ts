import { beforeAll, describe, expect, it } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { type Hid64Model, MockHid64Link } from "../src/mocks/ibasso-hid64.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

// Expected frames are those the official iBasso UAC web app sends (docs/protocols/ibasso/hid64.md). The
// simulator follows the same document; no real device has been tried.

function connect(model: Hid64Model) {
  const link = new MockHid64Link(model);
  const updates: Update[] = [];
  const session = new Session(link, new Driver(`ibasso.${model}`), { onUpdates: (u) => updates.push(...u) });
  return { link, session, updates };
}

/** The first bytes of a frame, the rest of the 63 being zero. */
function head(frame: Uint8Array, length: number): string {
  expect(frame.length).toBe(63);
  expect(frame.slice(length).every((b) => b === 0)).toBe(true);
  return hex(frame.slice(0, length));
}

const range = (n: number) => [...Array(n).keys()];

describe("Session with an iBasso HID64 device", () => {
  it("reads every section, then the bands of Custom 1 to 3, as the official app does", async () => {
    const { link, session } = connect("dc04-ultra");
    expect(await session.init()).toBe(0);
    expect(link.sent.slice(0, 6).map((f) => head(f, 5))).toEqual([
      "80 3F 08 58 F0",
      "80 3F 08 42 10",
      "80 3F 08 59 20",
      "80 3F 08 60 30",
      "80 3F 08 61 40",
      "80 3F 08 63 50",
    ]);
    expect(link.sent.slice(6).map((f) => head(f, 5))).toEqual(
      [7, 8, 9].flatMap((slot) => range(10).map((band) => `80 09 1F 0${slot} 0${band}`)),
    );
    const d = session.driver;
    expect(d.firmware).toBe("1.54.30");
    expect([d.value("volume"), d.value("balance"), d.value("gain"), d.value("op_voltage"), d.value("theme_color")]).toEqual([40, 0, 1, 45, 4]);
    expect([d.value("eq_enabled"), d.value("eq_preset")]).toEqual([1, 8]);
    const eq = d.eq()!;
    expect(eq.preset).toBe(8);
    expect(eq.bands.map((b) => b.freqHz)).toEqual([32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]);
    expect(eq.bands[0]).toEqual({ freqHz: 32, q: 0.7, gainDb: 0, filter: "low_shelf" });
  });

  it("writes a whole section with the other fields as read, and waits for the acknowledgement", async () => {
    const { link, session } = connect("dc04-ultra");
    await session.init();
    const before = link.sent.length;
    await session.set("gain", 2);
    await session.set("op_voltage", 52);
    await session.set("mic_input", 1);
    await session.set("volume", 37);
    expect(link.sent.slice(before).map((f) => head(f, 10))).toEqual([
      "01 3F 08 19 30 00 0A 02 00 00",
      "01 3F 08 19 40 00 0C 02 00 04",
      // UAC section: the USB mode (1) and brightness (5) are written back as read.
      "01 3F 08 21 50 01 00 01 01 05",
      "01 3F 08 01 10 25 25 00 00 00",
    ]);
    expect(link.sections[0x30]).toEqual([0, 10, 2]);
    expect(link.sections[0x40]).toEqual([0, 12, 2, 0, 4]);
    expect(link.volume).toBe(37);
    expect(session.driver.value("op_voltage")).toBe(52);
  });

  it("resends a write the device dropped, as a DC04 Ultra is reported to do", async () => {
    const { link, session } = connect("dc04-ultra");
    await session.init();
    const before = link.sent.length;
    link.dropWrites = 1;
    await session.set("screen_timeout", 3);
    expect(link.sent.slice(before).map((f) => head(f, 10))).toEqual([
      "01 3F 08 19 40 00 05 03 00 04",
      "01 3F 08 19 40 00 05 03 00 04",
    ]);
    expect(link.sections[0x40][2]).toBe(3);
  });

  it("keeps what the Macchiato's app does not show, and writes the D18's own layout", async () => {
    const macchiato = connect("macchiato");
    await macchiato.session.init();
    await macchiato.session.set("device_language", 2);
    expect(head(macchiato.link.sent.at(-1)!, 10)).toBe("01 3F 08 19 40 00 05 01 02 04");
    expect(macchiato.session.driver.value("op_voltage")).toBeUndefined();

    const d18 = connect("d18");
    await d18.session.init();
    const before = d18.link.sent.length;
    await d18.session.set("gain", 2);
    await d18.session.set("dac_gain", 1);
    await d18.session.set("digital_filter", 3);
    await d18.session.set("device_language", 0);
    expect(d18.link.sent.slice(before).map((f) => head(f, 9))).toEqual([
      "01 3F 08 19 30 00 0A 00 02",
      "01 3F 08 19 30 00 0A 01 02",
      "01 3F 08 11 20 03 00 00 00",
      "01 3F 08 19 40 00 00 02 00",
    ]);
    expect(d18.link.sections[0x30]).toEqual([0, 10, 1, 2]);
  });

  it("switches to a custom slot, then reads its bands", async () => {
    const { link, session, updates } = connect("d18");
    await session.init();
    expect(session.driver.eq()).toBeUndefined();
    const before = link.sent.length;
    updates.length = 0;
    await session.set("eq_enabled", 1);
    await session.set("eq_preset", 9);
    expect(link.sent.slice(before).map((f) => head(f, 8))).toEqual([
      "01 3F 08 11 20 00 08 00",
      ...range(10).map((band) => `80 09 1F 07 0${band} 00 00 00`),
      "01 3F 08 11 20 00 09 00",
      ...range(10).map((band) => `80 09 1F 08 0${band} 00 00 00`),
    ]);
    expect(link.eqIndex).toBe(9);
    expect(updates).toContainEqual({ type: "setting", key: "eq_preset", value: 9 });
    const eq = session.driver.eq()!;
    expect([eq.preset, eq.preampDb, eq.bands[0].gainDb, eq.bands[2].gainDb]).toEqual([9, -4, 4, 1.5]);
  });

  it("applies an EQ to the selected custom slot, saves it and reads it back", async () => {
    const { link, session } = connect("dc04-ultra");
    await session.init();
    const eq = session.driver.eq()!;
    eq.bands[0] = { freqHz: 32, q: 0.7, gainDb: -3.5, filter: "low_shelf" };
    eq.bands[5] = { freqHz: 1000, q: 1.41, gainDb: 2.3, filter: "peaking" };
    eq.preampDb = -6;
    const before = link.sent.length;
    await session.setEq(eq);
    const sent = link.sent.slice(before);
    expect(sent).toHaveLength(22);
    expect(hex(sent[0].slice(0, 5))).toBe("01 09 1F 07 00");
    expect(hex(sent[0].slice(27, 35))).toBe("20 00 B3 00 80 FC 01 FA");
    expect(hex(sent[5].slice(27, 35))).toBe("E8 03 69 01 4D 02 02 FA");
    expect(head(sent[10], 7)).toBe("01 0A 04 07 00 FF FF");
    expect(head(sent[11], 6)).toBe("01 01 04 00 00 02");
    expect(sent.slice(12).map((f) => head(f, 5))).toEqual(range(10).map((band) => `80 09 1F 07 0${band}`));
    expect([link.eqDone, link.saves]).toEqual([1, 1]);
    expect(link.slots[7].bands[0]).toEqual({ freq: 32, q: 179, gain: -896, type: 1 });
    expect(link.slots[7].totalGain).toBe(-6);
    const read = session.driver.eq()!;
    expect(read.bands[0]).toEqual({ freqHz: 32, q: 0.7, gainDb: -3.5, filter: "low_shelf" });
    expect(read.bands[5]).toEqual({ freqHz: 1000, q: 1.41, gainDb: 2.3, filter: "peaking" });
    expect(read.preampDb).toBe(-6);
  });

  it("refuses to edit a built-in preset, whose bands cannot be read", async () => {
    const { session } = connect("macchiato");
    await session.init();
    expect([session.driver.value("eq_enabled"), session.driver.value("eq_preset")]).toEqual([1, 3]);
    expect(session.driver.eq()).toBeUndefined();
    const flat = { preampDb: 0, bands: session.driver.model.eq!.defaultBands };
    await expect(session.setEq(flat)).rejects.toThrow("built-in");
  });

  it("reports that the EQ has nothing to show once it is turned off", async () => {
    const { link, session, updates } = connect("dc04-ultra");
    await session.init();
    expect(session.driver.eq()).toBeDefined();
    updates.length = 0;
    await session.set("eq_enabled", 0);
    expect(head(link.sent.at(-1)!, 8)).toBe("01 3F 08 11 20 00 00 00");
    expect(updates).toContainEqual({ type: "eq" });
    expect(session.driver.eq()).toBeUndefined();
    // Turning it back on goes back to Custom 1.
    await session.set("eq_enabled", 1);
    expect(link.eqIndex).toBe(8);
    expect(session.driver.value("eq_preset")).toBe(8);
  });
});
