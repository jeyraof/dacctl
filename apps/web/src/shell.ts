import { applyStaticText, lang, SWITCH_TO, t } from "./i18n.ts";
import { icon, PLUG, setTip } from "./icons.ts";
import { routePath, switchLangPath } from "./routes.ts";
import {
  type Lang,
  loadSidebarCollapsed,
  loadTheme,
  otherLang,
  otherTheme,
  saveLang,
  saveSidebarCollapsed,
  saveTheme,
  type Theme,
} from "./prefs.ts";

/** A window with a divider on the left, the sidebar. */
const PANEL = ["M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z", "M9 3v18"];
const CHEVRON_LEFT = "m16 9-3 3 3 3";
const CHEVRON_RIGHT = "m14 9 3 3-3 3";
const SUN = [
  "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8Z",
  "M12 2v2",
  "M12 20v2",
  "m4.93 4.93 1.41 1.41",
  "m17.66 17.66 1.41 1.41",
  "M2 12h2",
  "M20 12h2",
  "m6.34 17.66-1.41 1.41",
  "m19.07 4.93-1.41 1.41",
];
const MOON = ["M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z"];

const SVG_NS = "http://www.w3.org/2000/svg";

/**
 * The flags, drawn rather than emoji (Windows shows flag emoji as letters), both 3:2 in a 72×48 box with
 * a rounded edge. Every shape gives its own fill, so the stroke icons' styles don't reach them.
 *
 * Taegukgi, as the flag law draws it (국기법 시행령 별표): the taegeuk's diameter is half the flag's
 * height, centred; its red half is above the diagonal from the upper hoist to the lower fly corner, with
 * the red and blue each swelling into the other's side by a circle of half the diameter. The trigrams sit
 * on the diagonals, a quarter of the diameter from the taegeuk: geon ☰ upper left, gon ☷ lower right,
 * gam ☵ upper right, ri ☲ lower left. Each is half the diameter long and a third of it tall: three bars
 * of 1/12, 1/24 apart, a broken bar split by a gap of 1/24.
 */
const TAEGUKGI = (() => {
  // In units of 1/48 of the flag's height: diameter 24, bars 12 × 2, 3 apart, starting 6 off the taegeuk.
  const bar = (y: number, broken: boolean) =>
    broken
      ? `<rect x="-6" y="${y}" width="5.5" height="2"/><rect x="0.5" y="${y}" width="5.5" height="2"/>`
      : `<rect x="-6" y="${y}" width="12" height="2"/>`;
  /** A trigram's three bars from the outside in, above the centre (`y` < 0) of a turned group. */
  const outer = (broken: [boolean, boolean, boolean]) => broken.map((b, i) => bar(-26 + 3 * i, b)).join("");
  /** The same below the centre, from the inside out. */
  const inner = (broken: [boolean, boolean, boolean]) => broken.map((b, i) => bar(18 + 3 * i, b)).join("");
  // Turned so that up points to a corner: −56.31° to the upper hoist corner, −123.69° to the lower hoist one.
  const hoistUp = -(90 - (Math.atan2(2, 3) * 180) / Math.PI);
  const hoistDown = -(90 + (Math.atan2(2, 3) * 180) / Math.PI);
  return (
    `<rect x="-36" y="-24" width="72" height="48" fill="#fff"/>` +
    `<g transform="rotate(${hoistUp.toFixed(4)})">` +
    `<g fill="#000">${outer([false, false, false])}${inner([true, true, true])}</g>` +
    `<path fill="#cd2e3a" d="M0-12A12 12 0 0 1 0 12Z"/>` +
    `<path fill="#0047a0" d="M0-12A12 12 0 0 0 0 12A6 6 0 0 0 0 0Z"/>` +
    `<circle cy="-6" r="6" fill="#cd2e3a"/>` +
    `</g>` +
    `<g transform="rotate(${hoistDown.toFixed(4)})" fill="#000">${outer([false, true, false])}${inner([true, false, true])}</g>`
  );
})();

/** The US flag, simplified: 13 stripes and the canton over the top seven, two fifths of the width. */
const US_FLAG = (() => {
  const stripe = 48 / 13;
  const red = Array.from({ length: 7 }, (_, i) => `<rect x="-36" y="${(-24 + 2 * i * stripe).toFixed(3)}" width="72" height="${stripe.toFixed(3)}"/>`);
  // A few stars as dots, five rows staggered, enough to read as a canton at this size.
  const stars: string[] = [];
  for (let row = 0; row < 5; row++) {
    for (let col = 0; col < (row % 2 ? 4 : 5); col++) {
      stars.push(`<circle cx="${(-33 + col * 5.6 + (row % 2) * 2.8).toFixed(1)}" cy="${(-21.5 + row * 4.6).toFixed(1)}" r="1.1"/>`);
    }
  }
  return (
    `<rect x="-36" y="-24" width="72" height="48" fill="#fff"/>` +
    `<g fill="#b22234">${red.join("")}</g>` +
    `<rect x="-36" y="-24" width="28.8" height="${(7 * stripe).toFixed(3)}" fill="#3c3b6e"/>` +
    `<g fill="#fff">${stars.join("")}</g>`
  );
})();

let nextFlag = 0;

