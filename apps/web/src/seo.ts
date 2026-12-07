import type { ModelInfo } from "../wasm/dacctl_wasm.js";
import { brandName } from "./brands.ts";
import { escapeHtml, type Html, html, raw } from "./html.ts";
import { translate } from "./i18n.ts";
import type { Lang } from "./prefs.ts";
import { brandFeatures, modelFeatures } from "./pages.ts";
import { type Brand, LANGS, type Route, routePath, type Site } from "./routes.ts";
import { SITE_NAME, SITE_ORIGIN, SITE_VERIFICATION } from "./site-config.ts";
import type { ViewContext } from "./view.ts";

/**
 * What each page tells search engines and link previews: title, description, canonical address, its
 * address in the other language (hreflang), Open Graph and Twitter card, and structured data (JSON-LD).
 * The build writes it into each page's <head> (static-site.ts); the browser replaces it when the user
 * moves to another page (router.ts). Also the sitemap and robots.txt.
 */

export interface Alternate {
  /** "en", "ko" or "x-default". */
  readonly hreflang: string;
  readonly href: string;
}

export interface PageMeta {
  readonly lang: Lang;
  readonly title: string;
  readonly description: string;
  /** The page's absolute address; `null` for the not-found page, which has none. */
  readonly canonical: string | null;
  /** The same page in each language, and the default (English). Empty for the not-found page. */
  readonly alternates: readonly Alternate[];
  /** "noindex" for pages that must not be listed (not found, simulators), else `null`. */
  readonly robots: string | null;
  /** og:image: an absolute URL. */
  readonly image: string;
  readonly imageAlt: string;
  readonly jsonLd: readonly object[];
}

/** An address from the site's root as an absolute URL. */
export function absoluteUrl(path: string): string {
  return SITE_ORIGIN + path;
}

/** "a, b, c" for up to `max` names, "a, b, c and more" beyond. */
function someNames(names: readonly string[], max: number, lang: Lang): string {
  const list = names.slice(0, max).join(", ");
  return names.length > max ? translate(lang, "meta.andMore", { list }) : list;
}

/** The site's icon, the preview image of pages without a product photo. */
const SITE_IMAGE = "/apple-touch-icon.png";

/** The photo of a brand's first model that has one (supported models first), for the brand page's preview. */
function brandImage(ctx: ViewContext, brand: Brand): { path: string; alt: string } | undefined {
  for (const model of [...brand.models, ...brand.unsupported]) {
    const path = ctx.image(model.id);
    if (path) return { path, alt: `${brand.name} ${model.name}` };
  }
  return undefined;
}

function alternates(route: Route): Alternate[] {
  return [
    ...LANGS.map((lang) => ({ hreflang: lang, href: absoluteUrl(routePath(route, lang)) })),
    { hreflang: "x-default", href: absoluteUrl(routePath(route, "en")) },
  ];
}

function breadcrumbs(items: { name: string; path: string }[]): object {
  return {
    "@context": "https://schema.org",
    "@type": "BreadcrumbList",
    itemListElement: items.map((item, i) => ({ "@type": "ListItem", position: i + 1, name: item.name, item: absoluteUrl(item.path) })),
  };
}

