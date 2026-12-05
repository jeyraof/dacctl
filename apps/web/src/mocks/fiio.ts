import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

/** FiiO simulators, by model id. */
export const SIMULATORS: Simulators = {
  "fiio.btr25": { alias: "btr25", create: () => new MockFiioLink() },
};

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
