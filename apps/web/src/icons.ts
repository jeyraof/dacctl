import { type Html, html } from "./html.ts";

const SVG_NS = "http://www.w3.org/2000/svg";

/** A two-pin plug on its cable: connecting a device. */
export const PLUG = ["M9 2v5", "M15 2v5", "M6 7h12v4a6 6 0 0 1-12 0Z", "M12 17v5"];

/** An eight-lobed seal, with a check inside: the Verified mark. */
export const SEAL =
  "M15.06 4.61A3.43 3.43 0 0 1 19.39 8.94A3.43 3.43 0 0 1 19.39 15.06A3.43 3.43 0 0 1 15.06 19.39" +
  "A3.43 3.43 0 0 1 8.94 19.39A3.43 3.43 0 0 1 4.61 15.06A3.43 3.43 0 0 1 4.61 8.94A3.43 3.43 0 0 1 8.94 4.61" +
  "A3.43 3.43 0 0 1 15.06 4.61Z";
export const SEAL_CHECK = "m8.6 12.3 2.3 2.3 4.5-4.6";

export interface IconPath {
  d: string;
  className?: string;
}

/** A 24×24 icon from paths, each with an optional class for styling. */
export function svgIcon(...paths: IconPath[]): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const { d, className } of paths) {
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", d);
    if (className) path.setAttribute("class", className);
    svg.append(path);
  }
  return svg;
}

/** The same icon as markup, for the pre-rendered views. */
export function svgIconHtml(...paths: IconPath[]): Html {
  return html`<svg viewBox="0 0 24 24" aria-hidden="true">${paths.map(({ d, className }) =>
    className ? html`<path d="${d}" class="${className}"></path>` : html`<path d="${d}"></path>`,
  )}</svg>`;
}

/** A 24×24 stroke icon drawn in the text colour. */
export function icon(...paths: string[]): SVGSVGElement {
  return svgIcon(...paths.map((d) => ({ d })));
}

/** The same icon as markup. */
export function iconHtml(...paths: string[]): Html {
  return svgIconHtml(...paths.map((d) => ({ d })));
}

/** The seal with its check, without a tooltip or a name, as markup: for places that say "Verified" in words too. */
export function sealHtml(): Html {
  return html`<span class="verified-mark">${svgIconHtml({ d: SEAL, className: "seal" }, { d: SEAL_CHECK, className: "check" })}</span>`;
}

/**
 * The mark right of a verified model's name, as markup, with its tooltip and name (`label`, "Verified" in
 * every language). The DOM version is `verifiedMark` in devices.ts.
 */
export function verifiedMarkHtml(label: string): Html {
  return html`<span class="verified-mark" role="img" aria-label="${label}" data-tip="${label}">${svgIconHtml(
    { d: SEAL, className: "seal" },
    { d: SEAL_CHECK, className: "check" },
  )}</span>`;
}

/** Gives an icon-only control its accessible name and the tooltip shown on hover or focus (`[data-tip]`). */
export function setTip(element: HTMLElement, tip: string): void {
  element.setAttribute("aria-label", tip);
  element.dataset.tip = tip;
}

/** An icon-only button; `tip` is its accessible name and the tooltip shown on hover or focus. */
export function iconButton(tip: string, svg: SVGSVGElement): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "icon-button";
  button.append(svg);
  setTip(button, tip);
  return button;
}