/** The metadata of `route` in `ctx.lang`. */
export function pageMeta(ctx: ViewContext, route: Route): PageMeta {
  const { lang, site } = ctx;
  const t = (key: Parameters<typeof translate>[1], params?: Readonly<Record<string, string | number>>) => translate(lang, key, params);
  const home = routePath({ kind: "home" }, lang);
  const base = {
    lang,
    canonical: route.kind === "notFound" ? null : absoluteUrl(routePath(route, lang)),
    alternates: route.kind === "notFound" ? [] : alternates(route),
    robots: route.kind === "notFound" ? "noindex" : null,
  };
  switch (route.kind) {
    case "home": {
      const brands = site.brands.filter((b) => b.models.length > 0).map((b) => brandName(b, lang));
      const description = t("meta.homeDescription", { brands: brands.join(", ") });
      return {
        ...base,
        title: t("meta.homeTitle"),
        description,
        image: absoluteUrl(SITE_IMAGE),
        imageAlt: t("meta.logoAlt"),
        jsonLd: [
          { "@context": "https://schema.org", "@type": "WebSite", name: SITE_NAME, url: absoluteUrl("/"), inLanguage: lang },
          {
            "@context": "https://schema.org",
            "@type": "WebApplication",
            name: SITE_NAME,
            url: absoluteUrl(home),
            description,
            applicationCategory: "MultimediaApplication",
            operatingSystem: "Windows, macOS, Linux, ChromeOS",
            browserRequirements: t("meta.browserRequirements"),
            offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
            isAccessibleForFree: true,
            inLanguage: lang,
          },
        ],
      };
    }
    case "brand": {
      const { brand } = route;
      const name = brandName(brand, lang);
      const image = brandImage(ctx, brand);
      const supported = brand.models.length > 0;
      const names = (supported ? brand.models : brand.unsupported).map((m) => m.name);
      return {
        ...base,
        title: supported ? t("meta.brandTitle", { brand: name }) : t("meta.brandNoneTitle", { brand: name }),
        description: supported
          ? t("meta.brandDescription", {
              brand: name,
              models: someNames(names, 3, lang),
              features: brandFeatures(brand.models, lang),
            })
          : t("meta.brandNoneDescription", { brand: name, models: someNames(names, 3, lang) }),
        image: absoluteUrl(image?.path ?? SITE_IMAGE),
        imageAlt: image?.alt ?? t("meta.logoAlt"),
        jsonLd: [
          breadcrumbs([
            { name: SITE_NAME, path: home },
            { name: brand.name, path: routePath(route, lang) },
          ]),
        ],
      };
    }
    case "model": {
      const { brand, model } = route;
      const name = brandName(brand, lang);
      const photo = ctx.image(model.id);
      return {
        ...base,
        title: t("meta.modelTitle", { brand: name, name: model.name, features: modelFeatures(model, 2, lang) }),
        description: t("meta.modelDescription", { brand: name, name: model.name, features: modelFeatures(model, 4, lang) }),
        image: absoluteUrl(photo ?? SITE_IMAGE),
        imageAlt: photo ? `${brand.name} ${model.name}` : t("meta.logoAlt"),
        jsonLd: [
          breadcrumbs([
            { name: SITE_NAME, path: home },
            { name: brand.name, path: routePath({ kind: "brand", brand }, lang) },
            { name: model.name, path: routePath(route, lang) },
          ]),
        ],
      };
    }
    case "notFound":
      return {
        ...base,
        title: t("meta.notFoundTitle"),
        description: t("page.notFoundBody"),
        image: absoluteUrl(SITE_IMAGE),
        imageAlt: t("meta.logoAlt"),
        jsonLd: [],
      };
  }
}

/**
 * The metadata of a simulator's address (`?demo=`): not to be listed, and pointing at the model's page as
 * the one to list instead.
 */
export function simulatorMeta(meta: PageMeta, modelPage: string | null): PageMeta {
  return { ...meta, robots: "noindex", canonical: modelPage ? absoluteUrl(modelPage) : meta.canonical };
}

const OG_LOCALES: Readonly<Record<Lang, string>> = { en: "en_US", ko: "ko_KR" };

/** The verification tags of the search engines that have a token (site-config.ts). */
function verificationTags(): Html[] {
  const names = { google: "google-site-verification", naver: "naver-site-verification", bing: "msvalidate.01" } as const;
  return Object.entries(names).flatMap(([engine, name]) => {
    const token = SITE_VERIFICATION[engine as keyof typeof names];
    return token ? [html`<meta name="${name}" content="${token}">`] : [];
  });
}

