import type { HidLink, InputListener } from "../link.ts";

/**
 * Simulated TOPPING DX9 Discrete (docs/protocols/topping/dx9-discrete.md), on its own: the same `0x71xx` numbers
 * mean other things on the other TOPPING models, so it shares no code with their simulators. It answers the
 * official app's reads in the layouts its parser reads and applies the writes it sends. Its settings, PEQ configs
 * and scenes are invented, and so is how it behaves where nothing is known (marked "assumed"): it answers at once
 * instead of sending its state first, it reports a few values by itself, and a UAC switch makes it drop off USB
 * and come back (`onPresence`).
 */

// TOPPING HID frames (docs/protocols/topping/hid.md), as this simulator needs them.

const READ_NACK = 0x10;
/** The protocol type of the simulated replies (assumed: read acknowledgement). */
const READ_ACK = 0x11;
const WRITE_NACK = 0x20;

export interface Dx9dFrame {
  type: number;
  total: number;
  cur: number;
  cmd: number;
  data: number;
}

/** A frame in the shifted layout: `22 33 type total cur cmd data 00 00 66 77 00`. */
function frameBytes({ type, total, cur, cmd, data }: Dx9dFrame): number[] {
  return [0x22, 0x33, type, total, cur, (cmd >> 8) & 0xff, cmd & 0xff, (data >>> 24) & 0xff, (data >>> 16) & 0xff, (data >>> 8) & 0xff, data & 0xff, 0, 0, 0x66, 0x77, 0];
}

/** The frame in a report in the shifted layout, or `undefined`. */
export function parseDx9dFrame(bytes: ArrayLike<number>): Dx9dFrame | undefined {
  if (bytes.length < 15 || bytes[0] !== 0x22 || bytes[1] !== 0x33 || bytes[13] !== 0x66 || bytes[14] !== 0x77) return undefined;
  const data = ((bytes[7] << 24) | (bytes[8] << 16) | (bytes[9] << 8) | bytes[10]) >>> 0;
  return { type: bytes[2], total: bytes[3], cur: bytes[4], cmd: (bytes[5] << 8) | bytes[6], data };
}

/** Commands (official constant table, module 11010; `0x11xx`/`0x12xx` shared by every model). */
export const DX9D = {
  connectState: 0x1101,
  upload: 0x1106,
  downloadSingleConfig: 0x110b,
  renameConfigIndex: 0x110c,
  renameConfigName: 0x110d,
  switchMcuConfig: 0x110e,
  shutdownState: 0x1111,
  agreementConfig: 0x1120,
  mcuEqEnableState: 0x1204,
  mcuEqCurrentConfig: 0x1206,
  powerOn: 0x7101,
  volume: 0x7102,
  mute: 0x7103,
  inputType: 0x7104,
  uacMode: 0x7109,
  getSettings: 0x710c,
  getSampling: 0x710f,
  callC1: 0x7111,
  callC2: 0x7112,
  volumeStep: 0x711e,
  peqState: 0x7132,
  heartbeat: 0x7134,
  saveC1: 0x7135,
  saveC2: 0x7136,
} as const;

/** Settings block words of the plain settings, by the command that writes them. */
const FIELDS: Readonly<Record<number, number>> = {
  0x7103: 10, // mute
  0x7104: 11, // input
  0x7105: 12, // output
  0x7117: 13, // gain
  0x7113: 14, // home screen
  0x7114: 15, // theme
  0x7115: 16, // power trigger
  0x7116: 17, // balance
  0x710e: 19, // conversion mode
  0x7106: 20, // Bluetooth
  0x7107: 21, // aptX
  0x7108: 22, // remote
  0x7118: 23, // knob
  0x7109: 24, // UAC
  0x710a: 25, // screen brightness
  0x7119: 26, // language
  0x711a: 28, // input switching
  0x7128: 29, // IIS phase
  0x711b: 30, // input options
  0x711c: 31, // output options
  0x711d: 33, // polarity
  0x7121: 34, // volume memory
  0x7122: 35, // PEQ memory
  0x7129: 36, // IIS DSD channel
  0x712a: 37, // DSD mute
  0x711f: 38, // classic VU 0 dB
  0x7120: 39, // VU bar
  0x7123: 40, // button A
  0x7124: 41, // button B
  0x712b: 42, // crossfeed kind
  0x712c: 43, // convolution room
  0x712d: 44, // simple variant
  0x713a: 48, // VU style
  0x713b: 49, // screen
  0x7127: 51, // ambient light
  0x713f: 53, // DSD bypass
};

