import { describe, expect, it } from "vitest";
import { HID_BLOCKER_TEXT, type HidEnvironment, hidBlocker } from "../src/support.ts";

/** A policy API that allows only `allowed`, knowing `known` features (all, if undefined). */
function policy(allowed: string[], known?: string[]) {
  return {
    allowsFeature: (feature: string) => allowed.includes(feature),
    ...(known ? { features: () => known } : {}),
  };
}

/** Chrome on an HTTPS page of its own: secure, with WebHID, `hid` allowed. */
function env(overrides: Partial<HidEnvironment> = {}): HidEnvironment {
  return {
    isSecureContext: true,
    navigator: { hid: {} },
    document: { featurePolicy: policy(["hid", "usb"], ["hid", "usb"]) },
    ...overrides,
  };
}

describe("hidBlocker", () => {
  it("is null where WebHID works", () => {
    expect(hidBlocker(env())).toBeNull();
  });

  it("is insecure off HTTPS and localhost", () => {
    expect(hidBlocker(env({ isSecureContext: false }))).toBe("insecure");
  });

  it("is unsupported without navigator.hid", () => {
    expect(hidBlocker(env({ navigator: {} }))).toBe("unsupported");
  });

  it("is blocked when the permissions policy disallows hid", () => {
    expect(hidBlocker(env({ document: { permissionsPolicy: policy(["usb"], ["hid", "usb"]) } }))).toBe("blocked");
    expect(hidBlocker(env({ document: { featurePolicy: policy(["usb"], ["hid", "usb"]) } }))).toBe("blocked");
    expect(hidBlocker(env({ document: { featurePolicy: policy([]) } }))).toBe("blocked");
  });

  it("checks secure context first: Chrome hides navigator.hid on insecure pages", () => {
    expect(hidBlocker(env({ isSecureContext: false, navigator: {} }))).toBe("insecure");
    expect(
      hidBlocker(env({ isSecureContext: false, navigator: {}, document: { featurePolicy: policy([]) } })),
    ).toBe("insecure");
  });

  it("checks for WebHID before the policy", () => {
    expect(hidBlocker(env({ navigator: {}, document: { featurePolicy: policy([]) } }))).toBe("unsupported");
  });

  it("prefers permissionsPolicy to the older featurePolicy", () => {
    const allows = policy(["hid"], ["hid"]);
    const denies = policy([], ["hid"]);
    expect(hidBlocker(env({ document: { permissionsPolicy: denies, featurePolicy: allows } }))).toBe("blocked");
    expect(hidBlocker(env({ document: { permissionsPolicy: allows, featurePolicy: denies } }))).toBeNull();
  });

  it("allows hid without a policy API", () => {
    expect(hidBlocker(env({ document: {} }))).toBeNull();
    expect(hidBlocker(env({ document: { permissionsPolicy: undefined, featurePolicy: null } }))).toBeNull();
    expect(hidBlocker(env({ document: { featurePolicy: {} } }))).toBeNull();
  });

  it("falls back to featurePolicy when permissionsPolicy is not a policy API", () => {
    const denies = policy([], ["hid"]);
    expect(hidBlocker(env({ document: { permissionsPolicy: {}, featurePolicy: denies } }))).toBe("blocked");
  });

  it("ignores a policy that doesn't know hid", () => {
    expect(hidBlocker(env({ document: { featurePolicy: policy(["usb"], ["usb"]) } }))).toBeNull();
  });
});

describe("HID_BLOCKER_TEXT", () => {
  it("points to the simulators in every notice", () => {
    for (const text of Object.values(HID_BLOCKER_TEXT)) {
      expect(text.notice).toMatch(/You can still try a simulated device\.$/);
    }
  });

  it("keeps Connect's name at the start of its tooltip", () => {
    for (const text of Object.values(HID_BLOCKER_TEXT)) expect(text.tip).toMatch(/^Connect device: /);
  });

  it("explains the intro in one sentence", () => {
    for (const text of Object.values(HID_BLOCKER_TEXT)) expect(text.intro.match(/[.!?](\s|$)/g)).toHaveLength(1);
  });
});
