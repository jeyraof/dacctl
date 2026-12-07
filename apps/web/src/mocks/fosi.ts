import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

/** Fosi Audio simulators, by model id. */
export const SIMULATORS: Simulators = {
  "fosi.ds3": { create: () => new MockFosiLink() },
  "fosi.c1": { create: () => new MockFosiC1Link() },
  "fosi.zh3": { create: () => new MockFosiZhLink({ model: "zh3" }) },
  "fosi.zh1": { create: () => new MockFosiZhLink({ model: "zh1" }) },
};

const REPORT_ID = 0x01;
const SYNC = 0x77;
const FRAME_LEN = 63;

/** The official app's 32-band reset frequencies (firmware 1.4.15 and later). */
const RESET_32 = [
  20, 25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300,
  8000, 10000, 12500, 16000, 20000, 20000,
];

/** Band frequencies of the built-in modes here (invented: the real modes' bands are not known). */
const BUILT_IN_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000];

/** Gains of the seven built-in modes here, in dB (invented). */
const BUILT_IN_GAINS = [
  [4, 3, 1, 0, -1, 0, 2, 3],
  [-1, 1, 3, 4, 3, 1, -1, -2],
  [5, 3, 0, -2, -1, 1, 3, 4],
  [3, 2, 1, 0, 0, 1, 2, 3],
  [4, 5, 2, 0, -1, 1, 2, 1],
  [6, 5, 2, 0, 1, 3, 2, 0],
  [-3, -2, 0, 2, 4, 5, 3, 1],
];

/** One band as the device stores it: filter type code, frequency, Q, bandwidth and gain (float32 each). */
interface Band {
  type: number;
  freq: number;
  q: number;
  bandwidth: number;
  gain: number;
}

/**
 * Custom1's first eight bands as a real DS3 reported them (devicePEQ community capture, 2026-05-03); its
 * other bands are all zero, as bands 8 and 9 of that capture were.
 */
const CAPTURE_CUSTOM1: Band[] = [
  { type: 2, freq: 20, q: 1, bandwidth: 0, gain: 9.7 },
  { type: 2, freq: 88, q: 1, bandwidth: 0, gain: -4 },
  { type: 2, freq: 300, q: 1.9, bandwidth: 0, gain: 6.6 },
  { type: 2, freq: 390, q: 2, bandwidth: 0, gain: -5.2 },
  { type: 2, freq: 580, q: 2, bandwidth: 0, gain: 6 },
  { type: 2, freq: 980, q: 2, bandwidth: 0, gain: -8.7 },
  { type: 2, freq: 1700, q: 1.6, bandwidth: 0, gain: 4.8 },
  { type: 2, freq: 3500, q: 2, bandwidth: 0, gain: 8.6 },
];

const OFF: Band = { type: 0, freq: 0, q: 0, bandwidth: 0, gain: 0 };

/** How a simulated DS3 behaves. Every option has a default (see `MockFosiLink`). */
export interface FosiSimOptions {
  /** Firmware version bytes as the device sends them (two decimal digits per byte). Default 1.5.8. */
  firmware?: [number, number, number];
  /** USB audio mode: 0 UAC 2.0 (default), 1 UAC 1.0. */
  uacMode?: number;
  /** Returns feature reports with the report id first, as Chrome does (default), or without it. */
  prefixed?: boolean;
  /**
   * Feature reads that return an empty frame (`00 00`) after each frame before the reply, as a device that
   * has not answered yet might (the official app ignores empty frames). Default 0.
   */
  emptyReads?: number;
}

/**
 * Simulated Fosi Audio DS3, for UI work without hardware and for tests.
 *
 * It takes 63-byte output reports `[0x77, command, payload…]` on report 1 and answers every frame in
 * feature report 1 as docs/protocols/fosi/hid.md describes the official app's parser, with the report id
 * first as WebHID returns it. It answers only the commands dacctl may send and throws on others. Its state
 * is invented (firmware 1.5.8, UAC 2.0, EQ on with Custom1, volume 30, high gain), except for Custom1's
 * first eight bands, which a real DS3 reported in a devicePEQ capture. Custom2 and Custom3 hold the official
 * app's 32-band reset. It is not a reference for any real device's behaviour.
 */
