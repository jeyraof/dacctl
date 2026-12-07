import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

/** TOPPING simulators, by model id. Each model adds one line. */
export const SIMULATORS: Simulators = {
  "topping.dx5-ii": { create: () => new MockDx5IiLink() },
  "topping.e50-ii": { create: () => new MockE50IiLink() },
  "topping.d900": { create: () => new MockD900Link() },
  "topping.dx9-discrete": { create: () => new MockDx9DiscreteLink() },
  "topping.dx1-ii": { create: () => new MockDx1IiLink() },
};

// TOPPING HID frames (docs/protocols/topping/hid.md), shared by the simulators of every TOPPING model.

/** Protocol types. */
export const READ_NACK = 0x10;
export const READ_ACK = 0x11;
export const WRITE_NACK = 0x20;
export const WRITE_ACK = 0x21;

export const CONNECT_STATE = 0x1101;
export const UPLOAD = 0x1106;
export const SWITCH_MCU_CONFIG = 0x110e;
export const AGREEMENT_CONFIG = 0x1120;
export const SOFTWARE_VERSION = 0x1202;
export const MCU_EQ_CURRENT_CONFIG = 0x1206;

export interface ToppingFrame {
  type: number;
  total: number;
  cur: number;
  cmd: number;
  data: number;
}

/** CRC-16/MODBUS (initial `FFFF`, reflected polynomial `A001`), as TOPPING frames carry it. */
export function crc16(bytes: readonly number[]): number {
  let crc = 0xffff;
  for (const b of bytes) {
    crc ^= b;
    for (let i = 0; i < 8; i++) crc = crc & 1 ? (crc >>> 1) ^ 0xa001 : crc >>> 1;
  }
  return crc;
}

/**
 * A frame in the shifted layout every `152A:8750` model uses: `22 33 type total cur cmd data crc 66 77 00`.
 * The CRC (over type … data) is `00 00` unless asked for; a real DX1 II puts it on every frame it sends.
 */
export function toppingFrame({ type, total, cur, cmd, data }: ToppingFrame, withCrc = false): number[] {
  const fields = [type, total, cur, (cmd >> 8) & 0xff, cmd & 0xff, (data >>> 24) & 0xff, (data >>> 16) & 0xff, (data >>> 8) & 0xff, data & 0xff];
  const crc = withCrc ? crc16(fields) : 0;
  return [0x22, 0x33, ...fields, crc >> 8, crc & 0xff, 0x66, 0x77, 0];
}

/** The frame in a report in the shifted layout, or `undefined`. */
export function parseToppingFrame(bytes: ArrayLike<number>): ToppingFrame | undefined {
  if (bytes.length < 15 || bytes[0] !== 0x22 || bytes[1] !== 0x33 || bytes[13] !== 0x66 || bytes[14] !== 0x77) return undefined;
  const data = ((bytes[7] << 24) | (bytes[8] << 16) | (bytes[9] << 8) | bytes[10]) >>> 0;
  return { type: bytes[2], total: bytes[3], cur: bytes[4], cmd: (bytes[5] << 8) | bytes[6], data };
}

/**
 * Base for simulated TOPPING devices: unnumbered 16-byte reports, replies in the shifted layout with the
 * protocol type `11` (assumed) and frames numbered from 0. The DX1 II simulator answers as a real one did
 * instead (protocol types by command, CRCs, a connect dump).
 */
export abstract class MockToppingLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 1;
  private listeners = new Set<InputListener>();

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== 0) throw new Error("TOPPING devices use unnumbered reports");
    this.sent.push(data.slice());
    const frame = parseToppingFrame(data);
    if (frame) setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** The official app accepts only 16-byte input and output reports. */
  outputReportLength(reportId: number): number | null {
    return reportId === 0 ? 16 : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Sends one device frame. */
  protected reply(cmd: number, data: number, total = 1, cur = 0): void {
    this.emit(toppingFrame({ type: READ_ACK, total, cur, cmd, data }));
  }

  /** Sends one input report. */
  protected emit(bytes: readonly number[]): void {
    const data = Uint8Array.from(bytes);
    for (const listener of this.listeners) listener(0, data);
  }

  /** Sends a multi-frame value, numbered from 0. */
  protected replyWords(cmd: number, words: readonly number[]): void {
    words.forEach((word, i) => this.reply(cmd, word >>> 0, words.length, i));
  }

  protected abstract handle(frame: ToppingFrame): void;
}

// DX5 II (docs/protocols/topping/dx5-ii.md).

const DX5II = {
  power: 0x7101,
  getSettings: 0x710c,
  getSampling: 0x710f,
  peqState: 0x7132,
  heartbeat: 0x7134,
  peqPreviewState: 0x7137,
} as const;

/** Settings block words written by these commands. */
const DX5II_FIELDS: Readonly<Record<number, number>> = {
  0x7103: 10, // mute
  0x7117: 13, // headphone gain
  0x7113: 14, // home screen
  0x7114: 15, // theme
  0x7116: 17, // balance
  0x710d: 18, // PCM filter
  0x710a: 25, // screen brightness
  0x7119: 26, // language
  0x711d: 33, // polarity
  0x713a: 48, // auto screen-off time
};

/** One band of one channel, as a DX5 II stores it. */
interface RawBand {
  enabled: boolean;
  /** 1 peaking, 2 low pass, 3 high pass, 4 low shelf, 5 high shelf. */
  type: number;
  /** Tenths of a dB. */
  gain: number;
  freq: number;
  /** Q × 10000. */
  q: number;
}

interface Config {
  name: string;
  preampL: number;
  preampR: number;
  enabledL: boolean;
  enabledR: boolean;
  bandsL: RawBand[];
  bandsR: RawBand[];
}

/** Preamp values for 0 dB and the few levels the invented configs use (official table). */
const PREAMP = { "0": 0x2000000, "-2.5": 0x17ff21b, "-4": 0x1430ccb } as const;

/** Invented: the flat bands of the simulated configs are spread over the range (a real device's empty band sits at 632 Hz). */
const FLAT_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 12000, 16000];

function config(name: string, preamp: number, shaped: Partial<Record<number, RawBand>>): Config {
  const bands = FLAT_FREQS.map((freq, i): RawBand => shaped[i] ?? { enabled: false, type: 1, gain: 0, freq, q: 7070 });
  return { name, preampL: preamp, preampR: preamp, enabledL: true, enabledR: true, bandsL: bands, bandsR: bands.map((b) => ({ ...b })) };
}

