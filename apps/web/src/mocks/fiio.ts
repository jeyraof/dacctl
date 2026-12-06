import type { HidLink, InputListener } from "../link.ts";
import type { Simulators } from "./index.ts";

/** FiiO simulators, by model id. Each group of models adds its lines under its own comment. */
export const SIMULATORS: Simulators = {
  "fiio.btr25": { alias: "btr25", create: () => new MockFiioLink() },
  // fiio-legacy-dongles
  // The official app's legacy path: unpadded frames, no EQ switch. The KA17 and KA15 answer as in devicePEQ
  // captures (2026-05-03): a KA17 on report 1 in 32-byte reports with sequence 00 00 and CRC 00 and no write
  // echo, a KA15 with sequence numbers, CRCs and write echoes; they start on the captured presets. The flat
  // starting bands are invented. No BTR13 or BTR17 capture is known: they are assumed to answer like a KA15.
  "fiio.ka17": { create: () => new MockFiioLink({ reportId: 0x01, inputLength: 32, padded: false, echoWrites: false, hasSwitch: false, eqOn: 1, bandQ: 100, preset: 4, presetValues: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] }) },
  "fiio.ka15": { create: () => new MockFiioLink({ padded: false, replyStyle: "echoSeq", hasSwitch: false, eqOn: 1, bandQ: 100, preset: 9, presetValues: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] }) },
  "fiio.btr13": { create: () => new MockFiioLink({ padded: false, replyStyle: "echoSeq", hasSwitch: false, eqOn: 1, bandQ: 100, preset: 7, presetValues: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11] }) },
  "fiio.btr17": { create: () => new MockFiioLink({ padded: false, replyStyle: "echoSeq", hasSwitch: false, eqOn: 1, bandQ: 100, preset: 0xa0, presetValues: [0, 1, 2, 3, 4, 5, 6, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xf0] }) },
  // snowsky-jade-legacy
  // Official presets and band counts; reply styles and echoes assumed (see SNOWSKY_SIM).
  "fiio.snowsky-melody": { create: () => new MockFiioLink({ ...SNOWSKY_SIM, presetValues: SNOWSKY_PRESETS }) },
  "fiio.snowsky-tiny-a": { create: () => new MockFiioLink({ ...SNOWSKY_SIM, presetValues: SNOWSKY_PRESETS }) },
  "fiio.snowsky-tiny-b": { create: () => new MockFiioLink({ ...SNOWSKY_SIM, presetValues: SNOWSKY_PRESETS }) },
  "fiio.snowsky-retro-nano": {
    // 0–6, Retro, De-essing 1 and 2, USER1–USER3, Close EQ (11). Its band count (10) is a guess.
    create: () => new MockFiioLink({ ...SNOWSKY_SIM, presetValues: [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 0xa0, 0xa1, 0xa2, 11] }),
  },
  "fiio.jadeaudio-jiezi": { create: () => new MockFiioLink({ ...SNOWSKY_SIM, presetValues: SNOWSKY_PRESETS }) },
  "fiio.jadeaudio-ja11": {
    // Report 2, 5 bands, Vocal, Classic, Bass, USER1 (3), Close EQ (4). Assumed: replies with sequence and CRC
    // zero, no write echoes (KT firmware family; nothing captured).
    create: () =>
      new MockFiioLink({ ...SNOWSKY_SIM, reportId: 0x02, replyStyle: "zero", echoWrites: false, bands: 5, preset: 3, presetValues: [0, 1, 2, 3, 4] }),
  },
  // fiio-dsp-cables: the official app's legacy path (unpadded frames), 8 bands at its flat Q 1.00, its preset
  // table, USER1 selected. Assumed, as no device has been seen: replies with sequence and CRC 00 (as a BTR25),
  // no write echo, EQ off at start. All but the FX25 answer only the switch while the EQ is off (the official
  // changelog says so of the OAK NANO; the official app checks the switch first on all four).
  "fiio.fx17": { create: () => new MockFiioLink({ padded: false, replyStyle: "zero", echoWrites: false, bands: 8, bandQ: 100, preset: 0xa0, presetValues: [0, 1, 2, 3, 4, 5, 6, 0xa0], hasSwitch: true, eqOn: 0, readsNeedOn: true }) },
  "fiio.fp3": { create: () => new MockFiioLink({ padded: false, replyStyle: "zero", echoWrites: false, bands: 8, bandQ: 100, preset: 0xa0, presetValues: [0, 1, 2, 3, 4, 5, 6, 0xa0], hasSwitch: true, eqOn: 0, readsNeedOn: true }) },
  "fiio.ls-tc2": { create: () => new MockFiioLink({ padded: false, replyStyle: "zero", echoWrites: false, bands: 8, bandQ: 100, preset: 0xa0, presetValues: [0, 1, 2, 3, 4, 5, 6, 0xa0], hasSwitch: true, eqOn: 0, readsNeedOn: true }) },
  "fiio.oak-nano": { create: () => new MockFiioLink({ padded: false, replyStyle: "zero", echoWrites: false, bands: 8, bandQ: 100, preset: 0xa0, presetValues: [0, 1, 2, 3, 4, 5, 6, 0xa0], hasSwitch: true, eqOn: 0, readsNeedOn: true }) },
  "fiio.fx25": { create: () => new MockFiioLink({ padded: false, replyStyle: "zero", echoWrites: false, bands: 8, bandQ: 100, preset: 0xa0, presetValues: [0, 1, 2, 3, 4, 5, 6, 0xa0], hasSwitch: true, eqOn: 0, readsNeedOn: false }) },
  // fiio-desktop-legacy
  "fiio.k13": { create: () => new MockFiioLink({ ...DESKTOP_LEGACY, presetValues: BYPASS_FIRST_PRESETS }) },
  "fiio.k13-r2r": { create: () => new MockFiioLink({ ...DESKTOP_LEGACY, presetValues: BYPASS_FIRST_PRESETS }) },
  "fiio.br15-r2r": { create: () => new MockFiioLink({ ...DESKTOP_LEGACY, presetValues: BYPASS_FIRST_PRESETS }) },
  "fiio.air-amp": { create: () => new MockFiioLink({ ...DESKTOP_LEGACY, presetValues: AIR_AMP_PRESETS }) },
  // fiio-adapter-hid
  // The official app's adapter path: frames padded to the output report length, assumed 63 as on a BTR25.
  // The BTR19 answers like a BTR25 (same handler in the official app); the reply styles and write echoes
  // of the others are assumed. Built-in presets load flat bands: their values are not known.
  "fiio.btr19": { create: () => new MockFiioLink({ ...ADAPTER_HID, presetValues: [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, ...ADAPTER_HID_USER] }) },
  "fiio.btr15": {
    create: () => new MockFiioLink({ ...ADAPTER_HID, echoWrites: false, hasSwitch: false, preset: 7, presetValues: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 240, 11] }),
  },
  "fiio.qx13": {
    create: () => new MockFiioLink({ ...ADAPTER_HID, echoWrites: false, hasSwitch: false, presetValues: [0, 1, 2, 3, 4, 5, 6, 8, ...ADAPTER_HID_USER, 240] }),
  },
  "fiio.qx11": {
    create: () => new MockFiioLink({ ...ADAPTER_HID, replyStyle: "echoSeq", presetValues: [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, ...ADAPTER_HID_USER] }),
  },
};

