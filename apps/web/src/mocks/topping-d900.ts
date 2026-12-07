import type { HidLink, InputListener } from "../link.ts";

// TOPPING D900 (docs/protocols/topping/d900.md). Self-contained, with its own frame helpers, so that it stays apart
// from the other TOPPING simulators (`topping.ts`).

/** Protocol types: the official app writes with `20`; replies are sent with `11` (assumed). */
const WRITE_NACK = 0x20;
const READ_ACK = 0x11;

const CMD = {
  connectState: 0x1101,
  upload: 0x1106,
  downloadSingleConfig: 0x110b,
  renameIndex: 0x110c,
  renameName: 0x110d,
  switchConfig: 0x110e,
  shutdown: 0x1111,
  eqUi: 0x1112,
  agreement: 0x1120,
  currentConfig: 0x1206,
  power: 0x7101,
  uac: 0x7109,
  getSettings: 0x710c,
  callC1: 0x7111,
  callC2: 0x7112,
  usbSelect: 0x7127,
  serial: 0x7133,
  heartbeat: 0x7134,
  saveC1: 0x7135,
  saveC2: 0x7136,
  getScreenState: 0x7140,
  screenState: 0x7141,
  capabilities: 0x7144,
  result: 0x7145,
  peqIndex: 0x7149,
} as const;

/** The settings block word each command's value goes to (official table, module 16004 `C`). */
const WORD_OF: Readonly<Record<number, number>> = {
  0x7101: 0, // power
  0x7102: 9, // volume
  0x7103: 10, // mute
  0x7104: 11, // input
  0x7105: 12, // output
  0x7117: 13, // output level
  0x7113: 14, // home screen
  0x7114: 15, // theme
  0x7115: 16, // power trigger
  0x7116: 17, // balance
  0x7127: 18, // USB select
  0x7109: 19, // UAC
  0x7106: 20, // Bluetooth
  0x7107: 21, // aptX
  0x7108: 22, // remote
  0x7118: 23, // knob press
  0x710a: 24, // screen brightness
  0x7119: 25, // language
  0x710f: 26, // sample rate
  0x711a: 27, // input switching mode
  0x711b: 28, // input options
  0x711c: 29, // output options
  0x711e: 30, // volume step
  0x711d: 31, // polarity
  0x7121: 32, // volume memory
  0x7122: 33, // PEQ memory
  0x7129: 34, // crossfeed memory
  0x7128: 35, // IIS phase
  0x712a: 36, // IIS DSD channel
  0x713b: 37, // DSD mute
  0x711f: 38, // VU 0 dB level
  0x7120: 39, // level meter
  0x713a: 40, // VU style
  0x7123: 41, // button A
  0x7124: 42, // button B
  0x712b: 43, // crossfeed kind
  0x712c: 44, // convolution room
  0x712d: 45, // simple variant
  0x713c: 46, // DSD bypass
  0x7132: 47, // PEQ switch
  0x7149: 48, // PEQ config
};

interface Frame {
  type: number;
  total: number;
  cur: number;
  cmd: number;
  data: number;
}

/** A frame in the shifted layout of `152A:8750`: `22 33 type total cur cmd data 00 00 66 77 00`. */
function d900Frame({ type, total, cur, cmd, data }: Frame): number[] {
  return [0x22, 0x33, type, total, cur, (cmd >> 8) & 0xff, cmd & 0xff, (data >>> 24) & 0xff, (data >>> 16) & 0xff, (data >>> 8) & 0xff, data & 0xff, 0, 0, 0x66, 0x77, 0];
}

function parseFrame(bytes: ArrayLike<number>): Frame | undefined {
  if (bytes.length < 15 || bytes[0] !== 0x22 || bytes[1] !== 0x33 || bytes[13] !== 0x66 || bytes[14] !== 0x77) return undefined;
  const data = ((bytes[7] << 24) | (bytes[8] << 16) | (bytes[9] << 8) | bytes[10]) >>> 0;
  return { type: bytes[2], total: bytes[3], cur: bytes[4], cmd: (bytes[5] << 8) | bytes[6], data };
}

/** One band of one channel, as the D900 stores it. */
export interface D900Band {
  enabled: boolean;
  /** 1 peaking, 2 low pass, 3 high pass, 4 low shelf, 5 high shelf. */
  type: number;
  /** Tenths of a dB. */
  gain: number;
  freq: number;
  /** Q × 10000. */
  q: number;
}

export interface D900Config {
  name: string;
  preampL: number;
  preampR: number;
  enabledL: boolean;
  enabledR: boolean;
  /** 10 bands shown, and a hidden 11th. */
  bandsL: D900Band[];
  bandsR: D900Band[];
}

