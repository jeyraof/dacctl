import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { CATALOGUES, lang, type Message, type MessageKey, placeholders, SWITCH_TO, t, tNodes, translate } from "../src/i18n.ts";

const keys = Object.keys(CATALOGUES.en) as MessageKey[];
const forms = (message: Message) => (typeof message === "string" ? [message] : [message.one, message.other]);

/** Messages that read the same in Korean: status names, technical words and patterns of names and numbers. */
const SAME_IN_KOREAN = new Set<MessageKey>([
  "status.verified",
  "status.unverified",
  "status.unsupported",
  "notice.deviceIds",
  "setting.left",
  "setting.right",
  "eq.switch",
  "eq.q",
  // TOPPING PEQ
  "eq.channelBoth",
  "eq.channelLeft",
  "eq.channelRight",
]);

describe("message catalogues", () => {
  it("give every message in both languages", () => {
    expect(Object.keys(CATALOGUES.ko).sort()).toEqual([...keys].sort());
    for (const key of keys) {
      for (const language of ["en", "ko"] as const) {
        for (const form of forms(CATALOGUES[language][key])) expect(form.trim(), `${language} ${key}`).not.toBe("");
      }
    }
  });

  it("use the same placeholders in both languages", () => {
    for (const key of keys) {
      expect([...placeholders(CATALOGUES.ko[key])].sort(), key).toEqual([...placeholders(CATALOGUES.en[key])].sort());
    }
  });

  it("count with {count} wherever a message has plural forms", () => {
    for (const language of ["en", "ko"] as const) {
      for (const key of keys) {
        const message = CATALOGUES[language][key];
        if (typeof message !== "string") {
          expect(placeholders(message.one).has("count") && placeholders(message.other).has("count"), key).toBe(true);
        }
      }
    }
  });

  it("are translated, apart from the words that stay the same", () => {
    const same = keys.filter((key) => JSON.stringify(CATALOGUES.ko[key]) === JSON.stringify(CATALOGUES.en[key]));
    expect(same.sort()).toEqual([...SAME_IN_KOREAN].sort());
    for (const key of keys.filter((k) => !SAME_IN_KOREAN.has(k))) {
      for (const form of forms(CATALOGUES.ko[key])) expect(form, key).toMatch(/[가-힣]/);
    }
  });

  it("keep the status names in English", () => {
    for (const key of ["status.verified", "status.unverified", "status.unsupported"] as const) {
      expect(translate("ko", key)).toBe(translate("en", key));
    }
  });

  it("say the three safety facts of the start screen", () => {
    expect(translate("en", "start.factApply", { apply: translate("en", "eq.apply") })).toBe(
      "Most settings change right away; EQ band edits wait until you press Apply to device.",
    );
    expect(translate("ko", "start.factApply", { apply: translate("ko", "eq.apply") })).toBe(
      "대부분의 설정은 바로 바뀌고, EQ 밴드 편집은 장치에 적용을 눌러야 반영돼요.",
    );
  });
});

describe("translate", () => {
  it("fills placeholders, and leaves unknown ones", () => {
    expect(translate("en", "start.connectModel", { name: "BTR25" })).toBe("Connect BTR25");
    expect(translate("ko", "start.connectModel", { name: "BTR25" })).toBe("BTR25 연결");
    expect(translate("en", "start.connectModel")).toBe("Connect {name}");
  });

  it("picks plural forms by count", () => {
    expect(translate("en", "start.shown", { count: 1 })).toBe("1 model shown.");
    expect(translate("en", "start.shown", { count: 0 })).toBe("0 models shown.");
    expect(translate("en", "start.shown", { count: 33 })).toBe("33 models shown.");
    expect(translate("ko", "start.shown", { count: 1 })).toBe("모델 1개가 표시돼요.");
    expect(translate("en", "start.footnote", { count: 1, unsupported: "Unsupported" })).toBe(
      "Not on the list? 1 model is known not to work yet; Unsupported in the sidebar says why.",
    );
  });

  it("is English outside a page", () => {
    expect(lang).toBe("en");
    expect(t("connect.device")).toBe("Connect device");
  });
});

describe("tNodes", () => {
  it("puts nodes where their placeholders are", () => {
    const strong = { strong: true } as unknown as Node;
    expect(tNodes("start.factApply", { apply: strong })).toEqual(["Most settings change right away; EQ band edits wait until you press ", strong, "."]);
    const button = { button: true } as unknown as Node;
    expect(tNodes("start.footnote", { count: 18, unsupported: button })).toEqual([
      "Not on the list? 18 models are known not to work yet; ",
      button,
      " in the sidebar says why.",
    ]);
  });
});

describe("the language button", () => {
  it("names each language in that language", () => {
    expect(SWITCH_TO).toEqual({ en: "View in English", ko: "한국어로 보기" });
  });
});

describe("index.html", () => {
  const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  const body = html.slice(html.indexOf("<body>"));

  it("takes its text from the catalogues", () => {
    const used = [...body.matchAll(/data-i18n(?:-label|-tip)?="([^"]+)"/g)].map((m) => m[1]);
    expect(used.length).toBeGreaterThan(0);
    expect(used.filter((key) => !(key in CATALOGUES.en))).toEqual([]);
  });

  it("has no English of its own in the page", () => {
    // Text between tags and labels, outside comments and scripts: only the logo's letters are left.
    const markup = body.replace(/<!--[\s\S]*?-->/g, "").replace(/<script[\s\S]*?<\/script>/g, "");
    const text = [...markup.matchAll(/>([^<]+)</g)].map((m) => m[1].trim()).filter((s) => s !== "");
    expect(text).toEqual(["DAC", "ctl"]);
    expect(markup).not.toMatch(/(aria-label|data-tip|title|placeholder)="/);
  });
});