/**
 * fiio-adapter-hid: the official app's adapter path, padded to an assumed 63-byte output report. EQ on with
 * USER1 and the official app's flat bands (Q 1.00) at start, and no built-in preset values from a device.
 */
export const ADAPTER_HID: FiioSimOptions = {
  padded: true,
  outputReportLength: 63,
  replyStyle: "zero",
  echoWrites: true,
  bandQ: 100,
  eqOn: 1,
  preset: 0xa0,
  knownPresets: {},
};

/** USER1…USER10 (160…169), the user presets of the BTR19, QX13 and QX11. */
const ADAPTER_HID_USER = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9];

/**
 * How a simulated FiiO device behaves. Every option defaults to a BTR25 as read from a real one; the values
 * of other models come from the official app (docs/protocols/fiio/hid.md) and are not checked on a device.
 */
export interface FiioSimOptions {
  /** Report id of its output and input reports (official app: 0x01 KA17, 0x02 JA11, 0x07 the others). */
  reportId?: number;
  /** Input report length: 63, or 32 for a KA17 (devicePEQ capture). */
  inputLength?: number;
  /** Output report length its report descriptor declares (`outputReportLength`), or `null` for none. */
  outputReportLength?: number | null;
  /**
   * `true`: takes only frames zero-padded to `outputReportLength` (the official app's adapter path).
   * `false`: takes only frames of exactly 8 + payload bytes (its legacy path).
   */
  padded?: boolean;
  /**
   * Replies and echoes with sequence `00 00` and CRC `00` (`zero`: BTR25, KA17), or with a sequence number
   * and a valid CRC (`echoSeq`: as a KA15 does in a devicePEQ capture, where it is unclear whose sequence
   * number it is; this simulator returns the request's).
   */
  replyStyle?: "zero" | "echoSeq";
  /** Echoes each write as an `AA 0A` frame (BTR25, KA15; no echo was captured from a KA17). */
  echoWrites?: boolean;
  /** Band count it reports and keeps. The bands start flat at the official app's frequencies (32 Hz…). */
  bands?: number;
  /** Q of the starting bands in hundredths: 71 on a real BTR25, 100 in the official app's flat table. */
  bandQ?: number;
  /** The preset selected at start. */
  preset?: number;
  /** The presets it takes; writes of others are ignored. Every value when left out. */
  presetValues?: number[];
  /** Whether `0x1A` writes turn its EQ on and off. Without a switch they are ignored. */
  hasSwitch?: boolean;
  /** EQ switch at start: 1 on, 0 off. */
  eqOn?: number;
  /** Leaves every read but the EQ switch unanswered while the EQ is off (OAK NANO, per the official changelog). */
  readsNeedOn?: boolean;
  /**
   * Gains (tenths of a dB) and global gain of built-in presets read from a real device, by preset number.
   * Other built-in presets load flat bands here: their real values are not known.
   */
  knownPresets?: Readonly<Record<number, { gains: readonly number[]; globalGain: number }>>;
}

