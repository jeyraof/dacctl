import { type Lang, lang, type MessageKey, translate } from "./i18n.ts";

/**
 * Whether this page can reach USB devices over WebHID and, if not, why, with the words the UI uses to
 * say so. Pure: the environment comes in as an argument, so tests can fake each case.
 *
 * Support is decided by feature detection only. The platform (platform.ts) only picks the words: an Android
 * phone is told what WebHID needs there, never kept from trying because of a version number.
 */

/**
 * Why WebHID is unavailable:
 * - `insecure`: the page is not a secure context (not HTTPS or localhost). Chrome hides `navigator.hid`
 *   there too, so this is checked first: the browser itself may be fine.
 * - `unsupported`: the browser has no WebHID (Firefox, Safari, the browsers on iPhone and iPad).
 * - `unsupportedAndroid`: the same on Android, where Chrome has WebHID from version 158 on Android 17 and
 *   later (Chrome 158 release notes, 2026-11). On the one phone tried so far, its picker didn't open
 *   (docs/architecture.md).
 * - `blocked`: a permissions policy disallows `hid`, as for a page embedded in another site's frame
 *   without `allow="hid"`.
 */
export type HidBlocker = "insecure" | "unsupported" | "unsupportedAndroid" | "blocked";

/** The parts of `window` the check reads. */
export interface HidEnvironment {
  readonly isSecureContext: boolean;
  /** `navigator`: only whether it has `hid` matters. */
  readonly navigator: object;
  /** `document`: read for `permissionsPolicy`, or the older `featurePolicy`, where the browser has one. */
  readonly document: object;
  /** Whether the system is Android (`Platform.android`): only words the reason for a browser without WebHID. */
  readonly android: boolean;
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
  if (!("hid" in env.navigator)) return env.android ? "unsupportedAndroid" : "unsupported";
  if (!policyAllowsHid(env.document)) return "blocked";
  return null;
}

export interface HidBlockerText {
  /** Shown in the notice each time the user tries to connect. Ends with a pointer to the simulators. */
  readonly notice: string;
  /** One calm sentence on the start screen (start.ts), in place of its lead paragraph. */
  readonly intro: string;
  /** Connect's accessible name, and its tooltip in the collapsed sidebar. Starts with Connect's name ("Connect device: "). */
  readonly tip: string;
}

/** Every reason, for tests. */
export const HID_BLOCKERS: readonly HidBlocker[] = ["insecure", "unsupported", "unsupportedAndroid", "blocked"];

/** What the UI says about `reason`, in `language` (the page's by default). */
export function hidBlockerText(reason: HidBlocker, language: Lang = lang): HidBlockerText {
  const say = (key: MessageKey) => translate(language, key);
  return {
    notice: `${say(`blocker.${reason}.notice`)} ${say("blocker.trySimulator")}`,
    intro: say(`blocker.${reason}.intro`),
    tip: say(`blocker.${reason}.tip`),
  };
}

/** Why WebHID is unavailable, as the Protocol log says it (in English, like the rest of the log). */
export function hidBlockerLog(reason: HidBlocker): string {
  switch (reason) {
    case "insecure":
      return "WebHID unavailable: not a secure context (HTTPS or localhost)";
    case "unsupported":
    case "unsupportedAndroid":
      return "WebHID unavailable: the browser has no navigator.hid";
    case "blocked":
      return "WebHID unavailable: a permissions policy blocks hid";
  }
}
