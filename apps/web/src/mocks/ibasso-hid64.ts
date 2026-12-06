import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

/**
 * Simulators of iBasso models that speak the report-0x4B protocol (docs/protocols/ibasso/hid64.md), by
 * model id. `ibasso.ts` merges them into the iBasso list.
 */
export const SIMULATORS: Simulators = {
  "ibasso.dc04-ultra": { create: () => new MockHid64Link("dc04-ultra") },
  "ibasso.macchiato": { create: () => new MockHid64Link("macchiato") },
  "ibasso.d18": { create: () => new MockHid64Link("d18") },
};

export type Hid64Model = "dc04-ultra" | "macchiato" | "d18";

const REPORT_ID = 0x4b;
const REPORT_LEN = 63;

/** Query command (byte 3) of each section (byte 4). */
const QUERY_CMDS: Readonly<Record<number, number>> = { 0xf0: 0x58, 0x10: 0x42, 0x20: 0x59, 0x30: 0x60, 0x40: 0x61, 0x50: 0x63 };
/** Write command (byte 3) of each writable section. */
const WRITE_CMDS: Readonly<Record<number, number>> = { 0x10: 0x01, 0x20: 0x11, 0x30: 0x19, 0x40: 0x19, 0x50: 0x21 };

/** One EQ band as the device stores it: Q and gain × 256, filter type `1`..`7`. */
export interface Hid64Band {
  freq: number;
  q: number;
  gain: number;
  type: number;
}

export interface Hid64Slot {
  bands: Hid64Band[];
  /** dB. */
  totalGain: number;
}

/**
 * Initial section fields, by section. Plausible values in the layouts of the docs: EQ index Custom 1 on
 * the DC04 Ultra, Rock on the Macchiato and off on the D18, so that each demo starts in another EQ state.
 * The DC04 Ultra's screen section is the one in a published acknowledgement of a real one.
 */
const INITIAL_SECTIONS: Readonly<Record<Hid64Model, Record<number, number[]>>> = {
  "dc04-ultra": { 0x20: [0, 8, 0], 0x30: [0, 10, 1], 0x40: [0, 5, 2, 0, 4], 0x50: [1, 0, 0, 1, 5] },
  macchiato: { 0x20: [1, 3, 1], 0x30: [0, 10, 0], 0x40: [0, 5, 1, 0, 4], 0x50: [1, 1, 0, 1, 5] },
  d18: { 0x20: [0, 0, 0], 0x30: [0, 10, 0, 1], 0x40: [0, 0, 2, 1], 0x50: [1, 0, 0] },
};

const FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/** The official app's flat EQ with these gains in dB: low shelf, peaks, high shelf, Q 0.7. */
function slot(gains: number[], totalGain = 0): Hid64Slot {
  const bands = FREQS.map((freq, i) => ({ freq, q: Math.round(0.7 * 256), gain: Math.round(gains[i] * 256), type: i === 0 ? 1 : i === 9 ? 3 : 2 }));
  return { bands, totalGain };
}

/**
 * Simulated iBasso HID64 device (DC04 Ultra, Macchiato, D18), for UI work without hardware and for tests.
 *
 * It answers section queries with `80 3F 08 <cmd> <section> <fields>`, acknowledges section writes with
 * `00 3F 08 00 <section> <fields>`, and stores and answers the bands of the three custom EQ slots
 * (device slots 7 to 9); band writes, "EQ done" and the save get no reply, as in the docs. It knows
 * nothing beyond docs/protocols/ibasso/hid64.md and is not a reference for the real devices, which no one
 * has tried with dacctl yet.
 */
export class MockHid64Link implements HidLink {
  /** Every output report received, in order. */
  readonly sent: Uint8Array[] = [];
  /** Reply delay in milliseconds. */
  latencyMs = 2;
  /** Number of upcoming section writes to drop without applying or acknowledging them. */
  dropWrites = 0;
  /** Number of upcoming queries to leave unanswered. */
  dropReplies = 0;

