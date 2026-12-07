import type { Reconnect } from "../wasm/dacctl_wasm.js";

/**
 * When to try opening a device that came back, counted from its `connect` event, until one try works. A device
 * that has just enumerated may not open at once; the official TOPPING web app tries 300, 1000, 2500 and 5000 ms
 * after the event (its HID reconnect watcher).
 */
export const OPEN_RETRY_MS: readonly number[] = [300, 1000, 2500, 5000];

/** What identifies a WebHID device across a re-enumeration, which makes it a new object (WebHID shows no serial number). */
export interface HidIdentity {
  readonly vendorId: number;
  readonly productId: number;
  readonly productName: string;
}

/** Whether two WebHID devices are the same model by USB ids and product string. */
export function sameHidDevice(a: HidIdentity, b: HidIdentity): boolean {
  return a.vendorId === b.vendorId && a.productId === b.productId && a.productName === b.productName;
}

export interface ReconnectHooks<D> {
  /** Whether a device is the one followed (a re-enumerated device is a new object). */
  same(a: D, b: D): boolean;
  /** It dropped off as expected: close its session and say that it is coming back. */
  dropped(): void;
  /** Opens the device that came back and starts reading it. Rejects when it cannot be opened yet. */
  open(device: D): Promise<void>;
  /** It is open again. */
  back(): void;
  /** It did not come back, or could not be opened, within the time limit. */
  failed(): void;
  /** A line for the Protocol log. */
  log(text: string): void;
}

type Phase = "watching" | "waiting" | "opening" | "over";

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * Follows a change after which the device drops off USB and comes back (`Driver.reconnectAfter`, an action's
 * `after: "reconnect"`; a TOPPING DX1 II waking from standby). A disconnect within `watchMs` of the change is
 * expected: the page is not closed as for a lost device, and the same device is opened again and read when it
 * is connected (tried at `OPEN_RETRY_MS`), until `timeoutMs`. A disconnect later than `watchMs` is a real one.
 */
export class ExpectedReconnect<D> {
  private phase: Phase = "watching";
  private timer: ReturnType<typeof setTimeout>;
  /** The time limit passed while a try to open it was still going. */
  private late = false;

  constructor(
    private readonly device: D,
    readonly reconnect: Reconnect,
    private readonly hooks: ReconnectHooks<D>,
  ) {
    this.timer = setTimeout(() => this.watchOver(), reconnect.watchMs);
  }

  /** Whether it still follows the device: watching for the drop, or waiting for it to come back. */
  get active(): boolean {
    return this.phase !== "over";
  }

  /** Whether the device dropped off and is being waited for. */
  get waiting(): boolean {
    return this.phase === "waiting" || this.phase === "opening";
  }

  /** A device was disconnected. Whether it was the expected drop (the caller then leaves the page open). */
  disconnected(device: D): boolean {
    if (this.phase !== "watching" || !this.hooks.same(device, this.device)) return false;
    clearTimeout(this.timer);
    this.phase = "waiting";
    this.timer = setTimeout(() => this.timeUp(), this.reconnect.timeoutMs);
    this.hooks.log(`the device dropped off USB as expected; waiting up to ${this.reconnect.timeoutMs} ms for it to come back`);
    this.hooks.dropped();
    return true;
  }

  /** A device was connected. Whether it is the one waited for (it is then opened). */
  connected(device: D): boolean {
    if (!this.waiting || !this.hooks.same(device, this.device)) return false;
    if (this.phase === "waiting") void this.open(device);
    return true;
  }

  /** Stops following the device. */
  cancel(): void {
    clearTimeout(this.timer);
    this.phase = "over";
  }

  private async open(device: D): Promise<void> {
    this.phase = "opening";
    this.hooks.log("the device is back; opening it");
    let waited = 0;
    for (const at of OPEN_RETRY_MS) {
      await sleep(at - waited);
      waited = at;
      if (this.phase !== "opening") return;
      try {
        await this.hooks.open(device);
      } catch (error) {
        this.hooks.log(`could not open it ${at} ms after it came back: ${error instanceof Error ? error.message : String(error)}`);
        continue;
      }
      if (this.phase !== "opening") return;
      this.cancel();
      this.hooks.log("reconnected");
      this.hooks.back();
      return;
    }
    if (this.phase !== "opening") return;
    // Wait for another `connect` event, unless the time is up.
    this.phase = "waiting";
    if (this.late) this.timeUp();
  }

  private watchOver(): void {
    if (this.phase !== "watching") return;
    this.phase = "over";
    this.hooks.log(`the device stayed connected for ${this.reconnect.watchMs} ms after the change`);
  }

  private timeUp(): void {
    if (this.phase === "opening") {
      this.late = true;
      return;
    }
    if (this.phase !== "waiting") return;
    this.phase = "over";
    this.hooks.log(`the device did not come back within ${this.reconnect.timeoutMs} ms`);
    this.hooks.failed();
  }
}
