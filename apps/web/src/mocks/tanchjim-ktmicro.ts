import type { HidLink, InputListener } from "../link.ts";

const REPORT_ID = 0x4b;
/** Output and input reports 0x4B are 10 data bytes (11 with the report id). */
const REPORT_LENGTH = 10;
const READ = 0x52;
const WRITE = 0x57;
const COMMIT = 0x53;
const FIRST_EQ_REGISTER = 0x26;
const BANDS = 5;
const MIC_REGISTER = 0x65;

/** One EQ band as the device stores it in its two registers (docs/protocols/tanchjim/ktmicro.md). */
export interface KtMicroSimBand {
  /** dB × 10, signed. */
  gain: number;
  /** The stored frequency: hertz, or half of it on the models that store half. */
  freq: number;
  /** Q × 1000. */
  q: number;
  /** Filter type byte (0 peaking, 1 low pass, 2 high pass, 3 low shelf, 4 high shelf). */
  type: number;
}

export interface KtMicroSimOptions {
  /** Bands at start, as the device stores them. */
  bands: readonly KtMicroSimBand[];
  /** Microphone gain at start in whole dB, or `null` for a model whose app shows no microphone gain. */
  micGain: number | null;
  /**
   * What a write reply carries in byte 0: the register (a real BUNNY DSP and FISSION DSP) or a counter
   * that starts at 2 (a real ONE DSP).
   */
  writeReply: "register" | "counter";
}

/**
 * Simulated TANCHJIM DSP earphone on a KT Micro chip (ONE DSP, BUNNY, FISSION and the others), for UI work
 * without hardware and for tests.
 *
 * It answers reads of the EQ band registers (`0x26` to `0x2F`) and, when it has one, the microphone gain
 * register (`0x65`), applies writes to them, and acknowledges writes and the commit the way devicePEQ's
 * captures of real devices show: `<register or counter> 00 00 00 57 00 03 00 00 00` and
 * `00 00 00 00 53 00 03 00 00 00`. Reads of other registers get no reply. It is not a reference for the
 * real device's behaviour.
 */
export class MockKtMicroLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 2;
  readonly bands: KtMicroSimBand[];
  /** The microphone gain register's `d0`: twice the gain, signed. `null` without the register. */
  micByte: number | null;
  /** How many commits (`00 00 00 00 53 …`) arrived. */
  commits = 0;
  private readonly writeReply: KtMicroSimOptions["writeReply"];
  private counter = 2;
  private listeners = new Set<InputListener>();

  constructor(options: KtMicroSimOptions) {
    this.bands = Array.from({ length: BANDS }, (_, i) => ({ ...(options.bands[i] ?? { gain: 0, freq: 1000, q: 1000, type: 0 }) }));
    this.micByte = options.micGain === null ? null : (options.micGain * 2) & 0xff;
    this.writeReply = options.writeReply;
  }

  /** Microphone gain in whole dB, or `null` without the register. */
  get micGain(): number | null {
    return this.micByte === null ? null : ((this.micByte << 24) >> 24) / 2;
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID) throw new Error("KT Micro devices use report 0x4B");
    this.sent.push(data.slice());
    const frame = Array.from(data);
    setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  outputReportLength(reportId: number): number | null {
    return reportId === REPORT_ID ? REPORT_LENGTH : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** The register's four value bytes, or `null` for a register the device does not answer. */
  private value(register: number): number[] | null {
    const band = this.bands[(register - FIRST_EQ_REGISTER) >> 1];
    if (register >= FIRST_EQ_REGISTER && band) {
      return (register - FIRST_EQ_REGISTER) % 2 === 0 ? [...le16(band.gain), ...le16(band.freq)] : [...le16(band.q), band.type, 0x00];
    }
    if (register === MIC_REGISTER && this.micByte !== null) return [this.micByte, 0x00, 0x00, 0x00];
    return null;
  }

  /** Stores a write's value bytes, for the registers `value` answers. */
  private store(register: number, d: number[]): boolean {
    const band = this.bands[(register - FIRST_EQ_REGISTER) >> 1];
    if (register >= FIRST_EQ_REGISTER && band) {
      const u16 = (i: number) => d[i] | (d[i + 1] << 8);
      if ((register - FIRST_EQ_REGISTER) % 2 === 0) Object.assign(band, { gain: (u16(0) << 16) >> 16, freq: u16(2) });
      else Object.assign(band, { q: u16(0), type: d[2] });
      return true;
    }
    if (register === MIC_REGISTER && this.micByte !== null) {
      this.micByte = d[0];
      return true;
    }
    return false;
  }

  private handle(frame: number[]): void {
    const [register, , , , op] = frame;
    const d = frame.slice(6, 10);
    if (op === READ) {
      const value = this.value(register);
      if (value) this.emit([register, 0x00, 0x00, 0x00, READ, 0x00, ...value]);
    } else if (op === WRITE) {
      if (!this.store(register, d)) return;
      const first = this.writeReply === "register" ? register : this.counter++ & 0xff;
      this.emit([first, 0x00, 0x00, 0x00, WRITE, 0x00, 0x03, 0x00, 0x00, 0x00]);
    } else if (op === COMMIT && register === 0x00) {
      this.commits++;
      this.emit([0x00, 0x00, 0x00, 0x00, COMMIT, 0x00, 0x03, 0x00, 0x00, 0x00]);
    }
  }

  private emit(frame: number[]): void {
    const data = Uint8Array.from(frame);
    for (const listener of this.listeners) listener(REPORT_ID, data);
  }
}

