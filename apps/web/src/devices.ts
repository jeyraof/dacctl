import type { ModelInfo, UnsupportedModelInfo } from "../wasm/dacctl_wasm.js";
import { icon, iconButton, svgIcon } from "./icons.ts";
import { type ListSection, loadSectionOpen, saveSectionOpen } from "./prefs.ts";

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
  /** The open device's firmware version, once read (`null`: unknown). Another device clears it. */
  setFirmware(version: string | null): void;
  /**
   * Opens a collapsible section (remembered, as its button would), scrolls it into view and moves focus
   * to its title. Used by the start screen's pointer to "Unsupported".
   */
  revealSection(section: ListSection): void;
}

export interface DeviceListOptions {
  /** Supported models, listed under "Supported" (verified) or "Unverified", by vendor. */
  models: readonly ModelInfo[];
  /** Models known not to be supported, listed with the reason under "Unsupported". */
  unsupported: readonly UnsupportedModelInfo[];
  /** A supported model was clicked. */
  onPick(model: ModelInfo): void;
  /** The report link of the help next to "Unverified": a new device report, without a model. */
  reportUrl: string;
}

/** An eight-lobed seal. */
const SEAL =
  "M15.06 4.61A3.43 3.43 0 0 1 19.39 8.94A3.43 3.43 0 0 1 19.39 15.06A3.43 3.43 0 0 1 15.06 19.39" +
  "A3.43 3.43 0 0 1 8.94 19.39A3.43 3.43 0 0 1 4.61 15.06A3.43 3.43 0 0 1 4.61 8.94A3.43 3.43 0 0 1 8.94 4.61" +
  "A3.43 3.43 0 0 1 15.06 4.61Z";

/** Points right; turned down while its section is open (style.css). */
const CHEVRON = "m9 6 6 6-6 6";

/** A question mark in a circle. */
const QUESTION = [
  "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18Z",
  "M9.6 9.4a2.5 2.5 0 0 1 4.9.7c0 1.7-2.5 2.2-2.5 3.6",
  "M12 16.9h.01",
];

/** The seal with its check, without a tooltip or a name: for places that say "Verified" in words too. */
export function seal(): HTMLElement {
  return el(
    "span",
    { className: "verified-mark" },
    svgIcon({ d: SEAL, className: "seal" }, { d: "m8.6 12.3 2.3 2.3 4.5-4.6", className: "check" }),
  );
}

/**
 * The mark shown right of a verified model's name (tested on a real device), with a "Verified" tooltip.
 * `focusable` lets keyboard users reach the tooltip; leave it off inside a button.
 */
