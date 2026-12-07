import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  LANG_KEY,
  LIST_SECTIONS,
  loadLang,
  loadSectionOpen,
  loadSidebarCollapsed,
  loadTheme,
  otherLang,
  otherTheme,
  preferredLang,
  SIDEBAR_COLLAPSED_KEY,
  saveLang,
  saveSectionOpen,
  saveSidebarCollapsed,
  saveTheme,
  THEME_KEY,
} from "../src/prefs.ts";

function memoryStore(initial: Record<string, string> = {}) {
  const items = new Map(Object.entries(initial));
  return {
    items,
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
  };
}

describe("sidebar preference", () => {
  it("is expanded unless stored as collapsed", () => {
    expect(loadSidebarCollapsed(memoryStore())).toBe(false);
    expect(loadSidebarCollapsed(memoryStore({ [SIDEBAR_COLLAPSED_KEY]: "0" }))).toBe(false);
    expect(loadSidebarCollapsed(memoryStore({ [SIDEBAR_COLLAPSED_KEY]: "yes" }))).toBe(false);
    expect(loadSidebarCollapsed(memoryStore({ [SIDEBAR_COLLAPSED_KEY]: "1" }))).toBe(true);
  });

  it("is stored as 1 or 0 under dacctl.sidebarCollapsed", () => {
    const store = memoryStore();
    saveSidebarCollapsed(store, true);
    expect(store.items.get("dacctl.sidebarCollapsed")).toBe("1");
    saveSidebarCollapsed(store, false);
    expect(store.items.get("dacctl.sidebarCollapsed")).toBe("0");
  });
});

describe("theme preference", () => {
  it("follows the system (null) unless light or dark is stored", () => {
    expect(loadTheme(memoryStore())).toBeNull();
    expect(loadTheme(memoryStore({ [THEME_KEY]: "sepia" }))).toBeNull();
    expect(loadTheme(memoryStore({ [THEME_KEY]: "light" }))).toBe("light");
    expect(loadTheme(memoryStore({ [THEME_KEY]: "dark" }))).toBe("dark");
  });

  it("is stored under dacctl.theme and toggles between light and dark", () => {
    const store = memoryStore();
    saveTheme(store, otherTheme("light"));
    expect(store.items.get("dacctl.theme")).toBe("dark");
    expect(otherTheme("dark")).toBe("light");
  });
});

describe("language preference", () => {
  it("follows the browser (null) unless en or ko is stored", () => {
    expect(loadLang(memoryStore())).toBeNull();
    expect(loadLang(memoryStore({ [LANG_KEY]: "ja" }))).toBeNull();
    expect(loadLang(memoryStore({ [LANG_KEY]: "ko-KR" }))).toBeNull();
    expect(loadLang(memoryStore({ [LANG_KEY]: "en" }))).toBe("en");
    expect(loadLang(memoryStore({ [LANG_KEY]: "ko" }))).toBe("ko");
  });

  it("is stored under dacctl.lang and toggles between en and ko", () => {
    const store = memoryStore();
    saveLang(store, otherLang("en"));
    expect(store.items.get("dacctl.lang")).toBe("ko");
    expect(otherLang("ko")).toBe("en");
  });

  it("defaults to the first of the browser's languages that is Korean or English, else English", () => {
    expect(preferredLang(["ko-KR", "en-US"])).toBe("ko");
    expect(preferredLang(["ko"])).toBe("ko");
    expect(preferredLang(["KO-kr"])).toBe("ko");
    expect(preferredLang(["en-US", "ko-KR"])).toBe("en");
    expect(preferredLang(["ja-JP", "ko", "en"])).toBe("ko");
    expect(preferredLang(["ja-JP", "en-GB", "ko"])).toBe("en");
    expect(preferredLang(["ja-JP", "zh-CN"])).toBe("en");
    expect(preferredLang(["kok-IN"])).toBe("en");
    expect(preferredLang([])).toBe("en");
  });
});

