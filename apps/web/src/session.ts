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

/**
 * Why a request failed: the device went away, or it did not reply to `bytes` (hex). The message is the
 * English one the Protocol log shows; the UI words it in the page's language by `code`.
 */
export class SessionError extends Error {
  constructor(
    readonly code: "disconnected" | "noReply",
    readonly bytes = "",
  ) {
    super(code === "disconnected" ? "device is disconnected" : `no reply to ${bytes}`);
    this.name = "SessionError";
  }
}

export function hex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).toUpperCase().padStart(2, "0")).join(" ");
}

/** Report bytes for the log, prefixed with the report id when the device uses numbered reports. */
function frame(reportId: number, bytes: Uint8Array): string {
  return reportId === 0 ? hex(bytes) : `${hex(Uint8Array.of(reportId))}: ${hex(bytes)}`;
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** How often a feature report is read again while it is not yet the reply (`readFeatureReply`). */
const FEATURE_POLL_MS = 20;

/** How long a run of identical all-zero input reports goes on before the log counts it anyway (`logInput`). */
const ZERO_RUN_LOG_MS = 10_000;

/** Identical all-zero input reports in a row: the first is logged, the rest are counted. */
interface ZeroRun {
  reportId: number;
  length: number;
  /** Reports not in the log yet. */
  count: number;
  /** When the log last said something about this run. */
  since: number;
}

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
 * - After each request the session waits `settleMs`, then sends whatever `driver.takeRequests()`
 *   returns before the remaining requests.
 * - A request marked `padToReportSize` is zero-padded to the device's output report length.
 * - A request with a `featureReportId` gets its reply by reading that feature report after sending, again
 *   until it is the reply or `timeoutMs` has passed. Each read goes to `driver.handleInput` and the log.
 * - Once the init queries are done, whatever `driver.keepalive()` returns (a heartbeat some devices need)
 *   is sent every `intervalMs` in the same queue, for as long as it returns something.
 * - The log keeps the first of identical all-zero input reports in a row and counts the rest in one line
 *   (`logInput`). The driver still gets every report.
 */
export class Session {
  private queue: Promise<unknown> = Promise.resolve();
  private reply: ReplyWait | null = null;
  private waitingSets = new Map<string, WaitingSet>();
  private stopInput: () => void;
  private closed = false;
  private keepaliveTimer: ReturnType<typeof setInterval> | null = null;
  private keepaliveQueued = false;
  private zeroRun: ZeroRun | null = null;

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
      await this.runAll(this.driver.initRequests(), async (request) => {
        if (!(await this.run(request))) unanswered++;
      });
      this.startKeepalive();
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
      await this.runAll(requests, (request) => this.runOrThrow(request));
    });
    return entry.done;
  }

  /** Applies a whole EQ. The driver builds the frames when its turn comes. */
  setEq(eq: Eq): Promise<void> {
    return this.enqueue(async () => {
      const requests = this.driver.setEq(eq);
      this.log("info", `set EQ (${requests.length} frames)`);
      await this.runAll(requests, (request) => this.runOrThrow(request));
    });
  }

  /** Renames one of the device's EQ presets. */
  renameEqPreset(preset: number, name: string): Promise<void> {
    return this.enqueue(async () => {
      const requests = this.driver.renameEqPreset(preset, name);
      this.log("info", `rename EQ preset ${preset}`);
      await this.runAll(requests, (request) => this.runOrThrow(request));
    });
  }

  /** Creates a new EQ preset on the device (a copy of the selected one) and selects it. */
  createEqPreset(): Promise<void> {
    return this.enqueue(async () => {
      const requests = this.driver.createEqPreset();
      this.log("info", `create EQ preset (${requests.length} frames)`);
      await this.runAll(requests, (request) => this.runOrThrow(request));
    });
  }

  /**
   * Runs one of the driver's actions (`Driver.actions`), such as recalling a scene, with one of its values. The
   * driver builds the frames when its turn comes.
   */
  act(key: string, value: number): Promise<void> {
    return this.enqueue(async () => {
      const requests = this.driver.act(key, value);
      this.log("info", `act ${key} = ${value}`);
      await this.runAll(requests, (request) => this.runOrThrow(request));
    });
  }

  async close(): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    this.stopKeepalive();
    this.stopInput();
    this.endZeroRun();
    this.reply?.resolve(false);
    await this.link.close();
  }

  /** Starts the driver's keepalive timer, if it wants one and none runs yet. */
  private startKeepalive(): void {
    if (this.closed || this.keepaliveTimer !== null) return;
    const keepalive = this.driver.keepalive();
    if (!keepalive) return;
    const interval = keepalive.intervalMs;
    keepalive.free();
    this.keepaliveTimer = setInterval(() => this.sendKeepalive(), interval);
  }

  private stopKeepalive(): void {
    if (this.keepaliveTimer !== null) clearInterval(this.keepaliveTimer);
    this.keepaliveTimer = null;
  }

  /**
   * Queues one keepalive behind whatever is running, asking the driver again when its turn comes. A tick
   * while the last one still waits adds nothing.
   */
  private sendKeepalive(): void {
    if (this.closed || this.keepaliveQueued) return;
    this.keepaliveQueued = true;
    void this.enqueue(async () => {
      this.keepaliveQueued = false;
      const keepalive = this.driver.keepalive();
      if (!keepalive) {
        this.stopKeepalive();
        return;
      }
      const requests = keepalive.requests();
      keepalive.free();
      await this.runAll(requests, async (request) => {
        await this.run(request);
      });
    }).catch(() => {
      this.keepaliveQueued = false;
    });
  }

  private enqueue<T>(task: () => Promise<T>): Promise<T> {
    const result = this.queue.then(() => {
      if (this.closed) throw new SessionError("disconnected");
      return task();
    });
    this.queue = result.catch(() => undefined);
    return result;
  }

  /**
   * Sends requests in order with `send`, each followed by any queries the driver asks for after it (such
   * as one per EQ band once the band count is known).
   */
  private async runAll(requests: DeviceRequest[], send: (request: DeviceRequest) => Promise<void>): Promise<void> {
    const queue = [...requests];
    for (let request = queue.shift(); request; request = queue.shift()) {
      await send(request);
      queue.unshift(...this.driver.takeRequests());
    }
  }

  private async runOrThrow(request: DeviceRequest): Promise<void> {
    if (!(await this.run(request))) throw new SessionError("noReply", hex(request.data));
  }

  /** The bytes to send: the request's data, zero-padded to the output report length when it asks for that. */
  private payload(request: DeviceRequest): Uint8Array<ArrayBuffer> {
    const data = request.data;
    const length = request.padToReportSize ? (this.link.outputReportLength(request.reportId) ?? 0) : 0;
    // A fresh ArrayBuffer: WebHID rejects views of shared or resizable buffers.
    const out = new Uint8Array(Math.max(data.length, length));
    out.set(data);
    return out;
  }

  /** Sends one request. Resolves to false when it expected a reply and none arrived. */
  private async run(request: DeviceRequest): Promise<boolean> {
    const data = this.payload(request);
    const featureId = request.featureReportId;
    for (let attempt = 0; attempt <= request.retries; attempt++) {
      if (this.closed) throw new SessionError("disconnected");
      const reply = request.expectsReply && featureId === undefined ? this.waitForReply(request) : null;
      this.log("tx", frame(request.reportId, data));
      try {
        await this.link.sendReport(request.reportId, data);
      } catch (error) {
        this.reply?.resolve(false);
        throw error;
      }
      const answered = featureId === undefined ? !reply || (await reply) : await this.readFeatureReply(request, featureId);
      if (answered) {
        if (request.settleMs > 0) await sleep(request.settleMs);
        return true;
      }
      this.log("warn", `no reply within ${request.timeoutMs} ms`);
    }
    return false;
  }

  /**
   * Reads the feature report that answers `request`, again every `FEATURE_POLL_MS` until one is the reply
   * or `timeoutMs` has passed. Every read goes to the driver and the log like an input report, without the
   * report id that Chrome puts first.
   */
  private async readFeatureReply(request: DeviceRequest, reportId: number): Promise<boolean> {
    if (!this.link.receiveFeatureReport) throw new Error("this device link cannot read feature reports");
    const deadline = Date.now() + request.timeoutMs;
    for (;;) {
      if (this.closed) throw new SessionError("disconnected");
      const data = request.featureData(reportId, await this.link.receiveFeatureReport(reportId));
      this.deliver(reportId, data, " (feature report)");
      if (request.isReply(reportId, data)) return true;
      const left = deadline - Date.now();
      if (left <= 0) return false;
      await sleep(Math.min(FEATURE_POLL_MS, left));
    }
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
    this.deliver(reportId, data);
    if (this.reply?.request.isReply(reportId, data)) this.reply.resolve(true);
  }

  /** Logs a report from the device and passes it to the driver. */
  private deliver(reportId: number, data: Uint8Array, note = ""): void {
    this.logInput(reportId, data, note);
    const updates = this.driver.handleInput(reportId, data);
    if (updates.length > 0) this.events.onUpdates?.(updates);
  }

  /**
   * Logs an input report. Some devices fill the time between frames with all-zero reports (a TOPPING DX1 II
   * sends one every 16 ms when it has nothing else to send), which would push everything else out of the log.
   * Of identical all-zero reports in a row only the first is logged; the rest are counted in one line when
   * something else is logged, when the session closes, or every `ZERO_RUN_LOG_MS` while the run goes on.
   */
  private logInput(reportId: number, data: Uint8Array, note: string): void {
    const zero = note === "" && data.length > 0 && data.every((b) => b === 0);
    const run = this.zeroRun;
    if (zero && run && run.reportId === reportId && run.length === data.length) {
      run.count++;
      if (Date.now() - run.since >= ZERO_RUN_LOG_MS) this.countZeroRun();
      return;
    }
    this.log("rx", frame(reportId, data) + note);
    if (zero) this.zeroRun = { reportId, length: data.length, count: 0, since: Date.now() };
  }

  /** Logs how many reports of the current run are not in the log yet. */
  private countZeroRun(): void {
    const run = this.zeroRun;
    if (!run || run.count === 0) return;
    const text = `(${run.count} more of the same all-zero report)`;
    this.events.onLog?.({ time: Date.now(), kind: "rx", text });
    run.count = 0;
    run.since = Date.now();
  }

  private endZeroRun(): void {
    this.countZeroRun();
    this.zeroRun = null;
  }

  private log(kind: LogKind, text: string): void {
    this.endZeroRun();
    this.events.onLog?.({ time: Date.now(), kind, text });
  }
}
