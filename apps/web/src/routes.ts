import type { ModelInfo, UnsupportedModelInfo } from "../wasm/dacctl_wasm.js";
import type { Lang } from "./prefs.ts";

/**
 * The site's pages and their addresses, built from the core's model lists, so a new model or brand gets
 * its pages without being listed here.
 *
 * - English: `/`, `/<brand>/`, `/<brand>/<model>/`. Korean: the same under `/ko/`.
 * - `<brand>` and `<model>` are the two halves of the model id (`fiio.btr25` → `/fiio/btr25/`), as slugs.
 *   Model ids are stable, so the addresses are too.
 * - Every supported model has a page. Models known not to work are listed, with the reason, on their
 *   brand's page; a brand with only those still has its page.
 */

/** The site's languages, English first: it is also the default (`x-default`). */
export const LANGS: readonly Lang[] = ["en", "ko"];

export interface Brand {
  /** The first half of its models' ids, such as "fiio". */
  readonly id: string;
  /** Its address segment. */
  readonly slug: string;
  /** Its name as the core writes it (the models' `vendor`), such as "FiiO". */
  readonly name: string;
  /** Its supported models, in the core's order. */
  readonly models: readonly ModelInfo[];
  /** Its models known not to work, in the core's order. */
  readonly unsupported: readonly UnsupportedModelInfo[];
}

export type Route =
  | { readonly kind: "home" }
  | { readonly kind: "brand"; readonly brand: Brand }
  | { readonly kind: "model"; readonly brand: Brand; readonly model: ModelInfo }
  | { readonly kind: "notFound" };

export interface Site {
  /** Every brand, in the core's order. */
  readonly brands: readonly Brand[];
  readonly models: readonly ModelInfo[];
  readonly unsupported: readonly UnsupportedModelInfo[];
  /** Every page there is, in one language: the home page, then each brand's page followed by its models' pages. */
  readonly routes: readonly Route[];
  /** The brand of a model id. */
  brandOf(modelId: string): Brand;
}

/** The first half of a model id: `fiio.btr25` → `fiio`. */
export function brandIdOf(modelId: string): string {
  const dot = modelId.indexOf(".");
  return dot < 0 ? modelId : modelId.slice(0, dot);
}

/** Lower-case letters and digits, with single hyphens between the words: "DC07 Pro" → "dc07-pro". */
export function slugify(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

/** A model's address segment: the second half of its id, as a slug. */
export function modelSlug(modelId: string): string {
  return slugify(modelId.slice(brandIdOf(modelId).length + 1));
}

/**
 * The brands in the core's order. Brands with supported models come in the order of `models`; a brand
 * that has only unsupported models goes before the next brand that follows it in `unsupported`.
 */
function brandOrder(models: readonly ModelInfo[], unsupported: readonly UnsupportedModelInfo[]): string[] {
  const order = [...new Set(models.map((m) => brandIdOf(m.id)))];
  const others = [...new Set(unsupported.map((m) => brandIdOf(m.id)))];
  others.forEach((id, i) => {
    if (order.includes(id)) return;
    const next = others.slice(i + 1).find((later) => order.includes(later));
    order.splice(next === undefined ? order.length : order.indexOf(next), 0, id);
  });
  return order;
}

export function createSite(models: readonly ModelInfo[], unsupported: readonly UnsupportedModelInfo[]): Site {
  const brands: Brand[] = brandOrder(models, unsupported).map((id) => {
    const own = models.filter((m) => brandIdOf(m.id) === id);
    const ownUnsupported = unsupported.filter((m) => brandIdOf(m.id) === id);
    return { id, slug: slugify(id), name: (own[0] ?? ownUnsupported[0]).vendor, models: own, unsupported: ownUnsupported };
  });
  const byId = new Map(brands.map((b) => [b.id, b]));
  const routes: Route[] = [
    { kind: "home" },
    ...brands.flatMap((brand): Route[] => [{ kind: "brand", brand }, ...brand.models.map((model): Route => ({ kind: "model", brand, model }))]),
  ];
  return {
    brands,
    models,
    unsupported,
    routes,
    brandOf: (modelId) => {
      const brand = byId.get(brandIdOf(modelId));
      if (!brand) throw new Error(`no brand for ${modelId}`);
      return brand;
    },
  };
}

/** The language of an address: Korean under `/ko/`, else English. */
export function langOfPath(pathname: string): Lang {
  return pathname === "/ko" || pathname.startsWith("/ko/") ? "ko" : "en";
}

function prefix(lang: Lang): string {
  return lang === "ko" ? "/ko" : "";
}

/** The address of a page, from the site's root, with a trailing slash. The not-found page has none of its own. */
export function routePath(route: Route, lang: Lang): string {
  switch (route.kind) {
    case "home":
      return `${prefix(lang)}/`;
    case "brand":
      return `${prefix(lang)}/${route.brand.slug}/`;
    case "model":
      return `${prefix(lang)}/${route.brand.slug}/${modelSlug(route.model.id)}/`;
    case "notFound":
      return `${prefix(lang)}/404.html`;
  }
}

/** The address of a model's page. */
export function modelPath(site: Site, modelId: string, lang: Lang): string {
  const brand = site.brandOf(modelId);
  return `${prefix(lang)}/${brand.slug}/${modelSlug(modelId)}/`;
}

/**
 * The page at an address and its language. A missing trailing slash and a final `index.html` are
 * accepted; anything else unknown is the not-found page.
 */
export function parsePath(site: Site, pathname: string): { lang: Lang; route: Route } {
  const lang = langOfPath(pathname);
  const rest = pathname.slice(prefix(lang).length).replace(/(^|\/)index\.html$/, "$1");
  const parts = rest.split("/").filter((part) => part !== "");
  if (parts.length === 0) return { lang, route: { kind: "home" } };
  const brand = site.brands.find((b) => b.slug === parts[0]);
  if (!brand || parts.length > 2) return { lang, route: { kind: "notFound" } };
  if (parts.length === 1) return { lang, route: { kind: "brand", brand } };
  const model = brand.models.find((m) => modelSlug(m.id) === parts[1]);
  return { lang, route: model ? { kind: "model", brand, model } : { kind: "notFound" } };
}

/** The same address in another language: `/fiio/btr25/` ↔ `/ko/fiio/btr25/`. */
export function switchLangPath(pathname: string, to: Lang): string {
  const from = langOfPath(pathname);
  const rest = pathname.slice(prefix(from).length) || "/";
  return `${prefix(to)}${rest}`;
}

/**
 * A page in a language as one string, such as "ko:model:fiio.btr25". The pre-rendered view is marked with
 * it (`data-route`), so the browser knows it can wire it up as it is instead of rendering it again.
 */
export function routeKey(route: Route, lang: Lang): string {
  const id = route.kind === "brand" ? route.brand.id : route.kind === "model" ? route.model.id : "";
  return `${lang}:${route.kind}${id ? `:${id}` : ""}`;
}

/** Whether two routes are the same page. */
export function sameRoute(a: Route, b: Route): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "brand" && b.kind === "brand") return a.brand.id === b.brand.id;
  if (a.kind === "model" && b.kind === "model") return a.model.id === b.model.id;
  return true;
}