/** Gains of the built-in Rock preset in tenths of a dB, read from a real BTR25. */
const BTR25_ROCK_GAINS = [34, 26, 20, 12, -24, -12, 2, 23, 33, 42];

/** A BTR25, as read from a real one (EQ off, USER10, 10 flat bands at Q 0.71). */
const BTR25: Required<FiioSimOptions> = {
  reportId: 0x07,
  inputLength: 63,
  outputReportLength: 63,
  padded: true,
  replyStyle: "zero",
  echoWrites: true,
  bands: 10,
  bandQ: 71,
  preset: 0xa9,
  presetValues: [],
  hasSwitch: true,
  eqOn: 0,
  readsNeedOn: false,
  knownPresets: { 0x02: { gains: BTR25_ROCK_GAINS, globalGain: -60 } },
};

/** The official app's flat band frequencies. */
const FLAT_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

interface Band {
  /** Tenths of a dB. */
  gain: number;
  freq: number;
  /** Hundredths. */
  q: number;
  type: number;
}

/**
 * Simulated FiiO HID device, for UI work without hardware and for tests.
 *
 * It answers the reads in docs/protocols/fiio/hid.md (switch, band count, bands, preset, global gain) and
 * applies the writes, in the way `FiioSimOptions` describes. By default it is a BTR25: it replies the way a
 * real one does (sequence `00 00`, CRC `00`), echoes writes, and starts from the state read from a real
 * one. It does not answer reads a BTR25 ignores. It is not a reference for any real device's behaviour.
 */
