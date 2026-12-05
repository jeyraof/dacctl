import { describe, expect, it } from "vitest";
import { mergePresets, nextIndex, normalizePresets, type UserPreset } from "../src/presets.ts";

const eq = (gainDb: number) => ({ preampDb: 0, bands: [{ freqHz: 100, q: 1, gainDb }] });

describe("user preset numbers", () => {
  it("start at 32 and go one past the highest", () => {
    expect(nextIndex([])).toBe(32);
    expect(nextIndex([{ index: 32 }, { index: 40 }])).toBe(41);
    expect(() => nextIndex([{ index: 255 }])).toThrow(/No preset numbers left/);
  });

  it("are given to presets saved without one, keeping valid ones", () => {
    const out = normalizePresets([
      { name: "a", eq: eq(1) },
      { name: "b", index: 35, eq: eq(2) },
      { name: "c", index: 35, eq: eq(3) },
      { name: "d", index: 4, eq: eq(4) },
    ]);
    expect(out.map((p) => [p.name, p.index])).toEqual([
      ["a", 36],
      ["b", 35],
      ["c", 37],
      ["d", 38],
    ]);
  });

  it("survive a merge: same name keeps its number, new ones keep a free number or get the next", () => {
    const existing: UserPreset[] = [{ name: "a", index: 32, eq: eq(1) }];
    const out = mergePresets(existing, [
      { name: "a", index: 50, eq: eq(9) },
      { name: "b", index: 33, eq: eq(2) },
      { name: "c", index: 32, eq: eq(3) },
    ]);
    expect(out.map((p) => [p.name, p.index, p.eq.bands[0].gainDb])).toEqual([
      ["a", 32, 9],
      ["b", 33, 2],
      ["c", 34, 3],
    ]);
  });
});