export class MockFosiLink implements HidLink {
  /** Every output report sent, in order. */
  readonly sent: Uint8Array[] = [];
  /** Every feature report read. */
  featureReads = 0;
  firmware: [number, number, number];
  uacMode: number;
  eqOn = 1;
  mode = 7;
  /** Gain of each EQ mode in whole dB (invented). */
  gains = [0, -2, -3, -1, -2, -3, -2, -6, 0, 0];
  bands: Band[][];
  volume = 30;
  gain = 1;
  filter = 0;
  upsample = 0;
  led = 1;
  /** Modes saved with `SET_AND_SAVE_EQ_MODE`, in order. */
  readonly saved: number[] = [];
  private feature: number[] = [];
  private emptyLeft = 0;
  private readonly options: Required<FosiSimOptions>;
  private listeners = new Set<InputListener>();

  constructor(options: FosiSimOptions = {}) {
    this.options = { firmware: [0x01, 0x05, 0x08], uacMode: 0, prefixed: true, emptyReads: 0, ...options };
    this.firmware = this.options.firmware;
    this.uacMode = this.options.uacMode;
    const builtIn = BUILT_IN_GAINS.map((gains) => [
      ...gains.map((gain, i) => ({ type: 2, freq: BUILT_IN_FREQS[i], q: 0.71, bandwidth: 1, gain })),
      ...Array<Band>(24).fill(OFF),
    ]);
    const reset = RESET_32.map((freq) => ({ type: 2, freq, q: 0.71, bandwidth: 1, gain: 0 }));
    this.bands = [...builtIn, [...CAPTURE_CUSTOM1, ...Array<Band>(24).fill(OFF)], reset, reset.map((b) => ({ ...b }))];
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID) throw new Error("the DS3 takes report 1 only");
    if (data.length !== FRAME_LEN || data[0] !== SYNC) throw new Error("the DS3 takes 63-byte frames starting with 0x77");
    this.sent.push(data.slice());
    this.feature = this.handle(Array.from(data));
    this.emptyLeft = this.options.emptyReads;
  }

  async receiveFeatureReport(reportId: number): Promise<Uint8Array> {
    if (reportId !== REPORT_ID) throw new Error("the DS3 has feature report 1 only");
    this.featureReads++;
    const empty = this.emptyLeft > 0;
    if (empty) this.emptyLeft--;
    const frame = Array<number>(FRAME_LEN).fill(0);
    if (!empty) frame.splice(0, this.feature.length, ...this.feature);
    return Uint8Array.from(this.options.prefixed ? [REPORT_ID, ...frame] : frame);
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

  /** Turns the volume on the device, which reports it in an input report as the official app parses them. */
  turnVolume(volume: number): void {
    this.volume = volume;
    const report = Array<number>(FRAME_LEN).fill(0);
    report.splice(0, 3, SYNC, 0x94, volume);
    for (const listener of this.listeners) listener(REPORT_ID, Uint8Array.from(report));
  }

  /** The feature report after a frame: `[0x77, command, …]`. */
  private handle(frame: number[]): number[] {
    const [, c, ...p] = frame;
    const reply = (...bytes: number[]) => [SYNC, c, ...bytes];
    switch (c) {
      case 0xa6:
        return reply(...this.firmware);
      case 0x91:
        return reply(10, 7);
      case 0x9e:
        return reply(this.eqOn, this.mode);
      case 0x9d:
        this.eqOn = p[0];
        return reply(0, this.eqOn, this.mode);
      case 0x8b:
        return this.modeInfo(c, p[0] === 0xff ? this.mode : p[0]);
      case 0x8a:
        this.mode = p[0];
        return reply(p[0]);
      case 0x92:
        this.saved.push(p[0]);
        return reply(0);
      case 0x8c:
        this.gains[p[0]] = int32(p.slice(1, 5));
        return this.modeInfo(c, p[0]);
      case 0x8e:
        return reply(p[0], p[1], ...bandBytes(this.bands[p[0]][p[1]] ?? OFF));
      case 0x8d: {
        const view = new DataView(Uint8Array.from(p.slice(3, 19)).buffer);
        const f = (at: number) => view.getFloat32(at, true);
        this.bands[p[0]][p[1]] = { type: p[2], freq: f(0), q: f(4), bandwidth: f(8), gain: f(12) };
        return reply(...p.slice(0, 19));
      }
      case 0x9c:
        return reply(this.uacMode, ...ascii(this.uacMode === 0 ? "UAC2.0" : "UAC1.0", 8));
      case 0x97:
        return reply(p[0], this.led);
      case 0x96:
        this.led = p[1];
        return reply(0);
      case 0x98:
        // LED 0, colour #FF4D00, steady (invented).
        return reply(p[0], 0xff, 0x4d, 0x00, 1);
      case 0x94:
        return reply(this.volume);
      case 0x93:
        this.volume = p[0];
        return reply(this.volume);
      case 0x9f:
        // 48 kHz PCM (invented).
        return reply(0x80, 0xbb, 0x00, 0x00, 0);
      case 0xa1:
        return reply(this.gain);
      case 0xa0:
        this.gain = p[0];
        return reply(this.gain);
      case 0xa5:
        return reply(0);
      case 0xa3:
        return reply(this.filter);
      case 0xa2:
        this.filter = p[0];
        return reply(this.filter);
      case 0x81:
        return reply(this.upsample);
      case 0x80:
        this.upsample = p[0];
        return reply(this.upsample);
      default:
        throw new Error(`command 0x${c.toString(16)} is not one dacctl may send to a DS3`);
    }
  }

  /** `[0x77, command, mode, gain (int32 LE), name (16 bytes)]`. The built-in names are invented. */
  private modeInfo(command: number, mode: number): number[] {
    const name = mode >= 7 ? `Custom${mode - 6}` : `Preset ${mode + 1}`;
    return [SYNC, command, mode, ...le32(this.gains[mode] ?? 0), ...ascii(name, 16)];
  }
}

