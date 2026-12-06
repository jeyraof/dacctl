import { beforeAll, describe, expect, it } from "vitest";
import { Driver, models, type Update, unsupportedModels } from "../wasm/dacctl_wasm.js";
import {
  choiceLabel,
  koreanChoiceLabel,
  koreanSettingLabel,
  koreanUnsupported,
  NAMED_CHOICES,
  settingLabel,
  unsupportedText,
  warningText,
} from "../src/core-text.ts";
import { MockFiioLink } from "../src/mocks/fiio.ts";
import { Session } from "../src/session.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

const HANGUL = /[가-힣]/;

/**
 * Every word the core gives the UI must have Korean (core-text.ts). When a new model brings a setting,
 * a choice or an unsupported reason without one, these tests name it.
 */
describe("Korean for the core's words", () => {
  it("covers every setting of every model", () => {
    const missing = models().flatMap((m) =>
      m.settings.filter((s) => koreanSettingLabel(s) === undefined).map((s) => `${m.id}: ${s.key} "${s.label}"`),
    );
    expect(missing).toEqual([]);
  });

  it("covers every choice of every model, names aside", () => {
    const missing = models().flatMap((m) =>
      m.settings.flatMap((s) =>
        s.kind.type === "choice"
          ? s.kind.choices.filter((c) => koreanChoiceLabel(s.key, c) === undefined).map((c) => `${m.id}: ${s.key}.${c.key} "${c.label}"`)
          : [],
      ),
    );
    expect(missing).toEqual([]);
  });

  it("covers every unsupported model, from its current English reason", () => {
    const missing = unsupportedModels()
      .filter((m) => koreanUnsupported(m) === undefined)
      .map((m) => `${m.id}: "${m.summary}" / "${m.reason}"`);
    expect(missing).toEqual([]);
  });

  it("writes Korean, not a copy of the English, except for names", () => {
    const english = models().flatMap((m) =>
      m.settings.flatMap((s) => [
        ...(HANGUL.test(settingLabel(s, "ko")) || s.key === "eq_enabled" ? [] : [`${s.key}: ${settingLabel(s, "ko")}`]),
        ...(s.kind.type === "choice" && !NAMED_CHOICES.has(s.key)
          ? s.kind.choices.filter((c) => !HANGUL.test(choiceLabel(s.key, c, "ko"))).map((c) => `${s.key}.${c.key}: ${c.label}`)
          : []),
      ]),
    );
    expect(english).toEqual([]);
    for (const m of unsupportedModels()) {
      const { summary, reason } = unsupportedText(m, "ko");
      expect(HANGUL.test(summary) && HANGUL.test(reason), m.id).toBe(true);
    }
  });

  it("keeps names as the core labels them", () => {
    const btr25 = models().find((m) => m.id === "fiio.btr25")!;
    const presets = btr25.settings.find((s) => s.key === "eq_preset")!;
    if (presets.kind.type !== "choice") throw new Error("eq_preset is a choice");
    for (const c of presets.kind.choices) expect(choiceLabel("eq_preset", c, "ko")).toBe(c.label);
    expect(choiceLabel("digital_filter", { key: "fast_ll", label: "FAST-LL" }, "ko")).toBe("FAST-LL");
  });
});

describe("the core's words in each language", () => {
  const gain = { key: "gain", label: "Gain" };

  it("are the core's English in English", () => {
    expect(settingLabel(gain, "en")).toBe("Gain");
    expect(choiceLabel("gain", { key: "low", label: "Low" }, "en")).toBe("Low");
    const model = unsupportedModels()[0];
    expect(unsupportedText(model, "en")).toEqual({ summary: model.summary, reason: model.reason });
  });

  it("are English outside a page", () => {
    expect(settingLabel(gain)).toBe("Gain");
  });

  it("follow the English label where models label one key differently", () => {
    expect(settingLabel(gain, "ko")).toBe("게인");
    expect(settingLabel({ key: "gain", label: "AMP Gain" }, "ko")).toBe("앰프 게인");
    expect(settingLabel({ key: "amp_mode", label: "DAC Analog Supply" }, "ko")).toBe("DAC 아날로그 전원");
  });

  it("fall back to the core's English for anything not translated", () => {
    expect(settingLabel({ key: "new_setting", label: "New Setting" }, "ko")).toBe("New Setting");
    expect(settingLabel({ key: "gain", label: "Gain Mode" }, "ko")).toBe("Gain Mode");
    expect(choiceLabel("gain", { key: "turbo", label: "Turbo" }, "ko")).toBe("Turbo");
    // A reason the core has reworded since it was translated.
    const changed = { ...unsupportedModels()[0], reason: "A new reason." };
    expect(unsupportedText(changed, "ko")).toEqual({ summary: changed.summary, reason: "A new reason." });
    expect(koreanUnsupported(changed)).toBeUndefined();
  });

  it("translate the core's band count warning, and leave others in English", async () => {
    const link = new MockFiioLink({ padded: false, replyStyle: "echoSeq", hasSwitch: false, eqOn: 1, bands: 8, bandQ: 100, preset: 0xa0 });
    const updates: Update[] = [];
    const session = new Session(link, new Driver("fiio.snowsky-retro-nano"), { onUpdates: (u) => updates.push(...u) });
    await session.init();
    const warning = updates.find((u) => u.type === "warning");
    if (warning?.type !== "warning") throw new Error("no warning");
    expect(warningText(warning.text, "en")).toBe(warning.text);
    expect(warningText(warning.text, "ko")).toBe(
      "장치는 EQ 밴드가 8개라고 알려 왔지만 dacctl은 RETRO NANO에 10개를 예상해서 EQ를 건드리지 않아요. 이 내용을 보고해 주세요.",
    );
    expect(warningText("Something else.", "ko")).toBe("Something else.");
  });
});
