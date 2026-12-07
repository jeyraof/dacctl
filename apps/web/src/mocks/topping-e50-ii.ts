import type { HidLink, InputListener } from "../link.ts";

// TOPPING E50 II (docs/protocols/topping/e50-ii.md). Self-contained: its own frames, config codec and device state.

const READ_NACK = 0x10;
const READ_ACK = 0x11;
const WRITE_NACK = 0x20;

/** Commands (the official constant table; `0x71xx` are this model's own). */
export const E50II = {
  connectState: 0x1101,
  upload: 0x1106,
  downloadSingleConfig: 0x110b,
  renameConfigIndex: 0x110c,
  renameConfigName: 0x110d,
  switchMcuConfig: 0x110e,
  agreementConfig: 0x1120,
  mcuEqEnableState: 0x1204,
  mcuEqCurrentConfig: 0x1206,
  power: 0x7101,
  volume: 0x7102,
  mute: 0x7103,
  input: 0x7104,
  output: 0x7105,
  uacMode: 0x7109,
  screenBrightness: 0x710a,
  getSettings: 0x710c,
  pcmFilter: 0x710d,
  lineMode: 0x710e,
  getSampling: 0x710f,
  callC1: 0x7111,
  callC2: 0x7112,
  clearBluetoothPairing: 0x7114,
  adatChannel: 0x7116,
  executeKey: 0x7126,
  executeKeyDouble: 0x7127,
  saveC1: 0x712e,
  saveC2: 0x712f,
  bluetoothState: 0x7131,
  peqPreviewState: 0x7133,
  systemStatus: 0x7134,
  screenState: 0x7135,
  heartbeat: 0x7136,
  shutdownState: 0x1111,
} as const;

/** The settings block word each single-value command writes (official parser and writers). */
export const E50II_WORDS: Readonly<Record<number, number>> = {
  0x7101: 0, // power
  0x7102: 9, // volume
  0x7103: 10, // mute
  0x7104: 11, // input
  0x7105: 12, // output
  0x7113: 15, // Bluetooth mode
  0x7107: 16, // aptX Adaptive
  0x7108: 18, // remote
  0x7109: 19, // UAC mode
  0x710a: 20, // screen brightness
  0x7115: 21, // ADAT rate
  0x7116: 22, // ADAT channel
  0x710d: 23, // PCM filter
  0x711a: 24, // DSD filter
  0x710e: 25, // decode mode
  0x711d: 26, // auto standby
  0x7117: 29, // output level
  0x7118: 33, // balance
  0x7119: 34, // polarity
  0x711b: 35, // auto screen-off
  0x711c: 36, // resident display
  0x711e: 37, // remote left/right
  0x711f: 38, // remote mute
  0x7124: 39, // SEL single
  0x7125: 40, // SEL double
  0x7120: 41, // remote C1
  0x7121: 42, // remote C2
  0x7128: 43, // input cycle range
  0x7129: 44, // brightness cycle range
  0x712a: 45, // PCM filter cycle range
  0x712b: 46, // DSD filter cycle range
  0x712c: 47, // PEQ cycle range
  0x712d: 48, // output cycle range
};

/** What a scene stores (the official simulator's list): every word but mute, Bluetooth pairing, remote and SEL keys. */
const SCENE_WORDS = [9, 11, 12, 15, 16, 19, 20, 21, 22, 23, 24, 25, 26, 28, 29, 33, 34, 35, 36];

export interface E50IiFrame {
  type: number;
  total: number;
  cur: number;
  cmd: number;
  data: number;
}

/** A frame in the shifted layout: `22 33 type total cur cmd data 00 00 66 77 00` (no CRC, as the official app). */
export function e50IiFrame({ type, total, cur, cmd, data }: E50IiFrame): number[] {
  return [0x22, 0x33, type, total, cur, (cmd >> 8) & 0xff, cmd & 0xff, (data >>> 24) & 0xff, (data >>> 16) & 0xff, (data >>> 8) & 0xff, data & 0xff, 0, 0, 0x66, 0x77, 0];
}