/**
 * The 78 words of a config (official layout: name and band count, flags and preamps, 11 + 11 bands, 4 zeros).
 * `bandCount` is the band count the header stores.
 */
function configWords(c: Config, bandCount = 11): number[] {
  const head = new Uint8Array(16);
  head.set(new TextEncoder().encode(c.name).slice(0, 15));
  head[15] = bandCount;
  const view = new DataView(head.buffer);
  const words = [0, 4, 8, 12].map((i) => view.getUint32(i, true));
  words.push(Number(c.enabledL), c.preampL, Number(c.enabledR), c.preampR);
  for (const bands of [c.bandsL, c.bandsR]) {
    for (const b of bands) words.push((Number(b.enabled) | (b.type << 8) | ((b.gain & 0xff) << 16)) >>> 0, b.freq, b.q);
  }
  return [...words, 0, 0, 0, 0];
}

/**
 * Simulated TOPPING DX5 II. It answers the reads in docs/protocols/topping/dx5-ii.md in the layouts the
 * official app parses and applies the writes dacctl sends. Its settings and PEQ configs are invented, and
 * when it reports the PEQ switch (with the settings block) is an assumption: the official app never asks.
 */
export class MockDx5IiLink extends MockToppingLink {
  /** Firmware 2.40 (decimal digits in nibbles). */
  version = 0x0240;
  /** The settings block (52 words, firmware 2.40). Invented values. */
  readonly words: number[] = (() => {
    const w = Array<number>(52).fill(0);
    w[0] = 1; // on
    w[9] = 118; // volume −59 dB in 0.5 dB steps (not exposed)
    w[11] = 0; // input USB
    w[13] = 0; // low gain
    w[14] = 2; // home screen FFT
    w[15] = 0; // theme Aurora
    w[17] = 0; // balance centre
    w[18] = 0; // F-1
    w[24] = 1; // UAC 2.0
    w[25] = 1; // medium brightness
    w[26] = 0; // English
    w[27] = 48000;
    w[48] = 60; // auto screen-off 60 s
    return w;
  })();
  peqOn = 1;
  current = 1;
  /** Invented configs. */
  readonly configs: Config[] = [
    config("devconfig1", PREAMP["0"], {}),
    config("Bass Boost", PREAMP["-4"], {
      0: { enabled: true, type: 4, gain: 40, freq: 105, q: 7070 },
      1: { enabled: true, type: 1, gain: -15, freq: 250, q: 10000 },
      6: { enabled: true, type: 1, gain: 15, freq: 3000, q: 14000 },
      9: { enabled: true, type: 5, gain: 20, freq: 10000, q: 7070 },
    }),
    config("Vocal", PREAMP["-2.5"], { 6: { enabled: true, type: 1, gain: 25, freq: 2500, q: 12000 } }),
  ];
  heartbeats = 0;
  /** Sends the configs by itself after the settings block, which the official app waits 1.2 s for. */
  passiveUpload = false;
  /** Every write frame received: command and value. */
  readonly writes: [number, number][] = [];

  protected handle(f: ToppingFrame): void {
    if (f.type === WRITE_NACK) this.writes.push([f.cmd, f.data]);
    const current = this.configs[this.current];
    switch (f.cmd) {
      case SOFTWARE_VERSION:
        this.reply(SOFTWARE_VERSION, this.version);
        return;
      case DX5II.getSettings:
        this.replyWords(DX5II.getSettings, this.words);
        this.reply(DX5II.peqState, this.peqOn);
        if (this.passiveUpload && this.words[0] === 1) this.upload();
        return;
      case DX5II.getSampling:
        this.reply(DX5II.getSampling, this.words[27]);
        return;
      case DX5II.peqPreviewState:
        // Not previewing; no config selected before a preview (255).
        this.replyWords(DX5II.peqPreviewState, [0x0000ff00, 0, 0]);
        return;
      case AGREEMENT_CONFIG:
        if (f.data === 1) this.upload();
        return;
      case DX5II.heartbeat:
        this.heartbeats++;
        return;
      case DX5II.peqState:
        this.peqOn = f.data;
        return;
      case SWITCH_MCU_CONFIG:
        if (f.data < this.configs.length) this.current = f.data;
        return;
      case 0x9c01:
        current.preampL = f.data;
        return;
      case 0x9c02:
        current.enabledL = f.data === 1;
        return;
      case 0x9c03:
        current.preampR = f.data;
        return;
      case 0x9c04:
        current.enabledR = f.data === 1;
        return;
    }
    if (f.cmd >= 0x9101 && f.cmd <= 0x9b0a && f.type === WRITE_NACK) {
      const band = ((f.cmd >> 8) & 0x0f) - 1;
      const param = f.cmd & 0xff;
      const b = (param <= 5 ? current.bandsL : current.bandsR)[band];
      const value = f.data | 0;
      switch ((param - 1) % 5) {
        case 0:
          b.type = value;
          break;
        case 1:
          b.freq = value;
          break;
        case 2:
          b.gain = value;
          break;
        case 3:
          b.q = value;
          break;
        default:
          b.enabled = value === 1;
      }
      return;
    }
    const word = DX5II_FIELDS[f.cmd];
    if (word !== undefined && f.type === WRITE_NACK) this.words[word] = f.data;
  }

  /** The PEQ config upload: count, index in use, then 78 frames per config. */
  private upload(): void {
    this.reply(UPLOAD, this.configs.length, 2, 0);
    this.reply(UPLOAD, this.current, 2, 1);
    for (const c of this.configs) this.replyWords(UPLOAD, configWords(c));
  }
}

// E50 II (docs/protocols/topping/e50-ii.md).

const E50II = {
  getSettings: 0x710c,
  systemStatus: 0x7134,
  screenState: 0x7135,
  heartbeat: 0x7136,
  mcuEqEnableState: 0x1204,
} as const;

/** Settings block words written by these commands (the settings dacctl exposes). */
const E50II_FIELDS: Readonly<Record<number, number>> = {
  0x7103: 10, // mute
  0x7104: 11, // input
  0x710a: 20, // screen brightness
  0x710d: 23, // PCM filter
  0x711a: 24, // DSD filter
  0x711d: 26, // auto standby
  0x7117: 29, // output level
  0x7118: 33, // balance
  0x7119: 34, // polarity
  0x711b: 35, // auto screen-off
  0x711c: 36, // resident display
};

/**
 * Simulated TOPPING E50 II. It answers the reads in docs/protocols/topping/e50-ii.md in the layouts the
 * official app parses, applies the writes dacctl sends and echoes setting writes with the same command and
 * value (what the official app waits for). Its settings and PEQ configs are invented.
 */