  volume = 40;
  /** FPGA version bytes: `1.54.30`. */
  fpga = [1, 54, 0];
  /** Fields of the filter, codec, screen and UAC sections, by section. */
  readonly sections: Record<number, number[]>;
  /** Custom EQ slots by device slot (7 to 9 = Custom 1 to 3). */
  readonly slots: Record<number, Hid64Slot> = {
    7: slot(Array<number>(10).fill(0)),
    8: slot([4, 3, 1.5, 0, -1, -1.5, 0, 2, 3, 2.5], -4),
    9: slot(Array<number>(10).fill(0)),
  };
  /** "EQ done" and save frames received. */
  eqDone = 0;
  saves = 0;
  private listeners = new Set<InputListener>();

  constructor(readonly model: Hid64Model) {
    this.sections = structuredClone(INITIAL_SECTIONS[model]);
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID || data.length !== REPORT_LEN) throw new Error("HID64 uses 63-byte reports 0x4B");
    this.sent.push(data.slice());
    const frame = Array.from(data);
    setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** HID64 output report 0x4B is 63 bytes (docs/protocols/ibasso/hid64.md). */
  outputReportLength(reportId: number): number | null {
    return reportId === REPORT_ID ? REPORT_LEN : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** The EQ index (filter section field 1). */
  get eqIndex(): number {
    return this.sections[0x20][1];
  }

  private fields(section: number): number[] | undefined {
    if (section === 0xf0) return this.fpga;
    if (section === 0x10) return [this.volume, this.volume];
    return this.sections[section];
  }

  private handle(f: number[]): void {
    const [op, cmd, len, b3, b4] = f;
    if (cmd === 0x3f && len === 0x08) {
      const fields = this.fields(b4);
      if (!fields) return;
      if (op === 0x80 && QUERY_CMDS[b4] === b3) {
        if (this.dropReplies > 0) return void this.dropReplies--;
        return this.emit([0x80, 0x3f, 0x08, b3, b4, ...fields]);
      }
      if (op === 0x01 && WRITE_CMDS[b4] === b3) {
        if (this.dropWrites > 0) return void this.dropWrites--;
        if (b4 === 0x10) this.volume = f[5];
        else this.sections[b4] = f.slice(5, 5 + fields.length);
        return this.emit([0x00, 0x3f, 0x08, 0x00, b4, ...(this.fields(b4) ?? [])]);
      }
      return;
    }
    if (cmd === 0x09 && len === 0x1f) {
      const slot = this.slots[b3];
      const band = slot?.bands[b4];
      if (!band) return;
      if (op === 0x80) {
        if (this.dropReplies > 0) return void this.dropReplies--;
        const report = [0x80, 0x09, 0x1f, b3, b4, ...Array<number>(22).fill(0)];
        report.push(...le16(band.freq), ...le16(band.q), ...le16(band.gain), band.type, slot.totalGain & 0xff);
        return this.emit(report);
      }
      if (op === 0x01) {
        Object.assign(band, { freq: f[27] | (f[28] << 8), q: f[29] | (f[30] << 8), gain: int16(f[31] | (f[32] << 8)), type: f[33] });
        slot.totalGain = f[34] >= 0x80 ? f[34] - 0x100 : f[34];
      }
      return;
    }
    if (op === 0x01 && cmd === 0x0a && len === 0x04) this.eqDone++;
    else if (op === 0x01 && cmd === 0x01 && len === 0x04) this.saves++;
  }

  private emit(bytes: number[]): void {
    const report = new Uint8Array(REPORT_LEN);
    report.set(bytes);
    for (const listener of this.listeners) listener(REPORT_ID, report);
  }
}

function le16(value: number): [number, number] {
  const v = value & 0xffff;
  return [v & 0xff, v >> 8];
}

function int16(value: number): number {
  return value >= 0x8000 ? value - 0x10000 : value;
}
