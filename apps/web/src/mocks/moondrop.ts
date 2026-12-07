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
  // KTMicro register protocol (docs/protocols/moondrop/ktmicro.md).
  "moondrop.chu-ii-dsp": { create: () => new MockKtmicroLink() },
  "moondrop.old-fashioned": { create: () => new MockKtmicroLink() },
  // Parameter HID (MockMoondropParamLink). Starts on its built-in "Monitor" preset; choose Custom to edit the PEQ.
  "moondrop.mm3a": { create: () => new MockMoondropParamLink({ kind: "speaker", bands: 8, index: 0, indexes: MM3A_INDEXES }) },
  // The headset linked to its receiver; `setLinked(false)` simulates it leaving.
  "moondrop.gm01-pro": { create: () => new MockMoondropParamLink({ kind: "headset", bands: 10 }) },
  "moondrop.gm01": { create: () => new MockMoondropParamLink({ kind: "headset", bands: 10 }) },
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

/** The official app's default bands for 5 bands (peaking, Q 0.707, 0 dB), as the made-up start state. */
const KTMICRO_DEFAULT_FREQS = [20, 112, 632, 3557, 20000];
/** Band registers: band n keeps gain and frequency in 0x26 + 2n, its Q in 0x27 + 2n. */
const KTMICRO_FIRST_REGISTER = 0x26;
const KTMICRO_REGISTERS = 10;

/**
 * Simulated MOONDROP KTMicro register device (CHU II DSP, OLD FASHIONED): 10-byte frames on report 0x4B, padded
 * to a 63-byte output report. The 63 bytes are made up (the real length is unknown).
 *
 * It answers a register read (`<addr> 00 00 00 52 …`, docs/protocols/moondrop/ktmicro.md) with a 63-byte report
 * that echoes the read's address and command (assumed, from devicePEQ) and carries the register's bytes 6–9; the
 * rest is zeros. It keeps bytes 6–9 of each band register write and counts saves (`53`). It keeps a gain in one
 * byte, so byte 7 of a gain reply is `00` even for a cut (made up: the official app reads byte 6 only).
 * Registers other than the bands (0x26–0x2F) are not simulated and get no answer. It starts on the official
 * default bands (made up). It is not a reference for any real device's behaviour.
 */
export class MockKtmicroLink implements HidLink {
  /**
   * @param echoAddress Whether replies carry the read's address in byte 0 (assumed). `false` simulates a device
   *   that puts 0 there instead, which dacctl does not take for a reply.
   */
  constructor(private readonly echoAddress = true) {}

