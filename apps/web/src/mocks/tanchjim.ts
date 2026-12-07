import type { Simulators } from "./index.ts";
import { BUNNY_SIM, FISSION_SIM, inventedSim, MockKtMicroLink, ONE_DSP_SIM } from "./tanchjim-ktmicro.ts";
import { bandFromReply, MockTtgkLink, type TtgkSimOptions } from "./tanchjim-ttgk.ts";

/**
 * A real STARGATE II as devicePEQ found it (capture `walkplay_schemeno15_tanchjim_stargate_ii.json`,
 * 2026-05-03): firmware 0.3, these eight band replies, global gain -8 dB, preset number 0x65. Its
 * microphone gain was not read; 0 dB is invented.
 */
export const STARGATE_II_SIM: TtgkSimOptions = {
  bands: 8,
  initialBands: [
    "80 09 00 00 00 00 00 00 00 00 40 6C C9 49 82 0A E7 B6 3D 94 36 B6 7D F6 18 49 C2 64 00 2E 00 00 00 02 00 65",
    "80 09 00 00 01 00 00 70 3A BA 3F 40 C0 13 81 95 46 34 3F C0 3F EC 7E FB 7E 11 C1 B4 00 00 01 CD F9 02 00 65",
    "80 09 00 00 02 00 00 2A 96 FA 3F 74 6E 7E 80 B5 5D 8A 3F 8C 91 81 7F 21 0C 7B C0 DC 00 00 02 33 FF 02 00 65",
    "80 09 00 00 03 00 00 EC 4D C5 3F CF A8 E6 81 4D 54 65 3E 31 57 19 7E C7 5D D5 C1 F4 01 4D 01 80 FD 02 00 65",
    "80 09 00 00 04 00 00 98 F4 F1 42 37 F5 9B 83 8C CE C1 39 C9 0A 64 7C DC 3C 4C C3 38 04 CD 00 E6 08 02 00 65",
    "80 09 00 00 05 00 00 96 3B 14 3E FB 6A E0 87 24 0B 47 3B 05 95 1F 78 46 B9 A4 C6 84 08 00 02 80 F8 02 00 65",
    "80 09 00 00 06 00 00 00 00 00 40 01 95 6B 80 15 1E 95 3F FF 6A 94 7F EB E1 6A C0 64 00 00 01 00 00 02 00 65",
    "80 09 00 00 07 00 00 00 00 00 40 01 95 6B 80 15 1E 95 3F FF 6A 94 7F EB E1 6A C0 64 00 00 01 00 00 02 00 65",
  ].map(bandFromReply),
  firmware: "0.3",
  preamp: -8,
  preset: 0x65,
  micGain: 0,
};

/**
 * TANCHJIM simulators, by model id. TTGK devices share `tanchjim-ttgk.ts`. Each group of models adds its
 * lines under its own comment.
 */
export const SIMULATORS: Simulators = {
  // TTGK: STARGATE II
  "tanchjim.stargate-ii": { create: () => new MockTtgkLink(STARGATE_II_SIM) },
  // TTGK: SPACE series
  // TTGK: wired earphones and DSP M
  "tanchjim.ola-ii-dsp": { create: () => new MockTtgkLink(OLA_II_DSP_SIM) },
  "tanchjim.bunny-g": { create: () => new MockTtgkLink(TTGK_EARPHONE_SIM) },
  "tanchjim.dsp-m": { create: () => new MockTtgkLink(DSP_M_SIM) },
  // KTMicro: DSP earphones (tanchjim-ktmicro.ts). ONE DSP, BUNNY and FISSION start as real devices did.
  "tanchjim.one-dsp": { create: () => new MockKtMicroLink(ONE_DSP_SIM) },
  "tanchjim.zero-dsp": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: true, microphone: true })) },
  "tanchjim.tanya-dsp": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: true, microphone: true })) },
  "tanchjim.zero-ultima": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: false, microphone: true })) },
  "tanchjim.bunny": { create: () => new MockKtMicroLink(BUNNY_SIM) },
  "tanchjim.fission": { create: () => new MockKtMicroLink(FISSION_SIM) },
  "tanchjim.fission-rational": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: false, microphone: false })) },
  "tanchjim.ea-force": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: false, microphone: false })) },
  "tanchjim.fola": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: false, microphone: false })) },
  "tanchjim.origin-lost-manor": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: false, microphone: false })) },
  "tanchjim.dsp-s": { create: () => new MockKtMicroLink(inventedSim({ halfFrequency: false, microphone: false })) },
};

// TTGK: wired earphones and DSP M (used above only when a simulator is created)

/** A peaking band from frequency, Q and gain, with zero coefficients (invented: dacctl does not read them). */
function band(freq: number, q: number, gainDb: number) {
  return { freq, q: Math.round(q * 256), gain: Math.round(gainDb * 256), type: 2, coefficients: Array<number>(20).fill(0) };
}

/**
 * OLA II DSP with its default EQ as a review read it from a filter editor (pragmaticaudio.com, 2026-08):
 * eight peaking bands and global gain -2 dB. Not device bytes: the coefficients, firmware, preset
 * number and microphone gain are invented.
 */
export const OLA_II_DSP_SIM: TtgkSimOptions = {
  bands: 8,
  initialBands: [
    band(50, 0.5, 2),
    band(551, 2.3, 2),
    band(738, 3.6, 1.2),
    band(1433, 1.1, -2.5),
    band(2943, 3.7, 3),
    band(3461, 0.7, -2),
    band(5749, 4, 1.9),
    band(12400, 3, -5),
  ],
  firmware: "1.0",
  preamp: -2,
  preset: 20,
  micGain: 0,
};

/** Flat bands at dacctl's flat frequencies (Q 0.75, 0 dB). Invented: no capture of these models exists. */
const FLAT = [31, 62, 125, 250, 500, 1000, 4000, 16000].map((freq) => band(freq, 0.75, 0));

/** BUNNY G: 8 bands and a microphone, in an invented flat state. */
export const TTGK_EARPHONE_SIM: TtgkSimOptions = { bands: 8, initialBands: FLAT, micGain: 0 };

/** DSP M: 8 bands and no microphone command (the official app hides that screen). Invented flat state. */
export const DSP_M_SIM: TtgkSimOptions = { bands: 8, initialBands: FLAT, micGain: null };
