import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

/**
 * Simulators of SHANLING models that speak the "C7 A3" protocol (docs/protocols/shanling/c7a3.md), by
 * model id. `shanling.ts` merges them into the SHANLING list.
 */
export const SIMULATORS: Simulators = {
  "shanling.h7": { create: () => new MockC7a3Link("h7") },
  "shanling.h5": { create: () => new MockC7a3Link("h5") },
  "shanling.h2": { create: () => new MockC7a3Link("h2") },
  "shanling.h0": { create: () => new MockC7a3Link("h0") },
  "shanling.eh3": { create: () => new MockC7a3Link("eh3") },
};

export type C7a3Model = "h7" | "h5" | "h2" | "h0" | "eh3";

const FRAME_LEN = 8;
const MAGIC = [0xc7, 0xa3] as const;
const VERSION = 0x05;
const READ_F0 = 0xf0;
const READ_F1 = 0xf1;
const BALANCE = 0x04;

/**
 * What a byte of an F0 or F1 reply carries: an item number (its value), the balance's left or right
 * value, the battery level, the battery level with item 13 in the low four bits (H5), or nothing.
 */
type Slot = number | "left" | "right" | "battery" | "battery+13" | null;

interface C7a3Profile {
  /** Version bytes 3–5: major, minor, beta flag. */
  readonly version: readonly [number, number, number];
  /** Bytes 2–7 of the F0 and F1 replies. */
  readonly f0: readonly Slot[];
  readonly f1: readonly Slot[];
  /** Initial value of each item, by item number; the balance (item 4) is signed, left negative. */
  readonly values: Readonly<Record<number, number>>;
}

// Item numbers (docs/protocols/shanling/c7a3.md). H7 screen (H7, H5, H2): 1 volume, 2 filter, 3 gain,
// 4 balance, 6 SyncLink, 7 play mode, 8 power-off timer, 9 brightness, 10 rotation, 11 screen-off time,
// 13 the H5's DAC switch. H0: 1 volume, 2 filter, 3 gain, 4 balance, 6 brightness, 7 rotation,
// 8 screensaver seconds. EH3: 1 volume, 2 filter, 3 gain, 4 balance, 6 SyncLink, 7 play mode, 8 SRC,
// 9 brightness, 10 output, 11 I2S input mode. Layouts follow the official app's parsers. No real device
// has been seen: every value is made up.
const H7_F0: readonly Slot[] = [1, 2, 3, "left", "right", 11];
const H7_F1: readonly Slot[] = [6, 7, 8, 9, 10, "battery"];

const PROFILES: Record<C7a3Model, C7a3Profile> = {
  h7: {
    version: [1, 6, 0],
    f0: H7_F0,
    f1: H7_F1,
    values: { 1: 40, 2: 0, 3: 1, 4: 0, 6: 0, 7: 0, 8: 2, 9: 6, 10: 0, 11: 3 },
  },
  h5: {
    version: [1, 3, 0],
    f0: H7_F0,
    f1: [6, 7, 8, 9, 10, "battery+13"],
    values: { 1: 35, 2: 1, 3: 0, 4: -2, 6: 0, 7: 0, 8: 0, 9: 8, 10: 0, 11: 1, 13: 1 },
  },
  h2: {
    version: [1, 1, 0],
    f0: H7_F0,
    f1: H7_F1,
    values: { 1: 50, 2: 3, 3: 0, 4: 0, 6: 0, 7: 2, 8: 1, 9: 5, 10: 1, 11: 0 },
  },
  h0: {
    version: [1, 2, 0],
    f0: [1, 2, 3, "left", "right", 8],
    f1: [6, 7, null, null, null, null],
    values: { 1: 30, 2: 4, 3: 1, 4: 3, 6: 7, 7: 0, 8: 30 },
  },
  eh3: {
    version: [1, 0, 0],
    f0: [1, 2, 3, "left", "right", 6],
    f1: [7, 8, 9, 10, 11, null],
    values: { 1: 25, 2: 0, 3: 1, 4: 0, 6: 0, 7: 0, 8: 0, 9: 5, 10: 2, 11: 0 },
  },
};