export class MockE50IiLink extends MockToppingLink {
  /** The settings block (49 words). Invented values; MCU firmware V1.56. */
  readonly words: number[] = (() => {
    const w = Array<number>(49).fill(0);
    w[0] = 1; // on
    w[9] = 100; // volume −50 dB (not exposed)
    w[11] = 0; // input USB
    w[12] = 2; // RCA + TRS (not exposed)
    w[13] = 1; // PEQ on
    w[14] = 1; // config EQ2
    w[19] = 0; // UAC 2.0
    w[20] = 1; // medium brightness
    w[23] = 0; // F-1
    w[24] = 0; // DSD F-1
    w[26] = 10; // auto standby 10 min
    w[27] = 6; // 192 kHz PCM
    w[28] = 2; // PEQ on, EQ2
    w[29] = 0; // low output level
    w[31] = 0x0156; // MCU V1.56
    w[35] = 10; // auto screen-off 10 s
    w[43] = 15; // cycle ranges: every item
    w[44] = 7;
    w[45] = 63;
    w[46] = 3;
    w[47] = 15;
    w[48] = 7;
    return w;
  })();
  /** Invented configs; the 11th band (not shown for the E50 II) is off. */
  readonly configs: Config[] = [
    config("devconfig1", PREAMP["0"], {}),
    config("Speakers", PREAMP["-4"], {
      0: { enabled: true, type: 1, gain: 40, freq: 60, q: 7070 },
      3: { enabled: true, type: 1, gain: -30, freq: 250, q: 14000 },
      8: { enabled: true, type: 1, gain: 15, freq: 8000, q: 10000 },
    }),
    config("Headphones", PREAMP["-2.5"], { 6: { enabled: true, type: 1, gain: 25, freq: 2500, q: 12000 } }),
  ];
  heartbeats = 0;
  /** Every write frame received: command and value. */
  readonly writes: [number, number][] = [];

  get current(): number {
    return this.words[14];
  }

  protected handle(f: ToppingFrame): void {
    if (f.type === WRITE_NACK) this.writes.push([f.cmd, f.data]);
    const current = this.configs[this.current];
    switch (f.cmd) {
      case E50II.mcuEqEnableState:
        this.reply(E50II.mcuEqEnableState, this.words[28] > 0 ? 1 : 0);
        return;
      case E50II.getSettings:
        this.replyWords(E50II.getSettings, this.words);
        this.reply(E50II.systemStatus, 0);
        this.reply(E50II.screenState, 0);
        return;
      case UPLOAD:
        if (f.type === READ_NACK) this.upload();
        return;
      case E50II.heartbeat:
        this.heartbeats++;
        return;
      case SWITCH_MCU_CONFIG:
        if (f.data === 0xffffffff) {
          this.words[28] = 0;
          this.words[13] = 0;
        } else if (f.data < this.configs.length) {
          this.words[14] = f.data;
          this.words[28] = f.data + 1;
          this.words[13] = 1;
        }
        this.reply(SWITCH_MCU_CONFIG, f.data);
        return;
      case 0x9c01:
        current.preampL = f.data;
        return;
      case 0x9c02:
        current.enabledL = f.data === 1;
        return;
      case 0x9c03:
        current.preampR = f.data;
        return;
      case 0x9c04:
        current.enabledR = f.data === 1;
        return;
    }
    if (f.cmd >= 0x9101 && f.cmd <= 0x9b0a && f.type === WRITE_NACK) {
      const band = ((f.cmd >> 8) & 0x0f) - 1;
      const param = f.cmd & 0xff;
      const b = (param <= 5 ? current.bandsL : current.bandsR)[band];
      const value = f.data | 0;
      switch ((param - 1) % 5) {
        case 0:
          b.type = value;
          break;
        case 1:
          b.freq = value;
          break;
        case 2:
          b.gain = value;
          break;
        case 3:
          b.q = value;
          break;
        default:
          b.enabled = value === 1;
      }
      return;
    }
    const word = E50II_FIELDS[f.cmd];
    if (word !== undefined && f.type === WRITE_NACK) {
      this.words[word] = f.data;
      this.reply(f.cmd, f.data);
    }
  }

  /** The PEQ config upload: count, index in use, then 78 frames per config. */
  private upload(): void {
    this.reply(UPLOAD, this.configs.length, 2, 0);
    this.reply(UPLOAD, this.current, 2, 1);
    for (const c of this.configs) this.replyWords(UPLOAD, configWords(c));
  }
}

// D900 (docs/protocols/topping/d900.md).

const D900 = {
  getSettings: 0x710c,
  heartbeat: 0x7134,
  capabilities: 0x7144,
  result: 0x7145,
  peqIndex: 0x7149,
  eqUi: 0x1112,
} as const;

/** Settings block word of each command the simulator applies (official table; the D900's own numbers). */
const D900_FIELDS: Readonly<Record<number, number>> = {
  0x7103: 10, // mute
  0x7104: 11, // input
  0x7117: 13, // output level
  0x7113: 14, // home screen
  0x7114: 15, // theme
  0x7116: 17, // balance
  0x710a: 24, // screen brightness
  0x7119: 25, // language
  0x711d: 31, // polarity
  0x7132: 47, // PEQ switch
};

/** The D900's preamp value: round(2^25 · 10^(dB/20)), its own formula. */
function d900Preamp(db: number): number {
  return Math.round(10 ** (db / 20) * 0x2000000);
}

/** A D900 config: 10 bands shown and a hidden 11th per channel (all values invented). */
function d900Config(name: string, preampDb: number, shaped: Partial<Record<number, RawBand>>): Config {
  const c = config(name, d900Preamp(preampDb), shaped);
  c.bandsL[10] = { enabled: false, type: 1, gain: 0, freq: 632, q: 7070 };
  c.bandsR[10] = { ...c.bandsL[10] };
  return c;
}

/**
 * Simulated TOPPING D900. It answers the D900 controller's reads (capability block, session announcement,
 * settings block, PEQ upload with its two lead frames) in the layouts the official app parses, confirms
 * setting writes with result frames and applies the PEQ writes. Its settings and configs are invented, and
 * that it reports a newly selected config with `0x7149` is an assumption (the official app waits for that).
 */
