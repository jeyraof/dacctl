import { describe, expect, it } from "vitest";
import { translate } from "../src/i18n.ts";
import { HID_BLOCKERS, type HidEnvironment, hidBlocker, hidBlockerLog, hidBlockerText } from "../src/support.ts";

/** A policy API that allows only `allowed`, knowing `known` features (all, if undefined). */
function policy(allowed: string[], known?: string[]) {
  return {
    allowsFeature: (feature: string) => allowed.includes(feature),
    ...(known ? { features: () => known } : {}),
  };
}

/** Chrome on a computer, on an HTTPS page of its own: secure, with WebHID, `hid` allowed. */
function env(overrides: Partial<HidEnvironment> = {}): HidEnvironment {
  return {
    isSecureContext: true,
    navigator: { hid: {} },
    document: { featurePolicy: policy(["hid", "usb"], ["hid", "usb"]) },
    android: false,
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

  it("words a browser without navigator.hid on Android apart", () => {
    expect(hidBlocker(env({ navigator: {}, android: true }))).toBe("unsupportedAndroid");
  });

  it("lets Android try wherever navigator.hid is there, whatever its versions", () => {
    expect(hidBlocker(env({ android: true }))).toBeNull();
    expect(hidBlocker(env({ android: true, isSecureContext: false, navigator: {} }))).toBe("insecure");
    expect(hidBlocker(env({ android: true, document: { featurePolicy: policy([]) } }))).toBe("blocked");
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
  const texts = (["en", "ko"] as const).flatMap((lang) =>
    HID_BLOCKERS.map((reason) => ({ lang, reason, text: hidBlockerText(reason, lang) })),
  );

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

  it("tells Android what WebHID needs there, in every part", () => {
    for (const lang of ["en", "ko"] as const) {
      const text = hidBlockerText("unsupportedAndroid", lang);
      for (const part of [text.notice, text.intro, text.tip]) {
        expect(part).toContain("Chrome 158");
        expect(part).toContain("Android 17");
      }
    }
    expect(hidBlockerText("unsupportedAndroid", "en")).toEqual({
      notice:
        "This browser can't connect to USB devices: it has no WebHID. On Android, WebHID needs Chrome 158 or later on Android 17 or later. Update Chrome and Android if you can, or use Chrome or Edge on a computer. You can still try a simulated device.",
      intro:
        "This browser can't connect to USB devices; to use your DAC, open DACctl in Chrome 158 or later on Android 17 or later, or in Chrome or Edge on a computer.",
      tip: "Connect device: needs Chrome 158 or later on Android 17 or later",
    });
  });

  it("doesn't say mobile browsers lack WebHID", () => {
    for (const { text } of texts) expect(`${text.notice} ${text.intro}`).not.toMatch(/mobile browsers|모바일 브라우저/);
    expect(hidBlockerText("unsupported", "en").notice).toContain("Firefox, Safari and the browsers on iPhone and iPad don't have it.");
    expect(hidBlockerText("unsupported", "ko").notice).toContain("Firefox, Safari와 iPhone·iPad의 브라우저에는 WebHID가 없어요.");
  });

  it("names Android only where it is the reason", () => {
    for (const { reason, text } of texts) {
      if (reason !== "unsupportedAndroid") expect(`${text.notice} ${text.intro} ${text.tip}`).not.toContain("Android");
    }
  });
});

describe("hidBlockerLog", () => {
  it("says why in English for the Protocol log", () => {
    expect(hidBlockerLog("insecure")).toBe("WebHID unavailable: not a secure context (HTTPS or localhost)");
    expect(hidBlockerLog("unsupported")).toBe("WebHID unavailable: the browser has no navigator.hid");
    expect(hidBlockerLog("unsupportedAndroid")).toBe("WebHID unavailable: the browser has no navigator.hid");
    expect(hidBlockerLog("blocked")).toBe("WebHID unavailable: a permissions policy blocks hid");
  });
});