/** The frame in a report in the shifted layout, or `undefined`. */
export function parseE50IiFrame(bytes: ArrayLike<number>): E50IiFrame | undefined {
  if (bytes.length < 15 || bytes[0] !== 0x22 || bytes[1] !== 0x33 || bytes[13] !== 0x66 || bytes[14] !== 0x77) return undefined;
  const data = ((bytes[7] << 24) | (bytes[8] << 16) | (bytes[9] << 8) | bytes[10]) >>> 0;
  return { type: bytes[2], total: bytes[3], cur: bytes[4], cmd: (bytes[5] << 8) | bytes[6], data };
}

/** One band of one channel, as the device stores it. */
export interface E50IiBand {
  enabled: boolean;
  /** 1 peaking, 2 low pass, 3 high pass, 4 low shelf, 5 high shelf. */
  type: number;
  /** Tenths of a dB. */
  gain: number;
  freq: number;
  /** Q × 10000. */
  q: number;
}

export interface E50IiConfig {
  name: string;
  preampL: number;
  preampR: number;
  enabledL: boolean;
  enabledR: boolean;
  bandsL: E50IiBand[];
  bandsR: E50IiBand[];
}

/** Preamp values for 0 dB and the levels the invented configs use (official table). */
const PREAMP = { "0": 0x2000000, "-2.5": 0x17ff21b, "-4": 0x1430ccb } as const;

/** Invented: the flat bands of the simulated configs are spread over the range (a real device's empty band sits at 632 Hz). */
const FLAT_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 12000, 16000];

function config(name: string, preamp: number, shaped: Partial<Record<number, E50IiBand>>): E50IiConfig {
  const bands = FLAT_FREQS.map((freq, i): E50IiBand => shaped[i] ?? { enabled: false, type: 1, gain: 0, freq, q: 7070 });
  return { name, preampL: preamp, preampR: preamp, enabledL: true, enabledR: true, bandsL: bands, bandsR: bands.map((b) => ({ ...b })) };
}

/** The 78 words of a config (official layout: name and band count, flags and preamps, 11 + 11 bands, 4 zeros). */
function configWords(c: E50IiConfig): number[] {
  const head = new Uint8Array(16);
  head.set(new TextEncoder().encode(c.name).slice(0, 15));
  head[15] = 11;
  const view = new DataView(head.buffer);
  const words = [0, 4, 8, 12].map((i) => view.getUint32(i, true));
  words.push(Number(c.enabledL), c.preampL, Number(c.enabledR), c.preampR);
  for (const bands of [c.bandsL, c.bandsR]) {
    for (const b of bands) words.push((Number(b.enabled) | (b.type << 8) | ((b.gain & 0xff) << 16)) >>> 0, b.freq, b.q);
  }
  return [...words, 0, 0, 0, 0];
}

/** A config from its words (the first 74 at least), as the device would store a new one. */
function configFromWords(words: number[]): E50IiConfig {
  const head = new Uint8Array(new Uint32Array(words.slice(0, 4)).buffer);
  const end = head.indexOf(0);
  const name = String.fromCharCode(...head.slice(0, Math.min(15, end < 0 ? 15 : end)));
  const bands = (from: number) =>
    Array.from({ length: 11 }, (_, i): E50IiBand => {
      const [flags, freq, q] = words.slice(from + 3 * i, from + 3 * i + 3);
      return { enabled: (flags & 0xff) === 1, type: (flags >> 8) & 0xff, gain: ((flags >> 16) << 24) >> 24, freq, q };
    });
  return { name, enabledL: words[4] === 1, preampL: words[5], enabledR: words[6] === 1, preampR: words[7], bandsL: bands(8), bandsR: bands(41) };
}

/** Bytes of a word, least significant first: how names are packed. */
const wordBytes = (w: number) => [w & 0xff, (w >>> 8) & 0xff, (w >>> 16) & 0xff, (w >>> 24) & 0xff];

/**
 * Simulated TOPPING E50 II. It answers the reads in docs/protocols/topping/e50-ii.md in the layouts the official app
 * parses and applies the writes dacctl sends. Its settings and PEQ configs are invented; so is what it does beyond the
 * official parsers (no real E50 II has been seen), each an assumption the official app's waits suggest:
 * - it echoes a setting write once, with the same command and value, numbered 0 (the official controller waits for
 *   that echo);
 * - it answers the settings read with its 49 frames, then its system status and screen state (the official app waits
 *   for both after that read);
 * - it answers the preview state read with its 3 frames, and a `0x110E` write with its value;
 * - a SEL press runs the action assigned to it and reports what changed; a scene recall reports the scene's values;
 * - a UAC mode switch, and a scene recall that changes the UAC mode, make it drop off USB 37 ms later and come back
 *   `backAfterMs` later (`onPresence`), as the official app expects (it reconnects for up to 45 s).
 */