function le16(value: number): [number, number] {
  return [value & 0xff, (value >> 8) & 0xff];
}

/** Bands from the four value bytes of each register's read reply, `0x26` to `0x2F` in order, as hex. */
function bandsFromReplies(replies: readonly string[]): KtMicroSimBand[] {
  const values = replies.map((r) => r.split(" ").slice(6, 10).map((x) => parseInt(x, 16)));
  return Array.from({ length: BANDS }, (_, i) => {
    const [g0, g1, f0, f1] = values[2 * i];
    const [q0, q1, type] = values[2 * i + 1];
    return { gain: ((g0 | (g1 << 8)) << 16) >> 16, freq: f0 | (f1 << 8), q: q0 | (q1 << 8), type };
  });
}

/**
 * A real ONE DSP as devicePEQ found it (capture `ktmicro_tanchjim_one_dsp.json`, 2026-05-03): the device
 * stores half the frequency, band 0 is a low shelf, and it answers writes with a counter. Its microphone
 * gain was not read; 0 dB is invented.
 */
export const ONE_DSP_SIM: KtMicroSimOptions = {
  bands: bandsFromReplies([
    "26 00 00 00 52 00 D8 FF 1E 00",
    "27 00 00 00 52 00 B8 0B 03 00",
    "28 00 00 00 52 00 E2 FF C8 00",
    "29 00 00 00 52 00 40 1F 00 00",
    "2A 00 00 00 52 00 FD FF 20 03",
    "2B 00 00 00 52 00 F4 01 00 00",
    "2C 00 00 00 52 00 D8 FF A4 06",
    "2D 00 00 00 52 00 58 02 00 00",
    "2E 00 00 00 52 00 CE FF 94 11",
    "2F 00 00 00 52 00 70 17 00 00",
  ]),
  micGain: 0,
  writeReply: "counter",
};

/**
 * A real BUNNY DSP as devicePEQ found it (capture `ktmicro_tanchjim_bunny_dsp.json`, 2026-05-03). It echoes
 * the register in write replies. Its microphone gain was not read; 0 dB is invented.
 */
export const BUNNY_SIM: KtMicroSimOptions = {
  bands: bandsFromReplies([
    "26 00 00 00 52 00 D8 FF 32 00",
    "27 00 00 00 52 00 70 17 00 00",
    "28 00 00 00 52 00 3C 00 C8 00",
    "29 00 00 00 52 00 F4 01 00 00",
    "2A 00 00 00 52 00 FD FF 20 03",
    "2B 00 00 00 52 00 F4 01 00 00",
    "2C 00 00 00 52 00 E2 FF A4 06",
    "2D 00 00 00 52 00 94 11 00 00",
    "2E 00 00 00 52 00 C4 FF 4C 1D",
    "2F 00 00 00 52 00 58 1B 00 00",
  ]),
  micGain: 0,
  writeReply: "register",
};

/**
 * A real FISSION DSP as devicePEQ found it (capture `ktmicro_tanchjim_fission_dsp.json`, 2026-05-08). It
 * echoes the register in write replies. The official app shows no microphone gain for it.
 */
export const FISSION_SIM: KtMicroSimOptions = {
  bands: bandsFromReplies([
    "26 00 00 00 52 00 64 00 1E 00",
    "27 00 00 00 52 00 2C 01 00 00",
    "28 00 00 00 52 00 BF FF C8 00",
    "29 00 00 00 52 00 90 01 00 00",
    "2A 00 00 00 52 00 F4 FF 14 05",
    "2B 00 00 00 52 00 84 03 00 00",
    "2C 00 00 00 52 00 D0 FF B8 0B",
    "2D 00 00 00 52 00 90 01 00 00",
    "2E 00 00 00 52 00 A1 FF 28 23",
    "2F 00 00 00 52 00 A0 0F 00 00",
  ]),
  micGain: null,
  writeReply: "register",
};

/**
 * Invented start state for the models without a capture: the official app's built-in default EQ string for
 * these devices (`EQ_DEFAULT_SOUND_EFFECTS`, -3.2 dB at 30 Hz Q 0.3 … -3.5 dB at 7700 Hz Q 0.5, all peaking),
 * stored at half the frequency on the models that store half, and 0 dB microphone gain where the app shows
 * it. Write replies echo the register (assumed, as most captures do).
 */
export function inventedSim({ halfFrequency, microphone }: { halfFrequency: boolean; microphone: boolean }): KtMicroSimOptions {
  const bands = [
    [-32, 30, 300],
    [-58, 200, 500],
    [-5, 1300, 2000],
    [-38, 1800, 700],
    [-35, 7700, 500],
  ].map(([gain, freq, q]) => ({ gain, freq: halfFrequency ? freq / 2 : freq, q, type: 0 }));
  return { bands, micGain: microphone ? 0 : null, writeReply: "register" };
}
