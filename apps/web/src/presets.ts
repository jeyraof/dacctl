import type { Eq } from "../wasm/dacctl_wasm.js";

/**
 * An EQ the user saved. Kept in this browser's localStorage, per device model.
 *
 * `index` is the preset number written to the device with the EQ, so the preset is recognised when
 * the device is read again. Like the official NiceHCK tool, user presets are numbered from 32.
 */
export interface UserPreset {
  name: string;
  index: number;
  eq: Eq;
}

export const FIRST_USER_INDEX = 32;
const LAST_INDEX = 255;
const FORMAT = "dacctl-eq-presets";
const storageKey = (modelId: string) => `dacctl.eqPresets.${modelId}`;

function isNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

/** A stored preset; `index` may be missing in files written before presets had numbers. */
type StoredPreset = Omit<UserPreset, "index"> & { index?: number };

function isPreset(p: unknown, bands: number): p is StoredPreset {
  if (typeof p !== "object" || p === null) return false;
  const { name, eq, index } = p as Partial<UserPreset>;
  return (
    typeof name === "string" &&
    name.trim() !== "" &&
    (index === undefined || isNumber(index)) &&
    typeof eq === "object" &&
    eq !== null &&
    isNumber(eq.preampDb) &&
    Array.isArray(eq.bands) &&
    eq.bands.length === bands &&
    eq.bands.every((b) => isNumber(b?.freqHz) && isNumber(b?.q) && isNumber(b?.gainDb))
  );
}

/** The number a new user preset gets: one past the highest in use, from 32. */
export function nextIndex(presets: readonly { index?: number }[]): number {
  const used = presets.map((p) => p.index ?? 0);
  const next = Math.max(FIRST_USER_INDEX - 1, ...used) + 1;
  if (next > LAST_INDEX) throw new Error("No preset numbers left. Delete a preset first.");
  return next;
}

function validIndex(index: number | undefined, taken: Set<number>): index is number {
  return index !== undefined && Number.isInteger(index) && index >= FIRST_USER_INDEX && index <= LAST_INDEX && !taken.has(index);
}

/** Gives every preset a unique number, keeping the ones it already has where possible. */
export function normalizePresets(presets: readonly StoredPreset[]): UserPreset[] {
  const taken = new Set<number>();
  const kept = presets.map((p) => {
    if (!validIndex(p.index, taken)) return undefined;
    taken.add(p.index);
    return p.index;
  });
  return presets.map((p, i) => {
    let index = kept[i];
    if (index === undefined) {
      index = nextIndex([...taken].map((n) => ({ index: n })));
      taken.add(index);
    }
    return { name: p.name, index, eq: { preampDb: p.eq.preampDb, bands: p.eq.bands.map((b) => ({ ...b })) } };
  });
}

export function loadPresets(modelId: string, bands: number): UserPreset[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(storageKey(modelId)) ?? "[]");
    return Array.isArray(raw) ? normalizePresets(raw.filter((p) => isPreset(p, bands))) : [];
  } catch {
    return [];
  }
}

export function savePresets(modelId: string, presets: UserPreset[]): void {
  localStorage.setItem(storageKey(modelId), JSON.stringify(presets));
}

/** Downloads the presets as a JSON file, for backup or another browser. */
export function exportPresets(modelId: string, presets: UserPreset[]): void {
  const file = JSON.stringify({ format: FORMAT, version: 2, model: modelId, presets }, null, 2);
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([file], { type: "application/json" }));
  link.download = `dacctl-${modelId}-eq-presets.json`;
  link.click();
  URL.revokeObjectURL(link.href);
}

/** Reads a file written by [`exportPresets`] for the same model. */
export async function readPresetFile(file: File, modelId: string, bands: number): Promise<StoredPreset[]> {
  let data: { format?: unknown; model?: unknown; presets?: unknown };
  try {
    data = JSON.parse(await file.text());
  } catch {
    throw new Error("This file is not JSON.");
  }
  if (data?.format !== FORMAT || !Array.isArray(data.presets)) throw new Error("This is not a dacctl preset file.");
  if (data.model !== modelId) throw new Error(`These presets are for another device (${String(data.model)}).`);
  return data.presets.filter((p) => isPreset(p, bands));
}

/**
 * Adds `incoming` to `existing`. A preset with the same name is replaced and keeps its number; a new
 * one keeps its own number if it is free, or gets the next one.
 */
export function mergePresets(existing: UserPreset[], incoming: readonly StoredPreset[]): UserPreset[] {
  const out = existing.slice();
  for (const preset of incoming) {
    const i = out.findIndex((p) => p.name === preset.name);
    if (i >= 0) {
      out[i] = { ...out[i], eq: preset.eq };
      continue;
    }
    const taken = new Set(out.map((p) => p.index));
    const index = validIndex(preset.index, taken) ? preset.index : nextIndex(out);
    out.push({ name: preset.name, index, eq: preset.eq });
  }
  return out;
}
