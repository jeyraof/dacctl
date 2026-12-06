import { icon, PLUG, setTip } from "./icons.ts";
import {
  loadSidebarCollapsed,
  loadTheme,
  otherTheme,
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

function byId<T extends HTMLElement>(id: string): T {
  const node = document.getElementById(id);
  if (!node) throw new Error(`#${id} is missing`);
  return node as T;
}

export interface Shell {
  /** Opens the sidebar if it is collapsed to a rail, as its button would (and remembered the same way). */
  expandSidebar(): void;
}

/**
 * The app shell's own buttons: collapsing the sidebar to a rail and switching between the light and dark
 * theme. Both choices are remembered (prefs.ts) and live as attributes on `<html>`, `data-sidebar` and
 * `data-theme`, which style.css follows. Needs no wasm, so it runs before the core loads.
 */
export function setupShell(): Shell {
  const root = document.documentElement;
  const toggle = byId<HTMLButtonElement>("sidebar-toggle");
  const connect = byId<HTMLButtonElement>("connect");
  const themeButton = byId<HTMLButtonElement>("theme-toggle");
  const colorScheme = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');

  // Shown in place of the label when the sidebar is collapsed.
  connect.prepend(icon(...PLUG));

  let collapsed = loadSidebarCollapsed(localStorage);
  const showSidebar = () => {
    if (collapsed) root.dataset.sidebar = "collapsed";
    else delete root.dataset.sidebar;
    toggle.setAttribute("aria-expanded", String(!collapsed));
    toggle.replaceChildren(icon(...PANEL, collapsed ? CHEVRON_RIGHT : CHEVRON_LEFT));
    setTip(toggle, collapsed ? "Expand sidebar" : "Collapse sidebar");
  };
  showSidebar();
  const setCollapsed = (value: boolean) => {
    collapsed = value;
    saveSidebarCollapsed(localStorage, collapsed);
    showSidebar();
  };
  toggle.addEventListener("click", () => setCollapsed(!collapsed));

  // With nothing picked, the theme follows the system's, as the page did before it had a theme button.
  const systemDark = matchMedia("(prefers-color-scheme: dark)");
  let picked = loadTheme(localStorage);
  const current = (): Theme => picked ?? (systemDark.matches ? "dark" : "light");
  const showTheme = () => {
    if (picked) root.dataset.theme = picked;
    else delete root.dataset.theme;
    if (colorScheme) colorScheme.content = picked ?? "light dark";
    // The button shows the theme it switches to.
    const next = otherTheme(current());
    themeButton.replaceChildren(icon(...(next === "dark" ? MOON : SUN)));
    setTip(themeButton, next === "dark" ? "Switch to dark mode" : "Switch to light mode");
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
  };
}
