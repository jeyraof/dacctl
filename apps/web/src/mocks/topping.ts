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

/** A frame in the shifted layout every `152A:8750` model uses: `22 33 type total cur cmd data 00 00 66 77 00`. */
export function toppingFrame({ type, total, cur, cmd, data }: ToppingFrame): number[] {
  return [0x22, 0x33, type, total, cur, (cmd >> 8) & 0xff, cmd & 0xff, (data >>> 24) & 0xff, (data >>> 16) & 0xff, (data >>> 8) & 0xff, data & 0xff, 0, 0, 0x66, 0x77, 0];
}

/** The frame in a report in the shifted layout, or `undefined`. */
export function parseToppingFrame(bytes: ArrayLike<number>): ToppingFrame | undefined {
  if (bytes.length < 15 || bytes[0] !== 0x22 || bytes[1] !== 0x33 || bytes[13] !== 0x66 || bytes[14] !== 0x77) return undefined;
  const data = ((bytes[7] << 24) | (bytes[8] << 16) | (bytes[9] << 8) | bytes[10]) >>> 0;
  return { type: bytes[2], total: bytes[3], cur: bytes[4], cmd: (bytes[5] << 8) | bytes[6], data };
}

/**
 * Base for simulated TOPPING devices: unnumbered 16-byte reports, replies in the shifted layout with the
 * protocol type `11` (assumed; no real device has been seen) and frames numbered from 0.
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
    const bytes = Uint8Array.from(toppingFrame({ type: READ_ACK, total, cur, cmd, data }));
    for (const listener of this.listeners) listener(0, bytes);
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
  heartbeat: 0x111a,
  state: 0x7100,
  uacVersions: 0x8105,
  webFeatureFlag: 0x8107,
  outputState: 0x810a,
  cycleRange: 0x810d,
} as const;

/** Single-value settings the simulated DX1 II stores, echoes and sends after the state read (Next set). */
const DX1II_SETTINGS = {
  input: 0x7b00,
  filter: 0x7300,
  gain: 0x7500,
  brightness: 0x7a00,
  autoScreenOff: 0x7d00,
  displayMode: 0x8109,
  autoStandby: 0x7900,
  remoteDisable: 0x8102,
  analogBalance: 0x810b,
} as const;

/**
 * Simulated TOPPING DX1 II with current firmware (the "Next" command set). It answers the reads in
 * docs/protocols/topping/dx1-ii.md in the layouts the official app parses, echoes the writes, and applies
 * what dacctl sends. Its settings and PEQ configs are invented. When a real DX1 II sends its settings is
 * unconfirmed; this one sends them after the device state read (`0x7100`).
 */
export class MockDx1IiLink extends MockToppingLink {
  /** `0x8107` answer: `0xc0` the Next set, `0x80` the older one, `null` no answer. */
  flag: number | null = 0xc0;
  /** Device state: 1 working, 2 standby. */
  state = 1;
  /** Invented values. */
  readonly settings = new Map<number, number>([
    [DX1II_SETTINGS.input, 0], // USB
    [DX1II_SETTINGS.filter, 4], // F-5
    [DX1II_SETTINGS.gain, 0], // low
    [DX1II_SETTINGS.brightness, 1], // L-2
    [DX1II_SETTINGS.autoScreenOff, 1], // 10 s
    [DX1II_SETTINGS.displayMode, 0], // volume
    [DX1II_SETTINGS.autoStandby, 5], // 1 min
    [DX1II_SETTINGS.remoteDisable, 0], // remote on
    [DX1II_SETTINGS.analogBalance, 0], // centre
  ]);
  /** Output state, 12 words: protocol 2; LO + HP + OPT with PEQ on both; volumes −30 dB and 0 dB (OPT); no mute. */
  readonly output = [2, 7 | (2 << 6), 690, 690, 690, 990, 0, 0, 0, 0, 0, 0];
  /** PEQ on (bit 2 says bit 1 is valid; bit 0 running). */
  peqOn = true;
  current = 0;
  /** Invented configs in the three slots, 10 bands each. */
  readonly configs: Config[] = [
    config("EQ1", PREAMP["-4"], {
      0: { enabled: true, type: 4, gain: 40, freq: 105, q: 7070 },
      2: { enabled: true, type: 1, gain: -20, freq: 125, q: 10000 },
      6: { enabled: true, type: 1, gain: 15, freq: 3000, q: 14000 },
    }),
    config("EQ2", PREAMP["-2.5"], { 6: { enabled: true, type: 1, gain: 25, freq: 2500, q: 12000 } }),
    config("EQ3", PREAMP["0"], {}),
  ];
  heartbeats = 0;
  /** Every write frame received: command, frame number and value. */
  readonly writes: [number, number, number][] = [];

  protected handle(f: ToppingFrame): void {
    if (f.type === WRITE_NACK) {
      this.writes.push([f.cmd, f.cur, f.data]);
      this.write(f);
      return;
    }
    switch (f.cmd) {
      case DX1II.eqEnableState:
        this.one(f.cmd, this.peqOn ? 7 : 4);
        return;
      case UPLOAD:
        this.reply(UPLOAD, this.configs.length, 2, 0);
        this.reply(UPLOAD, 0, 2, 1);
        for (const c of this.configs) this.replyWords(UPLOAD, configWords(c, 10).slice(0, 74));
        return;
      case DX1II.hardwareVersion:
        this.one(f.cmd, 0x0100);
        return;
      case SOFTWARE_VERSION:
        this.one(f.cmd, 0x0319);
        return;
      case DX1II.state:
        this.one(f.cmd, this.state);
        for (const [cmd, value] of this.settings) this.one(cmd, value);
        return;
      case DX1II.uacVersions:
        this.one(f.cmd, 0x23191619);
        return;
      case DX1II.webFeatureFlag:
        if (this.flag !== null) this.one(f.cmd, this.flag);
        return;
      case DX1II.outputState:
        this.oneBased(f.cmd, this.output);
        return;
      case DX1II.cycleRange:
        this.oneBased(f.cmd, [1, 0x70, 7, 7, 0xff, 0xf, 7]);
        return;
      case MCU_EQ_CURRENT_CONFIG:
        this.one(f.cmd, this.current);
        return;
      default:
        this.one(f.cmd, 0);
    }
  }

  private write(f: ToppingFrame): void {
    const current = this.configs[this.current];
    if (f.cmd === DX1II.heartbeat) {
      this.heartbeats++;
      return;
    }
    if (f.cmd === SWITCH_MCU_CONFIG || f.cmd === MCU_EQ_CURRENT_CONFIG) {
      if (f.data === 0xffffffff) this.peqOn = false;
      else if (f.data < this.configs.length) [this.current, this.peqOn] = [f.data, true];
      this.one(f.cmd, f.data);
      return;
    }
    if (f.cmd === DX1II.outputState && f.total === 12 && f.cur >= 1 && f.cur <= 12) {
      this.output[f.cur - 1] = f.data;
      this.oneBased(f.cmd, this.output);
      return;
    }
    if (this.settings.has(f.cmd)) {
      this.settings.set(f.cmd, f.data);
      this.one(f.cmd, f.data);
      return;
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
  }

  /** One frame numbered 1, as the official Next handler requires. */
  private one(cmd: number, data: number): void {
    this.reply(cmd, data >>> 0, 1, 1);
  }

  /** A multi-frame value numbered from 1 (the Next groups). */
  private oneBased(cmd: number, words: readonly number[]): void {
    words.forEach((word, i) => this.reply(cmd, word >>> 0, words.length, i + 1));
  }
}
