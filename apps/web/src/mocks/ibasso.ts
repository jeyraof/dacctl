import type { HidLink, InputListener } from "../link.ts";
import { SIMULATORS as HID64 } from "./ibasso-hid64.ts";
import type { Simulators } from "./index.ts";

/** Simulators of iBasso HID8 models, by model id. */
const HID8: Simulators = {
  "ibasso.dc-tonfa": { alias: "tonfa", create: () => new MockHid8Link("tonfa") },
  "ibasso.dc-elite": { alias: "elite", create: () => new MockHid8Link("elite") },
  "ibasso.dc07-pro": { create: () => new MockHid8Link("dc07-pro") },
  "ibasso.dc07-ultra": { create: () => new MockHid8Link("dc07-ultra") },
  "ibasso.dc-nunchaku": { create: () => new MockHid8Link("dc-nunchaku") },
};

/** iBasso simulators, by model id. Models of the report-0x4B protocol are in `ibasso-hid64.ts`. */
export const SIMULATORS: Simulators = { ...HID8, ...HID64 };

/** HID8 models the simulator knows. */
export type Hid8Model = "tonfa" | "elite" | "dc07-pro" | "dc07-ultra" | "dc-nunchaku";

interface Hid8Profile {
  /** Initial fields of each group the model answers for, by group code: Filter, Codec, Screen. */
  readonly groups: Readonly<Record<number, readonly number[]>>;
  /** Codec query command: `0x60`, or `0x62` on the Elite. */
  readonly codecQuery: number;
  /** Answers the volume query and takes volume writes. */
  readonly volume: boolean;
  /** Replies and echoes repeat the request's CODE ~CODE (Tonfa) instead of carrying 00 FF (Elite). */
  readonly echoesCode: boolean;
}

// Tonfa and Elite reply as the real devices did. DC07 Pro, DC07 Ultra and DC-Nunchaku have never been
// seen by dacctl: their groups follow the official web app's layouts, their values are arbitrary, and
// their reply header is a guess (00 FF as on the Elite, whose PID is in the same series).
const PROFILES: Record<Hid8Model, Hid8Profile> = {
  tonfa: {
    groups: { 0x20: [0, 0, 0, 0], 0x30: [0, 10, 0, 0], 0x40: [0, 0, 2, 0] },
    codecQuery: 0x60,
    volume: true,
    echoesCode: true,
  },
  elite: { groups: { 0x20: [0, 1, 0, 0], 0x30: [0, 0, 1, 0] }, codecQuery: 0x62, volume: false, echoesCode: false },
  // Filter: filter, HP filter. Codec: coax, balance, gain (Low/Mid/High). Screen: rotation, key lock, timeout.
  "dc07-pro": {
    groups: { 0x20: [1, 0, 0, 0], 0x30: [0, 10, 1, 0], 0x40: [0, 0, 2, 0] },
    codecQuery: 0x60,
    volume: true,
    echoesCode: false,
  },
  // As DC07 Pro, and Filter F2 DAC mode (X6 here), F3 DRE (on here; dacctl keeps it without showing it).
  "dc07-ultra": {
    groups: { 0x20: [1, 0, 1, 1], 0x30: [0, 10, 1, 0], 0x40: [0, 0, 2, 0] },
    codecQuery: 0x60,
    volume: true,
    echoesCode: false,
  },
  // As DC07 Pro, but gain Low/High, and Screen F3 work mode (Tube here).
  "dc-nunchaku": {
    groups: { 0x20: [1, 0, 0, 0], 0x30: [0, 10, 0, 0], 0x40: [0, 0, 2, 0] },
    codecQuery: 0x60,
    volume: true,
    echoesCode: false,
  },
};

/**
 * Simulated iBasso HID8 device, for UI work without hardware and for tests.
 *
 * It answers the queries in docs/protocols/ibasso/hid8.md, applies and echoes set frames, and uses the
 * reply bytes captured from real devices where there are any. It knows nothing beyond the documents; it
 * is not a reference for the real device's behaviour.
 */
export class MockHid8Link implements HidLink {
  /** Every output report received, in order. */
  readonly sent: Uint8Array[] = [];
  /** Number of upcoming queries to leave unanswered, to exercise resends. */
  dropReplies = 0;
  /** Query commands (byte 0) that never get a reply, to exercise timeouts. */
  readonly ignoredCommands = new Set<number>();
  /** Reply delay in milliseconds. */
  latencyMs = 2;

  volume = 40;
  /** Field groups by group code (high nibble of CODE): Filter, Codec, Screen. */
  readonly groups: Record<number, number[]>;
  private readonly profile: Hid8Profile;
  private listeners = new Set<InputListener>();

  constructor(readonly model: Hid8Model) {
    this.profile = PROFILES[model];
    this.groups = Object.fromEntries(Object.entries(this.profile.groups).map(([code, fields]) => [code, [...fields]]));
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== 0 || data.length !== 8) throw new Error("HID8 uses unnumbered 8-byte reports");
    this.sent.push(data.slice());
    const frame = Array.from(data);
    setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** HID8 devices have one unnumbered 8-byte output report. */
  outputReportLength(reportId: number): number | null {
    return reportId === 0 ? 8 : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Simulates the volume buttons, which send an unsolicited report. */
  turnKnob(volume: number): void {
    this.volume = volume;
    this.emit([0x00, 0x12, 0xed, 0x00, volume, volume, 0, 0]);
  }

  private handle(frame: number[]): void {
    const [cmd, code, inv, b3, f0, f1, f2, f3] = frame;
    const { codecQuery, volume, echoesCode } = this.profile;
    // Real devices: Elite replies and echoes carry 00 FF where the request had CODE ~CODE.
    // Tonfa echoes them, except in the FPGA version reply.
    const header = echoesCode && cmd !== 0x58 ? [code, inv] : [0x00, 0xff];
    const reply = (fields: number[]) => {
      if (this.ignoredCommands.has(cmd)) return;
      if (this.dropReplies > 0) {
        this.dropReplies--;
        return;
      }
      this.emit([cmd, ...header, 0, ...fields]);
    };
    const echo = () => this.emit([cmd, ...header, ...frame.slice(3)]);
    switch (cmd) {
      case 0x58:
        return reply([1, 3, 0x0a, 0]);
      case 0x59:
        return reply(this.groups[0x20]);
      case 0x42:
        return volume ? reply([this.volume, this.volume, 0, 0]) : undefined;
      case 0x60:
      case 0x62:
        return cmd === codecQuery ? reply(this.groups[0x30]) : undefined;
      case 0x61:
        return this.groups[0x40] ? reply(this.groups[0x40]) : undefined;
      case 0x01:
        // The volume set frame carries the value from byte 3.
        if (!volume) return;
        this.volume = b3;
        return echo();
      case 0x11:
        this.groups[0x20] = [f0, f1, f2, f3];
        return echo();
      case 0x19:
        if (!this.groups[code & 0xf0]) return;
        this.groups[code & 0xf0] = [f0, f1, f2, f3];
        return echo();
    }
  }

  private emit(frame: number[]): void {
    const data = Uint8Array.from(frame);
    for (const listener of this.listeners) listener(0, data);
  }
}
