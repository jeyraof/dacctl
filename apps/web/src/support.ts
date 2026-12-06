/**
 * Whether this page can reach USB devices over WebHID and, if not, why, with the words the UI uses to
 * say so. Pure: the environment comes in as an argument, so tests can fake each case.
 */

/**
 * Why WebHID is unavailable:
 * - `insecure`: the page is not a secure context (not HTTPS or localhost). Chrome hides `navigator.hid`
 *   there too, so this is checked first: the browser itself may be fine.
 * - `unsupported`: the browser has no WebHID (Firefox, Safari, mobile browsers).
 * - `blocked`: a permissions policy disallows `hid`, as for a page embedded in another site's frame
 *   without `allow="hid"`.
 */
export type HidBlocker = "insecure" | "unsupported" | "blocked";

/** The parts of `window` the check reads. */
export interface HidEnvironment {
  readonly isSecureContext: boolean;
  /** `navigator`: only whether it has `hid` matters. */
  readonly navigator: object;
  /** `document`: read for `permissionsPolicy`, or the older `featurePolicy`, where the browser has one. */
  readonly document: object;
}

interface PolicyApi {
  allowsFeature(feature: string): boolean;
  features?(): string[];
}

function isPolicy(value: unknown): value is PolicyApi {
  return typeof (value as PolicyApi | null | undefined)?.allowsFeature === "function";
}

/**
 * Whether the page's permissions policy lets it use `hid`. Without a policy API there is nothing to go on,
 * so it is allowed. A policy that does not list `hid` among its features says nothing about it either:
 * `allowsFeature` answers false for names it doesn't know.
 */
function policyAllowsHid(document: object): boolean {
  const { permissionsPolicy, featurePolicy } = document as { permissionsPolicy?: unknown; featurePolicy?: unknown };
  const policy = [permissionsPolicy, featurePolicy].find(isPolicy);
  if (!policy) return true;
  if (typeof policy.features === "function" && !policy.features().includes("hid")) return true;
  return policy.allowsFeature("hid");
}

/** Why this page can't use WebHID, or `null` if it can. */
export function hidBlocker(env: HidEnvironment): HidBlocker | null {
  if (!env.isSecureContext) return "insecure";
  if (!("hid" in env.navigator)) return "unsupported";
  if (!policyAllowsHid(env.document)) return "blocked";
  return null;
}

export interface HidBlockerText {
  /** Shown in the notice each time the user tries to connect. Ends with a pointer to the simulators. */
  readonly notice: string;
  /** One calm sentence in the intro card, in place of the "plug in your DAC" paragraph. */
  readonly intro: string;
  /** Connect's accessible name, and its tooltip in the collapsed sidebar. Starts with "Connect device". */
  readonly tip: string;
}

const TRY_SIMULATOR = "You can still try a simulated device.";

export const HID_BLOCKER_TEXT: Readonly<Record<HidBlocker, HidBlockerText>> = {
  insecure: {
    notice: `Connecting to USB devices needs a secure page. Open DACctl over HTTPS or on localhost. ${TRY_SIMULATOR}`,
    intro: "USB devices can only be connected from a secure page; to use your DAC, open DACctl over HTTPS or on localhost.",
    tip: "Connect device: needs HTTPS or localhost",
  },
  unsupported: {
    notice:
      "This browser can't connect to USB devices: it has no WebHID. Use Chrome or Edge on a computer (Windows, " +
      `macOS, Linux or ChromeOS); Firefox, Safari and mobile browsers don't have it. ${TRY_SIMULATOR}`,
    intro: "This browser can't connect to USB devices; to use your DAC, open DACctl in Chrome or Edge on a computer.",
    tip: "Connect device: not available in this browser",
  },
  blocked: {
    notice: `This page is embedded in a way that blocks USB access. Open DACctl in its own tab to connect. ${TRY_SIMULATOR}`,
    intro: "USB access is blocked because DACctl is embedded in another page; to use your DAC, open it in its own tab.",
    tip: "Connect device: blocked in this embedded page",
  },
};