export class MockFiioLink implements HidLink {
  readonly sent: Uint8Array[] = [];
  /** Presets saved with `0x19`, in order. */
  readonly saved: number[] = [];
  latencyMs = 2;
  eqOn: number;
  preset: number;
  /** EQ global gain, tenths of a dB. */
  globalGain = 0;
  /** Bands as the device stores them: gain in tenths of a dB, frequency, Q in hundredths, filter type. */
  bands: Band[];
  /** Number of upcoming writes to drop without applying or echoing them, as a real BTR25 once did. */
  dropWrites = 0;
  private readonly options: Required<FiioSimOptions>;
  private listeners = new Set<InputListener>();

  constructor(options: FiioSimOptions = {}) {
    this.options = { ...BTR25, ...options };
    this.eqOn = this.options.eqOn;
    this.preset = this.options.preset;
    this.bands = this.presetBands([]);
  }

  async sendReport(reportId: number, data: Uint8Array<ArrayBuffer>): Promise<void> {
    const { reportId: id, padded, outputReportLength } = this.options;
    if (reportId !== id) throw new Error(`this FiiO device takes report 0x${id.toString(16)} only`);
    const exact = data.length >= 8 && data.length === 8 + data[5];
    if (padded ? data.length !== outputReportLength : !exact) {
      throw new Error(padded ? `this FiiO device takes ${outputReportLength}-byte reports` : "this FiiO device takes unpadded frames");
    }
    this.sent.push(data.slice());
    const frame = Array.from(data);
    setTimeout(() => this.handle(frame), this.latencyMs);
  }