  readonly sent: Uint8Array[] = [];
  latencyMs = 2;
  /** Bytes 6–9 of registers 0x26–0x2F, as written. */
  readonly registers: number[][] = Array.from({ length: KTMICRO_REGISTERS }, (_, i) =>
    i % 2 === 0 ? [0, 0, ...le16(KTMICRO_DEFAULT_FREQS[i / 2])] : [...le16(707), 0, 0],
  );
  /** How many saves it received. */
  saves = 0;
  private listeners = new Set<InputListener>();

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID) throw new Error("MOONDROP devices take report 0x4B only");
    if (data.length !== 63) throw new Error("this simulated device takes 63-byte reports (the official app pads every frame)");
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

  /** Band `band` as stored: gain in tenths of a dB (one signed byte), frequency in Hz, Q in thousandths. */
  band(band: number): { gain: number; freq: number; q: number } {
    const [g, , f0, f1] = this.registers[2 * band];
    const [q0, q1] = this.registers[2 * band + 1];
    return { gain: g >= 0x80 ? g - 0x100 : g, freq: f0 | (f1 << 8), q: int16(q0 | (q1 << 8)) };
  }

  private handle(frame: number[]): void {
    const [addr, , , , cmd] = frame;
    if (cmd === 0x53) {
      this.saves++;
      return;
    }
    const register = this.registers[addr - KTMICRO_FIRST_REGISTER];
    if (!register) return;
    if (cmd === 0x57) {
      register.splice(0, 4, ...frame.slice(6, 10));
      return;
    }
    if (cmd !== 0x52) return;
    const isGain = (addr - KTMICRO_FIRST_REGISTER) % 2 === 0;
    const report = Array<number>(63).fill(0);
    report.splice(0, 10, this.echoAddress ? addr : 0, 0, 0, 0, 0x52, 0, register[0], isGain ? 0 : register[1], register[2], register[3]);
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

/** The MM3A's presets (0–3) and PEQ slot (63). */
const MM3A_INDEXES = [0, 1, 2, 3, 63];

/**
 * How a simulated MOONDROP parameter HID device behaves (docs/protocols/moondrop/param-hid.md). The defaults are
 * invented, as no device has been seen.
 */
export interface MoondropParamSimOptions {
  /** `"speaker"` (MM3A) or `"headset"` (a Gaming Maestro receiver, which answers the link status read `80 31`). */
  kind: "speaker" | "headset";
  /** Band count: 8 (MM3A) or 10 (headsets). */
  bands: 8 | 10;
  /** Firmware version text it reports. Made up: `"1.2.3"`, the oldest the official app changes an MM3A's EQ on. */
  firmware?: string;
  /** EQ index at start: the PEQ slot (63 speaker, 99 headset) unless given. */
  index?: number;
  /** EQ indexes it takes; writes of others are ignored. Every index when left out. */
  indexes?: number[];
  /** Whether the headset is linked to its receiver at start (headsets only). */
  linked?: boolean;
}

/** The official app's default band frequencies for 8 and 10 bands (20 Hz–20 kHz, log spaced, rounded). */
const PARAM_FREQS = { 8: DEFAULT_FREQS, 10: [20, 43, 93, 200, 431, 928, 2000, 4309, 9283, 20000] };

/**
 * Simulated MOONDROP parameter HID device, the MM3A speakers or a Gaming Maestro headset's receiver (report 0x4B,
 * frames padded to a 63-byte output report), for UI work without hardware and for tests.
 *
 * It answers the reads in docs/protocols/moondrop/param-hid.md in the documented reply layout (band replies laid out
 * like band writes, `80 09 0B 00 <band> 00 00 <freq> <Q> <gain> <type>`, rest of the report zeros) and keeps what is
 * written. While a headset is not linked, its receiver answers only the link status read and ignores the rest (made
 * up). Band reads return the PEQ whatever the EQ index, and choosing a preset changes nothing else (unknown on a real
 * device). The 63-byte report length is assumed. It is not a reference for any real device's behaviour.
 */
export class MockMoondropParamLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 2;
  index: number;
  linked: boolean;
  bands: Omit<Band, "coefficients">[];
  /** Pre-gain, dB × 256 (signed). */
  preGain = 0;
  /** Every flash save (`01 01`, `01 04`) received, in order. */
  readonly saves: number[][] = [];
  private readonly options: Required<MoondropParamSimOptions>;
  private listeners = new Set<InputListener>();

  constructor(options: MoondropParamSimOptions) {
    const peq = options.kind === "speaker" ? 63 : 99;
    this.options = { firmware: "1.2.3", index: peq, indexes: [], linked: true, ...options };
    this.index = this.options.index;
    this.linked = this.options.linked;
    this.bands = PARAM_FREQS[options.bands].map((freq) => ({ freq, q: 182, gain: 0, type: 2 }));
  }

  /** Simulates the headset joining or leaving its receiver. */
  setLinked(linked: boolean): void {
    this.linked = linked;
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

  private handle(frame: number[]): void {
    const [op, cmd, , b3, b4] = frame;
    const { kind, indexes, firmware } = this.options;
    if (kind === "headset" && op === 0x80 && cmd === 0x31) return this.emit([0x80, 0x31, 0x01, this.linked ? 1 : 0]);
    if (kind === "headset" && !this.linked) return;
    if (op === 0x01) {
      if (cmd === 0x0f && (indexes.length === 0 || indexes.includes(b3))) this.index = b3;
      if (cmd === 0x09 && this.bands[b4]) {
        const u16 = (i: number) => frame[i] | (frame[i + 1] << 8);
        this.bands[b4] = { freq: u16(7), q: int16(u16(9)), gain: int16(u16(11)), type: frame[13] };
      }
      if (cmd === 0x23) this.preGain = int16(b3 | (b4 << 8));
      if (cmd === 0x01 || cmd === 0x04) this.saves.push(frame.slice(0, 3));
      return;
    }
    if (op !== 0x80) return;
    switch (cmd) {
      case 0x0c: {
        const text = Array.from(firmware, (c) => c.charCodeAt(0));
        return this.emit([0x80, 0x0c, text.length, ...text]);
      }
      case 0x0f:
        return this.emit([0x80, 0x0f, 0x01, this.index]);
      case 0x09: {
        const band = this.bands[b4];
        if (!band) return;
        return this.emit([0x80, 0x09, 0x0b, 0x00, b4, 0, 0, ...le16(band.freq), ...le16(band.q), ...le16(band.gain), band.type]);
      }
      case 0x23:
        return this.emit([0x80, 0x23, 0x02, ...le16(this.preGain)]);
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