export class MockE50IiLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 1;
  /** The settings block (49 words). Invented values; MCU firmware V1.56. */
  readonly words: number[] = (() => {
    const w = Array<number>(49).fill(0);
    w[0] = 1; // on
    w[1] = 0x2030_3545; // "E50 II" (invented)
    w[2] = 0x0000_4949;
    w[9] = 60; // volume −30 dB
    w[11] = 0; // input USB
    w[12] = 2; // RCA + TRS
    w[13] = 1; // PEQ on
    w[14] = 1; // config EQ2
    w[15] = 0; // Bluetooth on
    w[16] = 1; // aptX Adaptive
    w[18] = 1; // remote on
    w[19] = 0; // UAC 2.0
    w[20] = 1; // medium brightness
    w[21] = 0; // AdA1
    w[23] = 0; // F-1
    w[24] = 0; // DSD F-1
    w[26] = 10; // auto standby 10 min
    w[27] = 6; // 192 kHz PCM
    w[28] = 2; // PEQ on, EQ2
    w[29] = 0; // low output level
    w[30] = 0x0123; // XMOS version (invented)
    w[31] = 0x0156; // MCU V1.56
    w[35] = 10; // auto screen-off 10 s
    w[37] = 0; // remote arrows: input / output
    w[38] = 1; // remote mute: adaptive
    w[39] = 0; // SEL once: switch input
    w[40] = 11; // SEL twice: display off
    w[41] = 5; // remote C1: scene C1
    w[42] = 6; // remote C2: scene C2
    w[43] = 15; // cycle ranges: every item
    w[44] = 7;
    w[45] = 63;
    w[46] = 3;
    w[47] = 15;
    w[48] = 7;
    return w;
  })();
  /** Invented configs; the 11th band (not shown for the E50 II) is off. */
  readonly configs: E50IiConfig[] = [
    config("devconfig1", PREAMP["0"], {}),
    config("Speakers", PREAMP["-4"], {
      0: { enabled: true, type: 1, gain: 40, freq: 60, q: 7070 },
      3: { enabled: true, type: 1, gain: -30, freq: 250, q: 14000 },
      8: { enabled: true, type: 1, gain: 15, freq: 8000, q: 10000 },
    }),
    config("Headphones", PREAMP["-2.5"], { 6: { enabled: true, type: 1, gain: 25, freq: 2500, q: 12000 } }),
  ];
  /** The PEQ preview state's 3 words: none, no slot before (the official app's "off"). */
  preview = [0x0000ff00, 0, 0];
  /** Whether it sends its system status and screen state after the settings block. */
  status = true;
  /** Whether it answers the settings read. */
  answersSettings = true;
  /** Commands whose writes it applies without echoing them (the official app then reads the settings again). */
  readonly silent = new Set<number>();
  /** `0x7134`: its own settings menu is open. */
  menuOpen = false;
  /** `0x7135`: its screen is off. */
  screenOff = false;
  /** Scenes C1 and C2: the words they store, once saved (invented: C1 holds the initial state). */
  readonly scenes: (Map<number, number> | null)[] = [null, null];
  heartbeats = 0;
  /** Every write frame received: command and value. */
  readonly writes: [number, number][] = [];
  /** Whether it is on USB. */
  present = true;
  /** Ms it stays off USB after a UAC switch (invented). */
  backAfterMs = 3000;
  private listeners = new Set<InputListener>();
  private readonly presence = new Set<(present: boolean) => void>();
  /** A rename or a new config on its way: its slot and words. */
  private incoming: { slot: number; words: number[] } | null = null;

  constructor() {
    this.scenes[0] = new Map(SCENE_WORDS.map((w) => [w, this.words[w]]));
  }

  get current(): number {
    return this.words[14];
  }

  /** A device off USB takes nothing, as WebHID refuses to send to one. */
  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (reportId !== 0) throw new Error("TOPPING devices use unnumbered reports");
    if (!this.present) throw new Error("device is disconnected");
    this.sent.push(data.slice());
    const frame = parseE50IiFrame(data);
    if (frame) setTimeout(() => this.present && this.handle(frame), this.latencyMs);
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

  /** Sends one device frame (protocol type `11`, assumed; numbered 0). */
  private reply(cmd: number, data: number, total = 1, cur = 0): void {
    const bytes = Uint8Array.from(e50IiFrame({ type: READ_ACK, total, cur, cmd, data: data >>> 0 }));
    for (const listener of this.listeners) listener(0, bytes);
  }

  /** Sends a multi-frame value, numbered from 0. */
  private replyWords(cmd: number, words: readonly number[]): void {
    words.forEach((word, i) => this.reply(cmd, word >>> 0, words.length, i));
  }

  /** Sends what a single-value command now holds, as the device reports a change. */
  private report(cmd: number): void {
    const word = E50II_WORDS[cmd];
    if (word !== undefined) this.reply(cmd, this.words[word]);
  }

  /** Drops off USB 37 ms after a change that re-enumerates it and comes back `backAfterMs` later. */
  private dropOff(): void {
    setTimeout(() => {
      this.present = false;
      for (const listener of this.presence) listener(false);
      setTimeout(() => {
        this.present = true;
        for (const listener of this.presence) listener(true);
      }, this.backAfterMs);
    }, 37);
  }

  /** The PEQ config upload: count, index in use, then 78 frames per config. */
  private upload(): void {
    this.reply(E50II.upload, this.configs.length, 2, 0);
    this.reply(E50II.upload, this.current, 2, 1);
    for (const c of this.configs) this.replyWords(E50II.upload, configWords(c));
  }

  /** Selects a PEQ config (−1 off), as `0x110E` does. */
  private selectPeq(data: number): void {
    if (data === 0xffffffff) {
      this.words[28] = 0;
      this.words[13] = 0;
    } else if (data < this.configs.length) {
      this.words[14] = data;
      this.words[28] = data + 1;
      this.words[13] = 1;
    }
  }

  /** Recalls a scene: its words, reported; a different UAC mode re-enumerates the device. */
  private recall(scene: number): void {
    const saved = this.scenes[scene];
    if (!saved) return;
    const uac = this.words[19];
    for (const [word, value] of saved) this.words[word] = value;
    if (this.words[19] !== uac) {
      this.dropOff();
      return;
    }
    for (const [cmd, word] of Object.entries(E50II_WORDS)) if (saved.has(word)) this.reply(Number(cmd), this.words[word]);
  }

  /** The next value in a cycle range, as the device's own keys go: values in order, with their mask bits. */
  private cycle(word: number, maskWord: number, bits: readonly [number, number][]): void {
    const at = bits.findIndex(([value]) => value === this.words[word]);
    for (let step = 1; step <= bits.length; step++) {
      const [value, bit] = bits[(at + step) % bits.length];
      if (this.words[maskWord] & bit) {
        this.words[word] = value;
        return;
      }
    }
  }

  /** Runs a SEL action (the official list's numbers) and reports what changed. */
  private runAction(action: number): void {
    const changed = (cmd: number) => this.report(cmd);
    switch (action) {
      case 0: // input: USB, BT, OPT, COAX
        this.cycle(11, 43, [[0, 1], [3, 8], [1, 4], [2, 2]]);
        return changed(E50II.input);
      case 1: // brightness
        this.cycle(20, 44, [[0, 1], [1, 2], [2, 4]]);
        return changed(E50II.screenBrightness);
      case 2: // PCM filter
        this.cycle(23, 45, [0, 1, 2, 3, 4, 5].map((v): [number, number] => [v, 1 << v]));
        return changed(E50II.pcmFilter);
      case 3: // output
        this.cycle(12, 48, [[0, 1], [1, 2], [2, 4]]);
        return changed(E50II.output);
      case 4: {
        // PEQ: off, EQ1–EQ3
        const at = this.words[28];
        for (let step = 1; step <= 4; step++) {
          const next = (at + step) % 4;
          if (this.words[47] & (1 << next)) {
            this.selectPeq(next === 0 ? 0xffffffff : next - 1);
            this.reply(E50II.switchMcuConfig, next === 0 ? 0xffffffff : next - 1);
            return;
          }
        }
        return;
      }
      case 5:
      case 6:
        return this.recall(action - 5);
      case 7:
        return this.recall(0);
      case 8:
        this.words[36] ^= 1;
        return changed(0x711c);
      case 9:
        this.words[34] ^= 1;
        return changed(0x7119);
      case 10:
        this.words[22] = (this.words[22] + 1) % ([4, 2, 1][this.words[21]] ?? 4);
        return changed(E50II.adatChannel);
      case 11:
        this.screenOff = true;
        return this.reply(E50II.screenState, 1);
      case 12:
        this.words[10] ^= 1;
        return changed(E50II.mute);
      default: // media keys and "none": nothing the device reports
        return;
    }
  }

  private handle(f: E50IiFrame): void {
    if (f.type === WRITE_NACK) this.writes.push([f.cmd, f.data]);
    const current = this.configs[this.current];
    const echo = () => {
      if (!this.silent.has(f.cmd)) this.reply(f.cmd, f.data);
    };
    switch (f.cmd) {
      case E50II.mcuEqEnableState:
        if (f.type === READ_NACK) this.reply(E50II.mcuEqEnableState, this.words[13] & 1);
        return;
      case E50II.getSettings:
        if (f.type !== READ_NACK || !this.answersSettings) return;
        this.replyWords(E50II.getSettings, this.words);
        if (this.status) {
          this.reply(E50II.systemStatus, Number(this.menuOpen));
          this.reply(E50II.screenState, Number(this.screenOff));
        }
        return;
      case E50II.upload:
        if (f.type === READ_NACK) this.upload();
        return;
      case E50II.peqPreviewState:
        if (f.type === READ_NACK) this.replyWords(E50II.peqPreviewState, this.preview);
        return;
      case E50II.heartbeat:
        this.heartbeats++;
        return;
      case E50II.switchMcuConfig:
        this.selectPeq(f.data);
        return echo();
      case E50II.renameConfigIndex:
        this.incoming = { slot: f.data, words: [] };
        return;
      case E50II.renameConfigName:
        if (this.incoming && f.total === 4 && f.cur === this.incoming.words.length) this.incoming.words.push(f.data);
        if (this.incoming?.words.length === 4 && this.configs[this.incoming.slot]) {
          const bytes = this.incoming.words.flatMap(wordBytes);
          const end = bytes.indexOf(0);
          this.configs[this.incoming.slot].name = String.fromCharCode(...bytes.slice(0, end < 0 ? 16 : end));
          this.incoming = null;
        }
        return;
      case E50II.downloadSingleConfig:
        if (f.cur === 0) this.incoming = { slot: this.configs.length, words: [] };
        if (this.incoming && f.cur === this.incoming.words.length) this.incoming.words.push(f.data);
        if (this.incoming?.words.length === f.total && this.configs.length < 3) {
          this.configs.push(configFromWords(this.incoming.words));
          this.incoming = null;
        }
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
      // Sent without waiting by the official app: no echo; the device re-enumerates.
      case E50II.uacMode:
        if (this.words[19] !== f.data) this.dropOff();
        this.words[19] = f.data;
        return;
      case E50II.callC1:
      case E50II.callC2:
        echo();
        return this.recall(f.cmd - E50II.callC1);
      case E50II.saveC1:
      case E50II.saveC2:
        this.scenes[f.cmd - E50II.saveC1] = new Map(SCENE_WORDS.map((w) => [w, this.words[w]]));
        return echo();
      case E50II.executeKey:
      case E50II.executeKeyDouble:
        echo();
        // A touch first wakes a dark screen.
        if (this.screenOff) {
          this.screenOff = false;
          return this.reply(E50II.screenState, 0);
        }
        return this.runAction(this.words[f.cmd === E50II.executeKey ? 39 : 40]);
      case E50II.clearBluetoothPairing:
        echo();
        this.words[17] = 0;
        return this.reply(E50II.bluetoothState, 0);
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
    const word = E50II_WORDS[f.cmd];
    if (word !== undefined && f.type === WRITE_NACK) {
      this.words[word] = f.data;
      // The high output level keeps DSD filter F-1 (as the official app shows it).
      if (f.cmd === 0x7117 && f.data === 1) this.words[24] = 0;
      echo();
    }
  }
}
