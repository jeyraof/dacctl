import type { Eq } from "../wasm/dacctl_wasm.js";

/** An EQ the user saved. Kept in this browser's localStorage, per device model. */
export interface UserPreset {
  name: string;
  eq: Eq;
}

const FORMAT = "dacctl-eq-presets";
const storageKey = (modelId: string) => `dacctl.eqPresets.${modelId}`;

function isNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

function isPreset(p: unknown, bands: number): p is UserPreset {
  if (typeof p !== "object" || p === null) return false;
  const { name, eq } = p as Partial<UserPreset>;
  return (
    typeof name === "string" &&
    name.trim() !== "" &&
    typeof eq === "object" &&
    eq !== null &&
    isNumber(eq.preampDb) &&
    Array.isArray(eq.bands) &&
    eq.bands.length === bands &&
    eq.bands.every((b) => isNumber(b?.freqHz) && isNumber(b?.q) && isNumber(b?.gainDb))
  );
}

export function loadPresets(modelId: string, bands: number): UserPreset[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(storageKey(modelId)) ?? "[]");
    return Array.isArray(raw) ? raw.filter((p) => isPreset(p, bands)) : [];
  } catch {
    return [];
  }
}

export function savePresets(modelId: string, presets: UserPreset[]): void {
  localStorage.setItem(storageKey(modelId), JSON.stringify(presets));
}

/** Downloads the presets as a JSON file, for backup or another browser. */
export function exportPresets(modelId: string, presets: UserPreset[]): void {
  const file = JSON.stringify({ format: FORMAT, version: 1, model: modelId, presets }, null, 2);
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([file], { type: "application/json" }));
  link.download = `dacctl-${modelId}-eq-presets.json`;
  link.click();
  URL.revokeObjectURL(link.href);
}

/** Reads a file written by [`exportPresets`] for the same model. */
export async function readPresetFile(file: File, modelId: string, bands: number): Promise<UserPreset[]> {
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

/** Adds `incoming` to `existing`, replacing presets with the same name. */
export function mergePresets(existing: UserPreset[], incoming: UserPreset[]): UserPreset[] {
  const out = existing.slice();
  for (const preset of incoming) {
    const i = out.findIndex((p) => p.name === preset.name);
    if (i >= 0) out[i] = preset;
    else out.push(preset);
  }
  return out;
}
