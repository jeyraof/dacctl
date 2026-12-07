import type { ModelInfo } from "../wasm/dacctl_wasm.js";
import { settingLabel } from "./core-text.ts";
import { hasGlobalGain } from "./eq.ts";
import { type Html, h, html } from "./html.ts";
import { type MessageKey, translate } from "./i18n.ts";
import { iconHtml, PLUG, sealHtml, svgIconHtml, verifiedMarkHtml } from "./icons.ts";
import type { Lang } from "./prefs.ts";
import { modelPath, type Site } from "./routes.ts";

/**
 * What the views (the home page in start.ts, the other pages in pages.ts) are rendered from. The same
 * functions run in the browser and in the build's pre-render, which give them the same data.
 */
export interface ViewContext {
  readonly site: Site;
  /** The language of the page. */
  readonly lang: Lang;
  /** A model's photo, as a URL from the site's root, or `undefined` without one. */
  image(modelId: string): string | undefined;
  /** The `?demo=` value of a model's simulator, or `undefined` without one. */
  demo(modelId: string): string | undefined;
}

/** A message in the view's language. */
export function say(ctx: Pick<ViewContext, "lang">, key: MessageKey, params?: Readonly<Record<string, string | number>>): string {
  return translate(ctx.lang, key, params);
}

/** A triangle pointing right: open a simulator. Filled, not stroked (style.css). */
export const PLAY = "M8 5.5v13l10.5-6.5Z";
export const CHECK = "m5 12.5 4.5 4.5L19 7.5";

export function playIconHtml(): Html {
  return svgIconHtml({ d: PLAY, className: "play" });
}

export function plugIconHtml(): Html {
  return iconHtml(...PLUG);
}

/** The address of a model's simulator: its page with `?demo=`, or `undefined` without one. */
export function simulatorHref(ctx: ViewContext, modelId: string): string | undefined {
  const name = ctx.demo(modelId);
  return name === undefined ? undefined : `${modelPath(ctx.site, modelId, ctx.lang)}?${new URLSearchParams({ demo: name })}`;
}

/** A product photo on its plate, or an empty plate without one. `alt` is empty where the name is next to it. */
export function photoHtml(
  ctx: ViewContext,
  modelId: string,
  className: string,
  { alt = "", lazy = true }: { alt?: string; lazy?: boolean } = {},
): Html {
  const src = ctx.image(modelId);
  return h(
    "span",
    { class: className },
    src ? h("img", { src, alt, width: 320, height: 320, loading: lazy ? "lazy" : null, decoding: "async" }) : null,
  );
}

/** "PCM/DSD Volume Match" as "PCM/DSD volume match": capitalised words after the first lose their capital. */
function sentenceCase(label: string): string {
  return label.replace(/(?<=\s)([A-Z])([a-z]+)\b/g, (_, first: string, rest: string) => first.toLowerCase() + rest);
}

/** Settings the summary gives a short name of its own, in the order it names them. */
const SHORT_NAMES: [key: string, name: MessageKey][] = [
  ["gain", "summary.gain"],
  ["digital_filter", "summary.digitalFilter"],
  ["balance", "summary.balance"],
  ["volume", "summary.volume"],
  ["pcm_trim", "summary.pcmTrim"],
  ["coaxial_output", "summary.coaxial"],
];

/**
 * What a model's page offers, in a few short names, most telling first: its parametric EQ, the settings in
 * `SHORT_NAMES`, EQ presets and the EQ's global gain, then any other setting by its label (in sentence
 * case in English). For the Verified cards, such as "Gain · Digital filter · Balance · Volume", and the
 * pages' titles and descriptions.
 */
export function controlSummary({ settings, eq }: Pick<ModelInfo, "settings" | "eq">, limit = 4, language: Lang = "en"): string[] {
  const t = (key: MessageKey, params?: Readonly<Record<string, string | number>>) => translate(language, key, params);
  const has = (key: string) => settings.some((s) => s.key === key);
  const names: string[] = [];
  if (eq) names.push(t("summary.peq", { bands: eq.bands }));
  for (const [key, name] of SHORT_NAMES) {
    if (!has(key)) continue;
    names.push(t(key === "digital_filter" && has("dsd_filter") ? "summary.digitalDsdFilter" : name));
  }
  if (has("eq_preset") || (eq?.presets.length ?? 0) > 0) names.push(t("summary.presets"));
  if (eq && hasGlobalGain(eq)) names.push(t("summary.globalGain"));
  // The EQ switch belongs to the PEQ; the DSD filter was named with the digital filter.
  const named = new Set([...SHORT_NAMES.map(([key]) => key), "eq_enabled", "eq_preset"]);
  if (has("digital_filter")) named.add("dsd_filter");
  const others = settings
    .filter((s) => !named.has(s.key))
    .map((s) => (language === "en" ? sentenceCase(s.label) : settingLabel(s, language)));
  return [...names, ...others].slice(0, limit);
}

/**
 * A Verified model's card: photo and name link to its page; Connect (`data-connect`, wired by
 * `hydrateConnects`) and, with a simulator, Try simulator.
 */
