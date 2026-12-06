import { describe, expect, it } from "vitest";
import { translate } from "../src/i18n.ts";
import { HID_BLOCKERS, type HidEnvironment, hidBlocker, hidBlockerText } from "../src/support.ts";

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

describe("hidBlockerText", () => {
  const texts = (["en", "ko"] as const).flatMap((lang) => HID_BLOCKERS.map((reason) => ({ lang, text: hidBlockerText(reason, lang) })));

  it("is English outside a page", () => {
    expect(hidBlockerText("unsupported").tip).toBe("Connect device: not available in this browser");
  });

  it("points to the simulators in every notice", () => {
    expect(hidBlockerText("insecure", "en").notice).toMatch(/You can still try a simulated device\.$/);
    for (const { lang, text } of texts) expect(text.notice.endsWith(` ${translate(lang, "blocker.trySimulator")}`)).toBe(true);
  });

  it("keeps Connect's name at the start of its tooltip", () => {
    for (const { lang, text } of texts) expect(text.tip.startsWith(`${translate(lang, "connect.device")}: `)).toBe(true);
  });

  it("explains the intro in one sentence", () => {
    for (const { text } of texts) expect(text.intro.match(/[.!?](\s|$)/g)).toHaveLength(1);
  });
});
