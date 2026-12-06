const SVG_NS = "http://www.w3.org/2000/svg";

/** A two-pin plug on its cable: connecting a device. */
export const PLUG = ["M9 2v5", "M15 2v5", "M6 7h12v4a6 6 0 0 1-12 0Z", "M12 17v5"];

/** A 24×24 icon from paths, each with an optional class for styling. */
export function svgIcon(...paths: { d: string; className?: string }[]): SVGSVGElement {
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

/** A 24×24 stroke icon drawn in the text colour. */
export function icon(...paths: string[]): SVGSVGElement {
  return svgIcon(...paths.map((d) => ({ d })));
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
