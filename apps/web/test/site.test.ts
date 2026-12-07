import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";
import { type ModelInfo, models, type UnsupportedModelInfo, unsupportedModels } from "../wasm/dacctl_wasm.js";
import { BRAND_INFO, brandName } from "../src/brands.ts";
import { escapeHtml, h, html, raw } from "../src/html.ts";
import { demoName } from "../src/mocks/index.ts";
import { alternateSpellings, controlRows, renderPage } from "../src/pages.ts";
import {
  brandIdOf,
  createSite,
  LANGS,
  langOfPath,
  modelSlug,
  parsePath,
  type Route,
  routeKey,
  routePath,
  type Site,
  slugify,
  switchLangPath,
} from "../src/routes.ts";
import { pageMeta, robotsTxt, simulatorMeta } from "../src/seo.ts";
import { SITE_ORIGIN } from "../src/site-config.ts";
import { fileOf, generateSite, type StaticFile } from "../src/static-site.ts";
import type { ViewContext } from "../src/view.ts";
import { initWasm } from "./wasm.ts";

beforeAll(initWasm);

const image = (modelId: string) => `/assets/${modelId}.webp`;
const context = (site: Site, lang: "en" | "ko"): ViewContext => ({ site, lang, image, demo: demoName });

describe("addresses", () => {
  it("turn model ids into lower-case, hyphenated slugs", () => {
    expect(slugify("DC07 Pro")).toBe("dc07-pro");
    expect(slugify("  Fosi--Audio_ZH3!  ")).toBe("fosi-audio-zh3");
    expect(brandIdOf("fiio.btr25")).toBe("fiio");
    expect(modelSlug("fiio.btr25")).toBe("btr25");
    expect(modelSlug("ibasso.dc-tonfa")).toBe("dc-tonfa");
  });

  it("are the model ids themselves, so they stay as stable as the ids", () => {
    // Model ids are stable `brand.model` ids already written as slugs: the address is the id, split.
    for (const model of models()) {
      const [brand, name] = model.id.split(".");
      expect(slugify(brand), model.id).toBe(brand);
      expect(modelSlug(model.id), model.id).toBe(name);
    }
    const site = createSite(models(), unsupportedModels());
    const route = (id: string): Route => {
      const brand = site.brandOf(id);
      return { kind: "model", brand, model: brand.models.find((m) => m.id === id)! };
    };
    expect(routePath(route("fiio.btr25"), "en")).toBe("/fiio/btr25/");
    expect(routePath(route("fiio.btr25"), "ko")).toBe("/ko/fiio/btr25/");
    expect(routePath(route("ibasso.dc-tonfa"), "en")).toBe("/ibasso/dc-tonfa/");
    expect(routePath(route("nicehck.octave"), "ko")).toBe("/ko/nicehck/octave/");
    expect(routePath({ kind: "brand", brand: site.brandOf("fiio.btr25") }, "en")).toBe("/fiio/");
    expect(routePath({ kind: "home" }, "en")).toBe("/");
    expect(routePath({ kind: "home" }, "ko")).toBe("/ko/");
  });

  it("are unique, and no brand takes the Korean prefix", () => {
    const site = createSite(models(), unsupportedModels());
    const paths = site.routes.flatMap((route) => LANGS.map((lang) => routePath(route, lang)));
    expect(new Set(paths).size).toBe(paths.length);
    const brandSlugs = site.brands.map((b) => b.slug);
    expect(new Set(brandSlugs).size).toBe(brandSlugs.length);
    expect(brandSlugs).not.toContain("ko");
    for (const path of paths) expect(path).toMatch(/^\/(ko\/)?([a-z0-9]+(-[a-z0-9]+)*\/){0,2}$/);
  });

  it("give every supported model a page and every brand one, also a brand with only unsupported models", () => {
    const site = createSite(models(), unsupportedModels());
    const modelPages = site.routes.flatMap((r) => (r.kind === "model" ? [r.model.id] : []));
    expect(modelPages.sort()).toEqual(models().map((m) => m.id).sort());
    const brandPages = site.routes.flatMap((r) => (r.kind === "brand" ? [r.brand.id] : []));
    const brandIds = [...new Set([...models(), ...unsupportedModels()].map((m) => brandIdOf(m.id)))];
    expect(brandPages.sort()).toEqual(brandIds.sort());
    expect(site.routes[0]).toEqual({ kind: "home" });
  });

  it("put a brand with only unsupported models before the brand that follows it in the core", () => {
    const model = (id: string, vendor: string) => ({ id, vendor, name: id }) as ModelInfo;
    const unsupported = (id: string, vendor: string) => ({ id, vendor, name: id }) as UnsupportedModelInfo;
    const site = createSite([model("a.x", "A"), model("c.y", "C")], [unsupported("a.z", "A"), unsupported("b.w", "B"), unsupported("c.v", "C")]);
    expect(site.brands.map((b) => [b.id, b.name, b.models.length, b.unsupported.length])).toEqual([
      ["a", "A", 1, 1],
      ["b", "B", 0, 1],
      ["c", "C", 1, 1],
    ]);
    expect(site.routes.map((r) => (r.kind === "brand" ? r.brand.id : r.kind === "model" ? r.model.id : r.kind))).toEqual([
      "home",
      "a",
      "a.x",
      "b",
      "c",
      "c.y",
    ]);
  });

  it("are read back to their page and language", () => {
    const site = createSite(models(), unsupportedModels());
    for (const route of site.routes) {
      for (const lang of LANGS) {
        const path = routePath(route, lang);
        expect(routeKey(parsePath(site, path).route, parsePath(site, path).lang), path).toBe(routeKey(route, lang));
        // Without the trailing slash, and with index.html.
        expect(routeKey(parsePath(site, path.replace(/\/$/, "") || "/").route, lang)).toBe(routeKey(route, lang));
        expect(routeKey(parsePath(site, `${path}index.html`).route, lang)).toBe(routeKey(route, lang));
      }
    }
    for (const path of ["/nowhere/", "/fiio/nothing/", "/fiio/btr25/extra/", "/ko/nowhere", "/kofiio/"]) {
      expect(parsePath(site, path).route.kind, path).toBe("notFound");
    }
  });

  it("switch language by the /ko prefix", () => {
    expect(langOfPath("/ko/")).toBe("ko");
    expect(langOfPath("/ko")).toBe("ko");
    expect(langOfPath("/korea/")).toBe("en");
    expect(switchLangPath("/fiio/btr25/", "ko")).toBe("/ko/fiio/btr25/");
    expect(switchLangPath("/ko/fiio/btr25/", "en")).toBe("/fiio/btr25/");
    expect(switchLangPath("/", "ko")).toBe("/ko/");
    expect(switchLangPath("/ko/", "en")).toBe("/");
    expect(switchLangPath("/ko", "en")).toBe("/");
    expect(switchLangPath("/fiio/", "en")).toBe("/fiio/");
  });
});

