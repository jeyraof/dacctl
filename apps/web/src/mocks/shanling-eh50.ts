import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

/** The SHANLING EH50 simulator (docs/protocols/shanling/eh50.md), by model id. `shanling.ts` merges it into the SHANLING list. */
export const SIMULATORS: Simulators = {
  "shanling.eh50": { create: () => new MockEh50Link() },
};

/** Report id of the EH50's AA 55 frames. The simulator answers on the same id (an assumption). */
const REPORT_ID = 0x03;
const FRAME_LEN = 40;
const READ_PAGE = 0xff;

/** Setting numbers the official app writes on the EH50 (eh50.md): volume, gain, filter, balance, brightness, screen timeout, power-on volume, LED. */
const WRITABLE: ReadonlySet<number> = new Set([1, 2, 3, 4, 6, 9, 20, 21]);
/** Setting number of the output (0 headphone, 1 pre-out, 2 line-out), which the device reports and the app never writes. */
export const OUTPUT = 22;

/** Setting numbers at bytes 3–6 of each page's reply after the version page (`null`: a byte the app does not read). */
const PAGES: Readonly<Record<number, readonly (number | null)[]>> = {
  1: [1, 2, 3, 4],
  2: [6, 9, 21, 20],
  3: [OUTPUT, null, null, null],
};

/** The protocol's checksum: the bitwise NOT of the low byte of the sum. */
function checksum(bytes: ArrayLike<number>): number {
  let sum = 0;
  for (let i = 0; i < bytes.length; i++) sum += bytes[i];
  return ~sum & 0xff;
}

/**
 * Simulated SHANLING EH50, for UI work without hardware and for tests.
 *
 * It takes 40-byte frames on report `0x03` (`AA 55 10 setting value 00 … checksum`), answers a page read
 * (setting `FF`) with `AA 55 <0x20 + page> v0 v1 v2 v3 00`, the version page carrying the filter set in its
 * fourth byte, and stores a write and echoes it as `AA 55 10 setting value 00 00 00`. It refuses the
 * report-0x01 text commands (PEQ), which dacctl does not send. No real device has been seen: the version
 * and every value are made up. It knows nothing beyond the documents; it is not a reference for the real
 * device's behaviour.
 */
export class MockEh50Link implements HidLink {
  /** Every output report received, in order. */
  readonly sent: Uint8Array[] = [];
  /** Number of upcoming page reads to leave unanswered, to exercise resends and skipping. */
  dropReplies = 0;
  /** Reply delay in milliseconds. */
  latencyMs = 2;
  /** Firmware version bytes (page 0). */
  version = [0x01, 0x02, 0x00];
  /** Filter set of the version page: 1 for the EH50's four filters. */
  filterSet = 1;
  /** Setting values by setting number. The balance is signed. */
  readonly values: Record<number, number> = { 1: 30, 2: 0, 3: 0, 4: 0, 6: 6, 9: 2, 20: 25, 21: 1, [OUTPUT]: 0 };
  private listeners = new Set<InputListener>();

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID || data.length !== FRAME_LEN) throw new Error("EH50 settings frames are 40-byte reports 0x03");
    if (data[0] !== 0xaa || data[1] !== 0x55 || data[2] !== 0x10 || data[5] !== 0x00) throw new Error("not an EH50 AA 55 settings frame");
    if (checksum(data.subarray(0, FRAME_LEN - 1)) !== data[FRAME_LEN - 1]) throw new Error("bad AA 55 checksum");
    const [setting, value] = [data[3], data[4]];
    if (setting !== READ_PAGE && !WRITABLE.has(setting)) throw new Error(`setting ${setting} is not one the official app writes`);
    this.sent.push(data.slice());
    setTimeout(() => this.handle(setting, value), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  outputReportLength(reportId: number): number | null {
    return reportId === REPORT_ID ? FRAME_LEN : reportId === 0x01 ? 63 : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Simulates a change made on the device (its wheel, remote or menu), reported like an echo. */
  changeOnDevice(setting: number, value: number): void {
    this.values[setting] = value;
    this.emit([0x10, setting, value & 0xff, 0x00, 0x00, 0x00]);
  }

  private handle(setting: number, value: number): void {
    if (setting === READ_PAGE) {
      if (this.dropReplies > 0) {
        this.dropReplies--;
        return;
      }
      if (value === 0) return this.emit([0x20, ...this.version, this.filterSet, 0x00]);
      const layout = PAGES[value];
      if (!layout) return;
      return this.emit([0x20 + value, ...layout.map((s) => (s === null ? 0 : this.values[s] & 0xff)), 0x00]);
    }
    this.values[setting] = setting === 4 ? (value << 24) >> 24 : value;
    this.emit([0x10, setting, value, 0x00, 0x00, 0x00]);
  }

  private emit(body: number[]): void {
    const data = Uint8Array.from([0xaa, 0x55, ...body]);
    for (const listener of this.listeners) listener(REPORT_ID, data);
  }
}