export class MockD900Link extends MockToppingLink {
  /** The capability block the official app accepts ("D900 V2 control protocol"). */
  capabilities = [2, 255, 7, 10, 10, 30, 0x403f0, 0, 74, 78, 74, 10];
  /** "Not yet" answers to the session announcement before "ready". */
  busyConnects = 0;
  /** The settings block (51 words). Invented values. */
  readonly words: number[] = (() => {
    const w = Array<number>(51).fill(0);
    w[0] = 1; // on
    w[9] = 138; // volume −30 dB (not exposed)
    w[11] = 0; // input USB
    w[12] = 2; // output: all (not exposed)
    w[13] = 1; // 5 V
    w[14] = 0; // home screen normal
    w[15] = 0; // theme Aurora
    w[17] = 0; // balance centre
    w[18] = 2; // USB select auto
    w[19] = 1; // UAC 2.0
    w[22] = 1; // remote on
    w[24] = 1; // medium brightness
    w[25] = 0; // English
    w[26] = 2; // 48 kHz
    w[27] = 1; // input switching manual
    w[28] = 0xff; // every input offered
    w[29] = 7;
    w[37] = 2; // DSD mute off
    w[43] = 2; // crossfeed off
    w[47] = 1; // PEQ on
    w[48] = 1; // EQ2
    w[49] = 0x152; // MCU V1.52
    w[50] = 0x130; // XMOS V1.30
    return w;
  })();
  /** Status of the result frames (0 accepts every write). */
  resultStatus = 0;
  /** Invented configs. */
  readonly configs: Config[] = [
    d900Config("devconfig1", 0, {}),
    d900Config("Warm", -3, {
      0: { enabled: true, type: 4, gain: 30, freq: 105, q: 7070 },
      3: { enabled: true, type: 1, gain: -20, freq: 300, q: 14000 },
      7: { enabled: true, type: 1, gain: 15, freq: 4000, q: 10000 },
    }),
  ];
  heartbeats = 0;
  /** Every write frame received: command and value. */
  readonly writes: [number, number][] = [];

  protected handle(f: ToppingFrame): void {
    if (f.type === WRITE_NACK) this.writes.push([f.cmd, f.data]);
    const current = this.configs[this.words[48]];
    switch (f.cmd) {
      case D900.capabilities:
        this.replyWords(D900.capabilities, this.capabilities);
        return;
      case CONNECT_STATE:
        if (f.data !== 2) return;
        if (this.busyConnects > 0) {
          this.busyConnects--;
          this.reply(CONNECT_STATE, 0);
        } else {
          this.reply(CONNECT_STATE, 1);
        }
        return;
      case D900.getSettings:
        this.replyWords(D900.getSettings, this.words);
        return;
      case UPLOAD:
        this.upload();
        return;
      case SWITCH_MCU_CONFIG:
        if (f.data >= this.configs.length) return;
        this.words[48] = f.data;
        this.reply(D900.peqIndex, f.data);
        return;
      case D900.heartbeat:
        this.heartbeats++;
        this.reply(D900.heartbeat, 1);
        return;
      case 0x9c01:
        current.preampL = f.data;
        return;
      case 0x9c02:
        current.enabledL = f.data === 1;
        return;
      case 0x9c03:
        current.preampR = f.data;
        return;
      case 0x9c04:
        current.enabledR = f.data === 1;
        return;
    }
    if (f.cmd >= 0x9101 && f.cmd <= 0x9b0a) {
      const band = ((f.cmd >> 8) & 0x0f) - 1;
      const param = f.cmd & 0xff;
      const b = (param <= 5 ? current.bandsL : current.bandsR)[band];
      const value = f.data | 0;
      switch ((param - 1) % 5) {
        case 0:
          b.type = value;
          break;
        case 1:
          b.freq = value;
          break;
        case 2:
          b.gain = value;
          break;
        case 3:
          b.q = value;
          break;
        default:
          b.enabled = value === 1;
      }
      return;
    }
    const word = D900_FIELDS[f.cmd];
    if (word === undefined) return;
    if (this.resultStatus === 0) this.words[word] = f.data;
    this.replyWords(D900.result, [f.cmd, this.resultStatus, this.words[word]]);
  }

  /** The PEQ read: the L/R mask and the config in use (frame 1 of 1), then count, metadata and 78 frames per config. */
  private upload(): void {
    this.reply(D900.eqUi, 0, 1, 1);
    this.reply(MCU_EQ_CURRENT_CONFIG, this.words[48], 1, 1);
    this.reply(UPLOAD, this.configs.length, 2, 0);
    this.reply(UPLOAD, 0, 2, 1);
    for (const c of this.configs) this.replyWords(UPLOAD, configWords(c));
  }
}

// DX9 Discrete (docs/protocols/topping/dx9-discrete.md).

const DX9D = {
  getSettings: 0x710c,
  peqState: 0x7132,
  mcuEqEnableState: 0x1204,
} as const;

/** Settings block words written by the DX9 Discrete's own commands (the others sit where the DX5 II's do). */
const DX9D_FIELDS: Readonly<Record<number, number>> = {
  0x7104: 11, // input
  0x712b: 42, // crossfeed kind
  0x712c: 43, // convolution room
  0x712d: 44, // simple variant
  0x7127: 51, // ambient light
};

/**
 * Simulated TOPPING DX9 Discrete. It speaks like the simulated DX5 II (same frames, PEQ configs and writes)
 * with the DX9 Discrete's 56-word settings block, where the PEQ switch (word 54) and the config in use
 * (word 55) live, and its own commands. Its settings and PEQ configs are invented. It sends its PEQ configs
 * in answer to the connect sequence's `agreementConfig`.
 */
export class MockDx9DiscreteLink extends MockDx5IiLink {
  /** The settings block (56 words). Invented values. */
  override readonly words: number[] = (() => {
    const w = Array<number>(56).fill(0);
    w[0] = 1; // on
    w[9] = 60; // volume −30 dB in 0.5 dB steps (not exposed)
    w[11] = 0; // input USB
    w[12] = 0; // output All (not exposed)
    w[13] = 0; // low gain
    w[14] = 0; // home screen Normal
    w[15] = 0; // theme Aurora
    w[17] = 0; // balance centre
    w[19] = 0; // preamp mode (not exposed)
    w[24] = 1; // UAC 2.0
    w[25] = 1; // medium brightness
    w[26] = 0; // English
    w[27] = 2; // 48 kHz (sample rate number)
    w[30] = 0xff; // every input in the rotation
    w[31] = 0x0f; // the official default output options
    w[42] = 2; // crossfeed off
    w[46] = 0x46; // MCU firmware 0.46
    w[51] = 1; // ambient light medium
    return w;
  })();