function bandBytes({ type, freq, q, bandwidth, gain }: Band): number[] {
  const view = new DataView(new ArrayBuffer(16));
  [freq, q, bandwidth, gain].forEach((v, i) => view.setFloat32(i * 4, v, true));
  return [type, ...new Uint8Array(view.buffer)];
}

function le32(value: number): number[] {
  const view = new DataView(new ArrayBuffer(4));
  view.setInt32(0, value, true);
  return [...new Uint8Array(view.buffer)];
}

function int32(bytes: number[]): number {
  return new DataView(Uint8Array.from(bytes).buffer).getInt32(0, true);
}

function ascii(text: string, length: number): number[] {
  const out = Array<number>(length).fill(0);
  [...text].forEach((ch, i) => i < length && (out[i] = ch.charCodeAt(0)));
  return out;
}

/** How a simulated C1 behaves. Every option has a default (see `MockFosiC1Link`). */
export interface FosiC1SimOptions {
  /** Answers writes in the feature report too (default), or leaves the previous reply there. */
  answersWrites?: boolean;
  /** Microphone volume reads that still report the old value after a write, as a slow device might. Default 0. */
  staleMicReads?: number;
}

/**
 * Simulated Fosi Audio C1, for UI work without hardware and for tests.
 *
 * It takes 63-byte output reports `[0x77, command, payload…]` on report 1 and answers in feature report 1
 * as the official app's parser reads the C1 (docs/protocols/fosi/c1.md), with the report id first as
 * WebHID returns it. It answers only the commands dacctl may send to a C1 and throws on others. Its state
 * is invented (firmware 1.3.2, volume 40 of 67, high gain, microphone on at 20 of 25, monitor off, noise
 * reduction on). It is not a reference for any real device's behaviour.
 */
export class MockFosiC1Link implements HidLink {
  /** Every output report sent, in order. */
  readonly sent: Uint8Array[] = [];
  /** Every feature report read. */
  featureReads = 0;
  volume = 40;
  gain = 1;
  micVolume = 20;
  /** The official app's `muteSwitch`: `1` is the microphone on, `0` muted. */
  muteSwitch = 1;
  listen = 0;
  noiseReduction = 1;
  private staleMicReads = 0;
  private oldMicVolume = 0;
  private feature: number[] = [];
  private readonly options: Required<FosiC1SimOptions>;
  private listeners = new Set<InputListener>();