export function verifiedMark(focusable = false): HTMLElement {
  const mark = seal();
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

/** A row of the list, listed under its vendor's name. */
interface Row {
  vendor: string;
  li: HTMLLIElement;
  /** How many models the row stands for: 1, or more for unsupported models that share a reason. */
  models: number;
}

/** A supported model's row: a button that opens it. */
interface Item extends Row {
  model: ModelInfo;
  button: HTMLButtonElement;
  status: HTMLElement;
}

/** How many models a section lists for each vendor that has some, in the section's order. */
type Counts = [vendor: string, models: number][];

/**
 * Rows grouped by vendor, in the order they come. `show` lists every row but `open` (the open device, which
 * sits under "Connected"), hides the groups left empty, and returns how many models it lists.
 */
function vendorGroups(rows: readonly Row[]) {
  const vendors = [...new Set(rows.map((r) => r.vendor))].map((vendor) => {
    const list = el("ul");
    const group = el("section", { className: "vendor" }, el("h3", { className: "vendor-name" }, vendor), list);
    return { vendor, group, list, rows: rows.filter((r) => r.vendor === vendor) };
  });
  const show = (open: Row | undefined): Counts =>
    vendors.flatMap((v) => {
      const rest = v.rows.filter((r) => r !== open);
      v.list.replaceChildren(...rest.map((r) => r.li));
      v.group.hidden = rest.length === 0;
      const models = rest.reduce((sum, r) => sum + r.models, 0);
      return models === 0 ? [] : [[v.vendor, models] as [string, number]];
    });
  return { groups: vendors.map((v) => v.group), show };
}

interface Section {
  readonly root: HTMLElement;
  /** Lists every row but `open`, and hides the section if that leaves none. */
  show(open: Row | undefined): void;
}

interface CollapsibleSection extends Section {
  /** Opens the section, scrolls it into view and focuses its title button. */
  reveal(): void;
}

/** A titled section of the device list, grouped by vendor. */
function vendorSection(title: string, rows: readonly Row[]): Section {
  const { groups, show } = vendorGroups(rows);
  const root = el("section", { className: "device-section" }, el("h2", { className: "nav-title" }, title), ...groups);
  return {
    root,
    show: (open) => {
      root.hidden = show(open).length === 0;
    },
  };
}

/**
 * A section of the device list whose title is a disclosure button. Collapsed, a line under the title sums up
 * its vendors and how many models each lists; clicking it also opens the section. Whether it is open is
 * remembered (prefs.ts) and applied before the list is shown. `extras` go right after the title, outside
 * its button.
 */
function collapsibleSection(
  section: ListSection,
  title: string,
  rows: readonly Row[],
  ...extras: HTMLElement[]
): CollapsibleSection {
  const { groups, show } = vendorGroups(rows);
  const bodyId = `device-section-${section}`;
  const summaryId = `${bodyId}-summary`;
  const toggle = el("button", { type: "button", className: "nav-toggle" }, icon(CHEVRON), title);
  toggle.setAttribute("aria-controls", bodyId);
  const summary = el("p", { className: "nav-summary", id: summaryId });
  const body = el("div", { className: "device-section-body", id: bodyId }, ...groups);
  const root = el(
    "section",
    { className: "device-section collapsible" },
    el("div", { className: "nav-head" }, el("h2", { className: "nav-title" }, toggle), ...extras),
    summary,
    body,
  );

  let open = loadSectionOpen(localStorage, section);
  const render = () => {
    toggle.setAttribute("aria-expanded", String(open));
    body.hidden = !open;
    summary.hidden = open;
    // The summary describes the collapsed section's button.
    if (open) toggle.removeAttribute("aria-describedby");
    else toggle.setAttribute("aria-describedby", summaryId);
  };
  const setOpen = (value: boolean) => {
    open = value;
    saveSectionOpen(localStorage, section, open);
    render();
  };
  toggle.addEventListener("click", () => setOpen(!open));
  // A shortcut for the pointer; keyboard users have the button.
  summary.addEventListener("click", () => setOpen(true));
  render();

  return {
    root,
    show: (openRow) => {
      const counts = show(openRow);
      root.hidden = counts.length === 0;
      summary.replaceChildren(
        ...counts.flatMap(([vendor, n], i) => [
          i === 0 ? "" : " · ",
          el("span", { className: "nav-summary-vendor" }, vendor),
          ` ${n}`,
        ]),
      );
    },
    reveal: () => {
      if (!open) setOpen(true);
      toggle.focus({ preventScroll: true });
      const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
      root.scrollIntoView({ block: "start", behavior: reduced ? "instant" : "smooth" });
    },
  };
}

/**
 * A small button with a question mark that opens `content` in a popover beside it: `{ button, popover }`,
 * to be placed next to each other. The popover is in the top layer (the `popover` attribute), so the
 * scrolling list doesn't clip it; it is placed below the button, or above it when there is no room,
 * within the viewport. A click outside, Escape or tabbing out of it closes it, as does the button
 * scrolling out of sight. Browsers without popovers get the same behaviour from a fixed-position box.
 */
function helpPopover(id: string, label: string, ...content: (Node | string)[]) {
  const button = el("button", { type: "button", className: "nav-help" }, icon(...QUESTION));
  button.setAttribute("aria-label", label);
  const popover = el("div", { id, className: "help-popover" }, ...content);
  popover.setAttribute("role", "dialog");
  popover.setAttribute("aria-label", label);

  const native = typeof popover.showPopover === "function";
  const isOpen = () => (native ? popover.matches(":popover-open") : !popover.hidden);

  const place = () => {
    const anchor = button.getBoundingClientRect();
    const box = popover.getBoundingClientRect();
    const margin = 8;
    const gap = 6;
    // Lined up with the section title, the button's parent.
    const start = button.parentElement?.getBoundingClientRect().left ?? anchor.left;
    const left = Math.max(margin, Math.min(start, innerWidth - margin - box.width));
    const below = anchor.bottom + gap;
    const above = anchor.top - gap - box.height;
    const top =
      below + box.height <= innerHeight - margin
        ? below
        : above >= margin
          ? above
          : Math.max(margin, innerHeight - margin - box.height);
    popover.style.left = `${Math.round(left)}px`;
    popover.style.top = `${Math.round(top)}px`;
  };

  const close = () => {
    if (!isOpen()) return;
    if (native) popover.hidePopover();
    else {
      popover.hidden = true;
      closed();
    }
  };

  // Hidden or scrolled out of sight (also when the sidebar collapses to its rail): nothing to point at.
  const sight = new IntersectionObserver(([entry]) => {
    if (entry && !entry.isIntersecting) close();
  });
  const onScroll = () => place();
  const onPointerDown = (event: PointerEvent) => {
    const target = event.target as Node;
    if (!popover.contains(target) && !button.contains(target)) close();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    const inside = popover.contains(document.activeElement);
    close();
    if (inside) button.focus();
  };

  const opened = () => {
    button.dataset.open = "";
    sight.observe(button);
    addEventListener("scroll", onScroll, { capture: true, passive: true });
    addEventListener("resize", onScroll);
    if (!native) {
      button.setAttribute("aria-expanded", "true");
      document.addEventListener("pointerdown", onPointerDown, true);
      document.addEventListener("keydown", onKeyDown);
    }
  };
  function closed() {
    delete button.dataset.open;
    sight.disconnect();
    removeEventListener("scroll", onScroll, { capture: true });
    removeEventListener("resize", onScroll);
    if (!native) {
      button.setAttribute("aria-expanded", "false");
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown);
    }
  }

  // Tabbing from inside to somewhere else (not a click on its text, nor leaving the window).
  popover.addEventListener("focusout", (event) => {
    const to = event.relatedTarget;
    if (to instanceof Node && !popover.contains(to) && to !== button) close();
  });

  if (native) {
    popover.popover = "auto";
    button.setAttribute("popovertarget", id);
    // Placed once it is laid out, before it is first painted.
    popover.addEventListener("beforetoggle", (event) => {
      if (event.newState === "open") requestAnimationFrame(place);
    });
    popover.addEventListener("toggle", (event) => {
      if (event.newState === "open") opened();
      else closed();
    });
  } else {
    popover.hidden = true;
    button.setAttribute("aria-controls", id);
    button.setAttribute("aria-expanded", "false");
    button.addEventListener("click", () => {
      if (isOpen()) return close();
      popover.hidden = false;
      place();
      opened();
    });
  }

  return { button, popover };
}

