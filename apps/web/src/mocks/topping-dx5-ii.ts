import type { HidLink, InputListener } from "../link.ts";

// Simulated TOPPING DX5 II (docs/protocols/topping/dx5-ii.md). Self-contained: `topping.ts` imports it (its
// simulator list, and the DX9 Discrete simulator still extends it), so it imports nothing from there; the frame
// helpers below are the same as `topping.ts`'s.

const READ_ACK = 0x11;
const WRITE_NACK = 0x20;

const CONNECT_STATE = 0x1101;
const UPLOAD = 0x1106;
const DOWNLOAD_SINGLE_CONFIG = 0x110b;
const RENAME_CONFIG_INDEX = 0x110c;
const RENAME_CONFIG_NAME = 0x110d;
const SWITCH_MCU_CONFIG = 0x110e;
const SHUTDOWN_STATE = 0x1111;
const AGREEMENT_CONFIG = 0x1120;
const SOFTWARE_VERSION = 0x1202;

/** The DX5 II's own commands (official constant table, module 20323). */
const DX5II = {
  power: 0x7101,
  volume: 0x7102,
  input: 0x7104,
  uac: 0x7109,
  getSettings: 0x710c,
  getSampling: 0x710f,
  callC1: 0x7111,
  callC2: 0x7112,
  crossfeedType: 0x712b,
  crossfeedConvolution: 0x712c,
  crossfeedSimple: 0x712d,
  peqState: 0x7132,
  heartbeat: 0x7134,
  saveC1: 0x7135,
  saveC2: 0x7136,
  peqPreviewState: 0x7137,
  bluetoothState: 0x7138,
  bluetoothClearPairing: 0x7139,
  remoteMuteMode: 0x713e,
  peqOptionMask: 0x713f,
  pcmOptionMask: 0x7140,
  crossfeedOptionMask: 0x7141,
} as const;

/** One frame's fields. */
interface ToppingFrame {
  type: number;
  total: number;
  cur: number;
  cmd: number;
  data: number;
}

/** A frame in the shifted layout: `22 33 type total cur cmd data 00 00 66 77 00`. */
function toppingFrame({ type, total, cur, cmd, data }: ToppingFrame): number[] {
  return [0x22, 0x33, type, total, cur, (cmd >> 8) & 0xff, cmd & 0xff, (data >>> 24) & 0xff, (data >>> 16) & 0xff, (data >>> 8) & 0xff, data & 0xff, 0, 0, 0x66, 0x77, 0];
}

function parseToppingFrame(bytes: ArrayLike<number>): ToppingFrame | undefined {
  if (bytes.length < 15 || bytes[0] !== 0x22 || bytes[1] !== 0x33 || bytes[13] !== 0x66 || bytes[14] !== 0x77) return undefined;
  const data = ((bytes[7] << 24) | (bytes[8] << 16) | (bytes[9] << 8) | bytes[10]) >>> 0;
  return { type: bytes[2], total: bytes[3], cur: bytes[4], cmd: (bytes[5] << 8) | bytes[6], data };
}

/** Settings block words written by these commands, as the simulator kept them before the DX5 II's full set. */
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

/** Every settings block word a DX5 II setting writes (official parser `ac`). */
const DX5II_ALL_FIELDS: Readonly<Record<number, number>> = {
  ...DX5II_FIELDS,
  0x7102: 9, // volume
  0x7104: 11, // input
  0x7105: 12, // output
  0x7115: 16, // power trigger
  0x710e: 19, // line mode
  0x7106: 20, // Bluetooth
  0x7107: 21, // aptX
  0x7108: 22, // remote
  0x7118: 23, // knob
  0x7109: 24, // UAC
  0x711a: 28, // input switching
  0x7128: 29, // S/PDIF
  0x711b: 30, // input options
  0x711c: 31, // output options
  0x711e: 32, // volume step
  0x7121: 34, // volume memory
  0x7122: 35, // PEQ memory
  0x7129: 36, // crossfeed memory
  0x712a: 37, // DC detection
  0x711f: 38, // classic VU level
  0x7120: 39, // VU bar
  0x7123: 40, // remote A
  0x7124: 41, // remote B
  0x712b: 42, // crossfeed kind
  0x713b: 49, // screen-off display
  0x713c: 50, // 12 V trigger output
  0x713d: 51, // knob double press
};

/** One band of one channel, as a DX5 II stores it. */
export interface RawBand {
  enabled: boolean;
  /** 1 peaking, 2 low pass, 3 high pass, 4 low shelf, 5 high shelf. */
  type: number;
  /** Tenths of a dB. */
  gain: number;
  freq: number;
  /** Q × 10000. */
  q: number;
}