/** The inside of a flag's SVG, clipped by the clip path `clip` (an id unique in the page). */
function flagShapes(language: Lang, clip: string): string {
  return (
    `<clipPath id="${clip}"><rect x="-36" y="-24" width="72" height="48" rx="6"/></clipPath>` +
    `<g clip-path="url(#${clip})">${language === "ko" ? TAEGUKGI : US_FLAG}</g>` +
    // The edge, so the white reads on a white sidebar.
    `<rect class="flag-edge" x="-36" y="-24" width="72" height="48" rx="6" fill="none" vector-effect="non-scaling-stroke"/>`
  );
}

/** The flag as markup, for the pre-rendered pages (static-site.ts). */
export function flagMarkup(language: Lang, clip: string): string {
  return `<svg viewBox="-36 -24 72 48" aria-hidden="true" class="flag">${flagShapes(language, clip)}</svg>`;
}

/** A flag for the language link: the Korean one for Korean, the US one for English. */
function flag(language: Lang): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "-36 -24 72 48");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", "flag");
  svg.innerHTML = flagShapes(language, `flag-clip-${nextFlag++}`);
  return svg;
}

function byId<T extends HTMLElement>(id: string): T {
  const node = document.getElementById(id);
  if (!node) throw new Error(`#${id} is missing`);
  return node as T;
}

export interface Shell {
  /** Opens the sidebar if it is collapsed to a rail, as its button would (and remembered the same way). */
  expandSidebar(): void;
  /**
   * Asks `allow` before the language link leaves the page; it returns false to stay. Set once the page
   * knows what leaving would lose (unapplied EQ edits).
   */
  guardLanguageSwitch(allow: () => boolean): void;
  /** Points the language link at the current address in the other language, after the address changed. */
  updateLanguageLink(): void;
}

/**
 * The app shell's own controls: collapsing the sidebar to a rail, the language link and switching between
 * the light and dark theme. The sidebar and theme choices are remembered (prefs.ts) and live as attributes
 * on `<html>`, `data-sidebar` and `data-theme`, which style.css follows. The language is the address's
 * (routes.ts): the link goes to the same page in the other language and remembers that choice, which the
 * home page follows (index.html). Also fills index.html's static text in the page's language and points
 * the logo at the home page in it. Needs no wasm, so it runs before the core loads.
 */
export function setupShell(): Shell {
  const root = document.documentElement;
  const toggle = byId<HTMLButtonElement>("sidebar-toggle");
  const connect = byId<HTMLButtonElement>("connect");
  const langLink = byId<HTMLAnchorElement>("lang-toggle");
  const themeButton = byId<HTMLButtonElement>("theme-toggle");
  const colorScheme = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');

  applyStaticText();
  document.querySelector(".logo")?.setAttribute("href", routePath({ kind: "home" }, lang));
  // Shown in place of the label when the sidebar is collapsed.
  connect.prepend(icon(...PLUG));

  let collapsed = loadSidebarCollapsed(localStorage);
  const showSidebar = () => {
    if (collapsed) root.dataset.sidebar = "collapsed";
    else delete root.dataset.sidebar;
    toggle.setAttribute("aria-expanded", String(!collapsed));
    toggle.replaceChildren(icon(...PANEL, collapsed ? CHEVRON_RIGHT : CHEVRON_LEFT));
    setTip(toggle, t(collapsed ? "shell.expand" : "shell.collapse"));
  };
  showSidebar();
  const setCollapsed = (value: boolean) => {
    collapsed = value;
    saveSidebarCollapsed(localStorage, collapsed);
    showSidebar();
  };
  toggle.addEventListener("click", () => setCollapsed(!collapsed));

  // The link shows the flag of the language it switches to, and says so in that language. It loads the
  // same page in the other language and remembers the choice, unless the page would lose something and
  // the user says no. (A device reconnects there and is read again, a simulator restarts, the log stays.)
  const next = otherLang(lang);
  let allowSwitch = () => true;
  langLink.replaceChildren(flag(next));
  langLink.lang = next;
  langLink.hreflang = next;
  setTip(langLink, SWITCH_TO[next]);
  const updateLanguageLink = () => {
    langLink.href = switchLangPath(location.pathname, next) + location.search + location.hash;
  };
  updateLanguageLink();
  langLink.addEventListener("click", (event) => {
    if (!allowSwitch()) {
      event.preventDefault();
      return;
    }
    saveLang(localStorage, next);
  });

  // With nothing picked, the theme follows the system's, as the page did before it had a theme button.
  const systemDark = matchMedia("(prefers-color-scheme: dark)");
  let picked = loadTheme(localStorage);
  const current = (): Theme => picked ?? (systemDark.matches ? "dark" : "light");
  const showTheme = () => {
    if (picked) root.dataset.theme = picked;
    else delete root.dataset.theme;
    if (colorScheme) colorScheme.content = picked ?? "light dark";
    // The button shows the theme it switches to.
    const nextTheme = otherTheme(current());
    themeButton.replaceChildren(icon(...(nextTheme === "dark" ? MOON : SUN)));
    setTip(themeButton, t(nextTheme === "dark" ? "shell.toDark" : "shell.toLight"));
  };
  showTheme();
  themeButton.addEventListener("click", () => {
    picked = otherTheme(current());
    saveTheme(localStorage, picked);
    showTheme();
  });
  systemDark.addEventListener("change", showTheme);

  return {
    expandSidebar: () => {
      if (collapsed) setCollapsed(false);
    },
    guardLanguageSwitch: (allow) => {
      allowSwitch = allow;
    },
    updateLanguageLink,
  };
}
