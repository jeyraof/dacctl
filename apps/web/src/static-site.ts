import { escapeHtml } from "./html.ts";
import { CATALOGUES, type MessageKey, SWITCH_TO, translate } from "./i18n.ts";
import { renderPage } from "./pages.ts";
import { otherLang } from "./prefs.ts";
import { LANGS, type Route, routeKey, routePath, type Site, switchLangPath } from "./routes.ts";
import { headTags, pageMeta, robotsTxt, sitemapXml } from "./seo.ts";
import { flagMarkup } from "./shell.ts";
import type { ViewContext } from "./view.ts";

/**
 * The static site the build writes (scripts/prerender.ts): every page of routes.ts in both languages as its
 * own HTML file, with its view, text and metadata already in it, so it reads without JavaScript and search
 * engines see each page as it is. Then the app's script takes the page over (router.ts). Also 404.html
 * (what GitHub Pages serves for an unknown address), sitemap.xml and robots.txt.
 *
 * Pure: the built index.html comes in as the template, the files go out as text.
 */

export interface StaticSiteInput {
  /** The built index.html: the app shell, with the built script and style sheet. */
  readonly template: string;
  readonly site: Site;
  /** A model's photo as the build serves it (a URL from the site's root), or `undefined`. */
  image(modelId: string): string | undefined;
  /** The `?demo=` value of a model's simulator, or `undefined`. */
  demo(modelId: string): string | undefined;
  /** The sitemap's `lastmod`, YYYY-MM-DD. */
  readonly lastmod: string;
}

export interface StaticFile {
  /** Where it goes in the output, such as "fiio/btr25/index.html". */
  readonly path: string;
  readonly content: string;
}

/** The output file of a page's address: "/fiio/btr25/" → "fiio/btr25/index.html". */
export function fileOf(path: string): string {
  return `${path.slice(1)}index.html`;
}

function replaceOnce(text: string, pattern: RegExp, replacement: (...groups: string[]) => string): string {
  let found = false;
  const out = text.replace(pattern, (...match: string[]) => {
    found = true;
    return replacement(...match);
  });
  if (!found) throw new Error(`the template has no ${pattern}`);
  return out;
}

const known = (key: string): key is MessageKey => key in CATALOGUES.en;

/**
 * Fills the shell's static text as shell.ts does in the browser (`applyStaticText`): `data-i18n` gives an
 * empty element its text, `data-i18n-label` an `aria-label` and `data-i18n-tip` a `data-tip`.
 */
export function fillStaticText(markup: string, lang: (typeof LANGS)[number]): string {
  const withAttrs = markup.replace(/<(\w+)(\s[^>]*?\bdata-i18n-(?:label|tip)="[^"]*"[^>]*)>/g, (tag, name: string, rest: string) => {
    let extra = "";
    const label = /\bdata-i18n-label="([^"]+)"/.exec(rest)?.[1];
    const tip = /\bdata-i18n-tip="([^"]+)"/.exec(rest)?.[1];
    if (label && known(label)) extra += ` aria-label="${escapeHtml(translate(lang, label))}"`;
    if (tip && known(tip)) extra += ` data-tip="${escapeHtml(translate(lang, tip))}"`;
    return extra ? `<${name}${rest}${extra}>` : tag;
  });
  return withAttrs.replace(/(<(\w+)\s[^>]*?\bdata-i18n="([^"]+)"[^>]*>)(<\/\2>)/g, (whole, open: string, _name: string, key: string, close: string) =>
    known(key) ? `${open}${escapeHtml(translate(lang, key))}${close}` : whole,
  );
}

/** One page as a document: the template with the page's language, metadata, shell text and view. */
export function renderDocument(input: StaticSiteInput, route: Route, lang: (typeof LANGS)[number]): string {
  const ctx: ViewContext = { site: input.site, lang, image: input.image, demo: input.demo };
  const meta = pageMeta(ctx, route);
  const path = routePath(route, lang);
  const next = otherLang(lang);
  // The not-found page has no address of its own: its language link goes to the other language's home page.
  const otherPage = route.kind === "notFound" ? routePath({ kind: "home" }, next) : switchLangPath(path, next);
  let doc = input.template;
  doc = replaceOnce(doc, /<html lang="[^"]*">/, () => `<html lang="${lang}">`);
  doc = replaceOnce(doc, /<title>[^<]*<\/title>/, () => `<title>${escapeHtml(meta.title)}</title>\n    ${headTags(meta).html}`);
  doc = fillStaticText(doc, lang);
  doc = replaceOnce(doc, /<a class="logo" href="[^"]*"/, () => `<a class="logo" href="${routePath({ kind: "home" }, lang)}"`);
  doc = replaceOnce(
    doc,
    /<a id="lang-toggle"([^>]*)><\/a>/,
    (_, rest: string) =>
      `<a id="lang-toggle"${rest} href="${otherPage}" hreflang="${next}" lang="${next}" aria-label="${escapeHtml(SWITCH_TO[next])}" data-tip="${escapeHtml(
        SWITCH_TO[next],
      )}">${flagMarkup(next, "flag-clip-static")}</a>`,
  );
  doc = replaceOnce(
    doc,
    /<div id="page"><\/div>/,
    () => `<div id="page" data-route="${routeKey(route, lang)}">${renderPage(ctx, route).html}</div>`,
  );
  return doc;
}

/** Every file of the static site. */
export function generateSite(input: StaticSiteInput): StaticFile[] {
  const pages = input.site.routes.flatMap((route) =>
    LANGS.map((lang) => ({ path: fileOf(routePath(route, lang)), content: renderDocument(input, route, lang) })),
  );
  return [
    ...pages,
    { path: "404.html", content: renderDocument(input, { kind: "notFound" }, "en") },
    { path: "sitemap.xml", content: sitemapXml(input.site, input.lastmod) },
    { path: "robots.txt", content: robotsTxt() },
  ];
}
