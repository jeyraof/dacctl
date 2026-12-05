import type { DeviceRequest, Driver, Eq, Update } from "../wasm/dacctl_wasm.js";
import type { HidLink } from "./link.ts";

export type LogKind = "tx" | "rx" | "info" | "warn" | "error";

export interface LogEntry {
  time: number;
  kind: LogKind;
  text: string;
}

export interface SessionEvents {
  onUpdates?(updates: Update[]): void;
  onLog?(entry: LogEntry): void;
}

export function hex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).toUpperCase().padStart(2, "0")).join(" ");
}

/** Report bytes for the log, prefixed with the report id when the device uses numbered reports. */
function frame(reportId: number, bytes: Uint8Array): string {
  return reportId === 0 ? hex(bytes) : `${hex(Uint8Array.of(reportId))}: ${hex(bytes)}`;
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

interface ReplyWait {
  request: DeviceRequest;
  resolve(received: boolean): void;
}

interface WaitingSet {
  value: number;
  done: Promise<void>;
}

/**
 * Platform runner for one connected device (see docs/architecture.md, "플랫폼 러너").
 *
 * - Every input report goes to `driver.handleInput` with its report id.
 * - Requests go out one at a time. A request that expects a reply waits up to `timeoutMs`
 *   for a report that `isReply` accepts and is resent up to `retries` times.
 * - After each request the session waits `settleMs` before sending the next one.
 */
export class Session {
  private queue: Promise<unknown> = Promise.resolve();
  private reply: ReplyWait | null = null;
  private waitingSets = new Map<string, WaitingSet>();
  private stopInput: () => void;
  private closed = false;

  constructor(
    private readonly link: HidLink,
    readonly driver: Driver,
    private readonly events: SessionEvents = {},
  ) {
    this.stopInput = link.onInput((reportId, data) => this.receive(reportId, data));
  }

  /**
   * Sends the driver's init queries in order, each followed by any queries the driver asks for after
   * it (such as one per EQ band once the band count is known). Resolves to the number of queries that
   * got no reply.
   */
  init(): Promise<number> {
    return this.enqueue(async () => {
      let unanswered = 0;
      const queue = this.driver.initRequests();
      for (let request = queue.shift(); request; request = queue.shift()) {
        if (!(await this.run(request))) unanswered++;
        queue.unshift(...this.driver.takeRequests());
      }
      return unanswered;
    });
  }

  /**
   * Changes one setting. The driver builds the frame when its turn comes, so group writes use the
   * latest known device state. Calls for a key whose write has not started yet collapse into one
   * write with the last value.
   */
  set(key: string, value: number): Promise<void> {
    const waiting = this.waitingSets.get(key);
    if (waiting) {
      waiting.value = value;
      return waiting.done;
    }
    const entry: WaitingSet = { value, done: Promise.resolve() };
    this.waitingSets.set(key, entry);
    entry.done = this.enqueue(async () => {
      this.waitingSets.delete(key);
      const requests = this.driver.set(key, entry.value);
      this.log("info", `set ${key} = ${entry.value}`);
      for (const request of requests) {
        if (!(await this.run(request))) throw new Error(`no reply to ${hex(request.data)}`);
      }
    });
    return entry.done;
  }

  /** Applies a whole EQ. The driver builds the frames when its turn comes. */
  setEq(eq: Eq): Promise<void> {
    return this.enqueue(async () => {
      const requests = this.driver.setEq(eq);
      this.log("info", `set EQ (${requests.length} frames)`);
      for (const request of requests) {
        if (!(await this.run(request))) throw new Error(`no reply to ${hex(request.data)}`);
      }
    });
  }

  async close(): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    this.stopInput();
    this.reply?.resolve(false);
    await this.link.close();
  }

  private enqueue<T>(task: () => Promise<T>): Promise<T> {
    const result = this.queue.then(() => {
      if (this.closed) throw new Error("device is disconnected");
      return task();
    });
    this.queue = result.catch(() => undefined);
    return result;
  }

  /** Sends one request. Resolves to false when it expected a reply and none arrived. */
  private async run(request: DeviceRequest): Promise<boolean> {
    // Copy into a fresh ArrayBuffer: WebHID rejects views of shared or resizable buffers.
    const data = new Uint8Array(request.data);
    for (let attempt = 0; attempt <= request.retries; attempt++) {
      if (this.closed) throw new Error("device is disconnected");
      const reply = request.expectsReply ? this.waitForReply(request) : null;
      this.log("tx", frame(request.reportId, data));
      try {
        await this.link.sendReport(request.reportId, data);
      } catch (error) {
        this.reply?.resolve(false);
        throw error;
      }
      if (!reply || (await reply)) {
        if (request.settleMs > 0) await sleep(request.settleMs);
        return true;
      }
      this.log("warn", `no reply within ${request.timeoutMs} ms`);
    }
    return false;
  }

  /** Registers the wait before sending, so a fast reply cannot be missed. */
  private waitForReply(request: DeviceRequest): Promise<boolean> {
    return new Promise((resolve) => {
      const timer = setTimeout(() => wait.resolve(false), request.timeoutMs);
      const wait: ReplyWait = {
        request,
        resolve: (received) => {
          clearTimeout(timer);
          if (this.reply === wait) this.reply = null;
          resolve(received);
        },
      };
      this.reply = wait;
    });
  }

  private receive(reportId: number, data: Uint8Array): void {
    this.log("rx", frame(reportId, data));
    const updates = this.driver.handleInput(reportId, data);
    if (updates.length > 0) this.events.onUpdates?.(updates);
    if (this.reply?.request.isReply(reportId, data)) this.reply.resolve(true);
  }

  private log(kind: LogKind, text: string): void {
    this.events.onLog?.({ time: Date.now(), kind, text });
  }
}
