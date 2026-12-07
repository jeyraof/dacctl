import type { EqSpec, FilterType, ModelInfo, SettingSpec } from "../wasm/dacctl_wasm.js";
import { brandInfo, brandName, koreanSpellings } from "./brands.ts";
import { choiceLabel, settingLabel, unsupportedText } from "./core-text.ts";
import { hasGlobalGain } from "./eq.ts";
import { type Html, html, join } from "./html.ts";
import { type MessageKey, translate } from "./i18n.ts";
import { sealHtml } from "./icons.ts";
import type { Lang } from "./prefs.ts";
import { type Brand, type Route, routePath } from "./routes.ts";
import { reportUrl, SITE_NAME, SOURCE_URL } from "./site-config.ts";
import { hydrateStartScreen, renderStartScreen } from "./start.ts";
import type { HidBlockerText } from "./support.ts";
import {
  controlSummary,
  hydrateConnects,
  modelGroups,
  photoHtml,
  playIconHtml,
  plugIconHtml,
  say,
  simulatorHref,
  type ViewContext,
} from "./view.ts";

/**
 * The views of the site's pages (routes.ts), rendered as markup: the home page is the start screen
 * (start.ts); brand pages list a brand's models; model pages say what DACctl can change on a model, with
 * Connect and its simulator. The build pre-renders each into its own HTML file (scripts/prerender.ts) and
 * the browser renders them again when the user moves between pages (router.ts), then `hydratePage` wires
 * up their buttons. Everything shown is visible text; nothing is there for search engines alone.
 */

// Words built from the core's data

/** A range value in its unit, as the setting's control shows it (controls.ts). */
function formatRange(spec: SettingSpec, value: number, lang: Lang): string {
  const { symbol, decimals } = spec.unit;
  const shown = (v: number) => `${Number((v / 10 ** decimals).toFixed(decimals))}${symbol ? ` ${symbol}` : ""}`;
  if (spec.key === "balance" || spec.key === "opt_balance") {
    return value === 0 ? translate(lang, "setting.centre") : translate(lang, value < 0 ? "setting.left" : "setting.right", { value: shown(Math.abs(value)) });
  }
  const signed = spec.kind.type === "range" && spec.kind.min < 0 && value > 0;
  return `${signed ? "+" : ""}${shown(value)}`;
}

/** What a setting can be set to, in a few words: "Low, High", "0 to 100", "On or off". */
export function settingValues(spec: SettingSpec, lang: Lang): string {
  switch (spec.kind.type) {
    case "range":
      return translate(lang, "page.range", { min: formatRange(spec, spec.kind.min, lang), max: formatRange(spec, spec.kind.max, lang) });
    case "toggle":
      return translate(lang, "page.toggle");
    case "choice":
      return spec.kind.choices.map((choice) => choiceLabel(spec.key, choice, lang)).join(", ");
    case "mask":
      return spec.kind.bits.map((choice) => choiceLabel(spec.key, choice, lang)).join(", ");
    case "status":
      return translate(lang, "page.status");
  }
}

const FILTER_NAMES: Readonly<Record<FilterType, MessageKey>> = {
  peaking: "eq.filterPeaking",
  low_shelf: "eq.filterLowShelf",
  high_shelf: "eq.filterHighShelf",
  band_pass: "eq.filterBandPass",
  low_pass: "eq.filterLowPass",
  high_pass: "eq.filterHighPass",
  all_pass: "eq.filterAllPass",
};

function hz(value: number): string {
  return value >= 1000 ? `${Number((value / 1000).toFixed(2))} kHz` : `${value} Hz`;
}

function db(value: number): string {
  return `${value > 0 ? "+" : ""}${value} dB`;
}

/** The EQ's rows of the controls list: the PEQ's range, filter types, global gain, presets. */
function eqRows(spec: EqSpec, lang: Lang): [term: string, value: string][] {
  const t = (key: MessageKey, params?: Readonly<Record<string, string | number>>) => translate(lang, key, params);
  return [
    [
      t("page.peq"),
      t("page.peqValue", {
        bands: spec.bands,
        freqMin: hz(spec.freqHz.min),
        freqMax: hz(spec.freqHz.max),
        gainMin: db(spec.gainDb.min),
        gainMax: db(spec.gainDb.max),
        qMin: spec.q.min,
        qMax: spec.q.max,
      }),
    ],
    [t("page.peqFilters"), spec.filterTypes.map((type) => t(FILTER_NAMES[type])).join(", ")],
    ...(hasGlobalGain(spec)
      ? [[t("summary.globalGain"), t("page.range", { min: db(spec.preampDb.min), max: db(spec.preampDb.max) })] as [string, string]]
      : []),
    ...(spec.presets.length > 0 ? [[t("page.officialPresets"), spec.presets.map((p) => p.name).join(", ")] as [string, string]] : []),
    [t("page.myPresets"), t("page.myPresetsValue")],
  ];
}