export function modelCard(ctx: ViewContext, model: ModelInfo): Html {
  const page = modelPath(ctx.site, model.id, ctx.lang);
  const demo = simulatorHref(ctx, model.id);
  // Each name and the dot after it make a box (style.css), so lines break only between names.
  const does = controlSummary(model, 4, ctx.lang).map((name, i, all) => [
    i === 0 ? "" : " ",
    h("span", {}, i === all.length - 1 ? name : `${name} ·`),
  ]);
  return html`<li class="start-card" data-model="${model.id}"><a class="start-plate-link" href="${page}" tabindex="-1" aria-hidden="true">${photoHtml(
    ctx,
    model.id,
    "start-plate",
  )}</a><span class="start-card-brand">${model.vendor}</span><h4 class="start-card-name"><a href="${page}">${model.name}</a>${verifiedMarkHtml(
    say(ctx, "status.verified"),
  )}</h4><p class="start-card-does">${does}</p><div class="start-card-actions"><button type="button" class="primary" data-connect="${model.id}" aria-label="${say(
    ctx,
    "start.connectModel",
    { name: model.name },
  )}">${plugIconHtml()}${say(ctx, "start.connect")}</button>${
    demo
      ? html`<a class="start-button" href="${demo}" rel="nofollow" aria-label="${say(ctx, "start.trySimulatorFor", { name: model.name })}">${playIconHtml()}${say(
          ctx,
          "start.trySimulator",
        )}</a>`
      : null
  }</div></li>`;
}

/** An Unverified model's tile: a link to its page, with ▸ beside it for its simulator. */
export function modelTile(ctx: ViewContext, model: ModelInfo): Html {
  const demo = simulatorHref(ctx, model.id);
  const trySimulator = say(ctx, "start.trySimulator");
  return html`<li class="start-tile" data-model="${model.id}"><a class="start-tile-main" href="${modelPath(ctx.site, model.id, ctx.lang)}">${photoHtml(
    ctx,
    model.id,
    "start-thumb",
  )}<span class="start-tile-text"><span class="start-tile-name">${model.name}</span><span class="start-tile-meta">${model.vendor} <span class="start-tag">${say(
    ctx,
    "status.unverified",
  )}</span></span></span></a>${
    demo
      ? html`<a class="start-tile-sim" href="${demo}" rel="nofollow" aria-label="${say(ctx, "start.trySimulatorFor", { name: model.name })}" data-tip="${trySimulator}">${playIconHtml()}</a>`
      : null
  }</li>`;
}

/** The ▸ in the Unverified note, named for assistive tech. */
export function simulatorMarkHtml(ctx: ViewContext): Html {
  const label = say(ctx, "start.trySimulator");
  return html`<svg viewBox="0 0 24 24" class="start-inline-play" role="img" aria-label="${label}"><path d="${PLAY}" class="play"></path></svg>`;
}

/**
 * The models as two groups: Verified ones as photo cards, Unverified ones as tiles, each under a label with
 * how many it shows ("Verified · 4"). A group without models is left out. The home page's filters find
 * the groups by `data-group` and the models by `data-model`.
 */
export function modelGroups(ctx: ViewContext, models: readonly ModelInfo[]): Html {
  const verified = models.filter((m) => m.verified);
  const unverified = models.filter((m) => !m.verified);
  const group = (name: string, mark: Html | null, title: string, note: Html | string, items: Html[], listClass: string) =>
    html`<section class="start-group" data-group="${name}"><div class="start-group-head"><h3 class="start-label">${mark}<span>${title} <span class="start-count">${
      items.length
    }</span></span></h3><p>${note}</p></div><ul class="${listClass}">${items}</ul></section>`;
  return html`${
    verified.length > 0
      ? group(
          "verified",
          sealHtml(),
          say(ctx, "status.verified"),
          say(ctx, "start.verifiedNote"),
          verified.map((m) => modelCard(ctx, m)),
          "start-cards",
        )
      : null
  }${
    unverified.length > 0
      ? group(
          "unverified",
          null,
          say(ctx, "status.unverified"),
          translateNote(ctx),
          unverified.map((m) => modelTile(ctx, m)),
          "start-tiles",
        )
      : null
  }`;
}

function translateNote(ctx: ViewContext): Html {
  // The note names the ▸ button by showing it.
  const [before, after = ""] = say(ctx, "start.unverifiedNote", { simulator: "\u0000" }).split("\u0000");
  return html`${before}${simulatorMarkHtml(ctx)}${after}`;
}

/**
 * Wires the Connect buttons of a rendered view (`data-connect`: a model id, or empty for any device) to
 * `onConnect`. In a browser that can't connect (`blocked`: the id of the sentence that says why) they are
 * marked unavailable but stay clickable, to say why.
 */
export function hydrateConnects(
  root: ParentNode,
  models: readonly ModelInfo[],
  onConnect: (model?: ModelInfo) => void,
  blocked: string | null,
): void {
  for (const button of root.querySelectorAll<HTMLButtonElement>("button[data-connect]")) {
    const id = button.dataset.connect;
    const model = id ? models.find((m) => m.id === id) : undefined;
    if (id && !model) continue;
    button.addEventListener("click", () => onConnect(model));
    if (blocked) {
      button.setAttribute("aria-disabled", "true");
      button.setAttribute("aria-describedby", blocked);
    }
  }
}
