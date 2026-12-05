import type { HidLink, InputListener } from "./link.ts";

export type MockModel = "tonfa" | "elite" | "octave" | "btr25";

/** Model ids from dacctl-core, for opening a driver on a simulated device. */
export const MOCK_MODEL_IDS: Record<MockModel, string> = {
  tonfa: "ibasso.dc-tonfa",
  elite: "ibasso.dc-elite",
  octave: "nicehck.octave",
  btr25: "fiio.btr25",
};

export function createMock(model: MockModel): HidLink {
  if (model === "octave") return new MockWalkplayLink();
  if (model === "btr25") return new MockFiioLink();
  return new MockHid8Link(model);
}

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

const WALKPLAY_REPORT_ID = 0x4b;

/**
 * Simulated NiceHCK Octave (WalkPlay HID), for UI work without hardware and for tests.
 *
 * It answers the queries in docs/protocols/walkplay/hid.md with the reply layouts captured from a real
 * Octave, and applies digital filter, balance, mic gain and EQ writes. It is not a reference for the real
 * device's behaviour.
 */
export class MockWalkplayLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 2;
  digitalFilter = 2;
  /** EQ bands as the device stores them: frequency, Q × 256, gain × 256 (int16), coefficient bytes. */
  readonly bands = [20, 50, 100, 200, 4500, 7000, 8000, 12500, 15000, 18000].map((freq) => ({
    freq,
    q: 192,
    gain: 0,
    coefficients: Array<number>(20).fill(0),
  }));
  /** EQ global gain, dB × 256 as int16 LE bytes. */
  preamp: [number, number] = [0, 0];
  /** Preset number stored with the bands (1 is the official "Balanced"). */
  preset = 1;
  /** Microphone gain, dB × 256 as int16 LE bytes. */
  micGain: [number, number] = [0, 0];
  /** Every EQ commit frame received (`01 0A`, `01 01`, `01 04`). */
  readonly commits: number[][] = [];
  /** Channel gain bytes (left, right), dB × 256 as int16 LE. */
  readonly channelGain: [number, number][] = [
    [0, 0],
    [0, 0],
  ];
  private listeners = new Set<InputListener>();

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== WALKPLAY_REPORT_ID) throw new Error("WalkPlay uses report 0x4B");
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

  /** Simulates the volume buttons, which send a one-byte media key report (id 3). */
  pressVolumeUp(): void {
    this.emit(3, [0x01]);
  }

  private handle(frame: number[]): void {
    const [dir, cmd, , b3, b4, b5] = frame;
    if (dir === 0x01) {
      if (cmd === 0x11) this.digitalFilter = b3;
      if (cmd === 0x16 && (b3 === 0 || b3 === 1)) this.channelGain[b3] = [b4, b5];
      if (cmd === 0x09 && this.bands[b4]) {
        const u16 = (i: number) => frame[i] | (frame[i + 1] << 8);
        this.bands[b4] = { freq: u16(27), q: u16(29), gain: (u16(31) << 16) >> 16, coefficients: frame.slice(7, 27) };
        this.preset = frame[35];
      }
      if (cmd === 0x03) this.preamp = [b3, b4];
      if (cmd === 0x02) {
        // Like the real device, keep the nearest 1.5 dB step (384 in dB × 256).
        const raw = Math.round(((b4 << 24) >> 16 | b3) / 384) * 384;
        this.micGain = [raw & 0xff, (raw >> 8) & 0xff];
      }
      if (cmd === 0x0a || cmd === 0x01 || cmd === 0x04) this.commits.push(frame);
      return;
    }
    switch (cmd) {
      case 0x0c:
        return this.reply([0x80, 0x0c, 0x04, 0x31, 0x2e, 0x36, 0x00]);
      case 0x09: {
        const band = this.bands[b4];
        if (!band) return;
        const r = Array<number>(36).fill(0);
        r.splice(0, 7, 0x80, 0x09, 0, 0, b4, 0, 0xff);
        r.splice(7, 20, ...band.coefficients);
        r.splice(27, 9, ...le16(band.freq), ...le16(band.q), ...le16(band.gain), 0x02, this.preamp[1], this.preset);
        return this.reply(r);
      }
      case 0x03:
        return this.reply([0x80, 0x03, 0x02, ...this.preamp]);
      case 0x11:
        return this.reply([0x80, 0x11, 0x02, this.digitalFilter, 0x00]);
      case 0x02:
        return this.reply([0x80, 0x02, 0x02, ...this.micGain]);
      case 0x16:
        return this.reply([0x80, 0x16, 0x04, b3, ...(this.channelGain[b3] ?? [0, 0]), 0x00]);
    }
  }

  private reply(head: number[]): void {
    const report = Array<number>(63).fill(0);
    report.splice(0, head.length, ...head);
    this.emit(WALKPLAY_REPORT_ID, report);
  }

  private emit(reportId: number, frame: number[]): void {
    const data = Uint8Array.from(frame);
    for (const listener of this.listeners) listener(reportId, data);
  }
}

