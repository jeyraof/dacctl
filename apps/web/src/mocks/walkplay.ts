import type { HidLink, InputListener } from "../link.ts";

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

  /** The Octave's output report 0x4B is 63 bytes (docs/protocols/walkplay/hid.md). */
  outputReportLength(reportId: number): number | null {
    return reportId === WALKPLAY_REPORT_ID ? 63 : null;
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