  constructor(options: FosiC1SimOptions = {}) {
    this.options = { answersWrites: true, staleMicReads: 0, ...options };
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID) throw new Error("the C1 takes report 1 only");
    if (data.length !== FRAME_LEN || data[0] !== SYNC) throw new Error("the C1 takes 63-byte frames starting with 0x77");
    this.sent.push(data.slice());
    const reply = this.handle(Array.from(data));
    if (reply) this.feature = reply;
  }

  async receiveFeatureReport(reportId: number): Promise<Uint8Array> {
    if (reportId !== REPORT_ID) throw new Error("the C1 has feature report 1 only");
    this.featureReads++;
    const frame = Array<number>(FRAME_LEN).fill(0);
    frame.splice(0, this.feature.length, ...this.feature);
    return Uint8Array.from([REPORT_ID, ...frame]);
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

  /** Presses the device's microphone mute button, which reports the switch in an input report. */
  pressMute(): void {
    this.muteSwitch = this.muteSwitch ? 0 : 1;
    const report = Array<number>(FRAME_LEN).fill(0);
    report.splice(0, 3, SYNC, 0xb2, this.muteSwitch);
    for (const listener of this.listeners) listener(REPORT_ID, Uint8Array.from(report));
  }

  /** The feature report after a frame, or `null` to leave the previous one (a write the device does not answer). */
  private handle(frame: number[]): number[] | null {
    const [, c, p] = frame;
    const reply = (...bytes: number[]) => [SYNC, c, ...bytes];
    const written = (bytes: number[]) => (this.options.answersWrites ? bytes : null);
    switch (c) {
      case 0xa6:
        // Firmware 1.3.2 (invented).
        return reply(0x01, 0x03, 0x02);
      case 0x94:
        return reply(this.volume);
      case 0x93:
        this.volume = p;
        return written(reply(p));
      case 0xa1:
        return reply(this.gain);
      case 0xa0:
        this.gain = p;
        return written(reply(p));
      case 0x9b:
        if (this.staleMicReads > 0) {
          this.staleMicReads--;
          return reply(this.oldMicVolume);
        }
        return reply(this.micVolume);
      case 0x9a:
        this.oldMicVolume = this.micVolume;
        this.micVolume = p;
        this.staleMicReads = this.options.staleMicReads;
        return written(reply(p));
      case 0xb2:
        return reply(this.muteSwitch);
      case 0xb1:
        this.muteSwitch = p;
        return written(reply(0));
      case 0xb4:
        return reply(this.listen);
      case 0xb3:
        this.listen = p;
        return written(reply(0));
      case 0xc2:
        return reply(this.noiseReduction);
      case 0xc1:
        this.noiseReduction = p;
        return written(reply(p));
      default:
        throw new Error(`command 0x${c.toString(16)} is not one dacctl may send to a C1`);
    }
  }
}

/** `77` commands each official ZH page sends, and so the only ones the ZH simulators answer. */
const ZH_COMMANDS = {
  zh3: [0x8f, 0xa6, 0x91, 0x9e, 0x8b, 0x8e, 0x94, 0x9f, 0xa3, 0x9d, 0x8a, 0x8c, 0x8d, 0x92],
  zh1: [0x8f, 0xa6, 0x91, 0x9e, 0x8b, 0x8e, 0x9f, 0x8c, 0x8d],
} as const;

/** The ZH1's PARAMETER addresses dacctl may use (RCA gain, output, brightness, timeout, volume, filter, PEQ mode). */
const ZH1_PARAMS = [0, 1, 2, 3, 4, 5, 8];
const PEQ_MODE = 8;
const PARAM_HEAD = [0x55, 0xaa, 0x00, 0xee, 0x39];
const PARAMETER = 0x10;

/** Byte sum, as the official app checks the `55 AA` frames (bytes 0 to 61, in byte 62). */
function sum(bytes: number[]): number {
  return bytes.reduce((s, b) => (s + b) & 0xff, 0);
}

/** How a simulated ZH3 or ZH1 behaves. */
export interface FosiZhSimOptions {
  model: "zh3" | "zh1";
  /** EQ on at the start (default true). */
  eqOn?: boolean;
  /** Ignores EQ mode changes, to test the read-back checks. */
  stuckMode?: boolean;
}