describe("device list section preferences", () => {
  it("open Unverified and collapse Unsupported by default", () => {
    expect(loadSectionOpen(memoryStore(), "unverified")).toBe(true);
    expect(loadSectionOpen(memoryStore(), "unsupported")).toBe(false);
  });

  it("follow a stored 1 or 0, and ignore anything else", () => {
    const { unverified, unsupported } = LIST_SECTIONS;
    expect(loadSectionOpen(memoryStore({ [unverified.key]: "0" }), "unverified")).toBe(false);
    expect(loadSectionOpen(memoryStore({ [unverified.key]: "1" }), "unverified")).toBe(true);
    expect(loadSectionOpen(memoryStore({ [unverified.key]: "no" }), "unverified")).toBe(true);
    expect(loadSectionOpen(memoryStore({ [unsupported.key]: "1" }), "unsupported")).toBe(true);
    expect(loadSectionOpen(memoryStore({ [unsupported.key]: "0" }), "unsupported")).toBe(false);
    expect(loadSectionOpen(memoryStore({ [unsupported.key]: "true" }), "unsupported")).toBe(false);
    // Each section has its own key.
    expect(loadSectionOpen(memoryStore({ [unverified.key]: "0" }), "unsupported")).toBe(false);
    expect(loadSectionOpen(memoryStore({ [unsupported.key]: "1" }), "unverified")).toBe(true);
  });

  it("are stored as 1 or 0 under dacctl.unverifiedOpen and dacctl.unsupportedOpen", () => {
    const store = memoryStore();
    saveSectionOpen(store, "unverified", false);
    saveSectionOpen(store, "unsupported", true);
    expect(Object.fromEntries(store.items)).toEqual({ "dacctl.unverifiedOpen": "0", "dacctl.unsupportedOpen": "1" });
    expect(loadSectionOpen(store, "unverified")).toBe(false);
    expect(loadSectionOpen(store, "unsupported")).toBe(true);
    saveSectionOpen(store, "unverified", true);
    saveSectionOpen(store, "unsupported", false);
    expect(Object.fromEntries(store.items)).toEqual({ "dacctl.unverifiedOpen": "1", "dacctl.unsupportedOpen": "0" });
  });
});

/**
 * The first inline script in index.html's <head> applies the stored choices before the first paint and sets
 * the page's language from its address. It is run here against stand-ins for `document`, `localStorage`,
 * `navigator` and `location`. (The other one is the Google tag, test/gtm.test.ts.)
 */
