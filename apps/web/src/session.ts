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

/** Whether two lists of log lines are the same. */
function sameLines(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((line, i) => line === b[i]);
}

/** Report bytes for the log, prefixed with the report id when the device uses numbered reports. */
function frame(reportId: number, bytes: Uint8Array): string {
  return reportId === 0 ? hex(bytes) : `${hex(Uint8Array.of(reportId))}: ${hex(bytes)}`;
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** How long closing waits in all for the driver's close requests to go out (`Driver.closeRequests`). */
const CLOSE_MS = 500;

/** How often a feature report is read again while it is not yet the reply (`readFeatureReply`). */
const FEATURE_POLL_MS = 20;

/** Follows a report logged with bytes hidden (`Driver.logRedact`). */
const HIDDEN_NOTE = " (private data hidden)";

/**
 * How often the log sums up the routine traffic it leaves out (see `Quiet`) while nothing else is logged. A
 * connected device then adds about two lines a minute, so the 1000-line log keeps hours of history.
 */
const QUIET_SUMMARY_MS = 30_000;

/**
 * Routine traffic the log counts instead of writing out: identical all-zero input reports in a row (some devices
 * send one every 16 ms when they have nothing else to say; the first of a run is logged), and keepalive ticks
 * that repeat the exchange logged before (`Tick`). The counts go into one line when something else is logged,
 * when the session closes, or every `QUIET_SUMMARY_MS`.
 */
interface Quiet {
  /** The all-zero report of the current run, whose first is in the log. A logged line ends the run. */
  zeroRun: { reportId: number; length: number } | null;
  /** All-zero reports left out. */
  zeros: number;
  /** Keepalive ticks left out because their requests and replies repeated the exchange logged before. */
  sameReply: number;
  /** Keepalive ticks left out because, as before, no non-zero report came within the keepalive interval. */
  noReply: number;
  /** When the log last summed up. */
  since: number;
}

/**
 * What one keepalive tick sent and got: the TX lines of its requests, and the non-zero reports that came within
 * the keepalive interval, as the log compares them (`Driver.logKey`: the report with what changes on its own,
 * such as a sequence number, masked).
 */
interface Exchange {
  tx: string[];
  replies: string[];
}

/**
 * The keepalive tick in progress, from its first request until the next tick, any other request, or the
 * keepalive interval. While it repeats the exchange logged last (`hidden`), its lines are held back; once all of
 * that exchange's replies have come again it is counted (`done`), and later reports are logged as usual. As soon
 * as anything differs, the held lines are logged in full, at their own times, and so is the rest of the tick,
 * which becomes the exchange the next ticks are compared with.
 */
interface Tick extends Exchange {
  start: number;
  hidden: boolean;
  held: { kind: LogKind; text: string; time: number }[];
  done: boolean;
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
 * - The log counts routine traffic instead of writing it out (`Quiet`): identical all-zero input reports in
 *   a row after the first, and keepalive ticks whose requests and replies repeat the last ones logged (replies
 *   compared without what changes on its own, `Driver.logKey`). Anything else is logged in full. The driver
 *   still gets every report.
 * - A report that carries private data, such as a serial number, is logged with those bytes hidden
 *   (`Driver.logRedact`); the driver gets it as it came.
 * - Closing sends the driver's close requests (`Driver.closeRequests`) before the link closes.
 */
export class Session {
  private queue: Promise<unknown> = Promise.resolve();
  private reply: ReplyWait | null = null;
  private waitingSets = new Map<string, WaitingSet>();
  private stopInput: () => void;
  private closed = false;
  private keepaliveTimer: ReturnType<typeof setInterval> | null = null;
  private keepaliveQueued = false;
  private keepaliveMs = 0;
  private quiet: Quiet = { zeroRun: null, zeros: 0, sameReply: 0, noReply: 0, since: Date.now() };
  /** The keepalive exchange logged last, which repeating ticks are counted against. */
  private lastExchange: Exchange | null = null;
  private tick: Tick | null = null;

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
    // A keepalive tick still going is settled (logged in full unless it repeated; one the close cuts short is not
    // said to have got no reply); then what was left out is summed up.
    this.endTick(this.tick !== null && Date.now() - this.tick.start <= this.keepaliveMs);
    this.sumUp(Date.now());
    await this.sendCloseRequests();
    this.stopInput();
    this.reply?.resolve(false);
    await this.link.close();
  }

  /**
   * Sends the driver's close requests (`Driver.closeRequests`, such as the official app's "end session" command) in
   * order, without waiting for replies, and gives up after `CLOSE_MS` in all. Errors are ignored: the device may be
   * gone already. Each is logged once `sendReport` took it: since a failure here is not logged, a line written
   * before would claim a command that never reached a device already gone.
   */
  private async sendCloseRequests(): Promise<void> {
    // Stand-in drivers in tests may not have it.
    const requests = this.driver.closeRequests?.() ?? [];
    if (requests.length === 0) return;
    const send = async () => {
      for (const request of requests) {
        const data = this.payload(request);
        await this.link.sendReport(request.reportId, data);
        this.log("tx", frame(request.reportId, data));
      }
    };
    await Promise.race([send().catch(() => undefined), sleep(CLOSE_MS)]);
  }

  /** Starts the driver's keepalive timer, if it wants one and none runs yet. */
  private startKeepalive(): void {
    if (this.closed || this.keepaliveTimer !== null) return;
    const keepalive = this.driver.keepalive();
    if (!keepalive) return;
    const interval = keepalive.intervalMs;
    keepalive.free();
    this.keepaliveMs = interval;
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
      this.keepaliveMs = keepalive.intervalMs;
      keepalive.free();
      // What the driver queues after a keepalive is not one, and is logged like any request.
      const own = new Set(requests);
      this.beginTick();
      await this.runAll(requests, async (request) => {
        await this.run(request, own.has(request));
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

  /** Sends one request (a keepalive's own, or another). Resolves to false when it expected a reply and none arrived. */
  private async run(request: DeviceRequest, keepalive = false): Promise<boolean> {
    const data = this.payload(request);
    const featureId = request.featureReportId;
    for (let attempt = 0; attempt <= request.retries; attempt++) {
      if (this.closed) throw new SessionError("disconnected");
      const reply = request.expectsReply && featureId === undefined ? this.waitForReply(request) : null;
      this.logSent(frame(request.reportId, data), keepalive);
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
    // A reply the device may leave out (`replyOptional`): the line above is all; the driver decides what follows.
    return request.replyOptional;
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
    // What users should not paste into a public report, such as a serial number, is logged hidden
    // (`Driver.logRedact`); the driver gets the report as it came.
    const hidden = this.driver.logRedact?.(reportId, data);
    if (hidden) this.logInput(reportId, hidden, `${note}${HIDDEN_NOTE}`);
    else this.logInput(reportId, data, note);
    const updates = this.driver.handleInput(reportId, data);
    if (updates.length > 0) this.events.onUpdates?.(updates);
  }

  /** Starts a keepalive tick, settling the one before. */
  private beginTick(): void {
    this.endTick();
    this.tick = { start: Date.now(), tx: [], replies: [], hidden: this.lastExchange !== null, held: [], done: false };
  }

  /**
   * Settles the keepalive tick in progress: counted when it repeated the last exchange (also without a reply,
   * as before); otherwise logged in full (held lines first, "no reply" when none came and it was not `cutShort`)
   * and kept as the exchange the next ticks are compared with.
   */
  private endTick(cutShort = false): void {
    const tick = this.tick;
    this.tick = null;
    if (!tick || tick.done) return;
    const last = this.lastExchange;
    if (tick.hidden && last && tick.replies.length === 0 && last.replies.length === 0 && sameLines(tick.tx, last.tx)) {
      this.quiet.noReply++;
      this.sumUpIfDue();
      return;
    }
    this.reveal(tick);
    if (tick.replies.length === 0 && !cutShort) this.log("info", `no reply to the keepalive within ${this.keepaliveMs} ms`);
    this.lastExchange = { tx: tick.tx, replies: tick.replies };
  }

  /** Settles the keepalive tick once the keepalive interval has passed. */
  private endTickIfLate(): void {
    if (this.tick && Date.now() - this.tick.start > this.keepaliveMs) this.endTick();
  }

  /** Logs a tick's held lines in full, at their own times, and logs the rest of it as it comes. */
  private reveal(tick: Tick): void {
    tick.hidden = false;
    for (const line of tick.held) this.log(line.kind, line.text, line.time);
    tick.held = [];
  }

  /** Logs a request sent: a keepalive's as part of its tick (held back while it repeats the last exchange). */
  private logSent(text: string, keepalive: boolean): void {
    this.endTickIfLate();
    const tick = this.tick;
    if (!keepalive || !tick || tick.done) {
      if (!keepalive) this.endTick();
      this.log("tx", text);
      return;
    }
    tick.tx.push(text);
    if (tick.hidden && this.lastExchange?.tx[tick.tx.length - 1] === text) {
      tick.held.push({ kind: "tx", text, time: Date.now() });
      return;
    }
    this.reveal(tick);
    this.log("tx", text);
  }

  /**
   * Logs an input report, unless it is routine traffic (`Quiet`): an all-zero report like the one before
   * it, or a reply of a keepalive tick that repeats the exchange logged before.
   */
  private logInput(reportId: number, data: Uint8Array, note: string): void {
    this.endTickIfLate();
    const text = frame(reportId, data) + note;
    if (note === "" && data.length > 0 && data.every((b) => b === 0)) {
      const run = this.quiet.zeroRun;
      if (run && run.reportId === reportId && run.length === data.length) {
        this.quiet.zeros++;
        this.sumUpIfDue();
        return;
      }
      this.log("rx", text);
      this.quiet.zeroRun = { reportId, length: data.length };
      return;
    }
    const tick = this.tick;
    if (tick && !tick.done) {
      // Compared without what changes on its own (`Driver.logKey`), so that only a real change is logged.
      const masked = note === "" ? this.driver.logKey?.(reportId, data) : undefined;
      const key = masked ? frame(reportId, masked) : text;
      tick.replies.push(key);
      const last = this.lastExchange;
      const i = tick.replies.length - 1;
      if (tick.hidden && last && sameLines(tick.tx, last.tx) && last.replies[i] === key) {
        tick.held.push({ kind: "rx", text, time: Date.now() });
        if (tick.replies.length === last.replies.length) {
          tick.done = true;
          tick.held = [];
          this.quiet.sameReply++;
          this.sumUpIfDue();
        }
        return;
      }
      this.reveal(tick);
    }
    this.log("rx", text);
  }

  private sumUpIfDue(): void {
    if (Date.now() - this.quiet.since >= QUIET_SUMMARY_MS) this.sumUp(Date.now());
  }

  /** Logs one line with what was left out since the last one, if anything. */
  private sumUp(time: number): void {
    const q = this.quiet;
    const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
    const parts = [
      q.sameReply > 0 ? `${count(q.sameReply, "keepalive", "keepalives")} with the same reply` : "",
      q.noReply > 0 ? `${count(q.noReply, "keepalive", "keepalives")} without a reply, as before` : "",
      q.zeros > 0 ? count(q.zeros, "more all-zero report", "more all-zero reports") : "",
    ].filter(Boolean);
    q.sameReply = q.noReply = q.zeros = 0;
    q.since = Date.now();
    if (parts.length > 0) this.events.onLog?.({ time, kind: "rx", text: `(${parts.join(", ")})` });
  }

  /** Logs a line in full, after summing up what was left out before it. A run of all-zero reports ends. */
  private log(kind: LogKind, text: string, time = Date.now()): void {
    this.sumUp(time);
    this.quiet.zeroRun = null;
    this.events.onLog?.({ time, kind, text });
  }
}