/**
 * The sidebar list of devices. The open device sits under "Connected" at the top, under its vendor's name;
 * the others stay grouped by vendor, dimmed: verified models under "Supported", models not yet tested on a
 * real device under "Unverified", with a help button explaining what that means. "Unsupported" lists models
 * known not to work, with the reason once for the models of a vendor that share it; its rows are not
 * buttons. "Unverified" and "Unsupported" can be collapsed to a summary. A collapsed sidebar shows the open
 * device's thumbnail only, with a card of its details (vendor, name, Verified or not, status, firmware) on
 * hover or keyboard focus. Each device button's accessible name carries the same details.
 */
export function createDeviceList({ models, unsupported, onPick, reportUrl }: DeviceListOptions): DeviceList {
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
    // Escape hides the details card until the pointer or focus comes back (style.css).
    button.addEventListener("keydown", (event) => {
      if (event.key === "Escape") button.dataset.card = "closed";
    });
    for (const type of ["focus", "mouseenter"]) button.addEventListener(type, () => delete button.dataset.card);
    return { model, vendor: model.vendor, li: el("li", { className: "device-row" }, button), button, status, models: 1 };
  });

  // One row per reason within each vendor, in the order the reasons first come: the models' names, then the
  // reason once. Each name and the dot after it make a box of their own (style.css), so lines break only at
  // the spaces between the boxes: after a dot, never before one or inside a name that fits on a line.
  const byReason = new Map<string, UnsupportedModelInfo[]>();
  for (const model of unsupported) {
    const key = `${model.vendor}\n${model.reason}`;
    byReason.set(key, [...(byReason.get(key) ?? []), model]);
  }
  const unsupportedRows: Row[] = [...byReason.values()].map((group) => ({
    vendor: group[0].vendor,
    models: group.length,
    li: el(
      "li",
      { className: "unsupported-row" },
      el(
        "span",
        { className: "unsupported-names" },
        ...group.flatMap((model, i) => [
          ...(i === 0 ? [] : [" "]),
          el(
            "span",
            { className: "unsupported-item" },
            el("span", { className: "unsupported-name" }, model.name),
            ...(i === group.length - 1 ? [] : [el("span", { className: "unsupported-separator" }, " ·")]),
          ),
        ]),
      ),
      el("span", { className: "unsupported-reason" }, group[0].reason),
    ),
  }));

  const reread = iconButton("Re-read settings", icon("M20 12a8 8 0 1 1-2.34-5.66", "M20 4v4h-4"));
  const disconnect = iconButton(
    "Disconnect",
    // A chain link pulled apart, with marks at the break.
    icon("M9 7H7a5 5 0 0 0 0 10h2", "M15 7h2a5 5 0 0 1 0 10h-2", "M12 3v2", "M12 19v2"),
  );
  const actions = el("span", { className: "device-actions" }, reread, disconnect);

  // The same words as the callout shown for an open unverified model (index.html).
  const help = helpPopover(
    "unverified-help",
    "About Unverified models",
    el(
      "p",
      {},
      "Unverified models are built from the maker's official app but haven't been tested on a real device yet. " +
        "They work the same: connect one and try it.",
    ),
    el(
      "p",
      {},
      "If you own one, please report what works and what doesn't. Once someone confirms a model on a real " +
        "device, it becomes Verified.",
    ),
    el(
      "p",
      {},
      el("a", { className: "link-button", href: reportUrl, target: "_blank", rel: "noopener" }, "Report a device on GitHub"),
    ),
  );

  // The open device keeps its vendor heading, laid out like the groups below.
  const connectedList = el("ul");
  const connectedVendor = el("h3", { className: "vendor-name" });
  const connected = el(
    "section",
    { className: "device-section connected" },
    el("h2", { className: "nav-title" }, "Connected"),
    el("section", { className: "vendor" }, connectedVendor, connectedList),
  );
  const collapsible: Record<ListSection, CollapsibleSection> = {
    unverified: collapsibleSection(
      "unverified",
      "Unverified",
      items.filter((i) => !i.model.verified),
      help.button,
      help.popover,
    ),
    unsupported: collapsibleSection("unsupported", "Unsupported", unsupportedRows),
  };
  const sections = [
    vendorSection("Supported", items.filter((i) => i.model.verified)),
    collapsible.unverified,
    collapsible.unsupported,
  ];
  const root = el("div", { className: "device-list" }, connected, ...sections.map((s) => s.root));

  // The open device's details, in its button: shown beside the thumbnail when the sidebar is collapsed to a
  // rail (style.css). Its button's accessible name carries the same, so the card itself is hidden from it.
  const cardVendor = el("span", { className: "device-card-vendor" });
  const cardName = el("span", { className: "device-card-name" });
  const cardStatus = el("span", { className: "device-card-status" });
  const cardFirmware = el("span", { className: "device-card-firmware" });
  const card = el("span", { className: "device-card" }, cardVendor, cardName, cardStatus, cardFirmware);
  card.setAttribute("aria-hidden", "true");
  let openItem: Item | undefined;
  let firmware: string | null = null;

  /** Names `item`'s button by its details, such as "BTR25, FiiO, Verified, Connected, firmware 1.2". */
  const describe = (item: Item) => {
    const { name, vendor, verified } = item.model;
    const details = [name, vendor, verified ? "Verified" : "Unverified", item.status.textContent ?? ""];
    if (item === openItem && firmware) details.push(`firmware ${firmware}`);
    item.button.setAttribute("aria-label", details.join(", "));
  };

  const showCard = () => {
    if (!openItem) return card.remove();
    const { name, vendor, verified } = openItem.model;
    cardVendor.textContent = vendor;
    cardName.replaceChildren(name, verified ? seal() : el("span", { className: "device-card-tag" }, "Unverified"));
    cardStatus.textContent = openItem.status.textContent;
    cardFirmware.textContent = firmware ? `Firmware ${firmware}` : "";
    cardFirmware.hidden = !firmware;
    openItem.button.append(card);
  };

  const setActive = (modelId: string | null, label = "Connected") => {
    const open = items.find((i) => i.model.id === modelId);
    if (open !== openItem) firmware = null;
    openItem = open;
    for (const item of items) {
      const active = item === open;
      item.button.dataset.state = active ? "active" : "idle";
      item.status.textContent = active ? label : "Not connected";
      describe(item);
      if (active) item.button.setAttribute("aria-current", "true");
      else item.button.removeAttribute("aria-current");
    }
    showCard();
    connectedList.replaceChildren(...(open ? [open.li] : []));
    if (open) open.li.append(actions);
    else actions.remove();
    connectedVendor.textContent = open?.model.vendor ?? "";
    connected.hidden = !open;
    for (const section of sections) section.show(open);
  };
  setActive(null);

  const setFirmware = (version: string | null) => {
    firmware = version;
    if (!openItem) return;
    describe(openItem);
    showCard();
  };

  const revealSection = (section: ListSection) => collapsible[section].reveal();

  return { root, reread, disconnect, setActive, setFirmware, revealSection };
}