/** Words a scene keeps: all settings but power and mute (official `homeDx9dSceneSaveDescription`). */
const SCENE_WORDS = [9, 11, 12, 13, 14, 15, 16, 17, 19, 20, 21, 22, 23, 24, 25, 26, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 48, 49, 51, 53, 54, 55];

/** One band of one channel, as the device stores it. */
export interface Dx9dBand {
  enabled: boolean;
  /** 1 peaking, 2 low pass, 3 high pass, 4 low shelf, 5 high shelf. */
  type: number;
  /** Tenths of a dB. */
  gain: number;
  freq: number;
  /** Q × 10000. */
  q: number;
}

export interface Dx9dConfig {
  name: string;
  /** Bands in use, 1–11. */
  bandCount: number;
  preampL: number;
  preampR: number;
  enabledL: boolean;
  enabledR: boolean;
  bandsL: Dx9dBand[];
  bandsR: Dx9dBand[];
}

/** Preamp values for the levels the invented configs use (official table). */
const PREAMP = { "0": 0x2000000, "-2.5": 0x17ff21b, "-4": 0x1430ccb } as const;

/** Invented: the flat bands of the simulated configs are spread over the range (a real device's empty band sits at 632 Hz). */
const FLAT_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 12000, 16000];

function config(name: string, preamp: number, shaped: Partial<Record<number, Dx9dBand>>, bandCount = 11): Dx9dConfig {
  const bands = FLAT_FREQS.map((freq, i): Dx9dBand => shaped[i] ?? { enabled: false, type: 1, gain: 0, freq, q: 7070 });
  return { name, bandCount, preampL: preamp, preampR: preamp, enabledL: true, enabledR: true, bandsL: bands, bandsR: bands.map((b) => ({ ...b })) };
}

/** The 78 words of a config (official layout: name and band count, switches and preamps, 11 + 11 bands, 4 zeros). */
function configWords(c: Dx9dConfig): number[] {
  const head = new Uint8Array(16);
  head.set(new TextEncoder().encode(c.name).slice(0, 15));
  head[15] = c.bandCount;
  const view = new DataView(head.buffer);
  const words = [0, 4, 8, 12].map((i) => view.getUint32(i, true));
  words.push(Number(c.enabledL), c.preampL, Number(c.enabledR), c.preampR);
  for (const bands of [c.bandsL, c.bandsR]) {
    for (const b of bands) words.push((Number(b.enabled) | (b.type << 8) | ((b.gain & 0xff) << 16)) >>> 0, b.freq, b.q);
  }
  return [...words, 0, 0, 0, 0];
}

/** A config from its words (the official parser's layout). */
function parseConfig(words: number[]): Dx9dConfig {
  const head = new Uint8Array(16);
  const view = new DataView(head.buffer);
  words.slice(0, 4).forEach((w, i) => view.setUint32(4 * i, w, true));
  const end = head.subarray(0, 15).indexOf(0);
  const band = (at: number): Dx9dBand => ({
    enabled: (words[at] & 0xff) === 1,
    type: (words[at] >> 8) & 0xff,
    gain: ((words[at] >> 16) << 24) >> 24,
    freq: words[at + 1],
    q: words[at + 2],
  });
  return {
    name: new TextDecoder().decode(head.subarray(0, end < 0 ? 15 : end)),
    bandCount: head[15] || 11,
    enabledL: (words[4] & 0xff) === 1,
    preampL: words[5],
    enabledR: (words[6] & 0xff) === 1,
    preampR: words[7],
    bandsL: Array.from({ length: 11 }, (_, i) => band(8 + 3 * i)),
    bandsR: Array.from({ length: 11 }, (_, i) => band(41 + 3 * i)),
  };
}

/** The bytes of a name in `0x110D` words: least significant first in each word. */
function nameFromWords(words: number[]): string {
  const bytes = words.flatMap((w) => [w & 0xff, (w >>> 8) & 0xff, (w >>> 16) & 0xff, (w >>> 24) & 0xff]);
  const end = bytes.indexOf(0);
  return String.fromCharCode(...(end < 0 ? bytes : bytes.slice(0, end)));
}