/**
 * Simulated Fosi Audio ZH3 or ZH1, for UI work without hardware and for tests.
 *
 * It takes 63-byte output reports on report 1. `77` frames are answered in feature report 1 as the official
 * pages parse them (docs/protocols/fosi/zh3.md, zh1.md), with the report id first as WebHID returns it; the ZH1
 * also takes PARAMETER frames (`55 AA 00 EE 39 10 …`) and answers GETs with an input report. It answers only
 * what dacctl may send and throws on anything else, including a bad checksum. Everything about its state is
 * invented (no ZH3 or ZH1 reply has been captured): firmware, mode names, gains, bands and settings. It is not a
 * reference for any real device's behaviour.
 */
export class MockFosiZhLink implements HidLink {
  /** Every output report sent, in order. */
  readonly sent: Uint8Array[] = [];
  featureReads = 0;
  readonly model: "zh3" | "zh1";
  eqOn: number;
  /** The selected mode (the ZH1's PEQ mode parameter is this + 1 while the EQ is on). */
  mode: number;
  readonly modes: [number, number];
  gains: number[];
  names: string[];
  bands: Band[][];
  /** ZH1 PARAMETER values by address (invented): RCA gain L, output PO, 75 %, 30 s, volume 30, Min Phase. */
  params = [0, 0, 2, 2, 30, 0, 0, 0, 0];
  /** Modes saved with `SET_AND_SAVE_EQ_MODE`, in order. */
  readonly saved: number[] = [];
  stuckMode: boolean;
  private feature: number[] = [];
  private listeners = new Set<InputListener>();