  onInput(listener: InputListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  outputReportLength(reportId: number): number | null {
    return reportId === this.options.reportId ? this.options.outputReportLength : null;
  }

  async close(): Promise<void> {
    this.listeners.clear();
  }

  /** Flat bands with these gains (none: 0 dB). */
  private presetBands(gains: readonly number[]): Band[] {
    return FLAT_FREQS.slice(0, this.options.bands).map((freq, i) => ({ gain: gains[i] ?? 0, freq, q: this.options.bandQ, type: 0 }));
  }

  private handle(frame: number[]): void {
    const [h0, h1, seqHi, seqLo, cmd, len] = frame;
    const seq = [seqHi, seqLo];
    const payload = frame.slice(6, 6 + len);
    const { hasSwitch, presetValues, readsNeedOn, knownPresets } = this.options;
    if (h0 === 0xaa && h1 === 0x0a) {
      if (this.dropWrites > 0) {
        this.dropWrites--;
        return;
      }
      if (cmd === 0x1a && !hasSwitch) return;
      if (cmd === 0x16 && presetValues.length > 0 && !presetValues.includes(payload[0])) return;
      if (cmd === 0x1a) this.eqOn = payload[0];
      if (cmd === 0x16) {
        this.preset = payload[0];
        const known = knownPresets[this.preset];
        this.bands = this.presetBands(known?.gains ?? []);
        this.globalGain = known?.globalGain ?? 0;
      }
      if (cmd === 0x15 && this.bands[payload[0]]) {
        const [i, gHi, gLo, fHi, fLo, qHi, qLo, type] = payload;
        this.bands[i] = { gain: int16((gHi << 8) | gLo), freq: (fHi << 8) | fLo, q: (qHi << 8) | qLo, type };
      }
      if (cmd === 0x17) this.globalGain = int16((payload[0] << 8) | payload[1]);
      if (cmd === 0x19) this.saved.push(payload[0]);
      if (this.options.echoWrites) this.send([0xaa, 0x0a], seq, cmd, payload);
      return;
    }
    if (h0 !== 0xbb || h1 !== 0x0b) return;
    if (readsNeedOn && this.eqOn === 0 && cmd !== 0x1a) return;
    switch (cmd) {
      case 0x1a:
        return this.send([0xbb, 0x0b], seq, cmd, [this.eqOn]);
      case 0x18:
        return this.send([0xbb, 0x0b], seq, cmd, [this.bands.length]);
      case 0x16:
        return this.send([0xbb, 0x0b], seq, cmd, [this.preset]);
      case 0x17:
        return this.send([0xbb, 0x0b], seq, cmd, be16(this.globalGain));
      case 0x15: {
        const band = this.bands[payload[0]];
        if (band) this.send([0xbb, 0x0b], seq, cmd, [payload[0], ...be16(band.gain), ...be16(band.freq), ...be16(band.q), band.type]);
        return;
      }
    }
  }

  /** A frame in the device's reply style, zero-padded to its input report length. */
  private send(head: number[], seq: number[], cmd: number, payload: number[]): void {
    const echoSeq = this.options.replyStyle === "echoSeq";
    const body = [...head, ...(echoSeq ? seq : [0, 0]), cmd, payload.length, ...payload];
    const report = Array<number>(this.options.inputLength).fill(0);
    report.splice(0, body.length + 2, ...body, echoSeq ? crc8(body) : 0, 0xee);
    const data = Uint8Array.from(report.slice(0, this.options.inputLength));
    for (const listener of this.listeners) listener(this.options.reportId, data);
  }
}

/** CRC-8/MAXIM, as the protocol uses it. */
export function crc8(bytes: readonly number[]): number {
  let c = 0;
  for (const byte of bytes) {
    c ^= byte;
    for (let i = 0; i < 8; i++) c = c & 1 ? (c >> 1) ^ 0x8c : c >> 1;
  }
  return c;
}

function int16(value: number): number {
  return value >= 0x8000 ? value - 0x10000 : value;
}

function be16(value: number): [number, number] {
  const v = value & 0xffff;
  return [v >> 8, v & 0xff];
}

// snowsky-jade-legacy

/**
 * The SNOWSKY and JadeAudio models on the official app's legacy path (docs/protocols/fiio/snowsky-melody.md
 * and its siblings): unpadded frames on report 0x07, no EQ switch (the EQ counts as on), 10 bands at the
 * official flat values, starting on USER1. The reply style and the write echoes are assumed: they are those a
 * real KA15 (same SPV40V2 firmware family as the Melody, TINY and JIEZI) sent in a devicePEQ capture.
 */
const SNOWSKY_SIM: FiioSimOptions = {
  padded: false,
  replyStyle: "echoSeq",
  echoWrites: true,
  hasSwitch: false,
  eqOn: 1,
  bands: 10,
  bandQ: 100,
  preset: 0xa0,
  knownPresets: {},
};

/** The official preset table of the SNOWSKY Melody, TINY A, TINY B and JadeAudio JIEZI: 0–6, USER1–USER3, Close EQ. */
const SNOWSKY_PRESETS = [0, 1, 2, 3, 4, 5, 6, 0xa0, 0xa1, 0xa2, 0xf0];

// fiio-desktop-legacy
/**
 * FiiO K13, K13 R2R, BR15 R2R and AIR AMP as the official app 4.5.2 treats them (its legacy path): unpadded
 * frames on report 0x07, an EQ switch, 10 bands starting at its flat Q 1.00. How these models reply is not
 * known. Assumed here: replies in the BTR25 style (sequence `00 00`, CRC `00`), 63-byte input reports, write
 * echoes (the official legacy path waits for a report after most writes), and the starting state (EQ on,
 * USER1). Built-in presets load flat bands: their real values are not known.
 */
const DESKTOP_LEGACY: FiioSimOptions = {
  padded: false,
  replyStyle: "zero",
  echoWrites: true,
  hasSwitch: true,
  eqOn: 1,
  bands: 10,
  bandQ: 100,
  preset: 0xa0,
  knownPresets: {},
};

const USER_PRESETS = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9];
/** The official preset table of the K13, K13 R2R and BR15 R2R: Bypass, the built-in presets (no 7), USER1–USER10. */
const BYPASS_FIRST_PRESETS = [0xf0, 0, 1, 2, 3, 4, 5, 6, 8, 9, 10, ...USER_PRESETS];
/** The official preset table of the AIR AMP: the same with Bypass last. */
const AIR_AMP_PRESETS = [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, ...USER_PRESETS, 0xf0];