function le16(value: number): [number, number] {
  return [value & 0xff, (value >> 8) & 0xff];
}

const FIIO_REPORT_ID = 0x07;

/**
 * Simulated FiiO HID device (BTR25), for UI work without hardware and for tests.
 *
 * It answers the reads in docs/protocols/fiio/hid.md the way a real BTR25 does (sequence `00 00`,
 * CRC `00`), echoes writes as `AA 0A` frames, and starts from the state read from a real one (EQ off,
 * USER10, flat 10 bands). Choosing Rock loads the Rock values read from a real BTR25; the other
 * built-in presets are not known and load flat bands here. It does not answer reads a BTR25 ignores.
 */
export class MockFiioLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 2;
  eqOn = 0;
  preset = 0xa9;
  /** EQ global gain, tenths of a dB. */
  globalGain = 0;
  /** Bands as the device stores them: gain in tenths of a dB, frequency, Q in hundredths, filter type. */
  bands = fiioBands(Array<number>(10).fill(0));
  /** Number of upcoming writes to drop without applying or echoing them, as a real BTR25 once did. */
  dropWrites = 0;
  private listeners = new Set<InputListener>();

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== FIIO_REPORT_ID || data.length !== 63) throw new Error("FiiO uses 63-byte reports 0x07");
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

  private handle(frame: number[]): void {
    const [h0, h1, , , cmd, len] = frame;
    const payload = frame.slice(6, 6 + len);
    if (h0 === 0xaa && h1 === 0x0a) {
      if (this.dropWrites > 0) {
        this.dropWrites--;
        return;
      }
      if (cmd === 0x1a) this.eqOn = payload[0];
      if (cmd === 0x16) {
        this.preset = payload[0];
        const rock = this.preset === 0x02;
        this.bands = fiioBands(rock ? FIIO_ROCK_GAINS : Array<number>(10).fill(0));
        this.globalGain = rock ? -60 : 0;
      }
      if (cmd === 0x15 && this.bands[payload[0]]) {
        const [i, gHi, gLo, fHi, fLo, qHi, qLo, type] = payload;
        this.bands[i] = { gain: int16((gHi << 8) | gLo), freq: (fHi << 8) | fLo, q: (qHi << 8) | qLo, type };
      }
      if (cmd === 0x17) this.globalGain = int16((payload[0] << 8) | payload[1]);
      return this.send([0xaa, 0x0a], cmd, payload);
    }
    if (h0 !== 0xbb || h1 !== 0x0b) return;
    switch (cmd) {
      case 0x1a:
        return this.reply(cmd, [this.eqOn]);
      case 0x18:
        return this.reply(cmd, [this.bands.length]);
      case 0x16:
        return this.reply(cmd, [this.preset]);
      case 0x17:
        return this.reply(cmd, be16(this.globalGain));
      case 0x15: {
        const band = this.bands[payload[0]];
        if (band) this.reply(cmd, [payload[0], ...be16(band.gain), ...be16(band.freq), ...be16(band.q), band.type]);
        return;
      }
    }
  }

  private reply(cmd: number, payload: number[]): void {
    this.send([0xbb, 0x0b], cmd, payload);
  }

  /** A frame as a real BTR25 sends it: sequence `00 00` and CRC `00`. */
  private send(head: number[], cmd: number, payload: number[]): void {
    const report = Array<number>(63).fill(0);
    report.splice(0, payload.length + 8, ...head, 0, 0, cmd, payload.length, ...payload, 0, 0xee);
    const data = Uint8Array.from(report);
    for (const listener of this.listeners) listener(FIIO_REPORT_ID, data);
  }
}

/** Gains of the built-in Rock preset in tenths of a dB, read from a real BTR25. */
const FIIO_ROCK_GAINS = [34, 26, 20, 12, -24, -12, 2, 23, 33, 42];

/** A BTR25's 10 bands (as read from a real one) with these gains. */
function fiioBands(gains: number[]) {
  return [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].map((freq, i) => ({ gain: gains[i], freq, q: 71, type: 0 }));
}

function int16(value: number): number {
  return value >= 0x8000 ? value - 0x10000 : value;
}

function be16(value: number): [number, number] {
  const v = value & 0xffff;
  return [v >> 8, v & 0xff];
}
