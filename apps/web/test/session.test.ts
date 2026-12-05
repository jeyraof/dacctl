import { beforeAll, describe, expect, it } from "vitest";
import { Driver, type Update } from "../wasm/dacctl_wasm.js";
import { MockHid8Link } from "../src/mocks/ibasso.ts";
import { hex, Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

// The runner, driven through simulated iBasso HID8 devices. Other brands' devices are in <brand>.test.ts.

beforeAll(initWasm);

function connect(model: "tonfa" | "elite") {
  const link = new MockHid8Link(model);
  const updates: Update[] = [];
  const session = new Session(link, new Driver(`ibasso.dc-${model}`), {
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
