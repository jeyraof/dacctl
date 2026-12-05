import type { HidLink, InputListener } from "../link.ts";
import { SIMULATORS as HID64 } from "./ibasso-hid64.ts";
import type { Simulators } from "./index.ts";

/** Simulators of iBasso HID8 models, by model id. */
const HID8: Simulators = {
  "ibasso.dc-tonfa": { alias: "tonfa", create: () => new MockHid8Link("tonfa") },
  "ibasso.dc-elite": { alias: "elite", create: () => new MockHid8Link("elite") },
};

/** iBasso simulators, by model id. Models of the report-0x4B protocol are in `ibasso-hid64.ts`. */
export const SIMULATORS: Simulators = { ...HID8, ...HID64 };

/**
 * Simulated iBasso HID8 device, for UI work without hardware and for tests.
 *
 * It answers the queries in docs/protocols/ibasso/hid8.md, applies and echoes set frames, and uses the
 * reply bytes captured from real devices. It knows nothing beyond that document; it is not a reference
 * for the real device's behaviour.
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
  private listeners = new Set<InputListener>();

  constructor(readonly model: "tonfa" | "elite") {
    this.groups =
      model === "tonfa"
        ? { 0x20: [0, 0, 0, 0], 0x30: [0, 10, 0, 0], 0x40: [0, 0, 2, 0] }
        : { 0x20: [0, 1, 0, 0], 0x30: [0, 0, 1, 0] };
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
    const tonfa = this.model === "tonfa";
    // Real devices: Elite replies and echoes carry 00 FF where the request had CODE ~CODE.
    // Tonfa echoes them, except in the FPGA version reply.
    const header = tonfa && cmd !== 0x58 ? [code, inv] : [0x00, 0xff];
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
        return tonfa ? reply([this.volume, this.volume, 0, 0]) : undefined;
      case 0x60:
        return tonfa ? reply(this.groups[0x30]) : undefined;
      case 0x61:
        return tonfa ? reply(this.groups[0x40]) : undefined;
      case 0x62:
        return tonfa ? undefined : reply(this.groups[0x30]);
      case 0x01:
        // The volume set frame carries the value from byte 3.
        if (!tonfa) return;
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
