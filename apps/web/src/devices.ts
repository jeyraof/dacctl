import type { ModelInfo } from "../wasm/dacctl_wasm.js";

/**
 * Product pictures, by model id: `assets/devices/<brand>/<model>.webp` is the picture of `<brand>.<model>`.
 * A model without one shows its name only.
 */
const IMAGES = new Map(
  Object.entries(import.meta.glob<string>("./assets/devices/*/*.webp", { eager: true, import: "default" })).map(
    ([path, url]) => [path.replace(/^.*\/([^/]+)\/([^/]+)\.webp$/, "$1.$2"), url],
  ),
);

export function deviceImage(modelId: string): string | undefined {
  return IMAGES.get(modelId);
}

export interface DeviceList {
  readonly root: HTMLElement;
  /** Icon buttons shown on the open device's row. */
  readonly reread: HTMLButtonElement;
  readonly disconnect: HTMLButtonElement;
  /** Marks `modelId` as the open device (`null`: none). `label` is its status text. */
  setActive(modelId: string | null, label?: string): void;
}

const SVG_NS = "http://www.w3.org/2000/svg";

function svgIcon(...paths: { d: string; className?: string }[]): SVGSVGElement {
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
function icon(...paths: string[]): SVGSVGElement {
  return svgIcon(...paths.map((d) => ({ d })));
}

/** An icon-only button; `tip` is its accessible name and the tooltip shown on hover or focus. */
function iconButton(tip: string, svg: SVGSVGElement): HTMLButtonElement {
  const button = el("button", { type: "button", className: "icon-button" }, svg);
  button.setAttribute("aria-label", tip);
  button.dataset.tip = tip;
  return button;
}

/** An eight-lobed seal. */
const SEAL =
  "M15.06 4.61A3.43 3.43 0 0 1 19.39 8.94A3.43 3.43 0 0 1 19.39 15.06A3.43 3.43 0 0 1 15.06 19.39" +
  "A3.43 3.43 0 0 1 8.94 19.39A3.43 3.43 0 0 1 4.61 15.06A3.43 3.43 0 0 1 4.61 8.94A3.43 3.43 0 0 1 8.94 4.61" +
  "A3.43 3.43 0 0 1 15.06 4.61Z";

/**
 * The mark shown right of a verified model's name (tested on a real device), with a "Verified" tooltip.
 * `focusable` lets keyboard users reach the tooltip; leave it off inside a button.
 */
export function verifiedMark(focusable = false): HTMLElement {
  const mark = el(
    "span",
    { className: "verified-mark" },
    svgIcon({ d: SEAL, className: "seal" }, { d: "m8.6 12.3 2.3 2.3 4.5-4.6", className: "check" }),
  );
  mark.setAttribute("role", "img");
  mark.setAttribute("aria-label", "Verified");
  mark.dataset.tip = "Verified";
  if (focusable) mark.tabIndex = 0;
  return mark;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

interface Item {
  model: ModelInfo;
  li: HTMLLIElement;
  button: HTMLButtonElement;
  status: HTMLElement;
}

/** A titled section of the device list, grouped by vendor. It hides itself and empty groups. */
function vendorSection(title: string, items: readonly Item[]) {
  const vendors = [...new Set(items.map((i) => i.model.vendor))].map((vendor) => {
    const list = el("ul");
    const group = el("section", { className: "vendor" }, el("h3", { className: "vendor-name" }, vendor), list);
    return { group, list, items: items.filter((i) => i.model.vendor === vendor) };
  });
  const root = el(
    "section",
    { className: "device-section" },
    el("h2", { className: "nav-title" }, title),
    ...vendors.map((v) => v.group),
  );
  /** Lists every item but the open one. */
  const show = (open: Item | undefined) => {
    for (const vendor of vendors) {
      const rest = vendor.items.filter((i) => i !== open);
      vendor.list.replaceChildren(...rest.map((i) => i.li));
      vendor.group.hidden = rest.length === 0;
    }
    root.hidden = vendors.every((v) => v.group.hidden);
  };
  return { root, show };
}

/**
 * The sidebar list of supported devices. The open device sits under "Connected" at the top, under its
 * vendor's name; the others stay grouped by vendor, dimmed: verified models under "Supported", models
 * not yet tested on a real device under "Unverified".
 */
export function createDeviceList(models: readonly ModelInfo[], onPick: (model: ModelInfo) => void): DeviceList {
  const items: Item[] = models.map((model) => {
    const thumb = el("span", { className: "device-thumb" });
    const src = deviceImage(model.id);
    if (src) thumb.append(el("img", { src, alt: "" }));
    const status = el("span", { className: "device-item-status" });
    const name = el(
      "span",
      { className: "device-item-name" },
      el("span", { className: "device-item-label" }, model.name),
      ...(model.verified ? [verifiedMark()] : []),
    );
    const text = el("span", { className: "device-item-text" }, name, status);
    const button = el("button", { type: "button", className: "device-item" }, thumb, text);
    button.addEventListener("click", () => onPick(model));
    return { model, li: el("li", { className: "device-row" }, button), button, status };
  });

  const reread = iconButton("Re-read settings", icon("M20 12a8 8 0 1 1-2.34-5.66", "M20 4v4h-4"));
  const disconnect = iconButton(
    "Disconnect",
    // A chain link pulled apart, with marks at the break.
    icon("M9 7H7a5 5 0 0 0 0 10h2", "M15 7h2a5 5 0 0 1 0 10h-2", "M12 3v2", "M12 19v2"),
  );
  const actions = el("span", { className: "device-actions" }, reread, disconnect);

  // The open device keeps its vendor heading, laid out like the groups below.
  const connectedList = el("ul");
  const connectedVendor = el("h3", { className: "vendor-name" });
  const connected = el(
    "section",
    { className: "device-section" },
    el("h2", { className: "nav-title" }, "Connected"),
    el("section", { className: "vendor" }, connectedVendor, connectedList),
  );
  const supported = vendorSection("Supported", items.filter((i) => i.model.verified));
  const unverified = vendorSection("Unverified", items.filter((i) => !i.model.verified));
  const root = el("div", { className: "device-list" }, connected, supported.root, unverified.root);

  const setActive = (modelId: string | null, label = "Connected") => {
    const open = items.find((i) => i.model.id === modelId);
    for (const item of items) {
      const active = item === open;
      item.button.dataset.state = active ? "active" : "idle";
      item.status.textContent = active ? label : "Not connected";
      if (active) item.button.setAttribute("aria-current", "true");
      else item.button.removeAttribute("aria-current");
    }
    connectedList.replaceChildren(...(open ? [open.li] : []));
    if (open) open.li.append(actions);
    else actions.remove();
    connectedVendor.textContent = open?.model.vendor ?? "";
    connected.hidden = !open;
    supported.show(open);
    unverified.show(open);
  };
  setActive(null);

  return { root, reread, disconnect, setActive };
}
