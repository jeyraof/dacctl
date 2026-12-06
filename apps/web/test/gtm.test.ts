import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

/**
 * The Google tag: an inline script in index.html's <head> that loads Google Tag Manager on the production
 * host only. It is run here against stand-ins for `window`, `document` and `location`.
 */
describe("index.html Google tag script", () => {
  const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  const head = html.slice(0, html.indexOf("</head>"));
  const scripts = [...head.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
  const code = scripts.filter((s) => s.includes("googletagmanager.com"));

  function run(hostname: string) {
    const appended: { tagName: string; async: boolean; src: string }[] = [];
    const document = {
      createElement: (tagName: string) => ({ tagName, async: false, src: "" }),
      head: { appendChild: (el: (typeof appended)[number]) => void appended.push(el) },
    };
    const window: { dataLayer?: unknown[]; gtag?: unknown } = {};
    new Function("window", "document", "location", code[0])(window, document, { hostname });
    return { appended, window };
  }

  it("is one inline script in <head>, and the only place index.html loads Google Tag Manager from", () => {
    expect(code).toHaveLength(1);
    expect(html.split("googletagmanager.com")).toHaveLength(2);
  });

  it("on dac.leejaeyoung.org, queues the js entry and appends one async gtm.js script", () => {
    const { appended, window } = run("dac.leejaeyoung.org");
    expect(appended).toEqual([
      { tagName: "script", async: true, src: "https://www.googletagmanager.com/gtm.js?id=GTM-WXPJJ742" },
    ]);
    expect(typeof window.gtag).toBe("function");
    // Like the snippet's gtag(): it pushes the arguments object itself, not an array.
    expect(window.dataLayer).toHaveLength(1);
    const entry = window.dataLayer![0];
    expect(Object.prototype.toString.call(entry)).toBe("[object Arguments]");
    expect(Array.from(entry as ArrayLike<unknown>)).toEqual(["js", expect.any(Date)]);
  });

  it("does nothing on any other host", () => {
    for (const hostname of [
      "localhost",
      "127.0.0.1",
      "[::1]",
      "jeyraof.github.io",
      "leejaeyoung.org",
      "www.dac.leejaeyoung.org",
      "dac.leejaeyoung.org.example.com",
      "",
    ]) {
      expect(run(hostname), hostname).toEqual({ appended: [], window: {} });
    }
  });
});