/**
 * Simulated SHANLING H7, H5, H2, H0 or EH3, for UI work without hardware and for tests.
 *
 * It takes unnumbered 8-byte frames `C7 A3 item value 00 00 00 00`, answers item `05` with the version
 * (`C7 A3 05 major minor beta 00 00`) and items `F0` and `F1` with `C7 F0 …` and `C7 F1 …` laid out as
 * the official app's parser reads them, stores a write and echoes it as `C7 A3 item value…` (whether
 * real devices echo is not known). It knows nothing beyond the documents; it is not a reference for the
 * real devices' behaviour.
 */
export class MockC7a3Link implements HidLink {
  /** Every output report received, in order. */
  readonly sent: Uint8Array[] = [];
  /** Number of upcoming reads to leave unanswered, to exercise resends. */
  dropReplies = 0;
  /** Whether writes are echoed. */
  echoes = true;
  /** Reply delay in milliseconds. */
  latencyMs = 2;
  /** Battery level, `0`..`5` as the app's icons count it. */
  battery = 4;
  /** Item values by item number. */
  readonly values: Record<number, number>;
  private readonly profile: C7a3Profile;
  private listeners = new Set<InputListener>();

  constructor(readonly model: C7a3Model) {
    this.profile = PROFILES[model];
    this.values = { ...this.profile.values };
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== 0 || data.length !== FRAME_LEN) throw new Error("C7 A3 frames are unnumbered 8-byte reports");
    if (data[0] !== MAGIC[0] || data[1] !== MAGIC[1]) throw new Error("not a C7 A3 frame");
    this.sent.push(data.slice());
    const frame = Array.from(data);
    setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  outputReportLength(reportId: number): number | null {
    return reportId === 0 ? FRAME_LEN : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Simulates a change made on the device (its knob or menu), reported like an echo. */
  changeOnDevice(item: number, value: number): void {
    this.values[item] = value;
    this.emit([MAGIC[1], item, ...this.itemBytes(item)]);
  }

  private handle([, , item, a, b]: number[]): void {
    if (item === VERSION || item === READ_F0 || item === READ_F1) {
      if (this.dropReplies > 0) {
        this.dropReplies--;
        return;
      }
      if (item === VERSION) return this.emit([MAGIC[1], VERSION, ...this.profile.version]);
      return this.emit([item, ...(item === READ_F0 ? this.profile.f0 : this.profile.f1).map((s) => this.slot(s))]);
    }
    if (!(item in this.values)) return;
    this.values[item] = item === BALANCE ? (a > 0 ? -a : b) : a;
    if (this.echoes) this.emit([MAGIC[1], item, ...this.itemBytes(item)]);
  }

  /** Bytes 3–4 of a single-item report. */
  private itemBytes(item: number): number[] {
    const value = this.values[item];
    if (item !== BALANCE) return [value & 0xff, 0];
    return [Math.max(-value, 0), Math.max(value, 0)];
  }

  private slot(slot: Slot): number {
    const balance = this.values[BALANCE] ?? 0;
    switch (slot) {
      case null:
        return 0;
      case "left":
        return Math.max(-balance, 0);
      case "right":
        return Math.max(balance, 0);
      case "battery":
        return this.battery;
      case "battery+13":
        return (this.battery << 4) | (this.values[13] & 0x0f);
      default:
        return this.values[slot] & 0xff;
    }
  }

  /** Emits an input report: `C7` followed by `body`, zero-padded to 8 bytes. */
  private emit(body: number[]): void {
    const data = new Uint8Array(FRAME_LEN);
    data.set([MAGIC[0], ...body]);
    for (const listener of this.listeners) listener(0, data);
  }
}
