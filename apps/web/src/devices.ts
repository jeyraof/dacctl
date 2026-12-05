import type { ModelInfo } from "../wasm/dacctl_wasm.js";
import dcElite from "./assets/devices/dc-elite.webp";
import btr25 from "./assets/devices/btr25.webp";
import dcTonfa from "./assets/devices/dc-tonfa.webp";
import octave from "./assets/devices/octave.webp";

/** Product pictures, by model id. A model without one shows its name only. */
const IMAGES: Record<string, string> = {
  "ibasso.dc-tonfa": dcTonfa,
  "ibasso.dc-elite": dcElite,
  "nicehck.octave": octave,
  "fiio.btr25": btr25,
};

export function deviceImage(modelId: string): string | undefined {
  return IMAGES[modelId];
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

/** A 24×24 stroke icon drawn in the text colour. */
function icon(...paths: string[]): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const d of paths) {
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", d);
    svg.append(path);
  }
  return svg;
}

/** An icon-only button; `tip` is its accessible name and the tooltip shown on hover or focus. */
function iconButton(tip: string, svg: SVGSVGElement): HTMLButtonElement {
  const button = el("button", { type: "button", className: "icon-button" }, svg);
  button.setAttribute("aria-label", tip);
  button.dataset.tip = tip;
  return button;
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

/**
 * The sidebar list of supported devices. The open device sits under "Connected" at the top, under its
 * vendor's name; the others stay grouped by vendor, dimmed.
 */
export function createDeviceList(models: readonly ModelInfo[], onPick: (model: ModelInfo) => void): DeviceList {
  const items: Item[] = models.map((model) => {
    const thumb = el("span", { className: "device-thumb" });
    const src = deviceImage(model.id);
    if (src) thumb.append(el("img", { src, alt: "" }));
    const status = el("span", { className: "device-item-status" });
    const text = el("span", { className: "device-item-text" }, el("span", { className: "device-item-name" }, model.name), status);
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
  const vendors = [...new Set(models.map((m) => m.vendor))].map((vendor) => {
    const list = el("ul");
    const group = el("section", { className: "vendor" }, el("h3", { className: "vendor-name" }, vendor), list);
    return { group, list, items: items.filter((i) => i.model.vendor === vendor) };
  });
  const supported = el(
    "section",
    { className: "device-section" },
    el("h2", { className: "nav-title" }, "Supported"),
    ...vendors.map((v) => v.group),
  );
  const root = el("div", { className: "device-list" }, connected, supported);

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
    for (const vendor of vendors) {
      const rest = vendor.items.filter((i) => i !== open);
      vendor.list.replaceChildren(...rest.map((i) => i.li));
      vendor.group.hidden = rest.length === 0;
    }
    supported.hidden = vendors.every((v) => v.group.hidden);
  };
  setActive(null);

  return { root, reread, disconnect, setActive };
}