  protected override handle(f: ToppingFrame): void {
    switch (f.cmd) {
      case DX9D.getSettings:
        this.words[54] = this.peqOn;
        this.words[55] = this.current;
        break;
      case MCU_EQ_CURRENT_CONFIG:
        if (f.type === READ_NACK) this.reply(MCU_EQ_CURRENT_CONFIG, this.current);
        return;
      case DX9D.mcuEqEnableState:
        if (f.type === READ_NACK) this.reply(DX9D.mcuEqEnableState, this.peqOn);
        return;
    }
    const word = DX9D_FIELDS[f.cmd];
    if (word !== undefined && f.type === WRITE_NACK) {
      this.writes.push([f.cmd, f.data]);
      this.words[word] = f.data;
      return;
    }
    super.handle(f);
  }
}

// DX1 II (docs/protocols/topping/dx1-ii.md).

const DX1II = {
  hardwareVersion: 0x1201,
  deviceId: 0x1203,
  eqEnableState: 0x1204,
  sampling: 0x1107,
  eqUi: 0x1112,
  eqPreview: 0x111c,
  heartbeat: 0x111a,
  state: 0x7100,
  uacVersions: 0x8105,
  webFeatureFlag: 0x8107,
  knobEvent: 0x8400,
  outputState: 0x810a,
  cycleRange: 0x810d,
  remoteArrow: 0x810e,
  remoteMute: 0x810f,
  sceneSave: 0x7700,
  sceneRecall: 0x7800,
  input: 0x7b00,
  micVolume: 0x8110,
  micMute: 0x8111,
  micState: 0x8112,
  // TOPPING PEQ: the official editor's end of a flow.
  configSwitch: 0x9e01,
} as const;

/**
 * What a scene recall sent besides the outputs and the preview (the real one, 2026-12-08): input, OPT mode, PCM
 * filter, gain, then LO / HP and OPT balance. That a scene keeps exactly these is assumed.
 */
const DX1II_SCENE_VALUES = [0x7b00, 0x7c00, 0x7300, 0x7500, 0x810b, 0x810c] as const;

/** What the user's DX1 II reported (firmware 16.19.23.19, 2026-12-07). */
const DX1II_REAL = {
  hardwareVersion: 0x0500,
  softwareVersion: 0x0319,
  deviceId: 0x54505460,
  uacVersions: 0x23191619,
  /** The upload header's second value, also among the words after the last config (bytes `54 50 44 5A`). */
  uploadMark: 0x5450445a,
  /** The `0x8400` answer: both knob presses. */
  knobEvents: 3,
  /**
   * The microphone state the real one sent to another app's session (2026-12-07): version 1, capabilities
   * `0x7F`, volume 30, not muted, gain ready, saved, sequence 2, saved volume 30.
   */
  mic: [0x0001007f, 0x0001021e, 2, 0x1e],
} as const;

/** Single values in the order the real one's connect dump sends them, with the user's values (2026-12-07). */
const DX1II_VALUES: readonly [number, number][] = [
  [0x7300, 4], // PCM filter F-5
  [0x7500, 1], // high gain
  [0x7900, 4], // auto standby: never
  [0x7a00, 0], // brightness low
  [0x7d00, 1], // auto screen-off 10 s
  [0x7b00, 0], // input USB
  [0x7c00, 0], // OPT input mode 1
  [0x8109, 0], // resident display: volume
  [0x810b, 0], // LO / HP balance centre
  [0x810c, 0], // OPT balance centre
  [0x8102, 0], // remote on
  [0x810e, 0], // remote left / right: input
  [0x810f, 0], // remote mute button: mute
  [0x8200, 9 << 16], // knob single click: mute
  [0x8300, 10 << 16], // knob double click: none
  [0x8103, 0], // OPT not locked
  [0x8104, 1], // USB locked
];

/** Words the device keeps per config; it sends 78 from where each starts, so the last 4 are the next one's. */
const DX1II_STORED_WORDS = 74;

/** The official app's empty band, as the real one's configs keep their unused bands. */
const emptyBand = (enabled = false): RawBand => ({ enabled, type: 1, gain: 0, freq: 632, q: 7070 });

/** A config of the user's DX1 II (2026-12-07): the bands in use first, then off ones; both channels alike. */
function dx1Config(name: string, preamp: number, used: RawBand[]): Config {
  const bands = [...used];
  while (bands.length < 11) bands.push(emptyBand());
  return { name, preampL: preamp, preampR: preamp, enabledL: true, enabledR: true, bandsL: bands, bandsR: bands.map((b) => ({ ...b })) };
}

const LOW_SHELF_150: RawBand = { enabled: true, type: 4, gain: 30, freq: 150, q: 7070 };
const HIGH_SHELF_4K: RawBand = { enabled: true, type: 5, gain: 20, freq: 4000, q: 5000 };

/** Preamps of the user's configs: −3 dB as the device stores it, and −2 dB. */
const DX1II_PREAMP = { "-3": 0x016a77e5, "-2": 0x0196b228 } as const;

/**
 * Simulated TOPPING DX1 II that behaves as the user's did (firmware 16.19.23.19, 2026-12-07,
 * docs/protocols/topping/dx1-ii.md): `0x1101` makes it send its whole state (the connect dump, in the logged
 * order); it answers reads only after what it is sending, in order, with the protocol types the real one used;
 * a `0x1106` read makes it send its PEQ configs again; and it fills the time between frames with all-zero
 * reports. Every frame carries the CRC. Its values, PEQ configs ("Bass 1", "Airy", "Dynamic") and microphone
 * state are the real one's. It answers writes as the real one did (2026-12-08): a single value with its echo
 * twice, the 12 output frames or the 7 cycle range frames again as type `21`, standby with the outputs, a scene
 * recall with what it set, a microphone write with its echo and state; it keeps the fixed 0 dB snapshot. Woken
 * from standby it drops off USB, as the real one does, and comes back working `backAfterMs` later
 * (`onPresence`).
 *
 * The real one sends a report every 16 ms; this one sends its queued frames every `pollMs` (4 ms), so that a
 * demo connect takes about 2 s instead of 9, and its all-zero reports at the real rate.
 */
