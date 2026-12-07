import { describe, expect, it } from "vitest";
import { browserBrand, environmentLine, type Platform, platformDetails, platformOf, versionsText } from "../src/platform.ts";

// Example values in the shapes browsers give them. Chrome's user agent string on Android is the reduced one:
// it always reads "Android 10; K" and a "158.0.0.0" version.
const ANDROID_CHROME_UA =
  "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Mobile Safari/537.36";
const MAC_CHROME_UA =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";
const ANDROID_FIREFOX_UA = "Mozilla/5.0 (Android 16; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0";
const MAC_SAFARI_UA =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Safari/605.1.15";

const brands = (version: string) => [
  { brand: "Chromium", version },
  { brand: "Google Chrome", version },
  { brand: "Not_A Brand", version: version.includes(".") ? "24.0.0.0" : "24" },
];

/** Chrome's `navigator` on `platform`, answering high-entropy hints with `platformVersion`, or as `answer` says. */
function chrome(
  platform: string,
  mobile: boolean,
  userAgent: string,
  answer: () => Promise<unknown> = async () => ({
    platformVersion: platform === "Android" ? "16.0.0" : "15.5.0",
    fullVersionList: brands("158.0.7400.50"),
  }),
) {
  return { userAgent, userAgentData: { brands: brands("158"), mobile, platform, getHighEntropyValues: answer } };
}

describe("browserBrand", () => {
  it("skips made-up brands and prefers a named browser to Chromium", () => {
    expect(browserBrand(brands("158"))).toEqual({ name: "Google Chrome", version: "158" });
    expect(
      browserBrand([
        { brand: "Not)A;Brand", version: "8" },
        { brand: "Chromium", version: "158" },
        { brand: "Microsoft Edge", version: "158" },
      ]),
    ).toEqual({ name: "Microsoft Edge", version: "158" });
    expect(browserBrand([{ brand: " Not A;Brand", version: "99" }, { brand: "Chromium", version: "158" }])).toEqual({
      name: "Chromium",
      version: "158",
    });
    expect(browserBrand([{ brand: "Not/A)Brand", version: "8" }])).toBeNull();
    expect(browserBrand([])).toBeNull();
  });
});

describe("platformOf", () => {
  it("reads Client Hints where the browser has them", () => {
    expect(platformOf(chrome("Android", true, ANDROID_CHROME_UA))).toEqual({
      source: "userAgentData",
      android: true,
      browser: { name: "Google Chrome", version: "158" },
      os: "Android",
      osVersion: null,
      mobile: true,
      userAgent: ANDROID_CHROME_UA,
    });
    expect(platformOf(chrome("macOS", false, MAC_CHROME_UA))).toMatchObject({ android: false, os: "macOS", mobile: false });
  });

  it("falls back to the user agent string for Android when Client Hints name no platform", () => {
    expect(platformOf(chrome("", true, ANDROID_CHROME_UA))).toMatchObject({ android: true, os: "Android", osVersion: null });
  });

  it("falls back to the user agent string without Client Hints", () => {
    expect(platformOf({ userAgent: ANDROID_FIREFOX_UA })).toEqual({
      source: "userAgent",
      android: true,
      browser: null,
      os: "Android",
      osVersion: "16",
      mobile: null,
      userAgent: ANDROID_FIREFOX_UA,
    });
    expect(platformOf({ userAgent: MAC_SAFARI_UA })).toMatchObject({ source: "userAgent", android: false, os: null, osVersion: null });
  });

  it("doesn't take Chrome's frozen Android 10 for the version", () => {
    expect(platformOf({ userAgent: ANDROID_CHROME_UA })).toMatchObject({ android: true, osVersion: null });
  });

  it("copes with an empty navigator", () => {
    expect(platformOf({})).toMatchObject({ source: "userAgent", android: false, userAgent: "" });
    expect(platformOf({ userAgentData: null })).toMatchObject({ source: "userAgent" });
  });
});

describe("platformDetails", () => {
  it("adds the full browser version and the system's version", async () => {
    expect(await platformDetails(chrome("Android", true, ANDROID_CHROME_UA))).toMatchObject({
      android: true,
      browser: { name: "Google Chrome", version: "158.0.7400.50" },
      os: "Android",
      osVersion: "16.0.0",
    });
  });

  it("keeps what it has when the browser refuses, gives nothing, or doesn't answer", async () => {
    const base = platformOf(chrome("Android", true, ANDROID_CHROME_UA));
    expect(await platformDetails(chrome("Android", true, ANDROID_CHROME_UA, () => Promise.reject(new Error("no"))))).toEqual(base);
    expect(await platformDetails(chrome("Android", true, ANDROID_CHROME_UA, async () => ({})))).toEqual(base);
    expect(await platformDetails(chrome("Android", true, ANDROID_CHROME_UA, () => new Promise(() => undefined)), 10)).toEqual(base);
    expect(
      await platformDetails(
        chrome("Android", true, ANDROID_CHROME_UA, () => {
          throw new Error("sync");
        }),
      ),
    ).toEqual(base);
  });

  it("is platformOf without Client Hints", async () => {
    expect(await platformDetails({ userAgent: ANDROID_FIREFOX_UA })).toEqual(platformOf({ userAgent: ANDROID_FIREFOX_UA }));
  });
});

describe("environmentLine", () => {
  it("names the browser and system", async () => {
    expect(environmentLine(await platformDetails(chrome("Android", true, ANDROID_CHROME_UA)))).toBe(
      "environment: Google Chrome 158.0.7400.50 on Android 16.0.0 (mobile)",
    );
    expect(environmentLine(platformOf(chrome("macOS", false, MAC_CHROME_UA)))).toBe("environment: Google Chrome 158 on macOS (not mobile)");
  });

  it("quotes the user agent string without Client Hints, or when they name no browser", () => {
    expect(environmentLine(platformOf({ userAgent: MAC_SAFARI_UA }))).toBe(`environment: userAgent "${MAC_SAFARI_UA}"`);
    const nameless = { userAgent: ANDROID_CHROME_UA, userAgentData: { brands: [], platform: "Android" } };
    expect(environmentLine(platformOf(nameless))).toBe(
      `environment: an unknown browser on Android; userAgent "${ANDROID_CHROME_UA}"`,
    );
  });
});

describe("versionsText", () => {
  const android: Platform = {
    source: "userAgentData",
    android: true,
    browser: { name: "Google Chrome", version: "158.0.7400.50" },
    os: "Android",
    osVersion: "16.0.0",
    mobile: true,
    userAgent: ANDROID_CHROME_UA,
  };

  it("names the major versions it knows", () => {
    expect(versionsText(android)).toBe("Android 16, Chrome 158");
    expect(versionsText({ ...android, osVersion: null })).toBe("Chrome 158");
    expect(versionsText({ ...android, browser: { name: "Samsung Internet", version: "29.0" } })).toBe("Android 16, Samsung Internet 29");
    expect(versionsText({ ...android, browser: null })).toBe("Android 16");
    expect(versionsText({ ...android, browser: null, osVersion: null })).toBeNull();
  });
});
