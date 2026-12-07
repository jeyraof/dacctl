import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

const REPORT_ID = 0x4b;

/** MOONDROP simulators, by model id. One line per model, with its `MoondropSimOptions`. */
export const SIMULATORS: Simulators = {
  "moondrop.moonriver-3": { create: () => new MockMoondropLink() },
  "moondrop.dawn-pro-2": { create: () => new MockMoondropLink() },
  // Starts on its built-in "Default" preset; choose Custom to edit the PEQ.
  "moondrop.freedsp-pro": { create: () => new MockMoondropLink({ index: 0, indexes: FREEDSP_INDEXES }) },
  "moondrop.freedsp-mini": { create: () => new MockMoondropLink({ indexes: FREEDSP_INDEXES }) },
  // No EQ index; the official app never reads its pre-gain.
  "moondrop.dha15": { create: () => new MockMoondropLink({ eqIndex: false }) },
  // Starts on its built-in "Default" preset, firmware 0.6 (past its pre-gain gate, 0.2).
  "moondrop.rays": { create: () => new MockMoondropLink({ index: 0, indexes: [0, 1, 2, 3, 4, 7] }) },
  "moondrop.marigold": { create: () => new MockMoondropLink({ indexes: [0, 1, 2, 7] }) },
  "moondrop.position": { create: () => new MockMoondropLink({ indexes: [0, 7] }) },
  // PEQ in slot 4, after its four presets; starts on its built-in "FPS1" preset.
  "moondrop.es-combo": { create: () => new MockMoondropLink({ peqIndex: 4, index: 0, indexes: [0, 1, 2, 3, 4] }) },
};

/** The FREEDSP PRO's and FreeDSP Mini's presets (0–4) and PEQ slot (7). */
const FREEDSP_INDEXES = [0, 1, 2, 3, 4, 7];

/**
 * How a simulated MOONDROP device behaves. The protocol is the official web app's (docs/protocols/moondrop/hid.md);
 * the defaults are invented, as no device has been seen.
 */
export interface MoondropSimOptions {
  /** Firmware version text it reports. Made up: `"0.6"`, so a FREEDSP PRO passes its pre-gain gate. */
  firmware?: string;
  /** Whether it has an EQ index (`0x0F`): without one it neither answers nor takes it (DHA15). */
  eqIndex?: boolean;
  /** EQ index at start: the PEQ slot unless given. */
  index?: number;
  /** EQ index of the PEQ slot, also byte 35 of its band replies (made up: the official app does not read it): 7 unless given (E.S. combo: 4). */
  peqIndex?: number;
  /** EQ indexes it takes; writes of others are ignored. Every index when left out. */
  indexes?: number[];
}

interface Band {
  freq: number;
  /** Q × 256. */
  q: number;
  /** dB × 256, signed. */
  gain: number;
  type: number;
  /** The 20 coefficient bytes as written. */
  coefficients: number[];
}

/** The official app's default bands: peaking, Q 0.71 (182/256), 0 dB. Their starting coefficient bytes are left 0 (made up). */
const DEFAULT_FREQS = [20, 54, 144, 386, 1036, 2779, 7455, 20000];

/**
 * Simulated MOONDROP HID device (report 0x4B, frames padded to a 63-byte output report), for UI work without
 * hardware and for tests.
 *
 * It answers the reads in docs/protocols/moondrop/hid.md in the documented reply layout (band replies laid out like
 * band writes, rest of the report zeros) and keeps what is written. Its band reads return the PEQ slot whatever
 * the EQ index (unknown on a real device), and choosing a preset changes nothing else. The 63-byte report length
 * is assumed (WalkPlay's). It is not a reference for any real device's behaviour.
 */
export class MockMoondropLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 2;
  index: number;
  bands: Band[] = DEFAULT_FREQS.map((freq) => ({ freq, q: 182, gain: 0, type: 2, coefficients: Array<number>(20).fill(0) }));
  /** Pre-gain and EQ global gain, dB × 256 (signed). */
  preGain = 0;
  globalGain = 0;
  /** Every band commit (`01 0A`) and flash save (`01 01`) received, in order. */
  readonly commits: number[][] = [];
  private readonly options: Required<MoondropSimOptions>;
  private listeners = new Set<InputListener>();

  constructor(options: MoondropSimOptions = {}) {
    const peqIndex = options.peqIndex ?? 7;
    this.options = { firmware: "0.6", eqIndex: true, index: peqIndex, indexes: [], peqIndex, ...options };
    this.index = this.options.index;
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID) throw new Error("MOONDROP devices take report 0x4B only");
    if (data.length !== 63) throw new Error("this MOONDROP device takes 63-byte reports (the official app pads every frame)");
    this.sent.push(data.slice());
    const frame = Array.from(data);
    setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  outputReportLength(reportId: number): number | null {
    return reportId === REPORT_ID ? 63 : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Simulates turning the volume, which the device reports unasked (`xx 24 xx <volume>`; the other bytes are made up). */
  turnVolume(volume: number): void {
    this.emit([0x80, 0x24, 0x01, volume]);
  }

  private handle(frame: number[]): void {
    const [op, cmd, , b3, b4] = frame;
    const { eqIndex, indexes, firmware } = this.options;
    if (op === 0x01) {
      if (cmd === 0x0f && eqIndex && (indexes.length === 0 || indexes.includes(b3))) this.index = b3;
      if (cmd === 0x09 && this.bands[b4]) {
        const u16 = (i: number) => frame[i] | (frame[i + 1] << 8);
        this.bands[b4] = { freq: u16(27), q: int16(u16(29)), gain: int16(u16(31)), type: frame[33], coefficients: frame.slice(7, 27) };
      }
      if (cmd === 0x23) this.preGain = int16(b3 | (b4 << 8));
      if (cmd === 0x03) this.globalGain = int16(b3 | (b4 << 8));
      if (cmd === 0x0a || cmd === 0x01) this.commits.push(frame.slice(0, 3 + frame[2]));
      return;
    }
    if (op !== 0x80) return;
    switch (cmd) {
      case 0x0c: {
        const text = Array.from(firmware, (c) => c.charCodeAt(0));
        return this.emit([0x80, 0x0c, text.length, ...text]);
      }
      case 0x0f:
        if (eqIndex) this.emit([0x80, 0x0f, 0x01, this.index]);
        return;
      case 0x09: {
        const band = this.bands[b4];
        if (!band) return;
        const r = Array<number>(36).fill(0);
        r.splice(0, 7, 0x80, 0x09, 0x02, 0x00, b4, 0, 0);
        r.splice(7, 20, ...band.coefficients);
        r.splice(27, 7, ...le16(band.freq), ...le16(band.q), ...le16(band.gain), band.type);
        r[35] = this.options.peqIndex;
        return this.emit(r);
      }
      case 0x23:
        return this.emit([0x80, 0x23, 0x02, ...le16(this.preGain)]);
      case 0x03:
        return this.emit([0x80, 0x03, 0x02, ...le16(this.globalGain)]);
    }
  }

  /** A 63-byte input report on 0x4B, zero-padded. */
  private emit(head: number[]): void {
    const report = Array<number>(63).fill(0);
    report.splice(0, head.length, ...head);
    const data = Uint8Array.from(report);
    for (const listener of this.listeners) listener(REPORT_ID, data);
  }
}

function int16(value: number): number {
  return value >= 0x8000 ? value - 0x10000 : value;
}

function le16(value: number): [number, number] {
  const v = value & 0xffff;
  return [v & 0xff, v >> 8];
}
