import type { HidLink, InputListener } from "../link.ts";

const TTGK_REPORT_ID = 0x4b;
/** Output and input reports 0x4B are 63 data bytes (64 with the report id). */
const REPORT_LENGTH = 63;

/** One EQ band as the device stores it (docs/protocols/tanchjim/ttgk.md). */
export interface TtgkSimBand {
  freq: number;
  /** Q × 256. */
  q: number;
  /** dB × 256, signed. */
  gain: number;
  /** Filter type byte (2 is peaking). */
  type: number;
  /** The 20 coefficient bytes (five int32 LE), sent back as stored. */
  coefficients: number[];
}

export interface TtgkSimOptions {
  /** EQ band count (STARGATE II: 8). Bands beyond `initialBands` start flat. */
  bands: number;
  /** Bands at start, as the device stores them. */
  initialBands?: readonly TtgkSimBand[];
  /** Firmware version as the device reports it, ASCII from byte 3 of the version reply. */
  firmware?: string;
  /** EQ global gain at start, whole dB. */
  preamp?: number;
  /** Preset number stored with the bands at start. */
  preset?: number;
  /** Microphone gain at start in whole dB, or `null` for a model without the microphone command. */
  micGain?: number | null;
}

/**
 * Simulated TANCHJIM TTGK device (STARGATE II and others), for UI work without hardware and for tests.
 *
 * It answers the queries in docs/protocols/tanchjim/ttgk.md and applies band, global gain and microphone
 * gain writes. Like a WalkPlay device it answers in the request's buffer: a reply is the last request's
 * bytes with the reply fields written over them. Band and global gain replies follow a real STARGATE II
 * (devicePEQ capture); the microphone reply's layout is assumed to be the global gain's. It is not a
 * reference for the real device's behaviour.
 *
 * Models with more commands extend it: override `answer` and `apply`, and call `super` for the rest.
 */
export class MockTtgkLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 2;
  readonly bands: TtgkSimBand[];
  firmware: string;
  /** EQ global gain, whole dB. */
  preamp: number;
  preset: number;
  /** Microphone gain, whole dB, or `null` without the command. */
  micGain: number | null;
  /** Every save frame received (`01 0A`, `01 01`). */
  readonly commits: number[][] = [];
  /** The device's request and reply buffer. */
  protected buffer: number[] = Array<number>(REPORT_LENGTH).fill(0);
  private listeners = new Set<InputListener>();

  constructor(options: TtgkSimOptions) {
    this.bands = Array.from({ length: options.bands }, (_, i) => {
      const band = options.initialBands?.[i];
      return band ? { ...band, coefficients: [...band.coefficients] } : flatBand();
    });
    this.firmware = options.firmware ?? "1.0";
    this.preamp = options.preamp ?? 0;
    this.preset = options.preset ?? 20;
    this.micGain = options.micGain === undefined ? 0 : options.micGain;
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== TTGK_REPORT_ID) throw new Error("TTGK devices use report 0x4B");
    this.sent.push(data.slice());
    const frame = Array.from(data);
    setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  outputReportLength(reportId: number): number | null {
    return reportId === TTGK_REPORT_ID ? REPORT_LENGTH : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Simulates a volume button: a one-byte media key report (id 3), as WalkPlay devices send (assumed). */
  pressVolumeUp(): void {
    this.emit(3, [0x01]);
  }

  /**
   * Writes the reply fields of query `frame` into `reply` (the buffer, already holding the query), or
   * returns `false` for a query the device would not answer.
   */
  protected answer(cmd: number, frame: number[], reply: number[]): boolean {
    switch (cmd) {
      case 0x0c: {
        const text = Array.from(this.firmware, (c) => c.charCodeAt(0));
        reply.splice(3, text.length + 1, ...text, 0x00);
        return true;
      }
      case 0x09: {
        const band = this.bands[frame[4]];
        if (!band) return false;
        reply.splice(7, 29, ...band.coefficients, ...le16(band.freq), ...le16(band.q), ...le16(band.gain), band.type, 0x00, this.preset);
        return true;
      }
      // dB × 256 as 32 bits in bytes 3..6, as a real STARGATE II answers the global gain.
      case 0x03:
        reply.splice(2, 5, 0x02, ...le32(this.preamp * 256));
        return true;
      case 0x02:
        if (this.micGain === null) return false;
        reply.splice(2, 5, 0x02, ...le32(this.micGain * 256));
        return true;
      default:
        return false;
    }
  }

  /** Applies write `frame`. Unknown writes are ignored. */
  protected apply(cmd: number, frame: number[]): void {
    switch (cmd) {
      case 0x09: {
        const band = this.bands[frame[4]];
        if (!band) return;
        const u16 = (i: number) => frame[i] | (frame[i + 1] << 8);
        this.bands[frame[4]] = { freq: u16(27), q: u16(29), gain: (u16(31) << 16) >> 16, type: frame[33], coefficients: frame.slice(7, 27) };
        this.preset = frame[35];
        return;
      }
      case 0x03:
        this.preamp = (frame[4] << 24) >> 24;
        return;
      case 0x02:
        if (this.micGain !== null) this.micGain = (frame[4] << 24) >> 24;
        return;
      case 0x0a:
      case 0x01:
        this.commits.push(frame);
        return;
    }
  }

  private handle(frame: number[]): void {
    this.buffer.splice(0, frame.length, ...frame.slice(0, REPORT_LENGTH));
    const [dir, cmd] = frame;
    if (dir === 0x01) return this.apply(cmd, frame);
    if (dir !== 0x80) return;
    const reply = [...this.buffer];
    if (!this.answer(cmd, frame, reply)) return;
    this.buffer = reply;
    this.emit(TTGK_REPORT_ID, reply);
  }

  private emit(reportId: number, frame: number[]): void {
    const data = Uint8Array.from(frame);
    for (const listener of this.listeners) listener(reportId, data);
  }
}