export interface Config {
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

/** Text in 32-bit words, bytes least significant first (TOPPING's packing of names). */
function textWords(text: string, count: number): number[] {
  const bytes = new Uint8Array(4 * count);
  bytes.set(new TextEncoder().encode(text).slice(0, 4 * count));
  const view = new DataView(bytes.buffer);
  return Array.from({ length: count }, (_, i) => view.getUint32(4 * i, true));
}

function wordsText(words: readonly number[]): string {
  const bytes = new Uint8Array(4 * words.length);
  const view = new DataView(bytes.buffer);
  words.forEach((w, i) => view.setUint32(4 * i, w >>> 0, true));
  const end = bytes.indexOf(0);
  return new TextDecoder().decode(end < 0 ? bytes : bytes.slice(0, end));
}

/**
 * The 78 words of a config (official layout: name and band count, flags and preamps, 11 + 11 bands, 4 zeros).
 * `bandCount` is the band count the header stores.
 */
export function configWords(c: Config, bandCount = 11): number[] {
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

function configFromWords(words: readonly number[]): Config {
  const band = (at: number): RawBand => {
    const packed = words[at] >>> 0;
    return { enabled: (packed & 0xff) === 1, type: (packed >> 8) & 0xff, gain: ((packed >> 16) & 0xff) << 24 >> 24, freq: words[at + 1], q: words[at + 2] };
  };
  return {
    name: wordsText(words.slice(0, 4)).slice(0, 15),
    enabledL: (words[4] & 0xff) === 1,
    preampL: words[5] >>> 0,
    enabledR: (words[6] & 0xff) === 1,
    preampR: words[7] >>> 0,
    bandsL: Array.from({ length: 11 }, (_, i) => band(8 + 3 * i)),
    bandsR: Array.from({ length: 11 }, (_, i) => band(41 + 3 * i)),
  };
}

/** Invented sample rates per input (codes of the official table: 1 = 44.1 kHz, 2 = 48 kHz, 4 = 96 kHz). */
const INPUT_RATES = [2, 1, 4, 1];

/**
 * Simulated TOPPING DX5 II with firmware V2.43. It answers the reads of docs/protocols/topping/dx5-ii.md in the
 * layouts the official app parses, promptly and in order, and applies the writes dacctl sends. Its settings and
 * PEQ configs are invented. What it sends by itself is assumed (the official app never asks): the PEQ switch,
 * the Bluetooth status and the V2.43 values after the settings block; a change of power, a recalled scene and
 * cleared pairing records with the same command. A UAC switch makes it drop off USB and come back, which the
 * official app does not expect (assumed: the device enumerates again).
 */
export class MockDx5IiLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 1;
  private listeners = new Set<InputListener>();
  private readonly presence = new Set<(present: boolean) => void>();
  /** Firmware 2.43 (decimal digits in nibbles). */
  version = 0x0243;
  /** The settings block (52 words, firmware 2.40 on). Invented values. */
  readonly words: number[] = (() => {
    const w = Array<number>(52).fill(0);
    w[0] = 1; // on
    w.splice(1, 8, ...textWords("DX5 II", 8)); // the device's name
    w[9] = 118; // volume −59 dB in 0.5 dB steps
    w[11] = 0; // input USB
    w[12] = 0; // output ALL
    w[13] = 0; // low gain
    w[14] = 2; // home screen FFT
    w[15] = 0; // theme Aurora
    w[17] = 0; // balance centre
    w[18] = 0; // F-1
    w[20] = 1; // Bluetooth on
    w[21] = 1; // aptX on
    w[22] = 1; // remote on
    w[23] = 1; // knob: output select
    w[24] = 1; // UAC 2.0
    w[25] = 1; // medium brightness
    w[26] = 0; // English
    w[27] = 2; // 48 kHz (sample rate code)
    w[28] = 1; // manual input switching
    w[30] = 0x0f; // every input
    w[31] = 0x07; // ALL, HP ALL, LINE ALL
    w[34] = 1; // volume memory: output
    w[35] = 1;
    w[36] = 1;
    w[37] = 1; // DC detection high
    w[41] = 1; // button B: output select
    w[42] = 0; // crossfeed convolution
    w[43] = 1; // C1 (bit mask)
    w[44] = 1; // S1 (bit mask)
    w[48] = 60; // auto screen-off 60 s
    return w;
  })();
  /** `0x713E`, `0x713F`, `0x7140`, `0x7141` (V2.43): device mute; OFF and EQ1–EQ5; every filter; every crossfeed. */
  readonly v243 = [0, 0x3f, 0xff, 0x7f];
  bluetoothConnected = 1;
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
  /** Invented scenes C1 and C2: volume, input, output. */
  readonly scenes: [number, number, number][] = [
    [80, 0, 1],
    [50, 1, 0],
  ];
  heartbeats = 0;
  /** Whether `0x1111` (end of session) came. */
  sessionEnded = false;
  /** Whether it is on USB. */
  present = true;
  /** Ms it stays off USB after a UAC switch. */
  backAfterMs = 3000;
  /** Sends the configs by itself after the settings block, which the official app waits 1.2 s for. */
  passiveUpload = false;
  /** Every write frame received: command and value. */
  readonly writes: [number, number][] = [];
  /** A new config (`0x110B`) or a rename (`0x110C`, `0x110D`) on its way. */
  private incoming: number[] = [];
  private renaming: number | null = null;

  /** The DX5 II's own reactions; off for the DX9 Discrete simulator, which still extends this class. */
  private get own(): boolean {
    return this.constructor === MockDx5IiLink;
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== 0) throw new Error("TOPPING devices use unnumbered reports");
    if (!this.present) throw new Error("device is disconnected");
    this.sent.push(data.slice());
    const frame = parseToppingFrame(data);
    if (frame) setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  onPresence(listener: (present: boolean) => void): () => void {
    this.presence.add(listener);
    return () => this.presence.delete(listener);
  }

  /** The official app accepts only 16-byte input and output reports. */
  outputReportLength(reportId: number): number | null {
    return reportId === 0 ? 16 : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Sends one device frame (protocol type `11`, assumed). */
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

  protected handle(f: ToppingFrame): void {
    if (f.type === WRITE_NACK) this.writes.push([f.cmd, f.data]);
    if (this.own && this.handleOwn(f)) return;
    const current = this.configs[this.current];
    switch (f.cmd) {
      case SOFTWARE_VERSION:
        this.reply(SOFTWARE_VERSION, this.version);
        return;
      case DX5II.getSettings:
        this.replyWords(DX5II.getSettings, this.words);
        this.reply(DX5II.peqState, this.peqOn);
        if (this.own) {
          this.reply(DX5II.bluetoothState, this.bluetoothConnected);
          [DX5II.remoteMuteMode, DX5II.peqOptionMask, DX5II.pcmOptionMask, DX5II.crossfeedOptionMask].forEach((cmd, i) => this.reply(cmd, this.v243[i]));
        }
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
    const word = (this.own ? DX5II_ALL_FIELDS : DX5II_FIELDS)[f.cmd];
    if (word !== undefined && f.type === WRITE_NACK) this.words[word] = f.data;
  }

  /** The DX5 II's own reactions. Returns whether the frame is handled. */
  private handleOwn(f: ToppingFrame): boolean {
    if (f.type !== WRITE_NACK) return false;
    switch (f.cmd) {
      case DX5II.power:
        // Standby at once; waking takes a moment.
        this.words[0] = f.data;
        setTimeout(() => this.reply(DX5II.power, f.data), f.data === 1 ? 300 : 20);
        return true;
      case DX5II.input:
        this.words[11] = f.data;
        this.words[27] = INPUT_RATES[f.data] ?? 0;
        return true;
      case DX5II.callC1:
      case DX5II.callC2: {
        const [volume, input, output] = this.scenes[f.cmd === DX5II.callC1 ? 0 : 1];
        [this.words[9], this.words[11], this.words[12]] = [volume, input, output];
        this.words[27] = INPUT_RATES[input] ?? 0;
        this.reply(f.cmd, 1);
        return true;
      }
      case DX5II.saveC1:
      case DX5II.saveC2:
        this.scenes[f.cmd === DX5II.saveC1 ? 0 : 1] = [this.words[9], this.words[11], this.words[12]];
        return true;
      case DX5II.crossfeedConvolution:
        this.words[43] = 1 << f.data;
        return true;
      case DX5II.crossfeedSimple:
        this.words[44] = 1 << f.data;
        return true;
      case DX5II.bluetoothClearPairing:
        this.bluetoothConnected = 0;
        this.reply(DX5II.bluetoothState, 0);
        return true;
      case DX5II.uac:
        this.words[24] = f.data;
        this.dropOff();
        return true;
      case DX5II.remoteMuteMode:
      case DX5II.peqOptionMask:
      case DX5II.pcmOptionMask:
      case DX5II.crossfeedOptionMask:
        this.v243[f.cmd - DX5II.remoteMuteMode] = f.data;
        return true;
      case SHUTDOWN_STATE:
        this.sessionEnded = true;
        return true;
      case CONNECT_STATE:
        this.sessionEnded = false;
        return true;
      case DOWNLOAD_SINGLE_CONFIG:
        if (f.cur === 0) this.incoming = [];
        this.incoming.push(f.data);
        if (this.incoming.length === f.total) {
          this.configs.push(configFromWords(this.incoming));
          this.incoming = [];
        }
        return true;
      case RENAME_CONFIG_INDEX:
        this.renaming = f.data;
        this.incoming = [];
        return true;
      case RENAME_CONFIG_NAME:
        this.incoming.push(f.data);
        if (this.incoming.length === 4 && this.renaming !== null) {
          const target = this.configs[this.renaming];
          if (target) target.name = wordsText(this.incoming).slice(0, 15);
          this.renaming = null;
          this.incoming = [];
        }
        return true;
    }
    return false;
  }

  /** Drops off USB 50 ms after a UAC switch and comes back `backAfterMs` later (assumed). */
  private dropOff(): void {
    setTimeout(() => {
      this.present = false;
      for (const listener of this.presence) listener(false);
      setTimeout(() => {
        this.present = true;
        for (const listener of this.presence) listener(true);
      }, this.backAfterMs);
    }, 50);
  }

  /** The PEQ config upload: count, index in use, then 78 frames per config. */
  private upload(): void {
    this.reply(UPLOAD, this.configs.length, 2, 0);
    this.reply(UPLOAD, this.current, 2, 1);
    for (const c of this.configs) this.replyWords(UPLOAD, configWords(c));
  }
}

