import { type Lang, lang, translate } from "./i18n.ts";
import { type Platform, versionsText } from "./platform.ts";

/**
 * The words of the connect flow (main.ts): its lines in the Protocol log, in English like the rest of the
 * log, and the notices for an attempt that opened no device, in the page's language. Pure, for tests.
 */

/**
 * A device picker that returns no device sooner than this (ms) never opened: nobody can open and close one
 * that fast. A slower empty result is the user closing it. On a Galaxy Z Fold7 (Android 17, Chrome 158,
 * 2026-12-07), `requestDevice` returned no device in 2 to 3 ms and no picker appeared.
 */
export const PICKER_MIN_MS = 250;

/** Whether the device picker was shown, judging by how many devices it returned and how long it took. */
export function pickerShown(devices: number, elapsedMs: number): boolean {
  return devices > 0 || elapsedMs >= PICKER_MIN_MS;
}

/** A USB id as the log and the notices write it: "0x2972". */
export function hex4(n: number): string {
  return `0x${n.toString(16).toUpperCase().padStart(4, "0")}`;
}

/** `n` with `noun`, plural unless one: "1 filter", "4 filters". */
export function count(n: number, noun: string): string {
  return `${n} ${noun}${n === 1 ? "" : "s"}`;
}

/** An error as the log shows it: with its name, which tells WebHID's `DOMException`s apart ("NotSupportedError: …"). */
export function errorText(error: unknown): string {
  if (!(error instanceof Error)) return String(error);
  return error.message ? `${error.name}: ${error.message}` : error.name;
}

/** How long a call took, as the log says it: "after 2 ms". */
export function after(elapsedMs: number): string {
  return `after ${Math.round(elapsedMs)} ms`;
}

type DeviceIds = Pick<HIDDevice, "productName" | "vendorId" | "productId">;

/** A HID device as the log shows it: its product string and USB ids. */
export function deviceText(device: DeviceIds): string {
  const name = device.productName ? JSON.stringify(device.productName) : "unnamed device";
  return `${name} (VID ${hex4(device.vendorId)}, PID ${hex4(device.productId)})`;
}

/**
 * The log line for what the device picker returned after `elapsedMs`; for no device sooner than
 * `PICKER_MIN_MS`, also that no picker opened.
 */
export function chosenLine(devices: readonly DeviceIds[], elapsedMs: number): string {
  if (devices.length > 0) {
    return `requestDevice: ${count(devices.length, "device")} chosen (${after(elapsedMs)}): ${devices.map(deviceText).join(", ")}`;
  }
  return `requestDevice: no device chosen (${after(elapsedMs)})${pickerShown(0, elapsedMs) ? "" : ": no picker opened"}`;
}

/** `text` without a final full stop, to end a sentence of a message that adds its own. */
function withoutStop(text: string): string {
  return text.trim().replace(/[.。]+$/, "");
}

/** The notice when an attempt failed with `error` (the browser's words) where nothing more is known. */
export function connectFailedNotice(error: string, language: Lang = lang): string {
  return translate(language, "notice.connectFailed", { error: withoutStop(error) });
}

/** The notice when a device (`name`: its product string) could not be opened, with `error`. */
export function openFailedNotice(name: string | undefined, error: string, language: Lang = lang): string {
  return name
    ? translate(language, "notice.openFailed", { name, error: withoutStop(error) })
    : translate(language, "notice.openFailedUnnamed", { error: withoutStop(error) });
}

/**
 * On Android, what WebHID needs there, and that it may not work on every phone yet, with the phone's
 * versions when known. Said after an attempt on Android that opened no device.
 */
function androidHint(platform: Platform, language: Lang): string {
  const versions = versionsText(platform);
  return versions ? translate(language, "notice.androidHintVersions", { versions }) : translate(language, "notice.androidHint");
}

/**
 * The notice when the device picker returned no device after `elapsedMs`. Sooner than `PICKER_MIN_MS`, it
 * never opened: the notice says so, and why that may be (the site's settings or a policy on a computer,
 * WebHID itself on Android). Later, the user closed it: `null`, nothing to say (the log has its line).
 */
export function noDeviceNotice(elapsedMs: number, platform: Platform, language: Lang = lang): string | null {
  if (pickerShown(0, elapsedMs)) return null;
  return platform.android
    ? `${translate(language, "notice.noPickerAndroid")} ${androidHint(platform, language)}`
    : translate(language, "notice.noPicker");
}

/**
 * The notice when `getDevices` or `requestDevice` rejected with `error` (the browser's words, or the error's
 * name), other than with a `SecurityError` (support.ts explains that one). On Android it adds what WebHID
 * needs there.
 */
export function connectErrorNotice(
  step: "getDevices" | "requestDevice",
  error: string,
  platform: Platform,
  language: Lang = lang,
): string {
  if (platform.android) return `${connectFailedNotice(error, language)} ${androidHint(platform, language)}`;
  return step === "requestDevice" ? translate(language, "notice.pickerFailed", { error }) : connectFailedNotice(error, language);
}
