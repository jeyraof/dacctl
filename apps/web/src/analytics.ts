/**
 * Usage statistics: events pushed to Google Tag Manager's `dataLayer` (docs/analytics.md).
 *
 * index.html creates `window.dataLayer` and loads Google Tag Manager on the production host only. On every
 * other host (dev servers, `vite preview`, tests) there is no `dataLayer` and `track` does nothing.
 *
 * The events carry the model, and for a device that isn't supported its USB ids and product string. Never
 * serial numbers, settings values, EQ data, Protocol log contents or anything about the user.
 */
import type { ModelInfo } from "../wasm/dacctl_wasm.js";

/** What every event about a model dacctl knows carries. */
export interface ModelParams {
  /** Model id, such as "fiio.btr25". */
  device_model: string;
  /** Vendor, such as "FiiO". */
  device_vendor: string;
  /** Model name, such as "BTR25". */
  device_name: string;
  /** Whether the model is verified on a real device. */
  device_verified: boolean;
}

/** The events and their parameters. Names keep to GA4's limits: at most 40 characters. */
export interface EventParams {
  /** A real device was opened and its initial settings read succeeded: it shows "Connected". */
  dacctl_device_connected: ModelParams & {
    /** The firmware version the driver reported during that read, or "" if it reported none. */
    device_firmware: string;
  };
  /** Chrome's picker returned devices, none of them a supported model. Params of the one the notice names. */
  dacctl_device_unsupported: {
    /** USB vendor id, such as "0x2972". */
    device_vid: string;
    /** USB product id, such as "0x0095". */
    device_pid: string;
    /** USB product string, trimmed, or "" without one. */
    device_product: string;
    /** The model id `identifyUnsupported` gave (a model on the Unsupported list), or "" for any other device. */
    unsupported_model: string;
  };
  /** A simulator started (`?demo=`). */
  dacctl_simulator_opened: ModelParams;
}

export type EventName = keyof EventParams;
type ParamName = { [E in EventName]: keyof EventParams[E] }[EventName];

/**
 * Every parameter of every event, as `undefined`. Each push starts from these: Google Tag Manager keeps each
 * key in its data model until a later push sets it again, and `undefined` resets it, so a parameter of an
 * earlier event can't show up with a later one (a GA4 tag leaves out parameters that are `undefined`).
 * Unknown values of the event's own parameters are "", passed by the caller.
 */
const RESET: Record<ParamName, undefined> = {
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

/** GA4's limit on the length of a parameter value. */
export const MAX_VALUE_LENGTH = 100;

/** `value` cut to `MAX_VALUE_LENGTH` UTF-16 code units, never inside a surrogate pair. */
export function clip(value: string): string {
  if (value.length <= MAX_VALUE_LENGTH) return value;
  const cut = value.slice(0, MAX_VALUE_LENGTH);
  return /[\uD800-\uDBFF]$/.test(cut) ? cut.slice(0, -1) : cut;
}

/**
 * Pushes `{ event, ...params }` to `window.dataLayer`, with every other event's parameters reset and string
 * values clipped to `MAX_VALUE_LENGTH`. Does nothing without a `dataLayer` array, and never throws.
 */
export function track<E extends EventName>(event: E, params: EventParams[E]): void {
  try {
    const dataLayer = (globalThis as { dataLayer?: unknown }).dataLayer;
    if (!Array.isArray(dataLayer)) return;
    const values = Object.entries(params).map(([key, value]) => [key, typeof value === "string" ? clip(value) : value]);
    dataLayer.push({ event, ...RESET, ...Object.fromEntries(values) });
  } catch {
    // Statistics never get in the way of the app.
  }
}

/** The parameters every event about `model` carries. */
export function modelParams(model: Pick<ModelInfo, "id" | "vendor" | "name" | "verified">): ModelParams {
  return {
    device_model: model.id,
    device_vendor: model.vendor,
    device_name: model.name,
    device_verified: model.verified,
  };
}

function hex4(n: number): string {
  return `0x${n.toString(16).toUpperCase().padStart(4, "0")}`;
}

/**
 * The parameters of `dacctl_device_unsupported` for a picked device. Its product string loses control
 * characters (some devices pad it with NULs) and surrounding white space.
 */
export function unsupportedParams(
  device: Pick<HIDDevice, "vendorId" | "productId" | "productName">,
  unsupportedModel: string | undefined,
): EventParams["dacctl_device_unsupported"] {
  return {
    device_vid: hex4(device.vendorId),
    device_pid: hex4(device.productId),
    device_product: (device.productName ?? "").replace(/[\u0000-\u001F\u007F]/g, "").trim(),
    unsupported_model: unsupportedModel ?? "",
  };
}
