import { readdirSync, readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { Driver, models, type Update, unsupportedModels } from "../wasm/dacctl_wasm.js";
import {
  actionLabel,
  choiceLabel,
  confirmText,
  coreText,
  hasKoreanText,
  sectionLabel,
  koreanChoiceLabel,
  koreanSettingLabel,
  koreanUnsupported,
  NAMED_CHOICE_KEYS,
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
        s.kind.type === "choice" || s.kind.type === "mask"
          ? (s.kind.type === "choice" ? s.kind.choices : s.kind.bits)
              .filter((c) => koreanChoiceLabel(s.key, c) === undefined)
              .map((c) => `${m.id}: ${s.key}.${c.key} "${c.label}"`)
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
        ...((s.kind.type === "choice" || s.kind.type === "mask") && !NAMED_CHOICES.has(s.key)
          ? (s.kind.type === "choice" ? s.kind.choices : s.kind.bits)
              .filter((c) => !NAMED_CHOICE_KEYS.has(c.key) && !HANGUL.test(choiceLabel(s.key, c, "ko")))
              .map((c) => `${s.key}.${c.key}: ${c.label}`)
          : []),
      ]),
    );
    expect(english).toEqual([]);
    for (const m of unsupportedModels()) {
      const { summary, reason } = unsupportedText(m, "ko");
      expect(HANGUL.test(summary) && HANGUL.test(reason), m.id).toBe(true);
    }
  });

  it("covers the sections, actions, notes and confirmations a driver gives", () => {
    const missing: string[] = [];
    for (const m of models()) {
      const d = new Driver(m.id);
      for (const section of d.sections()) {
        if (!HANGUL.test(sectionLabel(section, "ko"))) missing.push(`${m.id}: section ${section.key}`);
        if (section.note && !hasKoreanText(section.note)) missing.push(`${m.id}: note "${section.note}"`);
      }
      for (const action of d.actions()) {
        if (!HANGUL.test(actionLabel(action, "ko"))) missing.push(`${m.id}: action ${action.key}`);
        for (const text of [action.confirm?.title, action.confirm?.body, action.confirm?.button]) {
          if (text && !hasKoreanText(text)) missing.push(`${m.id}: "${text}"`);
        }
      }
      for (const spec of m.settings) {
        const values = spec.kind.type === "toggle" ? [0, 1] : spec.kind.type === "choice" ? spec.kind.choices.map((c) => c.value) : [];
        for (const value of values) {
          const ask = d.confirmation(spec.key, value);
          for (const text of ask ? [ask.title, ask.body, ask.button] : []) if (!hasKoreanText(text)) missing.push(`${m.id}: "${text}"`);
        }
      }
      d.free();
    }
    expect(missing).toEqual([]);
    // The DX1 II's, with the official app's Korean.
    const d = new Driver("topping.dx1-ii");
    const ask = d.confirmation("line_out_mode", 1)!;
    expect(confirmText(ask, "", "ko").title).toBe("고정 0 dB를 활성화할까요?");
    expect(confirmText({ title: "Save to {choice}", body: "", button: "Save" }, "C2", "ko").title).toBe("C2에 저장");
    expect(coreText("Device is busy, controls are temporarily locked", "ko")).toBe("장치가 사용 중입니다. 제어가 일시적으로 잠겼습니다");
  });

  it("covers every reason a driver gives for a lock", () => {
    // Read from the core's source, so that a new reason fails here before it shows in English on a Korean page:
    // the string literals returned as `Some("…")` or `.then_some("…")`, or kept in a `&str` constant, in every
    // file that says why something is locked (`unavailable`, `action_unavailable`,
    // `create_eq_preset_unavailable`, a `lock_reason` helper), its tests left out.
    const src = new URL("../../../crates/dacctl-core/src/", import.meta.url);
    const files = readdirSync(src, { recursive: true, encoding: "utf8" }).filter((f) => f.endsWith(".rs"));
    const literal = /"((?:[^"\\]|\\[\s\S])*)"/.source;
    const patterns = [new RegExp(`(?:\\bSome|\\.then_some)\\(\\s*${literal}`, "g"), new RegExp(`:\\s*&(?:'static\\s+)?str\\s*=\\s*${literal}`, "g")];
    const reasons = new Set<string>();
    for (const file of files) {
      const code = readFileSync(new URL(file, src), "utf8").split("#[cfg(test)]")[0];
      if (!/fn (?:unavailable|action_unavailable|create_eq_preset_unavailable|lock_reason)\(/.test(code)) continue;
      for (const pattern of patterns) {
        for (const [, text] of code.matchAll(pattern)) reasons.add(text.replace(/\\\n\s*/g, ""));
      }
    }
    // The default of `create_eq_preset_unavailable` and the DX1 II's are among them.
    expect(reasons).toContain("this device does not create EQ presets");
    expect(reasons).toContain("the DX1 II is still sending its state after connecting; wait a few seconds");
    expect(reasons).toContain("Gain cannot be changed while HP output is off");
    expect(reasons.size).toBeGreaterThan(15);
    const missing = [...reasons].filter((text) => !hasKoreanText(text) || !HANGUL.test(coreText(text, "ko")));
    expect(missing).toEqual([]);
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
