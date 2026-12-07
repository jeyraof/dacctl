/**
 * Simulated devices, for UI work without hardware (`?demo=<model id>`) and for tests.
 *
 * Each brand registers its simulators by model id in its own module (`ibasso.ts`, `nicehck.ts`,
 * `fiio.ts`, `topping.ts`); protocols shared by several brands keep their simulated device in a module of their own
 * (`walkplay.ts`). Adding a model touches only its brand's module.
 */
import type { HidLink } from "../link.ts";
import { SIMULATORS as FIIO } from "./fiio.ts";
import { SIMULATORS as FOSI } from "./fosi.ts";
import { SIMULATORS as IBASSO } from "./ibasso.ts";
import { SIMULATORS as MOONDROP } from "./moondrop.ts";
import { SIMULATORS as NICEHCK } from "./nicehck.ts";
import { SIMULATORS as SHANLING } from "./shanling.ts";
import { SIMULATORS as TANCHJIM } from "./tanchjim.ts";
import { SIMULATORS as TOPPING } from "./topping.ts";

export interface Simulator {
  /**
   * Short `?demo=` name from before simulators were keyed by model id, kept so that old links still
   * work. New simulators go by their model id only.
   */
  readonly alias?: string;
  /** A new simulated device in its initial state. */
  create(): HidLink;
}

/** Simulators by model id. */
export type Simulators = Readonly<Record<string, Simulator>>;

const SIMULATORS = new Map<string, Simulator>(
  Object.entries({ ...IBASSO, ...NICEHCK, ...FIIO, ...TOPPING, ...TANCHJIM, ...MOONDROP, ...FOSI, ...SHANLING }),
);

/** The simulator a `?demo=` value names by model id or alias, with its model id. */
export function findSimulator(demo: string): (Simulator & { modelId: string }) | undefined {
  const found = [...SIMULATORS].find(([modelId, simulator]) => modelId === demo || simulator.alias === demo);
  return found && { ...found[1], modelId: found[0] };
}

/** The `?demo=` value that opens a model's simulator (its alias, if any), or `undefined` without one. */
export function demoName(modelId: string): string | undefined {
  const simulator = SIMULATORS.get(modelId);
  return simulator && (simulator.alias ?? modelId);
}