/** The D900's preamp value: round(2^25 · 10^(dB/20)), its own formula. */
export function d900Preamp(db: number): number {
  return Math.round(10 ** (db / 20) * 0x2000000);
}

/** Invented: the flat bands of the simulated configs are spread over the range (the official empty band sits at 632 Hz). */
const FLAT_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 12000, 16000];

/** A config of 10 bands shown and a hidden 11th per channel (all values invented). */
function d900Config(name: string, preampDb: number, shaped: Partial<Record<number, D900Band>>): D900Config {
  const bands = FLAT_FREQS.map((freq, i): D900Band => shaped[i] ?? { enabled: false, type: 1, gain: 0, freq, q: 7070 });
  bands[10] = { enabled: false, type: 1, gain: 0, freq: 632, q: 7070 };
  const preamp = d900Preamp(preampDb);
  return { name, preampL: preamp, preampR: preamp, enabledL: true, enabledR: true, bandsL: bands, bandsR: bands.map((b) => ({ ...b })) };
}

/** The 78 words of a config (official layout: name and band count, flags and preamps, 11 + 11 bands, 4 zeros). */
function configWords(c: D900Config): number[] {
  const head = new Uint8Array(16);
  head.set(new TextEncoder().encode(c.name).slice(0, 15));
  head[15] = 10;
  const view = new DataView(head.buffer);
  const words = [0, 4, 8, 12].map((i) => view.getUint32(i, true));
  words.push(Number(c.enabledL), c.preampL, Number(c.enabledR), c.preampR);
  for (const bands of [c.bandsL, c.bandsR]) {
    for (const b of bands) words.push((Number(b.enabled) | (b.type << 8) | ((b.gain & 0xff) << 16)) >>> 0, b.freq, b.q);
  }
  return [...words, 0, 0, 0, 0];
}

/** A config from the 74 words of `0x110B` (the official create). */
function parseConfig(words: number[]): D900Config {
  const head = new Uint8Array(16);
  const view = new DataView(head.buffer);
  words.slice(0, 4).forEach((w, i) => view.setUint32(4 * i, w, true));
  const end = head.indexOf(0);
  const name = new TextDecoder().decode(head.slice(0, end < 0 || end > 15 ? 15 : end));
  const band = (at: number): D900Band => ({
    enabled: (words[at] & 0xff) === 1,
    type: (words[at] >> 8) & 0xff,
    gain: ((words[at] >> 16) & 0xff) << 24 >> 24,
    freq: words[at + 1],
    q: words[at + 2],
  });
  return {
    name,
    enabledL: (words[4] & 0xff) === 1,
    preampL: words[5],
    enabledR: (words[6] & 0xff) === 1,
    preampR: words[7],
    bandsL: Array.from({ length: 11 }, (_, i) => band(8 + 3 * i)),
    bandsR: Array.from({ length: 11 }, (_, i) => band(41 + 3 * i)),
  };
}

/** Text in words, least significant byte first, as the D900 sends its serial number. */
function textWords(text: string, count: number): number[] {
  const bytes = new Uint8Array(4 * count);
  bytes.set(new TextEncoder().encode(text).slice(0, 4 * count));
  const view = new DataView(bytes.buffer);
  return Array.from({ length: count }, (_, i) => view.getUint32(4 * i, true));
}

function wordsText(words: number[]): string {
  const bytes = new Uint8Array(4 * words.length);
  const view = new DataView(bytes.buffer);
  words.forEach((w, i) => view.setUint32(4 * i, w >>> 0, true));
  const end = bytes.indexOf(0);
  return new TextDecoder().decode(bytes.slice(0, end < 0 ? bytes.length : end));
}

/**
 * Simulated TOPPING D900. It answers the official D900 controller's reads in the layouts the official app parses
 * (the serial number, the capability block, the session announcement, the settings block, the PEQ read with its two
 * lead frames, the screen state), confirms every write with a result frame (`0x7145`: command, status, value), and
 * applies the PEQ writes, creates, renames, the L/R mask and scenes. Its settings, serial number and configs are
 * invented. Assumed, as the official app expects them and no real D900 has shown: it reports a selected config with
 * `0x7149`; a scene recall reports each changed value before its result; changing the UAC mode or the USB port drops
 * it off USB and brings it back working `backAfterMs` later (`onPresence`), as the official app's reconnect watch
 * expects; standby keeps it on USB. With `dump` it sends its settings as single frames for a while after the session
 * announcement before answering it, as a real DX1 II sends its state (docs/protocols/topping/hid.md).
 */