/** A flat peaking band at 100 Hz, Q 1, with zero coefficients (invented). */
function flatBand(): TtgkSimBand {
  return { freq: 100, q: 256, gain: 0, type: 2, coefficients: Array<number>(20).fill(0) };
}

function le16(value: number): [number, number] {
  return [value & 0xff, (value >> 8) & 0xff];
}

function le32(value: number): [number, number, number, number] {
  return [value & 0xff, (value >> 8) & 0xff, (value >> 16) & 0xff, (value >> 24) & 0xff];
}

/** A band from bytes 7..35 of a band reply, as hex. */
export function bandFromReply(hex: string): TtgkSimBand {
  const b = hex.split(" ").map((x) => parseInt(x, 16));
  const u16 = (i: number) => b[i] | (b[i + 1] << 8);
  return { freq: u16(27), q: u16(29), gain: (u16(31) << 16) >> 16, type: b[33], coefficients: b.slice(7, 27) };
}

// SPACE series (SPACE II, SPACE PRO, SPACE PRO AT)

/** The SPACE series' DAC settings at start, as the device holds them. */
export interface SpaceSimOptions extends TtgkSimOptions {
  /** Digital filter, 1 to 5. */
  filter: number;
  /** Output gain: 0 low, 1 high. */
  gain: number;
  /** DAC output mode: 0 Class AB, 1 Class H. */
  dacMode: number;
  /** DRE optimization on (the device byte is then 00). */
  dre: boolean;
  /** Gain of each channel `[left, right]`, whole dB (0 or negative). */
  channelGain: [number, number];
}

/**
 * Simulated SPACE series device: a TTGK device that also answers the DAC setting queries of the official
 * app's `Space2Command` (docs/protocols/tanchjim/ttgk.md, "SPACE 계열") and applies their writes. Values
 * are in byte 3 of the reply (DRE inverted: 00 is on); the balance reply holds the channel's whole dB in
 * byte 5 and leaves byte 4 as the query had it, as a WalkPlay device (NiceHCK Octave) answers. These reply
 * layouts follow the official app's parser; no real SPACE reply to these queries has been seen. The volume
 * (`80 85`), which dacctl does not offer, is not simulated.
 */
export class MockSpaceLink extends MockTtgkLink {
  filter: number;
  gain: number;
  dacMode: number;
  dre: boolean;
  channelGain: [number, number];

  constructor(options: SpaceSimOptions) {
    super(options);
    this.filter = options.filter;
    this.gain = options.gain;
    this.dacMode = options.dacMode;
    this.dre = options.dre;
    this.channelGain = [...options.channelGain];
  }

  protected override answer(cmd: number, frame: number[], reply: number[]): boolean {
    switch (cmd) {
      case 0x11:
        reply[3] = this.filter;
        return true;
      case 0x19:
        reply[3] = this.gain;
        return true;
      case 0x1d:
        reply[3] = this.dacMode;
        return true;
      case 0x32:
        reply[3] = this.dre ? 0x00 : 0x01;
        return true;
      case 0x16: {
        const channel = frame[3];
        if (channel > 1) return false;
        reply[5] = this.channelGain[channel] & 0xff;
        return true;
      }
      default:
        return super.answer(cmd, frame, reply);
    }
  }

  protected override apply(cmd: number, frame: number[]): void {
    switch (cmd) {
      case 0x11:
        this.filter = frame[3];
        return;
      case 0x19:
        this.gain = frame[3];
        return;
      case 0x1d:
        this.dacMode = frame[3];
        return;
      case 0x32:
        this.dre = frame[3] === 0x00;
        return;
      case 0x16:
        // dB × 256 in bytes 4..5; whole dB in byte 5.
        if (frame[3] <= 1) this.channelGain[frame[3]] = (frame[5] << 24) >> 24;
        return;
      default:
        super.apply(cmd, frame);
    }
  }
}