export class MockDx1IiLink extends MockToppingLink {
  /** `0x8107`: `0xc0` the Next set, `0x80` the older one, `null` none (neither in the dump nor as an answer). */
  flag: number | null = 0xc0;
  /** Whether the connect dump carries the flag, as the real one's does. */
  flagInDump = true;
  /** Whether `0x1101` makes it send the connect dump. */
  dumps = true;
  /** Device state: 1 working, 2 standby, 11 display off (the real one's). */
  state = 11;
  /** Single values, in dump order. */
  readonly settings = new Map<number, number>(DX1II_VALUES);
  /** Output state, 12 words: protocol 2 (capabilities 0x0F); LO + HP + OPT, PEQ on both; HP −32, LO −32, LO + HP −40, OPT 0 dB; no mute. */
  readonly output = [0x0f02, 0x87, 670, 670, 590, 990, 0, 0, 0, 0, 0, 0];
  /** Cycle ranges, 7 words: LO+OPT / HP+OPT / LO+HP+OPT, fixed L / P / LP, every PEQ route, filter, EQ and scene. */
  readonly cycle = [0x0301, 0x70, 7, 7, 0xff, 0x0f, 7];
  peqOn = false;
  current = 2;
  // TOPPING PEQ
  /** The L/R mask (`0x1112`): the real one's 0, every config L+R. */
  eqUi = 0;
  /** Knob presses received (`0x8400`): 1 single, 2 double. */
  readonly knobPresses: number[] = [];
  /** The user's configs. "Bass 1" and "Airy" also have a peaking 0 dB band on. */
  readonly configs: Config[] = [
    dx1Config("Bass 1", DX1II_PREAMP["-3"], [{ ...LOW_SHELF_150 }, emptyBand(true)]),
    dx1Config("Airy", DX1II_PREAMP["-2"], [{ ...HIGH_SHELF_4K }, emptyBand(true)]),
    dx1Config("Dynamic", DX1II_PREAMP["-3"], [{ ...LOW_SHELF_150 }, { ...HIGH_SHELF_4K }]),
  ];
  /** Ms between the frames it sends. */
  pollMs = 4;
  heartbeats = 0;
  /** Every write frame received: command, frame number and value. */
  readonly writes: [number, number, number][] = [];
  /** The microphone state's 4 words, as the real one sent them; `null` answers no microphone read. */
  mic: number[] | null = [...DX1II_REAL.mic];
  /** A rename (`0x110C`, `0x110D`) or a new config (`0x110B`) on its way: its slot and words. */
  private incoming: { slot: number; words: number[] } | null = null;
  /** Scenes saved with `0x7700`: the output state and `DX1II_SCENE_VALUES`. */
  readonly scenes: ({ output: number[]; values: number[] } | null)[] = [null, null, null];
  /** Whether it is on USB: woken from standby it drops off 37 ms later, as the real one did (2026-12-08). */
  present = true;
  /** Ms it stays off USB after a wake (the real one: a few seconds, 2026-12-08). */
  backAfterMs = 3000;
  private readonly presence = new Set<(present: boolean) => void>();
  private micSave: ReturnType<typeof setTimeout> | undefined;
  private readonly outbox: number[][] = [];
  private timer: ReturnType<typeof setInterval> | null = null;
  private idleMs = 0;
  private samplingAfterHeartbeat = false;

  onInput(listener: InputListener): () => void {
    this.timer ??= setInterval(() => this.poll(), this.pollMs);
    return super.onInput(listener);
  }

  onPresence(listener: (present: boolean) => void): () => void {
    this.presence.add(listener);
    return () => this.presence.delete(listener);
  }