export class MockD900Link implements HidLink {
  readonly sent: Uint8Array[] = [];
  latencyMs = 1;
  /** The capability block the official app accepts ("D900 V2 control protocol"), with the screen state bit (18). */
  capabilities = [2, 255, 7, 10, 10, 30, 0x403f0, 0, 74, 78, 74, 10];
  /** "Not yet" answers to the session announcement before "ready". */
  busyConnects = 0;
  /** Single frames sent before the answer to the session announcement (0: none), `pollMs` apart. */
  dump = 0;
  pollMs = 4;
  /** The settings block (51 words). Invented values. */
  readonly words: number[] = (() => {
    const w = Array<number>(51).fill(0);
    w[0] = 1; // on
    w[9] = 138; // volume −30 dB
    w[11] = 0; // input USB
    w[12] = 2; // output: all
    w[13] = 1; // 5 V
    w[14] = 0; // home screen normal
    w[15] = 0; // theme Aurora
    w[16] = 2; // power trigger off
    w[17] = 0; // balance centre
    w[18] = 2; // USB select auto
    w[19] = 1; // UAC 2.0
    w[20] = 1; // Bluetooth on
    w[21] = 1; // aptX on
    w[22] = 1; // remote on
    w[23] = 0; // knob: mute
    w[24] = 1; // medium brightness
    w[25] = 0; // English
    w[26] = 2; // 48 kHz
    w[27] = 1; // input switching manual
    w[28] = 0xff; // every input offered
    w[29] = 7; // every output offered
    w[32] = 2; // volume memory: none
    w[33] = 2;
    w[34] = 2;
    w[37] = 2; // DSD mute off
    w[39] = 1; // level meter: all on
    w[41] = 6; // button A: PEQ select
    w[42] = 8; // button B: PEQ on/off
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
  readonly configs: D900Config[] = [
    d900Config("devconfig1", 0, {}),
    d900Config("Warm", -3, {
      0: { enabled: true, type: 4, gain: 30, freq: 105, q: 7070 },
      3: { enabled: true, type: 1, gain: -20, freq: 300, q: 14000 },
      7: { enabled: true, type: 1, gain: 15, freq: 4000, q: 10000 },
    }),
  ];
  /** The L/R mask: bit `n` set, config `n` is edited with separate channels. */
  eqUi = 0;
  screenOn = true;
  /** Invented serial number, in the official format (module 16004 `t`). */
  serial = "A-0554-SIMU-L4T0R-D900D-EMO00-00000-00000-00001";
  /** Scenes C1 and C2: the settings block words saved. */
  readonly scenes: (number[] | null)[] = [null, null];
  heartbeats = 0;
  /** Times the official "end session" command came. */
  shutdowns = 0;
  /** Every write frame received: command and value. */
  readonly writes: [number, number][] = [];
  /** Whether it is on USB. */
  present = true;
  /** Ms it stays off USB after a change that restarts its USB connection (invented). */
  backAfterMs = 2000;
  private readonly listeners = new Set<InputListener>();
  private readonly presence = new Set<(present: boolean) => void>();
  private incoming: number[] = [];
  private rename: { index: number; words: number[] } | null = null;

  /** A device off USB takes nothing, as WebHID refuses to send to one. */
  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    if (!this.present) throw new Error("device is disconnected");
    if (reportId !== 0) throw new Error("TOPPING devices use unnumbered reports");
    this.sent.push(data.slice());
    const frame = parseFrame(data);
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

  private emit(frame: Frame): void {
    if (!this.present) return;
    const data = Uint8Array.from(d900Frame(frame));
    for (const listener of this.listeners) listener(0, data);
  }

  private reply(cmd: number, data: number, total = 1, cur = 0): void {
    this.emit({ type: READ_ACK, total, cur, cmd, data: data >>> 0 });
  }

  private replyWords(cmd: number, words: readonly number[]): void {
    words.forEach((word, i) => this.reply(cmd, word, words.length, i));
  }

  private result(cmd: number, value: number): void {
    this.replyWords(CMD.result, [cmd, this.resultStatus, value >>> 0]);
  }

  /** Drops off USB and comes back working `backAfterMs` later, as the official app expects after the change (assumed). */
  private restartUsb(): void {
    setTimeout(() => {
      this.present = false;
      for (const listener of this.presence) listener(false);
      setTimeout(() => {
        this.present = true;
        for (const listener of this.presence) listener(true);
      }, this.backAfterMs);
    }, 50);
  }

  private get current(): D900Config {
    return this.configs[this.words[48]] ?? this.configs[0];
  }

  private handle(f: Frame): void {
    if (f.type === WRITE_NACK) this.writes.push([f.cmd, f.data]);
    switch (f.cmd) {
      case CMD.serial:
        this.replyWords(CMD.serial, textWords(this.serial, 12));
        return;
      case CMD.capabilities:
        this.replyWords(CMD.capabilities, this.capabilities);
        return;
      case CMD.connectState: {
        if (f.data !== 2) return;
        const ready = this.busyConnects > 0 ? 0 : 1;
        if (this.busyConnects > 0) this.busyConnects--;
        const dump = this.dump;
        this.dump = 0;
        const fields = Object.entries(WORD_OF);
        for (let i = 0; i < dump; i++) {
          const [cmd, word] = fields[i % fields.length];
          setTimeout(() => this.reply(Number(cmd), this.words[word]), i * this.pollMs);
        }
        setTimeout(() => this.reply(CMD.connectState, ready), dump * this.pollMs);
        return;
      }
      case CMD.agreement:
        return;
      case CMD.getSettings:
        this.replyWords(CMD.getSettings, this.words);
        return;
      case CMD.upload:
        this.upload();
        return;
      case CMD.switchConfig:
        if (f.data >= this.configs.length) return;
        this.words[48] = f.data;
        this.reply(CMD.peqIndex, f.data);
        return;
      case CMD.heartbeat:
        this.heartbeats++;
        this.reply(CMD.heartbeat, 1);
        return;
      case CMD.getScreenState:
        this.reply(CMD.screenState, Number(this.screenOn));
        return;
      case CMD.eqUi:
        this.eqUi = f.data;
        return;
      case CMD.shutdown:
        this.shutdowns++;
        return;
      case CMD.downloadSingleConfig:
        if (f.cur === 0) this.incoming = [];
        this.incoming.push(f.data);
        if (this.incoming.length === f.total && this.configs.length < 10) this.configs.push(parseConfig(this.incoming));
        return;
      case CMD.renameIndex:
        this.rename = { index: f.data, words: [] };
        return;
      case CMD.renameName:
        if (!this.rename) return;
        this.rename.words.push(f.data);
        if (this.rename.words.length === 4 && this.configs[this.rename.index]) this.configs[this.rename.index].name = wordsText(this.rename.words);
        return;
      case 0x9c01:
        this.current.preampL = f.data;
        return;
      case 0x9c02:
        this.current.enabledL = f.data === 1;
        return;
      case 0x9c03:
        this.current.preampR = f.data;
        return;
      case 0x9c04:
        this.current.enabledR = f.data === 1;
        return;
      case CMD.saveC1:
      case CMD.saveC2:
        this.scenes[f.cmd === CMD.saveC2 ? 1 : 0] = [...this.words];
        this.result(f.cmd, 0);
        return;
      case CMD.callC1:
      case CMD.callC2:
        this.recall(f.cmd === CMD.callC2 ? 1 : 0);
        this.result(f.cmd, 0);
        return;
    }
    if (f.cmd >= 0x9101 && f.cmd <= 0x9b0a) {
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
    const word = WORD_OF[f.cmd];
    if (word === undefined) return;
    const before = this.words[word];
    if (this.resultStatus === 0) this.words[word] = f.data;
    this.result(f.cmd, this.words[word]);
    if ((f.cmd === CMD.uac || f.cmd === CMD.usbSelect) && this.words[word] !== before) this.restartUsb();
  }

  /** Sets what a scene holds (power, mute and the sample rate aside), reporting each changed value. */
  private recall(scene: number): void {
    const saved = this.scenes[scene];
    if (!saved) return;
    let usb = false;
    for (const [cmd, word] of Object.entries(WORD_OF)) {
      if ([0, 10, 26].includes(word) || this.words[word] === saved[word]) continue;
      this.words[word] = saved[word];
      this.reply(Number(cmd), saved[word]);
      usb ||= word === 18 || word === 19;
    }
    if (usb) this.restartUsb();
  }

  /** The PEQ read: the L/R mask and the config in use (frame 1 of 1), then count, metadata and 78 frames per config. */
  private upload(): void {
    this.reply(CMD.eqUi, this.eqUi, 1, 1);
    this.reply(CMD.currentConfig, this.words[48], 1, 1);
    this.reply(CMD.upload, this.configs.length, 2, 0);
    this.reply(CMD.upload, 0, 2, 1);
    for (const c of this.configs) this.replyWords(CMD.upload, configWords(c));
  }
}

/** The bytes of a D900 frame, for tests. */
export function parseD900Frame(bytes: ArrayLike<number>): Frame | undefined {
  return parseFrame(bytes);
}