/** Everything DACctl can change on a model, as term and value: the EQ first, then each setting in the core's order. */
export function controlRows(model: Pick<ModelInfo, "settings" | "eq">, lang: Lang): [term: string, value: string][] {
  return [...(model.eq ? eqRows(model.eq, lang) : []), ...model.settings.map((spec): [string, string] => [settingLabel(spec, lang), settingValues(spec, lang)])];
}

/**
 * Other ways people write a model's name, where the name invites them: a hyphen as a space ("DC-Tonfa",
 * "DC Tonfa") and a generation numeral joined to the number before it ("DX5 II", "DX5II").
 */
export function alternateSpellings(name: string): string[] {
  const out = new Set<string>();
  if (name.includes("-")) out.add(name.replace(/-/g, " "));
  out.add(name.replace(/(\d) (II|III|IV)$/, "$1$2"));
  out.delete(name);
  return [...out];
}

/** What a brand's models offer, in a few lower-case words for a sentence: "parametric EQ, gain, digital filter". */
export function brandFeatures(models: readonly Pick<ModelInfo, "settings" | "eq">[], lang: Lang): string {
  const has = (key: string) => models.some((m) => m.settings.some((s) => s.key === key));
  const features: [boolean, MessageKey][] = [
    [models.some((m) => m.eq !== null), "page.featurePeq"],
    [has("gain"), "page.featureGain"],
    [has("digital_filter"), "page.featureFilter"],
    [has("balance"), "page.featureBalance"],
    [has("volume"), "page.featureVolume"],
    [has("eq_preset") || models.some((m) => (m.eq?.presets.length ?? 0) > 0), "page.featurePresets"],
  ];
  const names = features.filter(([present]) => present).map(([, key]) => translate(lang, key));
  return (names.length > 0 ? names.slice(0, 4) : [translate(lang, "page.featureSettings")]).join(", ");
}

/**
 * A model's features for a sentence: its control summary (view.ts), or "its settings" without one. In
 * English the names lose the capital they have on the cards ("Presets" → "presets"); acronyms keep theirs.
 */
export function modelFeatures(model: Pick<ModelInfo, "settings" | "eq">, limit: number, lang: Lang): string {
  const names = controlSummary(model, limit, lang).map((name) =>
    lang === "en" && /^[A-Z][a-z]/.test(name) ? name[0].toLowerCase() + name.slice(1) : name,
  );
  return names.length > 0 ? names.join(", ") : translate(lang, "page.featureSettings");
}

// Pieces

function crumbs(ctx: ViewContext, trail: { name: string; href?: string }[]): Html {
  return html`<nav class="page-crumbs" aria-label="${say(ctx, "page.breadcrumb")}"><ol><li><a href="${routePath(
    { kind: "home" },
    ctx.lang,
  )}">${SITE_NAME}</a></li>${trail.map(({ name, href }) =>
    href ? html`<li><a href="${href}">${name}</a></li>` : html`<li aria-current="page">${name}</li>`,
  )}</ol></nav>`;
}

function section(id: string, title: string, ...children: Html[]): Html {
  return html`<section class="page-section" aria-labelledby="${id}"><h2 id="${id}">${title}</h2>${children}</section>`;
}

/** A sentence saying why the browser can't connect, filled in by `hydratePage`; hidden until then. */
function blockerNote(): Html {
  return html`<p class="page-blocker" id="page-blocker" hidden></p>`;
}

function faq(ctx: ViewContext, brand: Brand): Html {
  const name = brandName(brand, ctx.lang);
  const qa = (q: string, a: Html | string) => html`<h3>${q}</h3><p>${a}</p>`;
  const app = brandInfo(brand.id).officialApp?.[ctx.lang];
  return section(
    "page-faq",
    say(ctx, "page.faqTitle"),
    qa(say(ctx, "page.faqDriverQ"), say(ctx, "page.faqDriverA")),
    qa(say(ctx, "page.faqBrowserQ"), say(ctx, "page.faqBrowserA")),
    qa(
      say(ctx, "page.faqOfficialQ", { brand: name }),
      html`${say(ctx, "page.faqOfficialA", { brand: name })}${app ? html` ${say(ctx, "page.officialAlt", { app, brand: name })}` : null}`,
    ),
  );
}