describe("html", () => {
  it("escapes text and attribute values, and keeps markup", () => {
    expect(escapeHtml(`<a href="x">Tom & 'Jerry'</a>`)).toBe("&lt;a href=&quot;x&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/a&gt;");
    const name = `R&B "<b>"`;
    expect(html`<p title="${name}">${name}${raw("<br>")}</p>`.html).toBe("<p title=\"R&amp;B &quot;&lt;b&gt;&quot;\">R&amp;B &quot;&lt;b&gt;&quot;<br></p>");
    expect(h("img", { src: "/a.webp", alt: "", hidden: true, loading: null }).html).toBe('<img src="/a.webp" alt="" hidden>');
    expect(h("ul", {}, [h("li", {}, "a"), null, false, h("li", {}, 2)]).html).toBe("<ul><li>a</li><li>2</li></ul>");
  });
});

describe("model pages", () => {
  it("say how else a name is written, where the name invites it", () => {
    expect(alternateSpellings("DC-Tonfa")).toEqual(["DC Tonfa"]);
    expect(alternateSpellings("DX5 II")).toEqual(["DX5II"]);
    expect(alternateSpellings("BTR25")).toEqual([]);
    expect(alternateSpellings("SPACE II")).toEqual([]);
  });

  it("list everything the driver can change, with its values", () => {
    const tonfa = models().find((m) => m.id === "ibasso.dc-tonfa")!;
    expect(controlRows(tonfa, "en")).toContainEqual(["Gain", "Low, High"]);
    expect(controlRows(tonfa, "en")).toContainEqual(["Volume", "0 to 100"]);
    expect(controlRows(tonfa, "en")).toContainEqual(["Channel Balance", "L 10 to R 10"]);
    expect(controlRows(tonfa, "ko")).toContainEqual(["게인", "낮음, 높음"]);
    const btr25 = models().find((m) => m.id === "fiio.btr25")!;
    expect(controlRows(btr25, "en")[0]).toEqual(["Parametric EQ (PEQ)", "10 bands, 20 Hz to 20 kHz, gain -24 dB to +12 dB, Q 0.25 to 8"]);
    expect(controlRows(btr25, "en")).toContainEqual(["Global gain", "-24 dB to +12 dB"]);
    for (const model of models()) expect(controlRows(model, "en").length, model.id).toBeGreaterThan(0);
  });
});

