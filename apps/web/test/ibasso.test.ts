import { beforeAll, describe, expect, it } from "vitest";
import { Driver } from "../wasm/dacctl_wasm.js";
import { type Hid8Model, MockHid8Link } from "../src/mocks/ibasso.ts";
import { findSimulator } from "../src/mocks/index.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

// iBasso HID8 models added from the official web app (Unverified). The runner itself is tested with the
// Tonfa and Elite simulators in session.test.ts. Expected frames are the official iBasso UAC web app's
// (https://ibasso.com/uac/, bundle index-CGS7YA-J.js, 2026-12-06); nothing here was checked on hardware.

beforeAll(initWasm);

function connect(model: Hid8Model) {
  const link = new MockHid8Link(model);
  const session = new Session(link, new Driver(`ibasso.${model}`));
  const sent = () => link.sent.map(hex);
  return { link, session, sent };
}

/** Lets the simulator apply a write and echo it. */
const settle = () => new Promise((r) => setTimeout(r, 10));

const NEWER: Hid8Model[] = ["dc07-pro", "dc07-ultra", "dc-nunchaku"];

describe("iBasso HID8 models from the official web app", () => {
  it.each(NEWER)("%s: runs the init queries and learns every setting", async (model) => {
    const { session, sent } = connect(model);
    expect(await session.init()).toBe(0);
    expect(sent()).toEqual([
      "58 F1 0E 00 00 00 00 00",
      "59 21 DE 00 00 00 00 00",
      "42 11 EE 00 00 00 00 00",
      "60 31 CE 00 00 00 00 00",
      "61 41 BE 00 00 00 00 00",
    ]);
    const d = session.driver;
    expect(d.model.verified).toBe(false);
    for (const spec of d.model.settings) expect(d.value(spec.key), spec.key).toBeDefined();
    expect([d.value("volume"), d.value("balance"), d.value("screen_timeout")]).toEqual([40, 0, 2]);
  });

  it.each(NEWER)("%s: has a simulator under its model id, without an alias", (model) => {
    const simulator = findSimulator(`ibasso.${model}`);
    expect(simulator?.modelId).toBe(`ibasso.${model}`);
    expect(simulator?.alias).toBeUndefined();
  });

  it("DC07 Pro: sets the gain to Mid with field 3 written as 00", async () => {
    const { link, session, sent } = connect("dc07-pro");
    link.groups[0x30] = [1, 12, 2, 5];
    await session.init();
    expect([session.driver.value("coaxial_output"), session.driver.value("balance")]).toEqual([1, 2]);
    await session.set("gain", 1);
    expect(sent().at(-1)).toBe("19 30 CF 00 01 0C 01 00");
    await session.set("volume", 41);
    expect(sent().at(-1)).toBe("01 10 EF 29 29 00 00 00");
    await settle();
    expect([link.groups[0x30], link.volume]).toEqual([[1, 12, 1, 0], 41]);
  });

  it("DC07 Ultra: keeps the DAC mode and DRE when turning the HP filter on", async () => {
    const { link, session, sent } = connect("dc07-ultra");
    await session.init();
    expect([session.driver.value("dac_mode"), session.driver.value("dre")]).toEqual([1, undefined]);
    await session.set("hp_filter", 1);
    expect(sent().at(-1)).toBe("11 20 DF 00 01 01 01 01");
    await session.set("dac_mode", 0);
    expect(sent().at(-1)).toBe("11 20 DF 00 01 01 00 01");
    await settle();
    expect(link.groups[0x20]).toEqual([1, 1, 0, 1]);
  });

  it("DC-Nunchaku: keeps the work mode when changing the screen timeout", async () => {
    const { link, session, sent } = connect("dc-nunchaku");
    await session.init();
    await session.set("amp_mode", 1);
    expect(sent().at(-1)).toBe("19 40 BF 00 00 00 02 01");
    await session.set("screen_timeout", 3);
    expect(sent().at(-1)).toBe("19 40 BF 00 00 00 03 01");
    await settle();
    expect(link.groups[0x40]).toEqual([0, 0, 3, 1]);
    await expect(session.set("gain", 2)).rejects.toThrow();
  });

  it("DC07 Pro: refuses group writes until the group was read", async () => {
    const { link, session, sent } = connect("dc07-pro");
    link.ignoredCommands.add(0x61);
    expect(await session.init()).toBe(1);
    await expect(session.set("screen_timeout", 3)).rejects.toThrow(/not known yet/);
    expect(sent().filter((f) => f.startsWith("19 40"))).toEqual([]);
    await session.set("digital_filter", 4);
    expect(sent().at(-1)).toBe("11 20 DF 00 04 00 00 00");
  });
});