function legal(ctx: ViewContext): Html {
  return html`<footer class="page-legal"><p>${say(ctx, "page.legal")} <a href="${SOURCE_URL}" rel="noopener">${say(ctx, "page.source")}</a></p></footer>`;
}

function brandLinks(ctx: ViewContext, title: string, brands: readonly Brand[]): Html {
  return html`<nav class="start-brand-links" aria-labelledby="page-brands-title"><h2 class="start-label" id="page-brands-title">${title}</h2><ul>${brands.map(
    (brand) =>
      html`<li><a href="${routePath({ kind: "brand", brand }, ctx.lang)}">${brand.name}${
        brand.models.length > 0 ? html` <span class="start-count">${brand.models.length}</span>` : null
      }</a></li>`,
  )}</ul></nav>`;
}

// Pages

/** A brand's page: its models as on the home page, those that don't work with the reason, questions, other brands. */
export function renderBrandPage(ctx: ViewContext, brand: Brand): Html {
  const name = brandName(brand, ctx.lang);
  const spellings = ctx.lang === "ko" ? koreanSpellings(brand.id) : [];
  const unsupported =
    brand.unsupported.length > 0
      ? section(
          "page-unsupported-title",
          say(ctx, "page.unsupportedTitle"),
          html`<p class="page-note">${say(ctx, "page.unsupportedNote")}</p><ul class="page-unsupported">${brand.unsupported.map((model) => {
            const text = unsupportedText(model, ctx.lang);
            return html`<li>${photoHtml(ctx, model.id, "start-thumb")}<div><p class="page-unsupported-name"><strong>${model.name}</strong> <span class="start-tag">${
              text.summary
            }</span></p><p>${text.reason}</p></div></li>`;
          })}</ul>`,
        )
      : null;
  return html`<div class="start page brand-page">${crumbs(ctx, [{ name: brand.name }])}<header class="page-head">${
    brand.models.length > 0 ? html`<p class="start-eyebrow">${say(ctx, "page.brandEyebrow", { count: brand.models.length })}</p>` : null
  }<h1 tabindex="-1">${say(ctx, "page.brandTitle", { brand: brand.name })}</h1><p class="start-lead">${
    brand.models.length > 0
      ? say(ctx, "page.brandLead", { brand: name, features: brandFeatures(brand.models, ctx.lang) })
      : say(ctx, "page.brandNone", { brand: name })
  }</p>${spellings.length > 0 ? html`<p class="page-note">${say(ctx, "page.alsoKnown", { names: spellings.join(", ") })}</p>` : null}${blockerNote()}</header>${
    brand.models.length > 0 ? html`<section class="page-models">${modelGroups(ctx, brand.models)}</section>` : null
  }${unsupported}${brand.models.length > 0 ? faq(ctx, brand) : null}${brandLinks(
    ctx,
    say(ctx, "page.otherBrands"),
    ctx.site.brands.filter((b) => b !== brand),
  )}${legal(ctx)}</div>`;
}

/**
 * A model's page: photo, name and status, what it is, Connect and its simulator; everything DACctl can change
 * on it; its status in full; what it needs; questions; the brand's other models.
 */