describe("index.html head script", () => {
  const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  const head = html.slice(0, html.indexOf("</head>"));
  const scripts = [...head.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
  const code = scripts.filter((s) => s.includes("localStorage"));

  type Navigator = { languages?: readonly string[]; language: string };
  const ENGLISH: Navigator = { languages: ["en-US"], language: "en-US" };

  function execute(
    stored: Record<string, string> | "throws",
    { navigator = ENGLISH, path = "/", search = "", hash = "" }: { navigator?: Navigator; path?: string; search?: string; hash?: string } = {},
  ) {
    const dataset: Record<string, string> = {};
    const meta = { content: "light dark" };
    const root = { dataset, lang: "en" };
    const document = { documentElement: root, querySelector: () => meta };
    const localStorage =
      stored === "throws"
        ? {
            getItem: () => {
              throw new Error("SecurityError");
            },
          }
        : memoryStore(stored);
    const replaced: string[] = [];
    const location = { pathname: path, search, hash, replace: (to: string) => void replaced.push(to) };
    new Function("document", "localStorage", "navigator", "location", code[0])(document, localStorage, navigator, location);
    return { dataset, colorScheme: meta.content, lang: root.lang, replaced };
  }

  function run(stored: Record<string, string> | "throws") {
    const { dataset, colorScheme } = execute(stored);
    return { dataset, colorScheme };
  }

  /** Where the home page sends a visitor (`null`: nowhere), with the browser's languages as given. */
  const redirectOf = (stored: Record<string, string> | "throws", languages: readonly string[] | undefined, language = "en-US") =>
    execute(stored, { navigator: { languages, language } }).replaced[0] ?? null;

  it("sets <html lang> from the address, whatever is stored", () => {
    const choices: Record<string, string>[] = [{}, { [LANG_KEY]: "ko" }, { [LANG_KEY]: "en" }];
    for (const stored of choices) {
      expect(execute(stored, { path: "/ko/" }).lang).toBe("ko");
      expect(execute(stored, { path: "/ko" }).lang).toBe("ko");
      expect(execute(stored, { path: "/ko/fiio/btr25/" }).lang).toBe("ko");
      expect(execute(stored, { path: "/fiio/btr25/" }).lang).toBe("en");
      expect(execute(stored, { path: "/korea/" }).lang).toBe("en");
      expect(execute(stored, { path: "/" }).lang).toBe("en");
    }
  });

  it("sends the home page to /ko/ for the stored language, keeping the query and fragment", () => {
    expect(execute({ [LANG_KEY]: "ko" }, { search: "?demo=tonfa", hash: "#x" }).replaced).toEqual(["/ko/?demo=tonfa#x"]);
    expect(redirectOf({ [LANG_KEY]: "ko" }, ["en-US"])).toBe("/ko/");
    expect(redirectOf({ [LANG_KEY]: "en" }, ["ko-KR"])).toBeNull();
  });

  it("else for the browser's language, as preferredLang picks it", () => {
    const cases: (readonly string[])[] = [["ko-KR", "en-US"], ["en-US", "ko"], ["ja-JP", "ko"], ["ja-JP", "zh-CN"], ["KO"], []];
    for (const languages of cases) {
      const expected = preferredLang(languages) === "ko" ? "/ko/" : null;
      expect(redirectOf({}, languages, languages[0] ?? "en-US")).toBe(expected);
      expect(redirectOf({ [LANG_KEY]: "fr" }, languages, languages[0] ?? "en-US")).toBe(expected);
      expect(redirectOf("throws", languages, languages[0] ?? "en-US")).toBe(expected);
    }
    // Without `navigator.languages`, or with it empty, `navigator.language` decides.
    expect(redirectOf({}, undefined, "ko-KR")).toBe("/ko/");
    expect(redirectOf({}, [], "ko")).toBe("/ko/");
    expect(redirectOf({}, undefined, "de-DE")).toBeNull();
  });

  it("never sends any other page anywhere, nor an English visitor with nothing stored (a search engine)", () => {
    const korean = { navigator: { languages: ["ko-KR"], language: "ko-KR" } };
    for (const path of ["/ko/", "/fiio/", "/fiio/btr25/", "/index.html", "/404.html", "/nowhere"]) {
      expect(execute({ [LANG_KEY]: "ko" }, { ...korean, path }).replaced, path).toEqual([]);
    }
    expect(execute({}).replaced).toEqual([]);
  });

  it("is the first inline script there, and the only one that reads storage", () => {
    expect(code).toHaveLength(1);
    expect(scripts[0]).toBe(code[0]);
  });

  it("applies the stored sidebar and theme to <html> and the color-scheme meta", () => {
    expect(run({ [SIDEBAR_COLLAPSED_KEY]: "1", [THEME_KEY]: "dark" })).toEqual({
      dataset: { sidebar: "collapsed", theme: "dark" },
      colorScheme: "dark",
    });
    expect(run({ [SIDEBAR_COLLAPSED_KEY]: "0", [THEME_KEY]: "light" })).toEqual({
      dataset: { theme: "light" },
      colorScheme: "light",
    });
  });

  it("leaves the defaults with nothing or junk stored, or no storage", () => {
    const defaults = { dataset: {}, colorScheme: "light dark" };
    expect(run({})).toEqual(defaults);
    expect(run({ [THEME_KEY]: "sepia" })).toEqual(defaults);
    expect(run("throws")).toEqual(defaults);
  });
});