  /** A device off USB takes nothing, as WebHID refuses to send to one. */
  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (!this.present) throw new Error("device is disconnected");
    return super.sendReport(reportId, data);
  }

  /** Drops off USB 37 ms after a wake and comes back working `backAfterMs` later, as the real one (2026-12-08). */
  private dropOff(): void {
    setTimeout(() => {
      this.present = false;
      this.outbox.length = 0;
      for (const listener of this.presence) listener(false);
      setTimeout(() => {
        this.present = true;
        for (const listener of this.presence) listener(true);
      }, this.backAfterMs);
    }, 37);
  }

  async close(): Promise<void> {
    if (this.timer !== null) clearInterval(this.timer);
    this.timer = null;
    await super.close();
  }

  /** The configs as the device stores them (the 74 words of each, then the count and two marks). */
  private stored(): number[] {
    const n = this.configs.length;
    return [...this.configs.flatMap((c) => configWords(c, 0).slice(0, DX1II_STORED_WORDS)), n, DX1II_REAL.uploadMark, DX1II_REAL.uploadMark, 0];
  }

  /** What it sends for a `0x1106` read and in the dump: `0x1206`, the header, 78 frames per config. */
  upload(): number[][] {
    const n = this.configs.length;
    const stored = this.stored();
    const out = [this.own(MCU_EQ_CURRENT_CONFIG, this.current), ...this.group(WRITE_NACK, UPLOAD, [n, DX1II_REAL.uploadMark], 0)];
    for (let k = 0; k < n; k++) out.push(...this.group(WRITE_NACK, UPLOAD, stored.slice(k * DX1II_STORED_WORDS, k * DX1II_STORED_WORDS + 78), 0));
    return out;
  }

  /** What `0x1101` makes it send after the echo, in the logged order. */
  dump(): number[][] {
    const out = [
      this.own(DX1II.hardwareVersion, DX1II_REAL.hardwareVersion),
      this.own(SOFTWARE_VERSION, DX1II_REAL.softwareVersion),
      // Bits 6 and 7 are set here only, not in a read's answer (unexplained).
      this.own(DX1II.eqEnableState, this.eqBits() | 0xc0),
      this.own(DX1II.sampling, 0),
      ...this.upload(),
      this.own(DX1II.deviceId, DX1II_REAL.deviceId),
      this.own(DX1II.eqUi, this.eqUi),
      this.own(DX1II.state, this.state),
      ...[...this.settings].map(([cmd, value]) => this.own(cmd, value)),
      this.own(DX1II.uacVersions, DX1II_REAL.uacVersions),
    ];
    if (this.flag !== null && this.flagInDump) out.push(this.own(DX1II.webFeatureFlag, this.flag));
    out.push(...this.group(WRITE_NACK, DX1II.outputState, this.output, 1));
    out.push(...this.group(WRITE_NACK, DX1II.cycleRange, this.cycle, 1));
    out.push(...this.group(WRITE_NACK, DX1II.eqPreview, [0x0000ff00, 0, 0], 0));
    return out;
  }

  protected handle(f: ToppingFrame): void {
    this.outbox.push(...(f.type === WRITE_NACK ? this.write(f) : this.answer(f)));
  }

  /** The answer to a read, with the protocol type the real one used for it. */
  private answer(f: ToppingFrame): number[][] {
    const reply = (type: number, data: number) => [this.frame(type, 1, 1, f.cmd, data)];
    switch (f.cmd) {
      case UPLOAD:
        return this.upload();
      case DX1II.hardwareVersion:
        return reply(READ_NACK, DX1II_REAL.hardwareVersion);
      case SOFTWARE_VERSION:
        return reply(READ_NACK, DX1II_REAL.softwareVersion);
      case DX1II.deviceId:
        return reply(READ_NACK, DX1II_REAL.deviceId);
      case DX1II.eqEnableState:
        return reply(READ_NACK, this.eqBits());
      case MCU_EQ_CURRENT_CONFIG:
        return reply(READ_NACK, this.current);
      case DX1II.state:
        return reply(WRITE_NACK, this.state);
      case DX1II.uacVersions:
        return reply(WRITE_ACK, DX1II_REAL.uacVersions);
      case DX1II.webFeatureFlag:
        return this.flag === null ? [] : reply(READ_NACK, this.flag);
      case DX1II.knobEvent:
        return reply(READ_NACK, DX1II_REAL.knobEvents);
      case DX1II.outputState:
        return this.group(READ_NACK, f.cmd, this.output, 1);
      case DX1II.cycleRange:
        return this.group(READ_NACK, f.cmd, this.cycle, 1);
      case DX1II.remoteArrow:
      case DX1II.remoteMute:
        return reply(READ_NACK, this.settings.get(f.cmd) ?? 0);
      case DX1II.micState:
        return this.micFrames();
      default: {
        const value = this.settings.get(f.cmd);
        return value === undefined ? [] : reply(WRITE_NACK, value);
      }
    }
  }

  private write(f: ToppingFrame): number[][] {
    this.writes.push([f.cmd, f.cur, f.data]);
    const echo = this.frame(WRITE_NACK, f.total, f.cur, f.cmd, f.data);
    const current = this.configs[this.current];
    switch (f.cmd) {
      case CONNECT_STATE:
        this.samplingAfterHeartbeat = true;
        return [echo, ...(this.dumps ? this.dump() : [])];
      case AGREEMENT_CONFIG:
        return [];
      case DX1II.heartbeat: {
        // The echo; after the first heartbeat of a connect, then the sample rate (as the real one, twice).
        this.heartbeats++;
        const sampling = this.samplingAfterHeartbeat ? [this.own(DX1II.sampling, 0)] : [];
        this.samplingAfterHeartbeat = false;
        return [echo, ...sampling];
      }
      case SWITCH_MCU_CONFIG:
      case MCU_EQ_CURRENT_CONFIG:
        if (f.data === 0xffffffff) this.peqOn = false;
        else if (f.data < this.configs.length) [this.current, this.peqOn] = [f.data, true];
        return [echo];
      case DX1II.outputState:
        return this.writeOutput(f);
      // The whole group again, as type 21 (2026-12-08).
      case DX1II.cycleRange:
        if (f.total !== 7 || f.cur < 2 || f.cur > 7) return [];
        this.cycle[f.cur - 1] = f.data;
        return this.group(WRITE_ACK, f.cmd, this.cycle, 1);
      case DX1II.state:
        // Standby: the echo twice, the outputs, the state once more (2026-12-08).
        if (f.data === 2) {
          this.state = 2;
          return [echo, echo, ...this.group(WRITE_NACK, DX1II.outputState, this.output, 1), echo];
        }
        if (f.data !== 1) return [];
        // Waking from standby: no answer; it drops off USB and comes back working (2026-12-08).
        if (this.state === 2) {
          this.state = 1;
          this.dropOff();
          return [];
        }
        this.state = 1;
        return [echo, echo];
      // Scenes: saving is echoed twice; recalling sends the echo, the preview, the echo again and what it set
      // (2026-12-08). An empty slot (not seen) recalls what is set now.
      case DX1II.sceneSave:
        if (f.data < 1 || f.data > 3) return [];
        this.scenes[f.data - 1] = { output: [...this.output], values: DX1II_SCENE_VALUES.map((c) => this.settings.get(c) ?? 0) };
        return [echo, echo];
      case DX1II.sceneRecall: {
        if (f.data < 1 || f.data > 3) return [];
        const scene = this.scenes[f.data - 1];
        if (scene) {
          this.output.splice(0, 12, ...scene.output);
          DX1II_SCENE_VALUES.forEach((c, i) => this.settings.set(c, scene.values[i]));
        }
        const value = (c: number) => this.own(c, this.settings.get(c) ?? 0);
        return [
          echo,
          ...this.group(WRITE_NACK, DX1II.eqPreview, [0x0000ff00, 0, 0], 0),
          echo,
          ...DX1II_SCENE_VALUES.slice(0, 4).map(value),
          ...this.group(WRITE_NACK, DX1II.outputState, this.output, 1),
          ...DX1II_SCENE_VALUES.slice(4).map(value),
          this.own(DX1II.eqEnableState, this.eqBits() | 0xc0),
        ];
      }
      // Renaming and creating configs (assumed: the names and the copy are stored as written, nothing is sent).
      case 0x110c:
        this.incoming = { slot: f.data, words: [] };
        return [];
      case 0x110d:
        if (this.incoming && f.total === 4 && f.cur === this.incoming.words.length) this.incoming.words.push(f.data);
        if (this.incoming?.words.length === 4 && this.configs[this.incoming.slot]) {
          const bytes = this.incoming.words.flatMap((w) => [w & 0xff, (w >>> 8) & 0xff, (w >>> 16) & 0xff, (w >>> 24) & 0xff]);
          this.configs[this.incoming.slot].name = String.fromCharCode(...bytes.slice(0, bytes.indexOf(0) < 0 ? 16 : bytes.indexOf(0)));
          this.incoming = null;
        }
        return [];
      case 0x110b:
        if (f.cur === 0) this.incoming = { slot: this.configs.length, words: [] };
        if (this.incoming && f.cur === this.incoming.words.length) this.incoming.words.push(f.data);
        if (this.incoming?.words.length === f.total && this.configs.length < 3) {
          const copy = this.configs[this.current];
          this.configs.push({ ...copy, bandsL: copy.bandsL.map((b) => ({ ...b })), bandsR: copy.bandsR.map((b) => ({ ...b })) });
          this.incoming = null;
        }
        return [];
      // The microphone: the echo once, then its state as type 20 with the sequence counted up and the saved state
      // (bits 16–17) 0; about 2 s later the state again, saved (1), the sequence counted up once more (2026-12-08).
      case DX1II.micVolume:
      case DX1II.micMute: {
        const mic = this.mic;
        if (!mic) return [];
        mic[1] = f.cmd === DX1II.micVolume ? (mic[1] & ~0x1ff) | Math.min(100, f.data) : (mic[1] & ~0x100) | ((f.data & 1) << 8);
        mic[1] &= ~0x30000;
        mic[2]++;
        clearTimeout(this.micSave);
        this.micSave = setTimeout(() => {
          mic[1] = (mic[1] & ~0x30000) | 0x10000;
          mic[2]++;
          // Sent only to a session that is open.
          if (this.present && this.timer !== null) this.outbox.push(...this.group(WRITE_NACK, DX1II.micState, mic, 1));
        }, 2000);
        return [echo, ...this.group(WRITE_NACK, DX1II.micState, mic, 1)];
      }
    }
    // A single value: its echo twice, about 16 ms apart (2026-12-08).
    if (this.settings.has(f.cmd)) {
      this.settings.set(f.cmd, f.data);
      return [echo, echo];
    }
    if (f.cmd === 0x9c01) current.preampL = f.data;
    else if (f.cmd === 0x9c02) current.enabledL = f.data === 1;
    else if (f.cmd === 0x9c03) current.preampR = f.data;
    else if (f.cmd === 0x9c04) current.enabledR = f.data === 1;
    else if (f.cmd >= 0x9101 && f.cmd <= 0x9b0a) {
      const band = ((f.cmd >> 8) & 0x0f) - 1;
      const param = f.cmd & 0xff;
      const b = (param <= 5 ? current.bandsL : current.bandsR)[band];
      const value = f.data | 0;
      switch ((param - 1) % 5) {
        case 0:
          b.type = value;
          break;
        case 1:
          b.freq = value;
          break;
        case 2:
          b.gain = value;
          break;
        case 3:
          b.q = value;
          break;
        default:
          b.enabled = value === 1;
      }
    }
    // TOPPING PEQ (assumed: no real device's answer to these writes is on record yet): every PEQ value, the end of a
    // flow and the L/R mask are echoed twice, like a single value.
    if ((f.cmd >= 0x9101 && f.cmd <= 0x9c04) || f.cmd === DX1II.configSwitch) return [echo, echo];
    if (f.cmd === DX1II.eqUi) {
      this.eqUi = f.data & 0xffff;
      return [echo, echo];
    }
    if (f.cmd === DX1II.knobEvent) return this.pressKnob(f.data, echo);
    return [];
  }

  /**
   * An output state frame: it applies and the 12 frames come again as type 21 (2026-12-08). Fixed 0 dB on sets
   * every volume to 0 dB (990) and keeps a snapshot of the outputs, link, target and mute (word 8) and of the
   * volumes (words 9–12); off restores the volumes and clears the snapshot (2026-12-08). With a link the OPT
   * volume moves by the analog step (assumed).
   */
  private writeOutput(f: ToppingFrame): number[][] {
    const o = this.output;
    if (f.total !== 12 || f.cur < 2 || f.cur > 7) return [];
    if (f.cur === 2) {
      const wasFixed = (o[1] & 8) !== 0;
      const fixed = (f.data & 8) !== 0;
      if (fixed && !wasFixed) {
        o[7] = 1 | ((o[1] & 7) << 1) | (((o[1] >> 4) & 1) << 4) | (((o[1] >> 5) & 1) << 5) | ((o[6] & 3) << 6);
        o.splice(8, 4, ...o.slice(2, 6));
        o.fill(990, 2, 6);
      } else if (!fixed && wasFixed && (o[7] & 1) === 1) {
        o.splice(2, 4, ...o.slice(8, 12));
        o.fill(0, 7, 12);
      }
      o[1] = f.data;
    } else {
      if (f.cur <= 5 && (o[1] & 16) !== 0) o[5] = Math.max(0, Math.min(990, o[5] + f.data - o[f.cur - 1]));
      o[f.cur - 1] = f.data;
    }
    return this.group(WRITE_ACK, f.cmd, o, 1);
  }

  // TOPPING PEQ
  /**
   * A knob press (`0x8400` = 1 single, 2 double; assumed: no real device's answer is on record): the echo twice, then
   * what the knob is set to do, as the device would report it. Simulated: input (`0x7B00`), display off (state 11),
   * mute (the analog mute bit, then the output state); the other functions do nothing here.
   */
  private pressKnob(press: number, echo: number[]): number[][] {
    this.knobPresses.push(press);
    const function_ = (this.settings.get(press === 2 ? 0x8300 : 0x8200) ?? 0) >>> 16;
    const out = [echo, echo];
    if (function_ === 1) {
      this.settings.set(DX1II.input, this.settings.get(DX1II.input) === 1 ? 0 : 1);
      out.push(this.own(DX1II.input, this.settings.get(DX1II.input) ?? 0));
    } else if (function_ === 8) {
      this.state = 11;
      out.push(this.own(DX1II.state, this.state));
    } else if (function_ === 9) {
      this.output[6] ^= 1;
      out.push(...this.group(WRITE_NACK, DX1II.outputState, this.output, 1));
    }
    return out;
  }

  /** The microphone state: 4 frames numbered from 1, with the CRC. */
  private micFrames(): number[][] {
    return this.mic ? this.group(READ_NACK, DX1II.micState, this.mic, 1) : [];
  }

  /** `0x1204` as a read answers it: bit 2 says bit 1 (on) is valid; bit 0 running. */
  private eqBits(): number {
    return this.peqOn ? 7 : 4;
  }

  /** One frame per poll: what it queued, else an all-zero report every 16 ms, as the real one. */
  private poll(): void {
    if (!this.present) return;
    const next = this.outbox.shift();
    if (next) {
      this.idleMs = 0;
      this.emit(next);
      return;
    }
    this.idleMs += this.pollMs;
    if (this.idleMs < 16) return;
    this.idleMs = 0;
    this.emit(Array<number>(16).fill(0));
  }

  private frame(type: number, total: number, cur: number, cmd: number, data: number): number[] {
    return toppingFrame({ type, total, cur, cmd, data: data >>> 0 }, true);
  }

  /** A frame it sends by itself: everything in its dump has protocol type `20`. */
  private own(cmd: number, data: number): number[] {
    return this.frame(WRITE_NACK, 1, 1, cmd, data);
  }

  private group(type: number, cmd: number, words: readonly number[], base: number): number[][] {
    return words.map((word, i) => this.frame(type, words.length, i + base, cmd, word));
  }
}