/** JSON in a <script>: `<` escaped, so no text in it can close the element. */
function jsonScript(data: object): Html {
  return raw(`<script type="application/ld+json">${JSON.stringify(data).replace(/</g, "\\u003c")}</script>`);
}

/**
 * The tags of `meta` for <head>, one per line, without <title> (set apart). `router.ts` removes the same
 * kinds of tag (`HEAD_SELECTOR`) before it adds them for another page. The verification tags are the
 * same on every page and stay.
 */
export function headTags(meta: PageMeta, { verification = true } = {}): Html {
  const other = LANGS.filter((lang) => lang !== meta.lang);
  const tags: Html[] = [
    html`<meta name="description" content="${meta.description}">`,
    ...(meta.canonical ? [html`<link rel="canonical" href="${meta.canonical}">`] : []),
    ...meta.alternates.map((alt) => html`<link rel="alternate" hreflang="${alt.hreflang}" href="${alt.href}">`),
    ...(meta.robots ? [html`<meta name="robots" content="${meta.robots}">`] : []),
    html`<meta property="og:type" content="website">`,
    html`<meta property="og:site_name" content="${SITE_NAME}">`,
    html`<meta property="og:title" content="${meta.title}">`,
    html`<meta property="og:description" content="${meta.description}">`,
    ...(meta.canonical ? [html`<meta property="og:url" content="${meta.canonical}">`] : []),
    html`<meta property="og:image" content="${meta.image}">`,
    html`<meta property="og:image:alt" content="${meta.imageAlt}">`,
    html`<meta property="og:locale" content="${OG_LOCALES[meta.lang]}">`,
    ...other.map((lang) => html`<meta property="og:locale:alternate" content="${OG_LOCALES[lang]}">`),
    html`<meta name="twitter:card" content="summary">`,
    ...(verification ? verificationTags() : []),
    ...meta.jsonLd.map(jsonScript),
  ];
  return raw(tags.map((tag) => tag.html).join("\n    "));
}

/** The head tags `headTags` writes that differ by page, for removing them before writing another page's. */
export const HEAD_SELECTOR = [
  'meta[name="description"]',
  'link[rel="canonical"]',
  'link[rel="alternate"][hreflang]',
  'meta[name="robots"]',
  'meta[property^="og:"]',
  'meta[name^="twitter:"]',
  'script[type="application/ld+json"]',
].join(", ");

/** Every page's address in every language, each with its alternates: what the sitemap lists. */
export function sitemapEntries(site: Site): { loc: string; alternates: Alternate[] }[] {
  return site.routes.flatMap((route) => LANGS.map((lang) => ({ loc: absoluteUrl(routePath(route, lang)), alternates: alternates(route) })));
}

/** sitemap.xml: every page in both languages, with its alternates (hreflang) and `lastmod` (YYYY-MM-DD). */
export function sitemapXml(site: Site, lastmod: string): string {
  const urls = sitemapEntries(site).map(
    ({ loc, alternates }) =>
      `  <url>\n    <loc>${escapeHtml(loc)}</loc>\n    <lastmod>${lastmod}</lastmod>\n${alternates
        .map((alt) => `    <xhtml:link rel="alternate" hreflang="${alt.hreflang}" href="${escapeHtml(alt.href)}"/>`)
        .join("\n")}\n  </url>`,
  );
  return `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n${urls.join(
    "\n",
  )}\n</urlset>\n`;
}

/** robots.txt: everything may be crawled; the sitemap is named. */
export function robotsTxt(): string {
  return `User-agent: *\nAllow: /\n\nSitemap: ${absoluteUrl("/sitemap.xml")}\n`;
}

/** The title of the page while a device is open on it. */
export function deviceTitle(model: Pick<ModelInfo, "vendor" | "name">): string {
  return `${model.vendor} ${model.name} · ${SITE_NAME}`;
}