  constructor(options: FosiZhSimOptions) {
    this.model = options.model;
    this.eqOn = options.eqOn === false ? 0 : 1;
    this.stuckMode = options.stuckMode ?? false;
    const zh3 = this.model === "zh3";
    this.modes = zh3 ? [7, 6] : [9, 6];
    this.mode = 6;
    // Invented names, gains and bands; the custom modes start as the official reset.
    this.names = zh3
      ? ["ROCK", "VOCAL", "BASS", "TREBLE", "CLEAR", "SOFT", "Custom1"]
      : ["Rock", "Pop", "Jazz", "Classic", "Game", "Movie", "Custom1", "Custom2", "Custom3"];
    this.gains = zh3 ? [-2, -1, -3, -2, -1, 0, 0] : [-2, -1, -1, -2, -3, -2, 0, 0, 0];
    const freqs = zh3 ? [32, 64, 125, 250, 500, 1000, 4000, 16000] : [32, 125, 500, 1000, 2000, 4000, 8000, 16000];
    const q = zh3 ? 0.7 : 0.71;
    const builtIn = BUILT_IN_GAINS.slice(0, 6).map((gains) => gains.map((gain, i) => ({ type: 2, freq: freqs[i], q, bandwidth: 1, gain })));
    const custom = () => freqs.map((freq) => ({ type: 2, freq, q, bandwidth: 1, gain: 0 }));
    this.bands = [...builtIn, ...Array.from({ length: this.modes[0] - 6 }, custom)];
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== REPORT_ID || data.length !== FRAME_LEN) throw new Error(`the ${this.model.toUpperCase()} takes 63-byte reports 1`);
    this.sent.push(data.slice());
    const frame = Array.from(data);
    if (frame[0] === PARAM_HEAD[0]) {
      const reply = this.parameter(frame);
      if (reply) queueMicrotask(() => this.emit(reply));
      return;
    }
    if (frame[0] !== SYNC) throw new Error("frames start with 0x77 or 0x55");
    this.feature = this.handle(frame);
  }

  async receiveFeatureReport(reportId: number): Promise<Uint8Array> {
    if (reportId !== REPORT_ID) throw new Error("feature report 1 only");
    this.featureReads++;
    const frame = Array<number>(FRAME_LEN).fill(0);
    frame.splice(0, this.feature.length, ...this.feature);
    return Uint8Array.from([REPORT_ID, ...frame]);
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

  /** ZH1: the device reports a PARAMETER value by itself (the knob, say), as the official app parses it. */
  report(address: number, value: number): void {
    this.params[address] = value;
    this.emit(paramFrame(0, address, value));
  }

  private emit(report: number[]): void {
    for (const listener of this.listeners) listener(REPORT_ID, Uint8Array.from(report));
  }

  /** The input report after a PARAMETER frame: GETs are answered, SETs are not. */
  private parameter(frame: number[]): number[] | null {
    if (this.model !== "zh1") throw new Error("the ZH3 takes no 55 AA frames");
    if (PARAM_HEAD.some((b, i) => frame[i] !== b) || frame[5] !== PARAMETER) throw new Error("only PARAMETER frames may be sent");
    if (frame[62] !== sum(frame.slice(0, 62))) throw new Error("bad checksum");
    const [sub, address, length, value] = frame.slice(6, 10);
    if (!ZH1_PARAMS.includes(address) || length !== 1 || (sub !== 0 && sub !== 1)) throw new Error(`PARAMETER ${address} is not one dacctl may use`);
    if (address === PEQ_MODE) {
      if (sub === 1 && !this.stuckMode) {
        this.eqOn = value > 0 ? 1 : 0;
        if (value > 0) this.mode = value - 1;
      }
      return sub === 0 ? paramFrame(0, address, this.eqOn ? this.mode + 1 : 0) : null;
    }
    if (sub === 1) this.params[address] = value;
    return sub === 0 ? paramFrame(0, address, this.params[address]) : null;
  }

  /** The feature report after a `77` frame. */
  private handle(frame: number[]): number[] {
    const [, c, ...p] = frame;
    if (!(ZH_COMMANDS[this.model] as readonly number[]).includes(c)) {
      throw new Error(`command 0x${c.toString(16)} is not one dacctl may send to a ${this.model.toUpperCase()}`);
    }
    const reply = (...bytes: number[]) => [SYNC, c, ...bytes];
    switch (c) {
      case 0x8f:
        // PID, VID, product, vendor and serial (16 bytes each).
        return reply(...le16(this.model === "zh3" ? 0x889b : 0x8989), ...le16(0x152a), ...ascii(`Fosi Audio ${this.model.toUpperCase()}`, 16), ...ascii("Fosi Audio", 16), ...ascii("0000", 16));
      case 0xa6:
        return reply(...(this.model === "zh3" ? [0x01, 0x00, 0x05] : [0x01, 0x01, 0x00]));
      case 0x91:
        return reply(...this.modes);
      case 0x9e:
        return reply(this.eqOn, this.mode);
      case 0x9d:
        this.eqOn = p[0];
        return reply(0, this.eqOn);
      case 0x8b:
        return this.modeInfo(c, p[0] === 0xff ? this.mode : p[0]);
      case 0x8a:
        if (!this.stuckMode) this.mode = p[0];
        return reply(p[0]);
      case 0x92:
        this.saved.push(p[0]);
        this.mode = p[0];
        return reply(0);
      case 0x8c:
        this.gains[p[0]] = int32(p.slice(1, 5));
        this.names[p[0]] = text(p.slice(5, 21));
        return this.modeInfo(c, p[0]);
      case 0x8e:
        return reply(p[0], p[1], ...bandBytes(this.bands[p[0]][p[1]]));
      case 0x8d: {
        const view = new DataView(Uint8Array.from(p.slice(3, 19)).buffer);
        const f = (at: number) => view.getFloat32(at, true);
        this.bands[p[0]][p[1]] = { type: p[2], freq: f(0), q: f(4), bandwidth: f(8), gain: f(12) };
        return reply(...p.slice(0, 19));
      }
      case 0x94:
        return reply(this.params[4]);
      case 0x9f:
        // 48 kHz PCM (invented).
        return reply(0x80, 0xbb, 0x00, 0x00, 0);
      case 0xa3:
        return reply(this.params[5]);
      default:
        throw new Error(`command 0x${c.toString(16)} is not simulated`);
    }
  }

  /** `[0x77, command, mode, gain (int32 LE), name (16 bytes)]`. */
  private modeInfo(command: number, mode: number): number[] {
    return [SYNC, command, mode, ...le32(this.gains[mode] ?? 0), ...ascii(this.names[mode] ?? "", 16)];
  }
}

/** A PARAMETER frame of one value, with its checksum. */
function paramFrame(sub: number, address: number, value: number): number[] {
  const frame = Array<number>(FRAME_LEN).fill(0);
  frame.splice(0, 10, ...PARAM_HEAD, PARAMETER, sub, address, 1, value);
  frame[62] = sum(frame.slice(0, 62));
  return frame;
}

function le16(value: number): number[] {
  return [value & 0xff, value >> 8];
}

function text(bytes: number[]): string {
  return String.fromCharCode(...bytes.filter((b) => b !== 0));
}
