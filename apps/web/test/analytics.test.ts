import { afterEach, describe, expect, it } from "vitest";
import { clip, type EventParams, MAX_VALUE_LENGTH, modelParams, track, unsupportedParams } from "../src/analytics.ts";

/** Statistics events pushed to Google Tag Manager's `dataLayer` (docs/analytics.md). */

const global = globalThis as { dataLayer?: unknown };

/** Gives the page a `dataLayer`, as index.html does on the production host. */
function withDataLayer(): unknown[] {
  const dataLayer: unknown[] = [];
  global.dataLayer = dataLayer;
  return dataLayer;
}

afterEach(() => {
  delete global.dataLayer;
});

const BTR25 = { id: "fiio.btr25", vendor: "FiiO", name: "BTR25", verified: true };
const TONFA = { id: "ibasso.dc-tonfa", vendor: "iBasso", name: "DC-Tonfa", verified: true };
const KA17 = { id: "fiio.ka17", vendor: "FiiO", name: "KA17", verified: false };

/** Every parameter of every event, as each push resets those its event does not have. */
const RESET = {
  device_model: undefined,
  device_vendor: undefined,
  device_name: undefined,
  device_verified: undefined,
  device_firmware: undefined,
  device_vid: undefined,
  device_pid: undefined,
  device_product: undefined,
  unsupported_model: undefined,
};

describe("track", () => {
  it("does nothing without a dataLayer, or with one that is not an array", () => {
    expect(() => track("dacctl_simulator_opened", modelParams(BTR25))).not.toThrow();
    expect(global.dataLayer).toBeUndefined();
    for (const value of [null, {}, "x", { push: () => undefined }]) {
      global.dataLayer = value;
      expect(() => track("dacctl_simulator_opened", modelParams(BTR25))).not.toThrow();
      expect(global.dataLayer).toBe(value);
    }
  });

  it("never throws, even if the push does", () => {
    const dataLayer = withDataLayer();
    dataLayer.push = () => {
      throw new Error("blocked");
    };
    expect(() => track("dacctl_simulator_opened", modelParams(BTR25))).not.toThrow();
  });

  it("pushes dacctl_device_connected with the model and the firmware", () => {
    const dataLayer = withDataLayer();
    track("dacctl_device_connected", { ...modelParams(TONFA), device_firmware: "1.3.0A" });
    expect(dataLayer).toStrictEqual([
      {
        event: "dacctl_device_connected",
        ...RESET,
        device_model: "ibasso.dc-tonfa",
        device_vendor: "iBasso",
        device_name: "DC-Tonfa",
        device_verified: true,
        device_firmware: "1.3.0A",
      },
    ]);
  });

  it("pushes dacctl_device_connected with an empty firmware when the device reported none", () => {
    const dataLayer = withDataLayer();
    track("dacctl_device_connected", { ...modelParams(KA17), device_firmware: "" });
    expect(dataLayer).toStrictEqual([
      {
        event: "dacctl_device_connected",
        ...RESET,
        device_model: "fiio.ka17",
        device_vendor: "FiiO",
        device_name: "KA17",
        device_verified: false,
        device_firmware: "",
      },
    ]);
  });

  it("pushes dacctl_device_unsupported with the USB ids, product string and unsupported model", () => {
    const dataLayer = withDataLayer();
    track(
      "dacctl_device_unsupported",
      unsupportedParams({ vendorId: 0x2972, productId: 0x1234, productName: "FIIO K17" }, "fiio.k17"),
    );
    track("dacctl_device_unsupported", unsupportedParams({ vendorId: 0x1234, productId: 0xabc, productName: "" }, undefined));
    expect(dataLayer).toStrictEqual([
      {
        event: "dacctl_device_unsupported",
        ...RESET,
        device_vid: "0x2972",
        device_pid: "0x1234",
        device_product: "FIIO K17",
        unsupported_model: "fiio.k17",
      },
      {
        event: "dacctl_device_unsupported",
        ...RESET,
        device_vid: "0x1234",
        device_pid: "0x0ABC",
        device_product: "",
        unsupported_model: "",
      },
    ]);
  });

  it("pushes dacctl_simulator_opened with the model", () => {
    const dataLayer = withDataLayer();
    track("dacctl_simulator_opened", modelParams(BTR25));
    expect(dataLayer).toStrictEqual([
      {
        event: "dacctl_simulator_opened",
        ...RESET,
        device_model: "fiio.btr25",
        device_vendor: "FiiO",
        device_name: "BTR25",
        device_verified: true,
      },
    ]);
  });

  it("resets the other events' parameters, so none carries over to a later event", () => {
    const dataLayer = withDataLayer();
    track("dacctl_device_unsupported", unsupportedParams({ vendorId: 0x2972, productId: 1, productName: "X" }, "fiio.k17"));
    track("dacctl_device_connected", { ...modelParams(BTR25), device_firmware: "" });
    // Google Tag Manager's data model: later pushes overwrite keys, `undefined` included, and keep the rest.
    const model = Object.assign({}, ...(dataLayer as object[]));
    expect(model).toStrictEqual({
      event: "dacctl_device_connected",
      ...RESET,
      ...modelParams(BTR25),
      device_firmware: "",
    });
  });

  it("clips string values to 100 characters", () => {
    const dataLayer = withDataLayer();
    track("dacctl_device_unsupported", unsupportedParams({ vendorId: 1, productId: 2, productName: "A".repeat(150) }, undefined));
    track("dacctl_device_connected", { ...modelParams(BTR25), device_firmware: "v".repeat(101) });
    const [unsupported, connected] = dataLayer as Record<string, unknown>[];
    expect(unsupported.device_product).toBe("A".repeat(100));
    expect(connected.device_firmware).toBe("v".repeat(100));
    expect(connected.device_verified).toBe(true);
  });
});

