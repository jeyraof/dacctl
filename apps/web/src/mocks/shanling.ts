import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";
import { SIMULATORS as C7A3 } from "./shanling-c7a3.ts";
import { SIMULATORS as EH50 } from "./shanling-eh50.ts";

/** SHANLING simulators, by model id. The UA6, UA6 II, UA7 and UA1 II speak the "AA 55" protocol (docs/protocols/shanling/aa55.md). */
export const SIMULATORS: Simulators = {
  "shanling.ua6": { create: () => new MockAa55Link("ua6") },
  "shanling.ua6-ii": { create: () => new MockAa55Link("ua6-ii") },
  "shanling.ua7": { create: () => new MockAa55Link("ua7") },
  "shanling.ua1-ii": { create: () => new MockAa55Link("ua1-ii") },
  ...EH50,
  ...C7A3,
};

export type Aa55Model = "ua6" | "ua6-ii" | "ua7" | "ua1-ii";

const REPORT_ID = 0x01;
const FRAME_LEN = 40;
const READ_PAGE = 0xff;
/** Firmware version that means the device waits for a firmware update. */
export const UPDATE_MODE_VERSION: readonly number[] = [0xff, 0xff, 0xff];

interface Aa55Profile {
  /** Firmware version bytes (page 0). */
  readonly version: readonly number[];
  /** Setting numbers at bytes 3–6 of each page's reply, by page number (`null`: an unused byte). */
  readonly pages: Readonly<Record<number, readonly (number | null)[]>>;
  /** Initial value of each setting, by setting number. */
  readonly values: Readonly<Record<number, number>>;
}

// Setting numbers (docs/protocols/shanling/aa55.md): 1 volume, 2 gain, 3 filter, 4 balance, 5 button
// function, 6 brightness, 7 rotation, 8 font, 9 screensaver, 10 DAC mode, 11 S/PDIF, 12 theme, 13–15 font
// colour (red, green, blue). Page layouts follow the official app's parser. No real device has been seen:
// the UA6's version, volume, gain, DAC mode and filter are those of the official app screenshot on its
// product page; every other value is made up.
const PROFILES: Record<Aa55Model, Aa55Profile> = {
  ua6: {
    version: [0x01, 0x01, 0x00],
    pages: { 1: [1, 2, 3, 4], 2: [5, 6, 7, 8], 3: [9, 10, 11, 12], 4: [null, 13, 14, 15] },
    values: { 1: 58, 2: 0, 3: 3, 4: 0, 5: 0, 6: 6, 7: 0, 8: 0, 9: 30, 10: 0, 11: 0, 12: 0, 13: 31, 14: 31, 15: 31 },
  },
  "ua6-ii": {
    version: [0x01, 0x00, 0x02],
    pages: { 1: [1, 2, 3, 4], 2: [6, 9, 7, 5], 3: [10, 12, null, null] },
    values: { 1: 40, 2: 1, 3: 0, 4: -2, 5: 0, 6: 8, 7: 0, 9: 15, 10: 1, 12: 4 },
  },
  // UA7 (ua7.md): 11 is the tube switch and 21 the DRE switch, which its app hides; page 3 byte 4 is unknown.
  // Values are made up.
  ua7: {
    version: [0x01, 0x00, 0x05],
    pages: { 1: [1, 2, 3, 4], 2: [6, 9, 7, 5], 3: [8, null, 11, 21] },
    values: { 1: 35, 2: 0, 3: 6, 4: 0, 5: 0, 6: 6, 7: 0, 8: 0, 9: 30, 11: 1, 21: 0 },
  },
  // UA1 II (ua1-ii.md): 21 is the screen offset (50–60). Values are made up.
  "ua1-ii": {
    version: [0x01, 0x00, 0x02],
    pages: { 1: [1, 2, 3, 4], 2: [6, 9, 7, null], 3: [21, null, null, null] },
    values: { 1: 30, 2: 0, 3: 0, 4: 0, 6: 5, 7: 0, 9: 20, 21: 55 },
  },
};

/** The protocol's checksum: the bitwise NOT of the low byte of the sum. */
export function checksum(bytes: ArrayLike<number>): number {
  let sum = 0;
  for (let i = 0; i < bytes.length; i++) sum += bytes[i];
  return ~sum & 0xff;
}

/**
 * Simulated SHANLING UA6, UA6 II, UA7 or UA1 II, for UI work without hardware and for tests.
 *
 * It takes 40-byte frames on report `0x01` (`AA 55 10 setting value 01 … checksum`), answers a page read
 * (setting `FF`) with `AA 55 <0x20 + page> v0 v1 v2 v3 00`, and stores a write and echoes it as
 * `AA 55 10 setting value 01 00 00`. Its input reports use report id `0x01`. It knows nothing beyond the
 * documents; it is not a reference for the real devices' behaviour.
 */
export class MockAa55Link implements HidLink {
  /** Every output report received, in order. */
  readonly sent: Uint8Array[] = [];
  /** Number of upcoming page reads to leave unanswered, to exercise resends. */
  dropReplies = 0;
  /** Reply delay in milliseconds. */
  latencyMs = 2;
  /** Firmware version bytes. Set `UPDATE_MODE_VERSION` to play a device waiting for a firmware update. */
  version: number[];
  /** Setting values by setting number. */
  readonly values: Record<number, number>;
  private readonly profile: Aa55Profile;
  private listeners = new Set<InputListener>();

  constructor(readonly model: Aa55Model) {
    this.profile = PROFILES[model];
    this.version = [...this.profile.version];
    this.values = { ...this.profile.values };
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID || data.length !== FRAME_LEN) throw new Error("AA 55 frames are 40-byte reports 0x01");
    if (data[0] !== 0xaa || data[1] !== 0x55 || data[2] !== 0x10 || data[5] !== 0x01) throw new Error("not an AA 55 settings frame");
    if (checksum(data.subarray(0, FRAME_LEN - 1)) !== data[FRAME_LEN - 1]) throw new Error("bad AA 55 checksum");
    this.sent.push(data.slice());
    const [setting, value] = [data[3], data[4]];
    setTimeout(() => this.handle(setting, value), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  outputReportLength(reportId: number): number | null {
    return reportId === REPORT_ID ? FRAME_LEN : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Simulates a change made on the device (its buttons or menu), reported like an echo. */
  changeOnDevice(setting: number, value: number): void {
    this.values[setting] = value;
    this.emit([0x10, setting, value & 0xff, 0x01, 0x00, 0x00]);
  }

  private handle(setting: number, value: number): void {
    if (setting === READ_PAGE) {
      if (this.dropReplies > 0) {
        this.dropReplies--;
        return;
      }
      if (value === 0) return this.emit([0x20, ...this.version, 0x00, 0x00]);
      const layout = this.profile.pages[value];
      if (!layout) return;
      return this.emit([0x20 + value, ...layout.map((s) => (s === null ? 0 : this.values[s] & 0xff)), 0x00]);
    }
    if (!(setting in this.values)) return;
    // Values are kept as the app means them: the balance is signed.
    this.values[setting] = setting === 4 ? (value << 24) >> 24 : value;
    this.emit([0x10, setting, value, 0x01, 0x00, 0x00]);
  }

  private emit(body: number[]): void {
    const data = Uint8Array.from([0xaa, 0x55, ...body]);
    for (const listener of this.listeners) listener(REPORT_ID, data);
  }
}