export function renderModelPage(ctx: ViewContext, brand: Brand, model: ModelInfo): Html {
  const name = brandName(brand, ctx.lang);
  const brandHref = routePath({ kind: "brand", brand }, ctx.lang);
  const demo = simulatorHref(ctx, model.id);
  const also = alternateSpellings(model.name);
  const status = model.verified
    ? html`<p class="page-status">${sealHtml()}<span>${say(ctx, "status.verified")}</span></p>`
    : html`<p class="page-status"><span class="start-tag">${say(ctx, "status.unverified")}</span></p>`;
  const hero = html`<header class="page-hero">${photoHtml(ctx, model.id, "start-plate page-photo", {
    alt: `${brand.name} ${model.name}`,
    lazy: false,
  })}<div class="page-hero-text"><p class="start-eyebrow"><a href="${brandHref}">${brand.name}</a></p><h1 tabindex="-1">${say(ctx, "page.modelTitle", {
    brand: brand.name,
    name: model.name,
  })}</h1>${status}<p class="start-lead">${say(ctx, "page.modelLead", {
    brand: name,
    name: model.name,
    features: modelFeatures(model, 6, ctx.lang),
  })}</p><div class="start-actions"><button type="button" class="primary" data-connect="${model.id}">${plugIconHtml()}${say(ctx, "start.connectModel", {
    name: model.name,
  })}</button>${
    demo ? html`<a class="start-button" href="${demo}" rel="nofollow">${playIconHtml()}${say(ctx, "start.trySimulator")}</a>` : null
  }</div>${blockerNote()}${also.length > 0 ? html`<p class="page-note">${say(ctx, "page.alsoWritten", { names: also.join(", ") })}</p>` : null}</div></header>`;

  const controls = section(
    "page-controls",
    say(ctx, "page.controlsTitle", { name: model.name }),
    html`<dl class="page-controls">${controlRows(model, ctx.lang).map(([term, value]) => html`<div><dt>${term}</dt><dd>${value}</dd></div>`)}</dl>`,
    html`<p class="page-note">${say(ctx, "start.factRead")}</p>`,
  );
  const verification = section(
    "page-status",
    say(ctx, "page.statusTitle"),
    model.verified
      ? html`<p>${say(ctx, "page.verifiedBody", { name: model.name })}</p>`
      : html`<p>${say(ctx, "page.unverifiedBody")}</p><p><a class="link-button" href="${reportUrl(model.id)}" target="_blank" rel="noopener">${say(
          ctx,
          "callout.report",
        )}</a></p>`,
  );
  const needs = section(
    "page-needs",
    say(ctx, "page.needTitle"),
    html`<ul class="page-list"><li>${say(ctx, "page.needBrowser")}</li><li>${say(ctx, "page.needUsb", { name: model.name })}</li><li>${say(
      ctx,
      "page.needNothing",
    )}</li></ul>`,
  );
  const siblings = brand.models.filter((m) => m !== model);
  const more = html`<nav class="start-brand-links" aria-labelledby="page-more-title"><h2 class="start-label" id="page-more-title">${say(ctx, "page.moreModels", {
    brand: brand.name,
  })}</h2><ul>${siblings.map(
    (m) => html`<li><a href="${routePath({ kind: "model", brand, model: m }, ctx.lang)}">${m.name}</a></li>`,
  )}<li><a href="${brandHref}">${say(ctx, "page.allModels", { brand: brand.name })}</a></li></ul></nav>`;
  return html`<div class="start page model-page">${crumbs(ctx, [{ name: brand.name, href: brandHref }, { name: model.name }])}${hero}${join([
    controls,
    verification,
    needs,
    faq(ctx, brand),
  ])}${more}${legal(ctx)}</div>`;
}

/** The page for an address that has none: links home and to every brand. */
export function renderNotFound(ctx: ViewContext): Html {
  return html`<div class="start page not-found"><header class="page-head"><h1 tabindex="-1">${say(ctx, "page.notFoundTitle")}</h1><p class="start-lead">${say(
    ctx,
    "page.notFoundBody",
  )}</p><p><a class="start-button page-home" href="${routePath({ kind: "home" }, ctx.lang)}">${say(ctx, "page.notFoundHome")}</a></p></header>${brandLinks(
    ctx,
    say(ctx, "start.brandLinks"),
    ctx.site.brands,
  )}</div>`;
}

/** The view of any page. */
export function renderPage(ctx: ViewContext, route: Route): Html {
  switch (route.kind) {
    case "home":
      return renderStartScreen(ctx);
    case "brand":
      return renderBrandPage(ctx, route.brand);
    case "model":
      return renderModelPage(ctx, route.brand, route.model);
    case "notFound":
      return renderNotFound(ctx);
  }
}

export interface PageHandlers {
  /** A Connect button was pressed: a model's, or the home page's (any supported device). */
  onConnect(model?: ModelInfo): void;
  /** The home page's pointer to "Unsupported" in the sidebar was pressed. */
  onShowUnsupported(): void;
}

/** Wires up a rendered page (`renderPage`, maybe pre-rendered) in `root`. */
export function hydratePage(
  root: HTMLElement,
  route: Route,
  ctx: ViewContext,
  blocker: HidBlockerText | null,
  { onConnect, onShowUnsupported }: PageHandlers,
): void {
  const models = ctx.site.models;
  if (route.kind === "home") {
    hydrateStartScreen(root, { models, unsupported: ctx.site.unsupported, blocker, onConnect, onShowUnsupported, ctx });
    return;
  }
  const note = root.querySelector<HTMLElement>("#page-blocker");
  if (blocker && note) {
    note.textContent = blocker.intro;
    note.hidden = false;
  }
  hydrateConnects(root, models, onConnect, blocker && note ? note.id : null);
}