describe("clip", () => {
  it("keeps values up to 100 characters and cuts longer ones, never inside a surrogate pair", () => {
    expect(MAX_VALUE_LENGTH).toBe(100);
    expect(clip("")).toBe("");
    expect(clip("x".repeat(100))).toBe("x".repeat(100));
    expect(clip("x".repeat(101))).toBe("x".repeat(100));
    // "🎧" is two UTF-16 code units: at 99–100 it fits, at 100–101 it is dropped whole.
    expect(clip(`${"x".repeat(98)}🎧yy`)).toBe(`${"x".repeat(98)}🎧`);
    expect(clip(`${"x".repeat(99)}🎧y`)).toBe("x".repeat(99));
  });
});

describe("unsupportedParams", () => {
  it("trims the product string and drops control characters", () => {
    expect(unsupportedParams({ vendorId: 0x2fc6, productId: 0x6011, productName: "  Foo DAC\u0000\u0000 " }, undefined)).toStrictEqual({
      device_vid: "0x2FC6",
      device_pid: "0x6011",
      device_product: "Foo DAC",
      unsupported_model: "",
    });
  });
});

describe("names", () => {
  it("keep to GA4's limits: at most 40 characters, letters, digits and underscores, starting with a letter", () => {
    const params: { [E in keyof EventParams]: EventParams[E] } = {
      dacctl_device_connected: { ...modelParams(BTR25), device_firmware: "" },
      dacctl_device_unsupported: unsupportedParams({ vendorId: 0, productId: 0, productName: "" }, undefined),
      dacctl_simulator_opened: modelParams(BTR25),
    };
    const names = [...Object.keys(params), ...Object.values(params).flatMap((p) => Object.keys(p)), ...Object.keys(RESET)];
    for (const name of names) {
      expect(name, name).toMatch(/^[A-Za-z][A-Za-z0-9_]{0,39}$/);
      expect(name, name).not.toMatch(/^(google_|ga_|firebase_)/);
    }
    // RESET above lists exactly the parameters the events have.
    expect(new Set(Object.values(params).flatMap((p) => Object.keys(p)))).toEqual(new Set(Object.keys(RESET)));
  });
});
