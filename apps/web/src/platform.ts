/**
 * What the page can tell about the browser and the system it runs on. Used only to word explanations (an
 * Android phone is told what WebHID needs there) and for the Protocol log's environment line. Whether to try
 * WebHID is never decided from this: that is feature detection (support.ts). None of it goes to the usage
 * statistics (analytics.ts).
 *
 * Chromium browsers describe themselves in `navigator.userAgentData` (User-Agent Client Hints): brands with
 * their major versions, the platform and whether it is mobile right away, full versions and the platform's
 * version on request (`getHighEntropyValues`). Other browsers have only `navigator.userAgent`. Chrome freezes
 * parts of that string: on Android it always reads "Android 10; K", so the Android version is taken from it
 * only when it reads otherwise (another browser).
 */

interface Brand {
  readonly brand: string;
  readonly version: string;
}

/** The parts of `navigator.userAgentData` read here (not in TypeScript's DOM types). */
interface UaData {
  readonly brands?: readonly Brand[];
  readonly mobile?: boolean;
  readonly platform?: string;
  getHighEntropyValues?(hints: string[]): Promise<{ platformVersion?: string; fullVersionList?: readonly Brand[] }>;
}

export interface Platform {
  /** Where this came from: Client Hints, or the user agent string of a browser without them. */
  readonly source: "userAgentData" | "userAgent";
  /** Whether the system is Android. */
  readonly android: boolean;
  /**
   * The browser's brand and version, such as "Google Chrome" and "158" (the full version, "158.0.7400.50",
   * once `platformDetails` got it). `null` when unknown, as from the user agent string.
   */
  readonly browser: { readonly name: string; readonly version: string } | null;
  /** The system, as Client Hints name it ("Android", "Windows", "macOS"…), or `null` when unknown. */
  readonly os: string | null;
  /** The system's version, such as "16.0.0", or `null` when unknown (always, until `platformDetails`). */
  readonly osVersion: string | null;
  /** Whether the browser says it is a mobile one; `null` when it doesn't say. */
  readonly mobile: boolean | null;
  /** `navigator.userAgent`. */
  readonly userAgent: string;
}

function uaDataOf(navigator: object): UaData | null {
  const data = (navigator as { userAgentData?: unknown }).userAgentData;
  return typeof data === "object" && data !== null ? (data as UaData) : null;
}

/**
 * The brand that names the browser among Client Hints brands: never a made-up "Not A Brand" one (GREASE),
 * and "Chromium" only when there is no other.
 */
export function browserBrand(brands: readonly Brand[]): { name: string; version: string } | null {
  const real = brands.filter(
    (b) => typeof b?.brand === "string" && typeof b.version === "string" && !/^not.?a.?brand$/i.test(b.brand.trim()),
  );
  const pick = real.find((b) => b.brand !== "Chromium") ?? real[0];
  return pick ? { name: pick.brand, version: pick.version } : null;
}

/** The Android version in a user agent string, unless it is Chrome's frozen "Android 10; K". */
function androidVersion(userAgent: string): string | null {
  const match = /\bAndroid\s+(\d+(?:\.\d+)*)(;\s*K\))?/.exec(userAgent);
  if (!match || (match[1] === "10" && match[2])) return null;
  return match[1];
}

/** What the browser says about itself right away: no full versions, no system version. */
export function platformOf(navigator: object): Platform {
  const userAgent = String((navigator as { userAgent?: unknown }).userAgent ?? "");
  const uaAndroid = /\bAndroid\b/.test(userAgent);
  const data = uaDataOf(navigator);
  if (!data) {
    return {
      source: "userAgent",
      android: uaAndroid,
      browser: null,
      os: uaAndroid ? "Android" : null,
      osVersion: uaAndroid ? androidVersion(userAgent) : null,
      mobile: null,
      userAgent,
    };
  }
  const os = typeof data.platform === "string" && data.platform !== "" ? data.platform : null;
  return {
    source: "userAgentData",
    android: os === null ? uaAndroid : os === "Android",
    browser: browserBrand(Array.isArray(data.brands) ? data.brands : []),
    os: os ?? (uaAndroid ? "Android" : null),
    osVersion: null,
    mobile: typeof data.mobile === "boolean" ? data.mobile : null,
    userAgent,
  };
}

/**
 * `platformOf`, with the browser's full version and the system's version where Client Hints give them.
 * Never rejects: without them, or if the browser doesn't answer within `timeoutMs`, it is `platformOf`.
 */
export async function platformDetails(navigator: object, timeoutMs = 1000): Promise<Platform> {
  const base = platformOf(navigator);
  const data = uaDataOf(navigator);
  if (typeof data?.getHighEntropyValues !== "function") return base;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const values = await Promise.race([
      data.getHighEntropyValues(["platformVersion", "fullVersionList"]),
      new Promise<null>((resolve) => {
        timer = setTimeout(() => resolve(null), timeoutMs);
      }),
    ]);
    if (!values) return base;
    const { platformVersion, fullVersionList } = values;
    return {
      ...base,
      browser: browserBrand(Array.isArray(fullVersionList) ? fullVersionList : []) ?? base.browser,
      osVersion: typeof platformVersion === "string" && platformVersion !== "" ? platformVersion : base.osVersion,
    };
  } catch {
    return base;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * The Protocol log's line about the browser and system, in English: "environment: Google Chrome
 * 158.0.7400.50 on Android 16.0.0 (mobile)". From the user agent string, or when Client Hints name no
 * browser, the string itself.
 */
export function environmentLine(platform: Platform): string {
  const quoted = `userAgent ${JSON.stringify(platform.userAgent)}`;
  if (platform.source === "userAgent") return `environment: ${quoted}`;
  const { browser, os, osVersion, mobile } = platform;
  const system = os ? [os, osVersion].filter((part) => part !== null).join(" ") : "an unknown platform";
  const kind = mobile === null ? "" : mobile ? " (mobile)" : " (not mobile)";
  const name = browser ? `${browser.name} ${browser.version}` : "an unknown browser";
  return `environment: ${name} on ${system}${kind}${browser ? "" : `; ${quoted}`}`;
}

function major(version: string): string {
  return version.split(".")[0];
}

/** A brand as people call it: "Chrome" for "Google Chrome", "Edge" for "Microsoft Edge". */
function shortBrand(name: string): string {
  return name.replace(/^(Google|Microsoft)\s+/, "");
}

/**
 * The system's and browser's major versions, as a notice names them ("Android 16, Chrome 158"), each only
 * when its version is known; `null` when neither is.
 */
export function versionsText(platform: Platform): string | null {
  const parts: string[] = [];
  if (platform.os && platform.osVersion) parts.push(`${platform.os} ${major(platform.osVersion)}`);
  if (platform.browser) parts.push(`${shortBrand(platform.browser.name)} ${major(platform.browser.version)}`);
  return parts.length > 0 ? parts.join(", ") : null;
}