describe("the static site", () => {
  let site: Site;
  let files: StaticFile[];
  const file = (path: string) => {
    const found = files.find((f) => f.path === path);
    if (!found) throw new Error(`no ${path}`);
    return found.content;
  };
  /** The page's own markup, without the shell around it. */
  const view = (doc: string) => doc.slice(doc.indexOf('<div id="page"'), doc.indexOf("</main>"));
  const attr = (doc: string, pattern: RegExp) => pattern.exec(doc)?.[1];
  const headOf = (doc: string) => doc.slice(0, doc.indexOf("</head>"));

  beforeAll(() => {
    site = createSite(models(), unsupportedModels());
    files = generateSite({
      template: readFileSync(new URL("../index.html", import.meta.url), "utf8"),
      site,
      image,
      demo: demoName,
      lastmod: "2026-12-07",
    });
  });

  const pages = () =>
    site.routes.flatMap((route) => LANGS.map((lang) => ({ route, lang, path: routePath(route, lang), doc: file(fileOf(routePath(route, lang))) })));

  it("has a file for every page in both languages, and 404.html, sitemap.xml and robots.txt", () => {
    expect(files).toHaveLength(site.routes.length * 2 + 3);
    expect(files.map((f) => f.path)).toContain("index.html");
    expect(files.map((f) => f.path)).toContain("ko/index.html");
    expect(files.map((f) => f.path)).toContain("fiio/btr25/index.html");
    expect(files.map((f) => f.path)).toContain("ko/fiio/btr25/index.html");
    expect(files.map((f) => f.path)).toContain("jcally/index.html");
    expect(new Set(files.map((f) => f.path)).size).toBe(files.length);
  });

  it("gives every page its language, a unique title and description, its canonical address and both languages", () => {
    const titles = new Set<string>();
    const descriptions = new Set<string>();
    for (const { route, lang, path, doc } of pages()) {
      expect(attr(doc, /<html lang="([^"]+)">/), path).toBe(lang);
      const title = attr(doc, /<title>([^<]+)<\/title>/)!;
      const description = attr(doc, /<meta name="description" content="([^"]+)">/)!;
      expect(title.length, path).toBeGreaterThan(10);
      expect(description.length, path).toBeGreaterThan(50);
      titles.add(title);
      descriptions.add(description);
      expect(attr(doc, /<link rel="canonical" href="([^"]+)">/), path).toBe(SITE_ORIGIN + path);
      const alternates = [...doc.matchAll(/<link rel="alternate" hreflang="([^"]+)" href="([^"]+)">/g)].map((m) => [m[1], m[2]]);
      expect(alternates, path).toEqual([
        ["en", SITE_ORIGIN + routePath(route, "en")],
        ["ko", SITE_ORIGIN + routePath(route, "ko")],
        ["x-default", SITE_ORIGIN + routePath(route, "en")],
      ]);
      expect(attr(doc, /<meta property="og:url" content="([^"]+)">/), path).toBe(SITE_ORIGIN + path);
      expect(attr(doc, /<meta property="og:image" content="([^"]+)">/), path).toMatch(/^https:\/\/dac\.leejaeyoung\.org\/.+\.(webp|png)$/);
      expect(headOf(doc), path).not.toMatch(/name="robots"|name="keywords"/);
      // The view was rendered for this page and language, as the browser would render it.
      expect(attr(doc, /<div id="page" data-route="([^"]+)">/), path).toBe(routeKey(route, lang));
      expect(view(doc), path).toContain(renderPage(context(site, lang), route).html);
    }
    expect(titles.size).toBe(site.routes.length * 2);
    expect(descriptions.size).toBe(site.routes.length * 2);
  });

  it("writes structured data: the web app on the home page, breadcrumbs on brand and model pages", () => {
    for (const { route, path, doc } of pages()) {
      const data = [...doc.matchAll(/<script type="application\/ld\+json">([^<]*)<\/script>/g)].map((m) => JSON.parse(m[1]));
      const types = data.map((d) => d["@type"]);
      if (route.kind === "home") expect(types, path).toEqual(["WebSite", "WebApplication"]);
      else expect(types, path).toEqual(["BreadcrumbList"]);
      if (route.kind === "model") {
        expect(data[0].itemListElement.map((i: { item: string }) => i.item)).toEqual([
          SITE_ORIGIN + routePath({ kind: "home" }, langOfPath(path)),
          SITE_ORIGIN + routePath({ kind: "brand", brand: route.brand }, langOfPath(path)),
          SITE_ORIGIN + path,
        ]);
      }
    }
    const app = JSON.parse(/<script type="application\/ld\+json">([^<]*)<\/script>\s*<script type="application\/ld\+json">([^<]*)<\/script>/.exec(file("index.html"))![2]);
    expect(app).toMatchObject({ "@type": "WebApplication", name: "DACctl", isAccessibleForFree: true, offers: { price: "0" } });
    expect(app.browserRequirements).toContain("WebHID");
  });

  it("shows a model page's heading, photo, controls and buttons without JavaScript", () => {
    const doc = view(file("fiio/btr25/index.html"));
    expect(doc).toContain('<h1 tabindex="-1">FiiO BTR25 web control</h1>');
    expect(doc).toContain('<img src="/assets/fiio.btr25.webp" alt="FiiO BTR25"');
    for (const [term, value] of controlRows(models().find((m) => m.id === "fiio.btr25")!, "en")) {
      expect(doc).toContain(`<dt>${escapeHtml(term)}</dt><dd>${escapeHtml(value)}</dd>`);
    }
    expect(doc).toContain('data-connect="fiio.btr25"');
    expect(doc).toContain(`href="/fiio/btr25/?demo=${demoName("fiio.btr25")}" rel="nofollow"`);
    expect(doc).toContain("not affiliated with or endorsed by FiiO");
    expect(doc).toContain("FiiO Control");
    const ko = view(file("ko/fiio/btr25/index.html"));
    expect(ko).toContain('<h1 tabindex="-1">FiiO BTR25 웹 컨트롤</h1>');
    expect(ko).toContain("FiiO(피오) BTR25");
    expect(ko).toContain("별도 드라이버나 앱을 설치할 필요가 없어요");
  });

  it("says an Unverified model is not confirmed on a real device, and links the report form", () => {
    const unverified = site.models.find((m) => !m.verified)!;
    const doc = view(file(fileOf(routePath({ kind: "model", brand: site.brandOf(unverified.id), model: unverified }, "en"))));
    expect(doc).toContain("not yet confirmed on a real device");
    expect(doc).toContain(`model=${encodeURIComponent(unverified.id)}`);
  });

  it("lists a brand's models with links, and its unsupported models with the reason", () => {
    const fiio = site.brandOf("fiio.btr25");
    const doc = view(file("fiio/index.html"));
    for (const model of fiio.models) expect(doc).toContain(`href="/fiio/${modelSlug(model.id)}/"`);
    for (const model of fiio.unsupported) expect(doc).toContain(escapeHtml(model.reason));
    const jcally = view(file("jcally/index.html"));
    expect(jcally).toContain("DACctl can&#39;t control any JCally model yet");
    for (const model of site.brandOf("jcally.jm20pro").unsupported) expect(jcally).toContain(escapeHtml(model.name));
  });

  it("links the home page to every brand page and model page", () => {
    const doc = view(file("index.html"));
    for (const route of site.routes.filter((r) => r.kind !== "home")) expect(doc).toContain(`href="${routePath(route, "en")}"`);
    const ko = view(file("ko/index.html"));
    for (const route of site.routes.filter((r) => r.kind !== "home")) expect(ko).toContain(`href="${routePath(route, "ko")}"`);
  });

  it("fills the shell's text and links in the page's language", () => {
    const en = file("fiio/btr25/index.html");
    expect(en).toContain('<span class="connect-label" data-i18n="connect.device">Connect device</span>');
    expect(en).toContain('<a class="logo" href="/"');
    expect(en).toMatch(/<a id="lang-toggle"[^>]* href="\/ko\/fiio\/btr25\/" hreflang="ko" lang="ko" aria-label="한국어로 보기"/);
    const ko = file("ko/fiio/btr25/index.html");
    expect(ko).toContain('<span class="connect-label" data-i18n="connect.device">장치 연결</span>');
    expect(ko).toContain('<a class="logo" href="/ko/"');
    expect(ko).toMatch(/<a id="lang-toggle"[^>]* href="\/fiio\/btr25\/" hreflang="en" lang="en" aria-label="View in English"/);
  });

  it("names brands as Korean buyers write them on the Korean pages", () => {
    for (const brand of site.brands) {
      const ko = BRAND_INFO[brand.id]?.ko;
      const title = attr(file(`ko/${brand.slug}/index.html`), /<title>([^<]+)<\/title>/)!;
      expect(title).toContain(brandName(brand, "ko"));
      if (ko) expect(title).toContain(`${brand.name}(${ko})`);
      expect(attr(file(`${brand.slug}/index.html`), /<title>([^<]+)<\/title>/)).not.toMatch(/[가-힣]/);
    }
  });

  it("lists exactly the pages in the sitemap, each with both languages", () => {
    const sitemap = file("sitemap.xml");
    const locs = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]);
    expect(locs.sort()).toEqual(pages().map((p) => SITE_ORIGIN + p.path).sort());
    expect(sitemap.match(/<lastmod>2026-12-07<\/lastmod>/g)).toHaveLength(locs.length);
    expect(sitemap.match(/<xhtml:link rel="alternate" hreflang="x-default"/g)).toHaveLength(locs.length);
    expect(sitemap).toContain(`<xhtml:link rel="alternate" hreflang="ko" href="${SITE_ORIGIN}/ko/fiio/btr25/"/>`);
    expect(sitemap.startsWith('<?xml version="1.0" encoding="UTF-8"?>')).toBe(true);
  });

  it("names the sitemap in robots.txt and keeps 404.html out of the index", () => {
    expect(file("robots.txt")).toBe(robotsTxt());
    expect(robotsTxt()).toContain(`Sitemap: ${SITE_ORIGIN}/sitemap.xml`);
    const notFound = file("404.html");
    expect(headOf(notFound)).toContain('<meta name="robots" content="noindex">');
    expect(headOf(notFound)).not.toContain('rel="canonical"');
    expect(view(notFound)).toContain('href="/fiio/"');
    expect(notFound).toMatch(/<a id="lang-toggle"[^>]* href="\/ko\/"/);
  });

  it("keeps simulators out of the index, pointing at the model's page", () => {
    const meta = pageMeta(context(site, "en"), { kind: "home" });
    expect(simulatorMeta(meta, "/fiio/btr25/")).toMatchObject({ robots: "noindex", canonical: `${SITE_ORIGIN}/fiio/btr25/` });
  });
});