export class MockDx9DiscreteLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 1;
  /** The settings block (56 words). Invented values. */
  readonly words: number[] = (() => {
    const w = Array<number>(56).fill(0);
    w[0] = 1; // on
    w[9] = 60; // volume −30 dB in 0.5 dB steps
    w[11] = 0; // input USB
    w[12] = 3; // all headphone outputs
    w[13] = 0; // low gain
    w[14] = 0; // home screen Normal
    w[15] = 0; // theme Aurora
    w[16] = 0; // power trigger: signal
    w[17] = 0; // balance centre
    w[19] = 0; // preamp
    w[20] = 1; // Bluetooth on
    w[21] = 1; // aptX
    w[22] = 1; // remote on
    w[23] = 1; // knob: input select
    w[24] = 1; // UAC 2.0
    w[25] = 1; // medium brightness
    w[26] = 0; // English
    w[27] = 2; // 48 kHz (sample rate number)
    w[28] = 0; // automatic input switching
    w[30] = 0xff; // every input in the rotation
    w[31] = 0x0f; // the official default output options
    w[34] = 1; // volume memory follows the output
    w[35] = 1; // PEQ memory follows the output
    w[39] = 1; // VU bar: all on
    w[40] = 2; // button A: output select
    w[41] = 7; // button B: on/off trigger
    w[42] = 2; // crossfeed off
    w[45] = 0x102; // XMOS 1.02
    w[46] = 0x46; // MCU firmware 0.46
    w[47] = 0x100; // Bluetooth 1.00
    w[51] = 1; // ambient light medium
    w[54] = 1; // PEQ on
    w[55] = 1; // EQ2
    return w;
  })();
  /** Invented configs. */
  readonly configs: Dx9dConfig[] = [
    config("devconfig1", PREAMP["0"], {}),
    config("Bass Boost", PREAMP["-4"], {
      0: { enabled: true, type: 4, gain: 40, freq: 105, q: 7070 },
      1: { enabled: true, type: 1, gain: -15, freq: 250, q: 10000 },
      6: { enabled: true, type: 1, gain: 15, freq: 3000, q: 14000 },
      9: { enabled: true, type: 5, gain: 20, freq: 10000, q: 7070 },
    }),
    config("Vocal", PREAMP["-2.5"], { 3: { enabled: true, type: 1, gain: 25, freq: 2500, q: 12000 } }, 6),
  ];
  /** Scenes C1 and C2: the scene words saved with `0x7135`/`0x7136` (invented: C1 holds the starting state). */
  readonly scenes: (number[] | null)[] = [SCENE_WORDS.map((w) => this.words[w]), null];
  heartbeats = 0;
  sessionEnded = false;
  /** Every write frame received: command and value. */
  readonly writes: [number, number][] = [];
  /** Whether it is on USB: a UAC switch makes it drop off and come back `backAfterMs` later (assumed). */
  present = true;
  backAfterMs = 2000;
  /** Ms after a scene recall until it sends its settings (assumed), which ends the official app's wait. */
  recallSettleMs = 1500;
  private listeners = new Set<InputListener>();
  private readonly presence = new Set<(present: boolean) => void>();
  /** A rename (`0x110C`, `0x110D`) or a new config (`0x110B`) on its way. */
  private incoming: { slot: number; words: number[] } | null = null;

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== 0) throw new Error("TOPPING devices use unnumbered reports");
    if (!this.present) throw new Error("device is disconnected");
    this.sent.push(data.slice());
    const frame = parseDx9dFrame(data);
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

  private reply(cmd: number, data: number, total = 1, cur = 0): void {
    const bytes = Uint8Array.from(frameBytes({ type: READ_ACK, total, cur, cmd, data: data >>> 0 }));
    for (const listener of this.listeners) listener(0, bytes);
  }

  /** A multi-frame value, numbered from 0. */
  private replyWords(cmd: number, words: readonly number[]): void {
    words.forEach((word, i) => this.reply(cmd, word >>> 0, words.length, i));
  }

  private get current(): Dx9dConfig {
    return this.configs[this.words[55]];
  }

  private handle(f: Dx9dFrame): void {
    if (f.type === WRITE_NACK) this.writes.push([f.cmd, f.data]);
    switch (f.cmd) {
      case DX9D.getSettings:
        if (f.type === READ_NACK) this.replyWords(DX9D.getSettings, this.words);
        return;
      case DX9D.getSampling:
        this.reply(DX9D.getSampling, this.words[0] ? this.words[27] : 0);
        return;
      case DX9D.agreementConfig:
        if (f.data === 1) this.upload();
        return;
      case DX9D.heartbeat:
        this.heartbeats++;
        return;
      case DX9D.shutdownState:
        this.sessionEnded = true;
        return;
      case DX9D.powerOn:
        this.words[0] = f.data ? 1 : 0;
        // Assumed: it reports its new power state.
        this.reply(DX9D.powerOn, this.words[0]);
        return;
      case DX9D.volume:
        this.words[9] = f.data;
        return;
      case DX9D.volumeStep:
        // Assumed: it keeps the volume in dB, counting it in the new step.
        if (f.data !== this.words[32]) this.words[9] = f.data ? Math.round(this.words[9] / 2) : this.words[9] * 2;
        this.words[32] = f.data;
        return;
      case DX9D.peqState:
        this.words[54] = f.data;
        return;
      case DX9D.switchMcuConfig:
        if (f.data < this.configs.length) this.words[55] = f.data;
        return;
      case DX9D.mcuEqCurrentConfig:
        if (f.type === READ_NACK) this.reply(DX9D.mcuEqCurrentConfig, this.words[55], 1, 1);
        return;
      case DX9D.mcuEqEnableState:
        if (f.type === READ_NACK) this.reply(DX9D.mcuEqEnableState, this.words[54], 1, 1);
        return;
      case DX9D.uacMode:
        if (f.data !== this.words[24]) this.dropOff();
        this.words[24] = f.data;
        return;
      case DX9D.saveC1:
      case DX9D.saveC2:
        this.scenes[f.cmd === DX9D.saveC1 ? 0 : 1] = SCENE_WORDS.map((w) => this.words[w]);
        return;
      case DX9D.callC1:
      case DX9D.callC2: {
        const scene = this.scenes[f.cmd === DX9D.callC1 ? 0 : 1];
        if (scene) SCENE_WORDS.forEach((w, i) => (this.words[w] = scene[i]));
        // Assumed: it sends its settings a moment after a recall, which ends the official app's wait.
        setTimeout(() => this.replyWords(DX9D.getSettings, this.words), this.recallSettleMs);
        return;
      }
      case DX9D.downloadSingleConfig:
        if (f.cur === 0) this.incoming = { slot: this.configs.length, words: [] };
        this.incoming?.words.push(f.data);
        if (this.incoming && f.cur === 73 && this.configs.length < 10) {
          this.configs.push(parseConfig([...this.incoming.words, 0, 0, 0, 0]));
          this.incoming = null;
        }
        return;
      case DX9D.renameConfigIndex:
        this.incoming = { slot: f.data, words: [] };
        return;
      case DX9D.renameConfigName:
        this.incoming?.words.push(f.data);
        if (this.incoming && f.cur === 3 && this.configs[this.incoming.slot]) {
          this.configs[this.incoming.slot].name = nameFromWords(this.incoming.words);
          this.incoming = null;
        }
        return;
    }
    if (f.cmd >= 0x9c01 && f.cmd <= 0x9c04) {
      const c = this.current;
      if (f.cmd === 0x9c01) c.preampL = f.data;
      else if (f.cmd === 0x9c02) c.enabledL = f.data === 1;
      else if (f.cmd === 0x9c03) c.preampR = f.data;
      else c.enabledR = f.data === 1;
      return;
    }
    if (f.cmd >= 0x9101 && f.cmd <= 0x9b0a && f.type === WRITE_NACK) {
      const band = ((f.cmd >> 8) & 0x0f) - 1;
      const param = f.cmd & 0xff;
      const b = (param <= 5 ? this.current.bandsL : this.current.bandsR)[band];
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
    const word = FIELDS[f.cmd];
    if (word !== undefined && f.type === WRITE_NACK) this.words[word] = f.data;
  }

  /** The PEQ config upload as the official DX9 Discrete collector reads it: the count, a second header word, then 78 frames per config. */
  private upload(): void {
    this.reply(DX9D.upload, this.configs.length, 2, 0);
    this.reply(DX9D.upload, 0, 2, 1);
    for (const c of this.configs) this.replyWords(DX9D.upload, configWords(c));
  }

  /** Drops off USB 300 ms later and comes back `backAfterMs` after that (assumed: the official app expects a UAC switch to re-enumerate the D900). */
  private dropOff(): void {
    setTimeout(() => {
      this.present = false;
      for (const listener of this.presence) listener(false);
      setTimeout(() => {
        this.present = true;
        for (const listener of this.presence) listener(true);
      }, this.backAfterMs);
    }, 300);
  }
}
